use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use smm_core::error::{Code, Error, Result};
use smm_core::java;
use smm_core::modrinth::{Known, Modrinth};
use smm_core::pack::{Roots, ServerInfo};
use smm_core::process::{self, Launch};
use smm_core::settings::Settings;
use smm_core::transaction::Undo;

use crate::server::Server;

/// Everything the commands share.
pub struct App {
    settings_path: PathBuf,
    pub work: PathBuf,
    pub modrinth: Modrinth,
    pub server: Arc<Server>,
    pub cancel: AtomicBool,
    applying: AtomicBool,
    settings: Mutex<Settings>,
    known: Mutex<Known>,
    undo: Mutex<Option<Undo>>,
}

impl App {
    pub fn new(config: &Path, cache: &Path) -> Self {
        let settings_path = config.join("settings.json");

        Self {
            settings: Mutex::new(Settings::load(&settings_path)),
            settings_path,
            work: cache.join("work"),
            modrinth: Modrinth::new(cache.join("jars")),
            server: Arc::default(),
            cancel: AtomicBool::new(false),
            applying: AtomicBool::new(false),
            known: Mutex::default(),
            undo: Mutex::default(),
        }
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn set_settings(&self, settings: Settings) -> Result<()> {
        settings.save(&self.settings_path)?;
        *lock(&self.settings) = settings;
        // Both belong to the folders that were open before.
        *lock(&self.known) = Known::default();
        *lock(&self.undo) = None;

        Ok(())
    }

    pub fn roots(&self) -> Result<Roots> {
        self.settings().roots()
    }

    pub fn known(&self) -> Known {
        lock(&self.known).clone()
    }

    pub fn set_known(&self, known: Known) {
        *lock(&self.known) = known;
    }

    pub fn take_undo(&self) -> Option<Undo> {
        lock(&self.undo).take()
    }

    pub fn set_undo(&self, undo: Undo) {
        *lock(&self.undo) = Some(undo);
    }

    pub fn busy(&self) -> bool {
        self.applying.load(Ordering::Relaxed) || self.server.live()
    }

    /// Take the only turn to change files, given back when dropped.
    pub fn turn(&self) -> Result<Turn<'_>> {
        let roots = self.roots()?;

        if self.server.live() || process::world_in_use(&roots.server) {
            return Err(Error::new(Code::ServerRunning, ""));
        }

        if self.applying.swap(true, Ordering::Relaxed) {
            return Err(Error::new(Code::Stale, ""));
        }

        self.cancel.store(false, Ordering::Relaxed);

        Ok(Turn(self))
    }

    pub fn launch(&self, roots: &Roots, info: &ServerInfo) -> Result<Launch> {
        let settings = self.settings();
        let java = java::find(settings.java.as_deref(), java::required(&roots.server, info))?;

        Ok(Launch {
            java: java.path,
            folder: roots.server.clone(),
            launcher: info.launcher.clone(),
            memory_mb: settings.memory_mb,
            flags: process::script_flags(&roots.server),
        })
    }
}

pub struct Turn<'a>(&'a App);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.applying.store(false, Ordering::Relaxed);
    }
}

/// A poisoned lock only means another command panicked; the data is still the
/// last thing written, so carry on with it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
