//! The app updates itself from the releases published on GitHub.

use std::sync::Mutex;

use serde::Serialize;
use smm_core::error::{Code, Error, Result};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::commands::stop_all;
use crate::state::App;

/// The version the last check found, kept until it is installed.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct Newer {
    version: String,
    notes: Option<String>,
}

fn failed(e: impl std::fmt::Display) -> Error {
    Error::new(Code::Update, e.to_string())
}

#[tauri::command]
pub fn version(handle: AppHandle) -> String {
    handle.package_info().version.to_string()
}

/// The newer version, if there is one.
#[tauri::command]
pub async fn check_update(handle: AppHandle, found: State<'_, Found>) -> Result<Option<Newer>> {
    let update = handle.updater().map_err(failed)?.check().await.map_err(failed)?;
    let newer = update.as_ref().map(|u| Newer {
        version: u.version.clone(),
        notes: u.body.clone(),
    });
    *found.0.lock().unwrap_or_else(|e| e.into_inner()) = update;

    Ok(newer)
}

/// Download the version found, stop the servers and restart into it.
#[tauri::command]
pub async fn install_update(handle: AppHandle, found: State<'_, Found>) -> Result<()> {
    let taken = found.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(update) = taken else {
        return Err(Error::new(Code::Stale, ""));
    };

    // The servers keep running while it comes down; it is checked against the
    // project's key, so nobody else can slip in a version of their own.
    let bytes = update.download(|_, _| {}, || {}).await.map_err(failed)?;

    let stopping = handle.clone();
    tauri::async_runtime::spawn_blocking(move || stop_all(&stopping, &stopping.state::<App>()))
        .await
        .map_err(failed)??;

    // On Windows the installer closes the app and opens the new one itself.
    update.install(bytes).map_err(failed)?;
    handle.restart()
}
