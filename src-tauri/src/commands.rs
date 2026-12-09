//! What the window can ask for. Everything that reads disk, network or waits
//! runs off the main thread.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use smm_core::config::{self, ConfigRef, Document};
use smm_core::create::{self, Blueprint};
use smm_core::error::{Code, Error, Result};
use smm_core::manifest;
use smm_core::modrinth::{Hit, Known, Target};
use smm_core::network::{self, Member, Network};
use smm_core::pack::{Pack, Root, ServerInfo, jar_path};
use smm_core::plan::{Change, Planner};
use smm_core::platform::Platform;
use smm_core::process::Tuning;
use smm_core::settings::{self, Entry, Settings};
use smm_core::sources::Sources;
use smm_core::{export as packing, jar, java, process, transaction};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use crate::server::{Phase, Status};
use crate::state::App;

#[derive(Serialize)]
pub struct Start {
    settings: Settings,
    instances: Vec<PathBuf>,
    library: Vec<Item>,
}

/// One server in the list on the left.
#[derive(Serialize)]
pub struct Item {
    path: PathBuf,
    name: String,
    /// Missing when the folder is gone or holds no server any more.
    info: Option<ServerInfo>,
    port: Option<u16>,
    phase: Phase,
    /// The proxy this server is behind, when the app knows both.
    proxy: Option<PathBuf>,
    /// Whether it lets a proxy in, this one or one elsewhere.
    linked: bool,
    /// Its manifest, when the folder keeps one.
    shared: Option<Shared>,
}

#[derive(Serialize)]
pub struct Shared {
    platform: Platform,
    minecraft: String,
    /// Mods or plugins it lists that the folder lacks.
    missing: usize,
}

/// How a manifest came out of the jars in a folder.
#[derive(Serialize)]
pub struct Listed {
    listed: usize,
    /// Jars no source knows, which go into the repository as they are.
    unknown: Vec<String>,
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
    /// Project of each mod, to tell what is already installed.
    projects: BTreeMap<String, String>,
    /// Pictures of the projects, by mod.
    icons: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct Log {
    status: Status,
    lines: Vec<String>,
}

#[derive(Serialize)]
pub struct NetworkView {
    network: Network,
    members: Vec<MemberView>,
}

#[derive(Serialize)]
pub struct MemberView {
    name: String,
    address: String,
    /// The folder, when the server is on this machine and in the app.
    path: Option<PathBuf>,
    phase: Phase,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Join {
    New {
        platform: Platform,
        minecraft: String,
        port: u16,
        eula: bool,
    },
    Existing {
        path: PathBuf,
    },
    Remote {
        address: String,
    },
}

#[derive(Deserialize)]
pub struct NewNetwork {
    parent: PathBuf,
    name: String,
    minecraft: String,
    port: u16,
    servers: Vec<String>,
    online_mode: bool,
    eula: bool,
}

#[derive(Clone, Serialize)]
struct Step<'a> {
    name: &'a str,
    step: &'a str,
}

#[tauri::command(async)]
pub fn settings(app: State<App>) -> Start {
    Start {
        settings: app.settings(),
        instances: settings::instances(),
        library: library(&app),
    }
}

#[tauri::command(async)]
pub fn library_list(app: State<App>) -> Vec<Item> {
    library(&app)
}

/// Memory, Java and betas; the folders change through their own commands.
#[tauri::command(async)]
pub fn save_settings(app: State<App>, memory_mb: u32, java: Option<PathBuf>, beta: bool) -> Result<Settings> {
    app.edit(|s| {
        s.memory_mb = memory_mb.clamp(512, 65536);
        s.java = java;
        s.beta = beta;
    })
}

#[tauri::command(async)]
pub fn set_instance(app: State<App>, instance: Option<PathBuf>) -> Result<Settings> {
    let current = app.current()?;

    if let Some(path) = instance.as_ref().filter(|p| !p.join("mods").is_dir()) {
        return Err(Error::new(Code::NotAnInstance, path.display().to_string()));
    }

    app.edit(|s| {
        if let Some(entry) = s.servers.iter_mut().find(|e| e.path == current) {
            entry.instance = instance;
        }
    })
}

/// Memory for one server, or none to take the one for all.
#[tauri::command(async)]
pub fn set_memory(app: State<App>, path: PathBuf, memory_mb: Option<u32>) -> Result<Settings> {
    app.edit(|s| {
        if let Some(entry) = s.servers.iter_mut().find(|e| e.path == path) {
            entry.memory_mb = memory_mb.map(|mb| mb.clamp(512, 65536));
        }
    })
}

/// Open another server in the window.
#[tauri::command(async)]
pub fn select(app: State<App>, path: PathBuf) -> Result<Settings> {
    app.edit(|s| s.current = Some(path))
}

/// Add a folder that already holds a server.
#[tauri::command(async)]
pub fn add_folder(app: State<App>, path: PathBuf, instance: Option<PathBuf>) -> Result<Settings> {
    // A clone of a shared server has its manifest but none of its jars yet.
    if manifest::load(&path)?.is_none() {
        ServerInfo::read(&path)?;
    }

    register(&app, &path, instance)?;

    app.edit(|s| s.current = Some(path))
}

/// Take a server out of the list. Its folder stays as it is.
#[tauri::command(async)]
pub fn forget(app: State<App>, path: PathBuf) -> Result<Settings> {
    if app.server(&path).live() {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    app.edit(|s| {
        s.servers.retain(|e| e.path != path);

        if s.current.as_ref() == Some(&path) {
            s.current = s.servers.first().map(|e| e.path.clone());
        }
    })
}

/// The open server's own settings files that its folder has.
#[tauri::command(async)]
pub fn server_files(app: State<App>) -> Result<Vec<ConfigRef>> {
    Ok(config::server_files(&app.current()?))
}

#[derive(Serialize)]
pub struct Script {
    /// The script the folder has, if any.
    name: Option<String>,
    content: Option<String>,
    /// The flags that suit this kind of server.
    tuning: Tuning,
}

#[tauri::command(async)]
pub fn start_script(app: State<App>) -> Result<Script> {
    let path = app.current()?;
    let info = ServerInfo::read(&path)?;
    let found = process::find_script(&path);

    Ok(Script {
        name: found.as_ref().map(|(name, _)| name.clone()),
        content: found.map(|(_, text)| text),
        tuning: Tuning::for_proxy(info.platform.proxy()),
    })
}

/// A launcher script for the open server, as the app would start it.
#[tauri::command(async)]
pub fn make_start_script(app: State<App>, name: String, tuning: Tuning, restart: bool) -> Result<String> {
    let path = app.current()?;
    let roots = app.settings().roots(Some(&path))?;
    let info = ServerInfo::read(&path)?;
    let launch = app.launch(&roots, &info)?;

    Ok(process::start_script(&name, &launch, tuning, restart))
}

/// Write the launcher script. Saved under a new name, it replaces the old one.
#[tauri::command(async)]
pub fn save_start_script(app: State<App>, old: Option<String>, name: String, content: String) -> Result<()> {
    let folder = app.current()?;

    if !process::is_script(&name) || old.as_deref().is_some_and(|o| !process::is_script(o)) {
        return Err(Error::new(Code::BadConfig, name));
    }

    // Windows wants CRLF in a batch file; a shell wants LF.
    let lf = content.replace("\r\n", "\n");
    let text = if name.to_ascii_lowercase().ends_with(".sh") {
        lf
    } else {
        lf.replace('\n', "\r\n")
    };
    let path = folder.join(&name);
    fs::write(&path, text).map_err(|e| Error::io(&path, &e))?;

    if let Some(old) = old.filter(|o| *o != name) {
        let before = folder.join(old);

        if before.is_file() {
            fs::remove_file(&before).map_err(|e| Error::io(&before, &e))?;
        }
    }

    Ok(())
}

/// Start keeping the server's mods or plugins in a manifest, and their jars out of git.
#[tauri::command(async)]
pub fn share(app: State<App>, path: PathBuf) -> Result<Listed> {
    write_manifest(&app, &path)
}

fn write_manifest(app: &App, path: &Path) -> Result<Listed> {
    let roots = app.settings().roots(Some(path))?;
    let pack = Pack::load(&roots)?;
    let known = identify(app, &pack)?;
    let scan = manifest::scan(&app.modrinth, &roots, &pack, &known)?;
    manifest::save(path, &scan.manifest)?;
    manifest::ignore(path, roots.content(Root::Server), &scan.unknown)?;

    Ok(Listed {
        listed: scan.manifest.content.len(),
        unknown: scan.unknown,
    })
}

/// Stop keeping the manifest. Asked with the server's name typed out.
#[tauri::command(async)]
pub fn unshare(path: PathBuf, confirm: String) -> Result<()> {
    named(&path, &confirm)?;

    manifest::remove(&path)
}

/// Get what the manifest lists and the folder lacks, the server itself included.
#[tauri::command(async)]
pub fn install_shared(handle: AppHandle, app: State<App>, path: PathBuf) -> Result<()> {
    if app.server(&path).live() {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    let _turn = app.work_turn()?;
    let shared = manifest::load(&path)?.ok_or_else(|| Error::new(Code::Stale, manifest::FILE))?;
    let name = jar::file_name(&path);
    let step = |s: &str| {
        let _ = handle.emit("create-step", Step { name: &name, step: s });
    };

    if ServerInfo::read(&path).is_err() {
        let needs = if shared.platform.proxy() {
            21
        } else {
            java::assumed(&shared.minecraft)
        };
        let plan = Blueprint {
            platform: shared.platform,
            minecraft: shared.minecraft.clone(),
            folder: path.clone(),
            port: 0,
            online_mode: false,
            eula: false,
            loader: shared.loader.clone(),
        };
        create::download(app.modrinth.fetch(), &plan, &app.java(needs)?, &step, &app.cancel)?;
    }

    let missing = manifest::missing(&path, &shared);

    manifest::install(&app.modrinth, &path, &shared, &missing, &|item| {
        let _ = handle.emit(
            "create-step",
            Step {
                name: item,
                step: "item",
            },
        );
    })
}

/// Send a server's folder to the Recycle Bin and take it off the list. Asked
/// with the server's name typed out.
#[tauri::command(async)]
pub fn delete_server(app: State<App>, path: PathBuf, confirm: String) -> Result<Settings> {
    named(&path, &confirm)?;

    if app.settings().entry(&path).is_none() {
        return Err(Error::new(Code::NotAServer, path.display().to_string()));
    }

    if app.server(&path).live() || process::world_in_use(&path) {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    let item = library(&app).into_iter().find(|i| i.path == path);

    // A server behind a proxy leaves its network; a proxy lets its servers go.
    if let Some(proxy) = item.as_ref().and_then(|i| i.proxy.clone()) {
        for member in members(&app, &proxy)? {
            if member.path.as_ref() == Some(&path) {
                network::remove_server(&proxy, &member.name)?;
            }
        }
    }

    if item
        .as_ref()
        .and_then(|i| i.info.as_ref())
        .is_some_and(|i| i.platform.proxy())
    {
        let online = network::read(&path)?.online_mode;

        for member in members(&app, &path)? {
            if let Some(server) = member.path {
                let info = ServerInfo::read(&server)?;
                network::unlink(&server, info.platform, online)?;
            }
        }
    }

    trash::delete(&path).map_err(|e| Error::new(Code::Io, format!("{}: {e}", path.display())))?;

    app.edit(|s| {
        s.servers.retain(|e| e.path != path);

        if s.current.as_ref() == Some(&path) {
            s.current = s.servers.first().map(|e| e.path.clone());
        }
    })
}

#[derive(Deserialize)]
pub struct Reinstall {
    platform: Platform,
    minecraft: String,
    keep_world: bool,
}

/// Put another kind or version of server in this one's folder. What the old
/// one leaves goes to the Recycle Bin. Asked with the server's name typed out.
#[tauri::command(async)]
pub fn reinstall_server(
    handle: AppHandle,
    app: State<App>,
    path: PathBuf,
    plan: Reinstall,
    confirm: String,
) -> Result<Settings> {
    named(&path, &confirm)?;

    if app.settings().entry(&path).is_none() {
        return Err(Error::new(Code::NotAServer, path.display().to_string()));
    }

    if app.server(&path).live() || process::world_in_use(&path) {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    let _turn = app.work_turn()?;
    let old = ServerInfo::read(&path)?;
    let link = network::link_of(&path, old.platform);

    // Only these let a proxy in without a mod to add first.
    if link.is_some() && !matches!(plan.platform, Platform::Paper | Platform::Purpur | Platform::Folia) {
        return Err(Error::new(Code::Unsupported, format!("{:?}", plan.platform)));
    }

    // Its last change was made to a server that is no longer there.
    drop(app.take_undo(&path));

    let eula = fs::read_to_string(path.join("eula.txt")).is_ok_and(|t| t.lines().any(|l| l.trim() == "eula=true"));
    let blueprint = Blueprint {
        platform: plan.platform,
        minecraft: plan.minecraft.clone(),
        folder: path.clone(),
        port: 0,
        online_mode: false,
        eula,
        loader: String::new(),
    };
    let name = jar::file_name(&path);
    let step = |s: &str| {
        let _ = handle.emit("create-step", Step { name: &name, step: s });
    };
    let java = app.java(java::assumed(&plan.minecraft))?;
    let aside = create::reinstall(
        app.modrinth.fetch(),
        &blueprint,
        plan.keep_world,
        &java,
        &step,
        &app.cancel,
    )?;

    // Without a Recycle Bin, as on some network drives, it stays beside the server.
    let _ = trash::delete(&aside);

    if let Some((code, online)) = link {
        network::link(&path, plan.platform, &code, online, false)?;
    }

    // A Modrinth instance is for mods.
    app.edit(|s| {
        if plan.platform.plugins()
            && let Some(entry) = s.servers.iter_mut().find(|e| e.path == path)
        {
            entry.instance = None;
        }

        s.current = Some(path.clone());
    })?;

    // The manifest still lists what the old server had.
    if manifest::load(&path)?.is_some() {
        write_manifest(&app, &path)?;
    }

    Ok(app.settings())
}

/// What was typed has to be the server's name, as a last look before something
/// that cannot be taken back.
fn named(path: &Path, confirm: &str) -> Result<()> {
    if confirm.trim() == jar::file_name(path) {
        Ok(())
    } else {
        Err(Error::new(Code::BadConfig, confirm))
    }
}

/// Show a server's folder in the file explorer. Only folders in the list.
#[tauri::command(async)]
pub fn open_folder(app: State<App>, path: PathBuf) -> Result<()> {
    if app.settings().entry(&path).is_none() || !path.is_dir() {
        return Err(Error::new(Code::NotAServer, path.display().to_string()));
    }

    std::process::Command::new("explorer")
        .arg(&path)
        .spawn()
        .map(drop)
        .map_err(|e| Error::io(&path, &e))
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
    let roots = app.roots()?;
    let pack = Pack::load(&roots)?;
    let known = identify(&app, &pack)?;
    let target = Target::of(&pack.info);
    let beta = app.settings().beta;
    let found = app.modrinth.updates(&known.by_hash, &target, beta)?;
    let mut projects = known.projects(&pack.mods);
    let both = if roots.instance.is_some() {
        app.modrinth.needed_on_both(&projects.keys().collect::<Vec<_>>())?
    } else {
        Default::default()
    };
    let mut online = Online {
        updates: BTreeMap::new(),
        both: projects
            .iter()
            .filter(|(project, _)| both.contains(*project))
            .map(|(_, id)| id.clone())
            .collect(),
        projects: BTreeMap::new(),
        icons: BTreeMap::new(),
    };
    let sources = Sources::load(&roots.server);

    for m in &pack.mods {
        let Some((_, placed)) = m.any() else { continue };

        if let Some(v) = found.get(&placed.sha512) {
            online.updates.insert(m.id.clone(), update(v));
        }

        // Hangar cannot recognize a jar, so its newest version is asked by name.
        if let Some(record) = m.server.as_ref().and_then(|p| sources.0.get(&p.file)) {
            projects.insert(record.project.clone(), m.id.clone());

            if let Ok(v) = app.modrinth.pick(&record.project, &target, beta)
                && v.version_number != record.version
            {
                online.updates.insert(m.id.clone(), update(&v));
            }
        }
    }

    let pictures = app.modrinth.pictures(&projects.keys().collect::<Vec<_>>());
    online.icons = projects
        .iter()
        .filter_map(|(project, id)| Some((id.clone(), pictures.get(project)?.clone())))
        .collect();
    online.projects = projects;

    Ok(online)
}

fn update(v: &smm_core::modrinth::Version) -> Update {
    Update {
        version: v.id.clone(),
        number: v.version_number.clone(),
        beta: v.version_type != "release",
    }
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

    app.modrinth.search(&text, &Target::of(&info))
}

#[tauri::command(async)]
pub fn apply(handle: AppHandle, app: State<App>, changes: Vec<Change>) -> Result<()> {
    let roots = app.roots()?;
    let _turn = app.turn(&roots.server)?;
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

    // Changes go straight in: Undo brings the server back if one breaks it.
    let touches_server = ops
        .iter()
        .any(|o| o.root() == Root::Server && !o.rel().starts_with(".smm"));

    step("copy");
    drop(app.take_undo(&roots.server));
    let backup = fresh(&app.work.join("undo"))?;
    app.set_undo(&roots.server, transaction::apply(&roots, &ops, &backup)?);
    app.server(&roots.server).forget_crash(&handle);

    // A server that keeps its list in a manifest keeps it current. The change
    // itself went in already, so a list that cannot be written waits for the next.
    if touches_server && manifest::load(&roots.server).is_ok_and(|m| m.is_some()) {
        let _ = write_manifest(&app, &roots.server);
    }

    Ok(())
}

#[tauri::command]
pub fn cancel(app: State<App>) {
    app.cancel.store(true, Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn undo(app: State<App>) -> Result<()> {
    let folder = app.current()?;
    let _turn = app.turn(&folder)?;

    match app.take_undo(&folder) {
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
pub fn start_server(handle: AppHandle, app: State<App>, path: PathBuf) -> Result<()> {
    start(&handle, &app, &path)
}

fn start(handle: &AppHandle, app: &App, path: &Path) -> Result<()> {
    let server = app.server(path);

    if server.live() || process::world_in_use(path) {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    let roots = app.settings().roots(Some(path))?;
    let info = ServerInfo::read(path)?;
    let launch = app.launch(&roots, &info)?;

    server.start(handle, &launch)
}

/// Start a proxy and every server of its network that lives on this machine.
#[tauri::command(async)]
pub fn start_network(handle: AppHandle, app: State<App>, proxy: PathBuf) -> Result<()> {
    for member in members(&app, &proxy)? {
        if let Some(path) = member.path
            && !app.server(&path).live()
        {
            start(&handle, &app, &path)?;
        }
    }

    if !app.server(&proxy).live() {
        start(&handle, &app, &proxy)?;
    }

    Ok(())
}

#[tauri::command(async)]
pub fn stop_network(handle: AppHandle, app: State<App>, proxy: PathBuf) -> Result<()> {
    app.server(&proxy).stop(&handle)?;

    for member in members(&app, &proxy)? {
        if let Some(path) = member.path {
            app.server(&path).stop(&handle)?;
        }
    }

    Ok(())
}

/// The user agreed to the EULA in the window.
#[tauri::command(async)]
pub fn accept_eula(handle: AppHandle, app: State<App>, path: PathBuf) -> Result<()> {
    process::accept_eula(&path)?;
    app.server(&path).forget_crash(&handle);

    Ok(())
}

#[tauri::command(async)]
pub fn stop_server(handle: AppHandle, app: State<App>, path: PathBuf) -> Result<()> {
    app.server(&path).stop(&handle)
}

#[tauri::command(async)]
pub fn send_command(app: State<App>, path: PathBuf, command: String) -> Result<()> {
    app.server(&path).send(&command)
}

#[tauri::command(async)]
pub fn server_log(app: State<App>, path: PathBuf) -> Log {
    let server = app.server(&path);

    Log {
        status: server.status(),
        lines: server.log(),
    }
}

/// Game versions there are servers of a kind for.
#[tauri::command(async)]
pub fn versions(app: State<App>, platform: Platform) -> Result<Vec<String>> {
    create::versions(app.modrinth.fetch(), platform)
}

/// The first port from this one that no known server uses.
#[tauri::command(async)]
pub fn free_port(app: State<App>, from: u16) -> u16 {
    let used = used_ports(&app);

    (from..u16::MAX).find(|p| !used.contains(p)).unwrap_or(from)
}

#[tauri::command(async)]
pub fn create_server(handle: AppHandle, app: State<App>, plan: Blueprint) -> Result<Settings> {
    let _turn = app.work_turn()?;
    make(&handle, &app, &plan)?;

    app.edit(|s| s.current = Some(plan.folder.clone()))
}

#[tauri::command(async)]
pub fn create_network(handle: AppHandle, app: State<App>, plan: NewNetwork) -> Result<Settings> {
    let _turn = app.work_turn()?;
    let folder = plan.parent.join(&plan.name);
    let proxy = folder.join("proxy");

    if plan.servers.is_empty() || plan.servers.iter().any(|n| !simple(n)) || !simple(&plan.name) {
        return Err(Error::new(Code::BadConfig, plan.servers.join(", ")));
    }

    make(
        &handle,
        &app,
        &Blueprint {
            platform: Platform::Velocity,
            minecraft: String::new(),
            folder: proxy.clone(),
            port: plan.port,
            online_mode: plan.online_mode,
            eula: plan.eula,
            loader: String::new(),
        },
    )?;
    let code = network::read(&proxy)?.code;

    for (i, name) in plan.servers.iter().enumerate() {
        let path = folder.join(name);
        let port = free_port(app.clone(), plan.port + 1 + u16::try_from(i).unwrap_or_default());
        make(
            &handle,
            &app,
            &Blueprint {
                platform: Platform::Paper,
                minecraft: plan.minecraft.clone(),
                folder: path.clone(),
                port,
                online_mode: false,
                eula: plan.eula,
                loader: String::new(),
            },
        )?;
        network::link(&path, Platform::Paper, &code, plan.online_mode, true)?;
        network::put_server(&proxy, name, &format!("127.0.0.1:{port}"))?;
    }

    app.edit(|s| s.current = Some(proxy))
}

fn make(handle: &AppHandle, app: &App, plan: &Blueprint) -> Result<()> {
    let needs = if plan.platform.proxy() {
        21
    } else {
        java::assumed(&plan.minecraft)
    };
    let java = app.java(needs)?;
    let name = jar::file_name(&plan.folder);
    let step = |step: &str| {
        let _ = handle.emit("create-step", Step { name: &name, step });
    };

    match create::create(app.modrinth.fetch(), plan, &java, &step, &app.cancel) {
        Ok(_) => register(app, &plan.folder, None),
        Err(e) => {
            // What a failed creation left is of no use; the folder was empty.
            if e.code != Code::FolderNotEmpty {
                let _ = fs::remove_dir_all(&plan.folder);
            }
            Err(e)
        }
    }
}

#[tauri::command(async)]
pub fn network_view(app: State<App>, proxy: PathBuf) -> Result<NetworkView> {
    Ok(NetworkView {
        network: network::read(&proxy)?,
        members: members(&app, &proxy)?,
    })
}

/// Put a server behind the proxy: a new one, one in a folder, or one elsewhere.
#[tauri::command(async)]
pub fn network_add(handle: AppHandle, app: State<App>, proxy: PathBuf, name: String, how: Join) -> Result<NetworkView> {
    let net = network::read(&proxy)?;
    let parent = proxy.parent().unwrap_or(&proxy).to_path_buf();

    let address = match how {
        Join::Remote { address } => address,
        Join::Existing { path } => {
            let info = ServerInfo::read(&path)?;
            let port = network::port(&path).unwrap_or(25565);
            network::link(&path, info.platform, &net.code, net.online_mode, true)?;
            register(&app, &path, None)?;
            format!("127.0.0.1:{port}")
        }
        Join::New {
            platform,
            minecraft,
            port,
            eula,
        } => {
            let _turn = app.work_turn()?;
            let path = parent.join(&name);
            make(
                &handle,
                &app,
                &Blueprint {
                    platform,
                    minecraft,
                    folder: path.clone(),
                    port,
                    online_mode: false,
                    eula,
                    loader: String::new(),
                },
            )?;
            network::link(&path, platform, &net.code, net.online_mode, true)?;
            format!("127.0.0.1:{port}")
        }
    };

    network::put_server(&proxy, &name, &address)?;

    network_view(app, proxy)
}

/// Take a server out of the network. Its folder and the app's list keep it,
/// and one on this PC lets players in directly again.
#[tauri::command(async)]
pub fn network_remove(app: State<App>, proxy: PathBuf, name: String) -> Result<NetworkView> {
    let local = members(&app, &proxy)?
        .into_iter()
        .find(|m| m.name == name)
        .and_then(|m| m.path);

    if let Some(path) = &local {
        if app.server(path).live() {
            return Err(Error::new(Code::ServerRunning, ""));
        }

        let info = ServerInfo::read(path)?;
        network::unlink(path, info.platform, network::read(&proxy)?.online_mode)?;
    }

    network::remove_server(&proxy, &name)?;

    network_view(app, proxy)
}

/// Move a server to another port, on its own settings and the proxy's.
#[tauri::command(async)]
pub fn network_port(app: State<App>, proxy: PathBuf, name: String, port: u16) -> Result<NetworkView> {
    let member = members(&app, &proxy)?
        .into_iter()
        .find(|m| m.name == name)
        .ok_or_else(|| Error::new(Code::Stale, &name))?;

    match member.path {
        Some(path) => {
            if app.server(&path).live() {
                return Err(Error::new(Code::ServerRunning, ""));
            }

            network::set_property(&path, "server-port", &port.to_string())?;
            network::put_server(&proxy, &name, &format!("127.0.0.1:{port}"))?;
        }
        None => {
            let host = member
                .address
                .rsplit_once(':')
                .map_or("127.0.0.1", |(h, _)| h)
                .to_owned();
            network::put_server(&proxy, &name, &format!("{host}:{port}"))?;
        }
    }

    network_view(app, proxy)
}

/// Move a server to another port, and the network it is in with it.
#[tauri::command(async)]
pub fn set_port(app: State<App>, path: PathBuf, port: u16) -> Result<()> {
    if app.server(&path).live() {
        return Err(Error::new(Code::ServerRunning, ""));
    }

    let old = network::port(&path);
    let proxy = library(&app).into_iter().find(|i| i.path == path).and_then(|i| i.proxy);
    network::set_property(&path, "server-port", &port.to_string())?;

    if let Some(proxy) = proxy {
        for member in network::read(&proxy)?.servers {
            if local_port(&member.address).is_some_and(|p| Some(p) == old) {
                network::put_server(&proxy, &member.name, &format!("127.0.0.1:{port}"))?;
            }
        }
    }

    Ok(())
}

/// Where players connect to the proxy.
#[tauri::command(async)]
pub fn network_bind(app: State<App>, proxy: PathBuf, port: u16) -> Result<NetworkView> {
    network::set_bind(&proxy.join(network::VELOCITY), &format!("0.0.0.0:{port}"))?;

    network_view(app, proxy)
}

#[tauri::command(async)]
pub fn network_order(app: State<App>, proxy: PathBuf, order: Vec<String>) -> Result<NetworkView> {
    network::set_order(&proxy, &order)?;

    network_view(app, proxy)
}

/// A new code, given to every server of the network on this machine.
#[tauri::command(async)]
pub fn network_new_code(app: State<App>, proxy: PathBuf) -> Result<NetworkView> {
    network::new_secret(&proxy)?;
    relink(&app, &proxy)?;

    network_view(app, proxy)
}

/// Premium accounts only, or anyone, for the whole network.
#[tauri::command(async)]
pub fn network_online(app: State<App>, proxy: PathBuf, online_mode: bool) -> Result<NetworkView> {
    network::set_online_mode(&proxy, online_mode)?;
    relink(&app, &proxy)?;

    network_view(app, proxy)
}

/// Tell the servers of the network on this machine how the proxy is set.
fn relink(app: &App, proxy: &Path) -> Result<()> {
    let net = network::read(proxy)?;

    for member in members(app, proxy)? {
        if let Some(path) = member.path {
            let info = ServerInfo::read(&path)?;
            network::link(&path, info.platform, &net.code, net.online_mode, true)?;
        }
    }

    Ok(())
}

/// Make the open server accept a proxy elsewhere, by the code it shows.
#[tauri::command(async)]
pub fn join_with_code(app: State<App>, code: String, online_mode: bool) -> Result<()> {
    let path = app.current()?;
    let code = code.trim();

    if code.len() < 8 || code.contains(char::is_whitespace) {
        return Err(Error::new(Code::BadConfig, code));
    }

    let info = ServerInfo::read(&path)?;

    network::link(&path, info.platform, code, online_mode, false)
}

/// Stop whatever is going on, wait for it, and leave.
#[tauri::command(async)]
pub fn quit(handle: AppHandle, app: State<App>) -> Result<()> {
    app.cancel.store(true, Ordering::Relaxed);
    stop_all(&handle, &app)?;
    handle.exit(0);

    Ok(())
}

/// Stop every server, saving its world, and wait for the work under way to end.
pub fn stop_all(handle: &AppHandle, app: &App) -> Result<()> {
    for path in app.running() {
        app.server(&path).stop(handle)?;
    }

    while app.busy() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    Ok(())
}

fn register(app: &App, path: &Path, instance: Option<PathBuf>) -> Result<()> {
    app.edit(|s| {
        match s.servers.iter_mut().find(|e| e.path == path) {
            Some(entry) => {
                if instance.is_some() {
                    entry.instance = instance;
                }
            }
            None => s.servers.push(Entry {
                path: path.to_path_buf(),
                instance,
                memory_mb: None,
            }),
        }

        s.current.get_or_insert(path.to_path_buf());
    })?;

    Ok(())
}

fn library(app: &App) -> Vec<Item> {
    let settings = app.settings();
    let mut items: Vec<Item> = settings
        .servers
        .iter()
        .map(|e| {
            let info = ServerInfo::read(&e.path).ok();

            Item {
                shared: shared(&e.path),
                name: jar::file_name(&e.path),
                linked: info.as_ref().is_some_and(|i| network::linked(&e.path, i.platform)),
                info,
                // A proxy's port is where players connect.
                port: network::port(&e.path).or_else(|| bind_port(&e.path)),
                phase: app.server(&e.path).status().phase,
                proxy: None,
                path: e.path.clone(),
            }
        })
        .collect();

    // A server belongs to a proxy that points at its port on this machine.
    let proxies: Vec<PathBuf> = items
        .iter()
        .filter(|i| i.info.as_ref().is_some_and(|i| i.platform.proxy()))
        .map(|i| i.path.clone())
        .collect();

    for proxy in proxies {
        let Ok(net) = network::read(&proxy) else { continue };

        for member in net.servers {
            if let Some(item) = items
                .iter_mut()
                .find(|i| local_port(&member.address).is_some_and(|p| Some(p) == i.port))
            {
                item.proxy = Some(proxy.clone());
            }
        }
    }

    items
}

fn members(app: &App, proxy: &Path) -> Result<Vec<MemberView>> {
    let net = network::read(proxy)?;
    let items = library(app);

    Ok(net
        .servers
        .into_iter()
        .map(|Member { name, address }| {
            let path = items
                .iter()
                .find(|i| local_port(&address).is_some_and(|p| Some(p) == i.port))
                .map(|i| i.path.clone());
            let phase = path.as_ref().map_or(Phase::Stopped, |p| app.server(p).status().phase);

            MemberView {
                name,
                address,
                path,
                phase,
            }
        })
        .collect())
}

/// The port of an address on this machine, or nothing for one elsewhere.
fn local_port(address: &str) -> Option<u16> {
    let (host, port) = address.rsplit_once(':')?;

    matches!(host, "127.0.0.1" | "localhost" | "0.0.0.0").then(|| port.parse().ok())?
}

fn used_ports(app: &App) -> BTreeSet<u16> {
    library(app).into_iter().filter_map(|i| i.port).collect()
}

fn shared(path: &Path) -> Option<Shared> {
    let m = manifest::load(path).ok()??;

    Some(Shared {
        missing: manifest::missing(path, &m).len(),
        platform: m.platform,
        minecraft: m.minecraft,
    })
}

fn bind_port(proxy: &Path) -> Option<u16> {
    network::read(proxy).ok()?.bind.rsplit_once(':')?.1.parse().ok()
}

fn simple(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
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
fn fresh(path: &Path) -> Result<PathBuf> {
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

    #[test]
    fn only_addresses_on_this_machine_have_a_local_port() {
        assert_eq!(local_port("127.0.0.1:25566"), Some(25566));
        assert_eq!(local_port("localhost:25567"), Some(25567));
        assert_eq!(local_port("192.168.1.4:25566"), None);
        assert_eq!(local_port("nope"), None);
    }

    #[test]
    fn hangar_ids_are_told_apart() {
        assert!("hangar:Vault".starts_with(smm_core::modrinth::FROM_HANGAR));
    }
}
