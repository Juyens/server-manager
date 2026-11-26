//! Which jars came from Hangar. Modrinth recognizes its files by their hash;
//! Hangar cannot, so the app writes down what it installed from there.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const FILE: &str = ".smm/sources.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The project, as `hangar:<slug>`.
    pub project: String,
    pub version: String,
}

/// Records by the jar's file name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sources(pub BTreeMap<String, Record>);

impl Sources {
    /// A missing or broken record only means nothing is known.
    pub fn load(server: &Path) -> Self {
        fs::read_to_string(server.join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_record_is_an_empty_one() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".smm")).unwrap();
        fs::write(dir.path().join(FILE), "nope").unwrap();

        assert_eq!(Sources::load(dir.path()), Sources::default());
    }
}
