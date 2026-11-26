//! What the window can ask for. Everything that reads disk, network or waits
//! runs off the main thread.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use smm_core::config::{self, ConfigRef, Document};
use smm_core::diagnose::Cause;
use smm_core::error::{Code, Error, Result};
use smm_core::modrinth::{Hit, Known};
use smm_core::pack::{Pack, Root, ServerInfo, jar_path};
use smm_core::plan::{Change, Planner};
use smm_core::settings::{self, Settings};
use smm_core::trial::{self, Outcome};
use smm_core::{export as packing, jar, process, transaction};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use crate::server::Status;
use crate::state::App;

#[derive(Serialize)]
pub struct Start {
    settings: Settings,
    instances: Vec<PathBuf>,
}

#[derive(Serialize)]
pub struct Update {
    version: String,
    number: String,
    beta: bool,
}

#[derive(Serialize)]
pub struct Online {
    updates: BTreeMap<String, Update>,
    /// Mods both sides must have, according to their authors.
    both: Vec<String>,
    /// Modrinth project of each mod, to tell what is already installed.
    projects: BTreeMap<String, String>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Applied {
    Done { tried: bool },
    Failed { cause: Cause },
}

#[derive(Serialize)]
pub struct Log {
    status: Status,
    lines: Vec<String>,
}

#[tauri::command(async)]
pub fn settings(app: State<App>) -> Start {
    Start {
        settings: app.settings(),
        instances: settings::instances(),
    }
}

#[tauri::command(async)]
pub fn save_settings(app: State<App>, settings: Settings) -> Result<()> {
    if app.busy() {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    if let Some(server) = &settings.server {
        ServerInfo::read(server)?;
    }

    if let Some(instance) = settings.instance.as_ref().filter(|p| !p.join("mods").is_dir()) {
        return Err(Error::new(Code::NotAnInstance, instance.display().to_string()));
    }

    app.set_settings(settings)
}

#[tauri::command(async)]
pub fn pick_folder(handle: AppHandle) -> Option<PathBuf> {
    handle.dialog().file().blocking_pick_folder()?.into_path().ok()
}

#[tauri::command(async)]
pub fn pick_java(handle: AppHandle) -> Option<PathBuf> {
    handle
        .dialog()
        .file()
        .add_filter("Java", &["exe"])
        .blocking_pick_file()?
        .into_path()
        .ok()
}

#[tauri::command(async)]
pub fn load(app: State<App>) -> Result<Pack> {
    Pack::load(&app.roots()?)
}

#[tauri::command(async)]
pub fn online(app: State<App>) -> Result<Online> {
    let pack = Pack::load(&app.roots()?)?;
    let known = identify(&app, &pack)?;
    let found = app
        .modrinth
        .updates(&known.by_hash, &pack.info.minecraft, app.settings().beta)?;
    let projects = known.projects(&pack.mods);
    let both = app.modrinth.needed_on_both(&projects.keys().collect::<Vec<_>>())?;
    let mut online = Online {
        updates: BTreeMap::new(),
        both: projects
            .iter()
            .filter(|(project, _)| both.contains(*project))
            .map(|(_, id)| id.clone())
            .collect(),
        projects,
    };

    for m in &pack.mods {
        let Some((_, placed)) = m.any() else { continue };

        if let Some(v) = found.get(&placed.sha512) {
            online.updates.insert(
                m.id.clone(),
                Update {
                    version: v.id.clone(),
                    number: v.version_number.clone(),
                    beta: v.version_type != "release",
                },
            );
        }
    }

    Ok(online)
}

#[tauri::command(async)]
pub fn icons(app: State<App>) -> Result<HashMap<String, String>> {
    let roots = app.roots()?;
    let pack = Pack::load(&roots)?;

    Ok(pack
        .mods
        .iter()
        .filter_map(|m| {
            let (root, placed) = m.any()?;
            let bytes = jar::icon(&jar_path(&roots, root, placed).ok()?)?;
            Some((
                m.id.clone(),
                format!("data:image/png;base64,{}", STANDARD.encode(bytes)),
            ))
        })
        .collect())
}

#[tauri::command(async)]
pub fn open_config(app: State<App>, at: ConfigRef) -> Result<Document> {
    config::open(&app.roots()?, &at)
}

#[tauri::command(async)]
pub fn search(app: State<App>, text: String) -> Result<Vec<Hit>> {
    let info = ServerInfo::read(&app.roots()?.server)?;

    app.modrinth.search(&text, &info.minecraft)
}

#[tauri::command(async)]
pub fn apply(handle: AppHandle, app: State<App>, changes: Vec<Change>) -> Result<Applied> {
    let _turn = app.turn()?;
    let roots = app.roots()?;
    let pack = Pack::load(&roots)?;
    let step = |name: &str| {
        let _ = handle.emit("apply-step", name);
    };

    step("download");
    // Config edits work without a network, so only ask when it matters.
    let online = changes
        .iter()
        .any(|c| matches!(c, Change::Update { .. } | Change::Add { .. }));
    let known = if online { identify(&app, &pack)? } else { app.known() };
    let ops = Planner {
        roots: &roots,
        pack: &pack,
        known: &known,
        modrinth: &app.modrinth,
        beta: app.settings().beta,
    }
    .plan(&changes)?;

    let tried = ops.iter().any(|o| o.root() == Root::Server);

    if tried {
        step("trial");
        let scratch = fresh(&app.work.join("trial"))?;
        let launch = app.launch(&roots, &pack.info)?;
        let outcome = trial::run(&roots.server, &pack.info, &ops, &launch, &scratch, &app.cancel);
        // It holds a copy of the server's settings; do not leave it around.
        let _ = fs::remove_dir_all(&scratch);

        if let Outcome::Fails(cause) = outcome? {
            return Ok(Applied::Failed { cause });
        }
    }

    step("copy");
    // Only the last change can be undone, so its backup replaces the previous.
    drop(app.take_undo());
    let backup = fresh(&app.work.join("undo"))?;
    app.set_undo(transaction::apply(&roots, &ops, &backup)?);
    app.server.forget_crash(&handle);

    Ok(Applied::Done { tried })
}

#[tauri::command]
pub fn cancel(app: State<App>) {
    app.cancel.store(true, Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn undo(app: State<App>) -> Result<()> {
    let _turn = app.turn()?;

    match app.take_undo() {
        Some(undo) => undo.revert(),
        None => Err(Error::new(Code::Stale, "")),
    }
}

/// How many mods were exported, or nothing when the dialog was closed.
#[tauri::command(async)]
pub fn export(handle: AppHandle, app: State<App>) -> Result<Option<usize>> {
    let roots = app.roots()?;
    roots.path(Root::Instance)?;
    let pack = Pack::load(&roots)?;
    let known = identify(&app, &pack)?;
    let chosen = handle
        .dialog()
        .file()
        .add_filter("Modrinth", &["mrpack"])
        .set_file_name(format!("{}.mrpack", pack.info.name))
        .blocking_save_file()
        .and_then(|p| p.into_path().ok());

    match chosen {
        Some(to) => packing::mrpack(&roots, &pack, &known, &to).map(Some),
        None => Ok(None),
    }
}

#[tauri::command(async)]
pub fn start_server(handle: AppHandle, app: State<App>) -> Result<()> {
    let roots = app.roots()?;

    if app.busy() || process::world_in_use(&roots.server) {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    let info = ServerInfo::read(&roots.server)?;
    let launch = app.launch(&roots, &info)?;

    app.server.start(&handle, &launch)
}

/// The user agreed to the EULA in the window.
#[tauri::command(async)]
pub fn accept_eula(handle: AppHandle, app: State<App>) -> Result<()> {
    process::accept_eula(&app.roots()?.server)?;
    app.server.forget_crash(&handle);

    Ok(())
}

#[tauri::command(async)]
pub fn stop_server(handle: AppHandle, app: State<App>) -> Result<()> {
    app.server.stop(&handle)
}

#[tauri::command(async)]
pub fn send_command(app: State<App>, command: String) -> Result<()> {
    app.server.send(&command)
}

#[tauri::command(async)]
pub fn server_log(app: State<App>) -> Log {
    Log {
        status: app.server.status(),
        lines: app.server.log(),
    }
}

/// Stop whatever is going on, wait for it, and leave.
#[tauri::command(async)]
pub fn quit(handle: AppHandle, app: State<App>) -> Result<()> {
    app.cancel.store(true, Ordering::Relaxed);
    app.server.stop(&handle)?;

    while app.busy() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    handle.exit(0);

    Ok(())
}

fn identify(app: &App, pack: &Pack) -> Result<Known> {
    let mut known = app.known();
    let hashes: Vec<String> = pack
        .mods
        .iter()
        .flat_map(|m| [&m.server, &m.instance])
        .flatten()
        .map(|p| p.sha512.clone())
        .collect();

    if hashes.iter().any(|h| !known.by_hash.contains_key(h)) {
        known = Known {
            by_hash: app.modrinth.identify(&hashes)?,
        };
        app.set_known(known.clone());
    }

    Ok(known)
}

/// An empty folder of our own to work in.
fn fresh(path: &std::path::Path) -> Result<PathBuf> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(Error::io(path, &e)),
        _ => {}
    }

    fs::create_dir_all(path).map_err(|e| Error::io(path, &e))?;

    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_folder_is_empty() {
        let dir = std::env::temp_dir().join("smm-fresh-test");
        fs::create_dir_all(dir.join("old")).unwrap();

        assert_eq!(fs::read_dir(fresh(&dir).unwrap()).unwrap().count(), 0);

        fs::remove_dir_all(dir).unwrap();
    }
}
