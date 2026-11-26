use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::error::{Code, Error, Result};
use crate::jar;
use crate::pack::ServerInfo;
use crate::process;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Java {
    pub path: PathBuf,
    pub major: u32,
}

const EXE: &str = if cfg!(windows) { "java.exe" } else { "java" };

/// The Java this server needs, from the game jar when it is there.
pub fn required(folder: &Path, info: &ServerInfo) -> u32 {
    // Velocity 3.4 and newer need Java 21.
    if info.platform.proxy() {
        return 21;
    }

    let v = &info.minecraft;
    let game = folder.join("versions").join(v).join(format!("server-{v}.jar"));

    jar::read_text(&game, "version.json")
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|j| u32::try_from(j.get("java_version")?.as_u64()?).ok())
        .unwrap_or_else(|| assumed(v))
}

/// The Java a game version needs, when there is no game jar to ask.
pub fn assumed(minecraft: &str) -> u32 {
    let parts: Vec<u32> = minecraft.split('.').map_while(|p| p.parse().ok()).collect();

    match parts.as_slice() {
        [major, ..] if *major >= 26 => 25,
        [1, minor, patch, ..] if (*minor, *patch) >= (20, 5) => 21,
        [1, minor, ..] if *minor >= 21 => 21,
        [1, minor, ..] if *minor >= 18 => 17,
        _ => 17,
    }
}

/// The chosen Java if it is enough, or the closest one this machine has.
pub fn find(chosen: Option<&Path>, required: u32) -> Result<Java> {
    if let Some(path) = chosen {
        return probe(path)
            .filter(|j| j.major >= required)
            .ok_or_else(|| Error::new(Code::NoJava, required.to_string()));
    }

    all()
        .into_iter()
        .filter(|j| j.major >= required)
        .min_by_key(|j| j.major)
        .ok_or_else(|| Error::new(Code::NoJava, required.to_string()))
}

pub fn all() -> Vec<Java> {
    let mut seen = BTreeSet::new();

    candidates()
        .into_iter()
        .filter(|p| p.is_file())
        .filter(|p| seen.insert(fs::canonicalize(p).unwrap_or_else(|_| p.clone())))
        .filter_map(|p| probe(&p))
        .collect()
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();

    out.extend(env::var_os("JAVA_HOME").map(|h| Path::new(&h).join("bin").join(EXE)));
    out.extend(
        env::var_os("PATH")
            .iter()
            .flat_map(env::split_paths)
            .map(|p| p.join(EXE)),
    );

    let mut parents = Vec::new();

    if let Some(data) = env::var_os("APPDATA") {
        parents.push(Path::new(&data).join("ModrinthApp").join("meta").join("java_versions"));
    }

    if let Some(files) = env::var_os("ProgramFiles") {
        for vendor in [
            "Java",
            "Eclipse Adoptium",
            "Zulu",
            "Microsoft",
            "Amazon Corretto",
            "BellSoft",
        ] {
            parents.push(Path::new(&files).join(vendor));
        }
    }

    if cfg!(unix) {
        parents.push("/usr/lib/jvm".into());
    }

    for parent in parents {
        for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
            out.push(entry.path().join("bin").join(EXE));
        }
    }

    out
}

fn probe(path: &Path) -> Option<Java> {
    let mut command = Command::new(path);
    command.arg("-version").stdin(Stdio::null());
    process::hide_window(&mut command);
    let done = command.output().ok()?;
    // -version answers on stderr, and always has.
    let text = String::from_utf8_lossy(&done.stderr).into_owned() + &String::from_utf8_lossy(&done.stdout);

    Some(Java {
        path: path.to_path_buf(),
        major: major(&text)?,
    })
}

fn major(text: &str) -> Option<u32> {
    let version = text.split_once("version \"")?.1.split('"').next()?;
    let mut parts = version.split(['.', '-', '+', '_']);
    let first: u32 = parts.next()?.parse().ok()?;

    // Java 8 and older called themselves 1.8.
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_from_what_java_prints() {
        assert_eq!(major("openjdk version \"25.0.5.1\" 2026-11-17 LTS"), Some(25));
        assert_eq!(major("openjdk version \"25\" 2025-09-16"), Some(25));
        assert_eq!(major("java version \"1.8.0_401\""), Some(8));
        assert_eq!(major("nonsense"), None);
    }

    #[test]
    fn old_and_new_games_want_different_javas() {
        assert_eq!(assumed("26.2"), 25);
        assert_eq!(assumed("1.21.4"), 21);
        assert_eq!(assumed("1.20.5"), 21);
        assert_eq!(assumed("1.20.1"), 17);
    }
}
