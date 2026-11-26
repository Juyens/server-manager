use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Code, Error, Result};
use crate::pack::{MODS, Roots};
use crate::util;

const DEFAULT_MEMORY_MB: u32 = 4096;

/// One server folder the app knows about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    #[serde(default)]
    pub instance: Option<PathBuf>,
    /// Its own memory, when it should not take what the others do.
    #[serde(default)]
    pub memory_mb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub servers: Vec<Entry>,
    pub current: Option<PathBuf>,
    pub memory_mb: u32,
    pub java: Option<PathBuf>,
    pub beta: bool,
    /// From the first version, which knew one server only.
    #[serde(skip_serializing)]
    server: Option<PathBuf>,
    #[serde(skip_serializing)]
    instance: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            servers: Vec::new(),
            current: None,
            memory_mb: DEFAULT_MEMORY_MB,
            java: None,
            beta: false,
            server: None,
            instance: None,
        }
    }
}

impl Settings {
    /// Missing or unreadable settings are the same as none.
    pub fn load(path: &Path) -> Self {
        let mut settings: Self = fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();

        if let Some(path) = settings.server.take() {
            let instance = settings.instance.take();
            settings.current.get_or_insert(path.clone());
            settings.servers.push(Entry {
                path,
                instance,
                memory_mb: None,
            });
        }

        settings
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(|e| Error::new(Code::Io, e.to_string()))?;

        util::write_fresh(path, text.as_bytes())
    }

    pub fn entry(&self, path: &Path) -> Option<&Entry> {
        self.servers.iter().find(|e| e.path == path)
    }

    /// Folders for a server, the current one when none is named.
    pub fn roots(&self, path: Option<&Path>) -> Result<Roots> {
        let path = path
            .or(self.current.as_deref())
            .ok_or_else(|| Error::new(Code::NotAServer, ""))?;
        let instance = self.entry(path).and_then(|e| e.instance.clone()).filter(|p| p.is_dir());

        Ok(Roots::new(path.to_path_buf(), instance))
    }
}

/// Instances Modrinth App keeps on this machine.
pub fn instances() -> Vec<PathBuf> {
    let Some(data) = env::var_os("APPDATA") else {
        return Vec::new();
    };
    let profiles = Path::new(&data).join("ModrinthApp").join("profiles");
    let mut found: Vec<PathBuf> = fs::read_dir(profiles)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(MODS).is_dir())
        .collect();
    found.sort();

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip_and_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/settings.json");
        let settings = Settings {
            memory_mb: 6144,
            beta: true,
            servers: vec![Entry {
                path: "a".into(),
                instance: None,
                memory_mb: None,
            }],
            ..Settings::default()
        };

        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);

        fs::write(&path, r#"{"server": "old", "instance": "inst"}"#).unwrap();
        let old = Settings::load(&path);
        assert_eq!(old.current.as_deref(), Some(Path::new("old")));
        assert_eq!(old.servers[0].instance.as_deref(), Some(Path::new("inst")));

        fs::write(&path, "{ nope").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }
}
