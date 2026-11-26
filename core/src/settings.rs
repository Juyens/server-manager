use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Code, Error, Result};
use crate::pack::{MODS, Roots};
use crate::util;

const DEFAULT_MEMORY_MB: u32 = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub server: Option<PathBuf>,
    pub instance: Option<PathBuf>,
    pub memory_mb: u32,
    pub java: Option<PathBuf>,
    pub beta: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: None,
            instance: None,
            memory_mb: DEFAULT_MEMORY_MB,
            java: None,
            beta: false,
        }
    }
}

impl Settings {
    /// Missing or unreadable settings are the same as none.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(|e| Error::new(Code::Io, e.to_string()))?;

        util::write_fresh(path, text.as_bytes())
    }

    pub fn roots(&self) -> Result<Roots> {
        let server = self.server.clone().ok_or_else(|| Error::new(Code::NotAServer, ""))?;

        Ok(Roots {
            server,
            instance: self.instance.clone().filter(|p| p.is_dir()),
        })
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
            ..Settings::default()
        };

        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);

        fs::write(&path, "{ nope").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }
}
