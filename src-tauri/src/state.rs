use std::collections::HashMap;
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
    pub cancel: AtomicBool,
    applying: AtomicBool,
    settings: Mutex<Settings>,
    servers: Mutex<HashMap<PathBuf, Arc<Server>>>,
    known: Mutex<Known>,
    /// The last change, with the server it was made to.
    undo: Mutex<Option<(PathBuf, Undo)>>,
}

impl App {
    pub fn new(config: &Path, cache: &Path) -> Self {
        let settings_path = config.join("settings.json");

        Self {
            settings: Mutex::new(Settings::load(&settings_path)),
            settings_path,
            work: cache.join("work"),
            modrinth: Modrinth::new(cache.join("jars")),
            cancel: AtomicBool::new(false),
            applying: AtomicBool::new(false),
            servers: Mutex::default(),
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

        Ok(())
    }

    /// Change the settings in place and save them.
    pub fn edit(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut settings = self.settings();
        change(&mut settings);
        self.set_settings(settings.clone())?;

        Ok(settings)
    }

    /// Folders of the server open in the window.
    pub fn roots(&self) -> Result<Roots> {
        self.settings().roots(None)
    }

    pub fn current(&self) -> Result<PathBuf> {
        self.settings().current.ok_or_else(|| Error::new(Code::NotAServer, ""))
    }

    pub fn server(&self, folder: &Path) -> Arc<Server> {
        Arc::clone(
            lock(&self.servers)
                .entry(folder.to_path_buf())
                .or_insert_with(|| Arc::new(Server::new(folder.to_path_buf()))),
        )
    }

    pub fn known(&self) -> Known {
        lock(&self.known).clone()
    }

    pub fn set_known(&self, known: Known) {
        *lock(&self.known) = known;
    }

    /// The undo of the last change, if it was made to this server.
    pub fn take_undo(&self, folder: &Path) -> Option<Undo> {
        let mut undo = lock(&self.undo);

        if undo.as_ref().is_some_and(|(f, _)| f == folder) {
            undo.take().map(|(_, u)| u)
        } else {
            None
        }
    }

    pub fn set_undo(&self, folder: &Path, undo: Undo) {
        // Only the last change can be undone, so its backup replaces the previous.
        if let Some((_, old)) = lock(&self.undo).replace((folder.to_path_buf(), undo)) {
            drop(old);
        }
    }

    pub fn running(&self) -> Vec<PathBuf> {
        lock(&self.servers)
            .iter()
            .filter(|(_, s)| s.live())
            .map(|(p, _)| p.clone())
            .collect()
    }

    pub fn busy(&self) -> bool {
        self.applying.load(Ordering::Relaxed) || !self.running().is_empty()
    }

    /// Take the only turn to change files, given back when dropped.
    pub fn turn(&self, folder: &Path) -> Result<Turn<'_>> {
        if self.server(folder).live() || process::world_in_use(folder) {
            return Err(Error::new(Code::ServerRunning, ""));
        }

        self.work_turn()
    }

    /// A turn for work that does not touch a running server, like creating one.
    pub fn work_turn(&self) -> Result<Turn<'_>> {
        if self.applying.swap(true, Ordering::Relaxed) {
            return Err(Error::new(Code::Stale, ""));
        }

        self.cancel.store(false, Ordering::Relaxed);

        Ok(Turn(self))
    }

    pub fn java(&self, needs: u32) -> Result<PathBuf> {
        Ok(java::find(self.settings().java.as_deref(), needs)?.path)
    }

    pub fn launch(&self, roots: &Roots, info: &ServerInfo) -> Result<Launch> {
        let settings = self.settings();
        let java = java::find(settings.java.as_deref(), java::required(&roots.server, info))?;
        // A proxy holds no world and needs little memory.
        let own = settings.entry(&roots.server).and_then(|e| e.memory_mb);
        let memory_mb = match own {
            Some(mb) => mb,
            None if info.platform.proxy() => settings.memory_mb.min(1024),
            None => settings.memory_mb,
        };

        Ok(Launch {
            java: java.path,
            folder: roots.server.clone(),
            pre: info.pre.clone(),
            memory_mb,
            flags: process::script_flags(&roots.server),
            args: info.args.clone(),
            stop: info.platform.stop().to_owned(),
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
