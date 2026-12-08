//! A server's mods or plugins written down with where each one comes from, so
//! a repository can hold this list instead of the jars, and anyone who clones
//! it gets the same jars back.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{At, Code, Error, Result};
use crate::modrinth::{FROM_HANGAR, Known, Modrinth, Target};
use crate::pack::{Pack, Root, Roots, ServerInfo};
use crate::platform::Platform;
use crate::sources::{self, Record, Sources};
use crate::util;

pub const FILE: &str = "server-manager.json";
/// Its name while the app was called All Shall Align: still read, and renamed
/// the next time the list is written.
const OLD_FILE: &str = "align.manifest.json";
const SCHEMA: u32 = 1;
const GITIGNORE: &str = ".gitignore";
const BEGIN: &str = "# Server Manager keeps the lines from here to its end mark.";
const END: &str = "# Server Manager: end";
/// The marks written while the app was called All Shall Align, still recognized.
const OLD_BEGIN: &str = "# All Shall Align keeps the lines from here to its end mark.";
const OLD_END: &str = "# All Shall Align: end";

/// What a run fetches or regenerates, or what belongs to one machine. Configs
/// stay in the repository: they are what it is for.
const IGNORED: &[&str] = &[
    "*.jar",
    "eula.txt",
    "world*/",
    "logs/",
    "crash-reports/",
    "debug/",
    "cache/",
    "libraries/",
    "versions/",
    ".fabric/",
    "usercache.json",
    "version_history.json",
    "plugins/.paper-remapped/",
    "forwarding.secret",
    ".smm/",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub platform: Platform,
    /// Empty for a proxy.
    #[serde(default)]
    pub minecraft: String,
    /// The loader's or the proxy's own version.
    #[serde(default)]
    pub loader: String,
    #[serde(default)]
    pub content: Vec<Item>,
}

/// One mod or plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    pub file: String,
    pub source: Source,
    pub project: String,
    /// What gets this exact version back from its source.
    pub version: String,
    pub number: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Modrinth,
    Hangar,
}

/// A manifest made from the jars in a folder, and the jars no source knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Scan {
    pub manifest: Manifest,
    pub unknown: Vec<String>,
}

impl Manifest {
    pub fn of(info: &ServerInfo) -> Self {
        Self {
            schema: SCHEMA,
            platform: info.platform,
            minecraft: info.minecraft.clone(),
            loader: pin(info),
            content: Vec::new(),
        }
    }
}

/// What installs the same server jar again: the loader's or proxy's version,
/// or for Paper, Purpur and Folia the build in the jar's name.
fn pin(info: &ServerInfo) -> String {
    let build = || {
        let stem = info.launcher.strip_suffix(".jar")?;
        let (_, build) = stem.rsplit_once('-')?;
        build.bytes().all(|b| b.is_ascii_digit()).then(|| build.to_owned())
    };

    match info.platform {
        Platform::Paper | Platform::Purpur | Platform::Folia => build().unwrap_or_default(),
        _ => info.loader.clone(),
    }
}

/// The folder's manifest, if it has one.
pub fn load(server: &Path) -> Result<Option<Manifest>> {
    for name in [FILE, OLD_FILE] {
        let path = server.join(name);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(Error::io(&path, &e)),
        };
        let manifest: Manifest =
            serde_json::from_str(&text).map_err(|e| Error::new(Code::BadConfig, format!("{name}: {e}")))?;

        if manifest.schema > SCHEMA {
            return Err(Error::new(Code::Unsupported, name));
        }

        return Ok(Some(manifest));
    }

    Ok(None)
}

pub fn save(server: &Path, manifest: &Manifest) -> Result<()> {
    let mut text = serde_json::to_string_pretty(manifest).map_err(|e| Error::new(Code::BadConfig, e.to_string()))?;
    text.push('\n');

    util::write_fresh(&server.join(FILE), text.as_bytes())?;
    remove_file(&server.join(OLD_FILE))
}

/// Delete a file that may be gone already.
fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(Error::io(path, &e)),
        _ => Ok(()),
    }
}

/// Write down every jar of the server a source can give back.
pub fn scan(modrinth: &Modrinth, roots: &Roots, pack: &Pack, known: &Known) -> Result<Scan> {
    let target = Target::of(&pack.info);
    let records = Sources::load(&roots.server);
    let folder = roots.server.join(roots.content(Root::Server));
    let mut manifest = Manifest::of(&pack.info);
    let mut unknown = Vec::new();

    for m in &pack.mods {
        let Some(placed) = &m.server else { continue };
        let item = |source, project: &str, version: &str, number: &str| Item {
            name: m.name.clone(),
            file: placed.file.clone(),
            source,
            project: project.to_owned(),
            version: version.to_owned(),
            number: number.to_owned(),
        };

        if let Some(v) = known.by_hash.get(&placed.sha512) {
            manifest
                .content
                .push(item(Source::Modrinth, &v.project_id, &v.id, &v.version_number));
        } else if let (Some(r), Some(platform)) = (records.0.get(&placed.file), target.hangar) {
            let id = format!("{}@{}@{platform}", r.project, r.version);
            manifest.content.push(item(Source::Hangar, &r.project, &id, &r.version));
        } else if let Some(v) = util::sha256(&folder.join(&placed.file))
            .ok()
            .and_then(|sha256| modrinth.hangar_match(&m.name, &sha256, &target))
        {
            manifest
                .content
                .push(item(Source::Hangar, &v.project_id, &v.id, &v.version_number));
        } else {
            unknown.push(placed.file.clone());
        }
    }

    manifest.content.sort_by(|a, b| a.file.cmp(&b.file));
    unknown.sort();

    Ok(Scan { manifest, unknown })
}

/// What the manifest lists and the folder lacks.
pub fn missing(server: &Path, manifest: &Manifest) -> Vec<Item> {
    let folder = server.join(manifest.platform.content());

    manifest
        .content
        .iter()
        .filter(|i| !folder.join(&i.file).is_file())
        .cloned()
        .collect()
}

/// Download each item, check it, and put it in the server's folder.
pub fn install(
    modrinth: &Modrinth,
    server: &Path,
    manifest: &Manifest,
    items: &[Item],
    step: &dyn Fn(&str),
) -> Result<()> {
    let folder = server.join(manifest.platform.content());
    let mut records = Sources::load(server);

    for item in items {
        step(&item.name);

        // A manifest from a repository is not trusted to name paths.
        if item.file.contains(['/', '\\', ':']) || item.file.starts_with('.') || !item.file.ends_with(".jar") {
            return Err(Error::new(Code::BadConfig, &item.file));
        }

        let version = modrinth.version(&item.version)?;
        let cached = modrinth.download(&version)?;
        let target = folder.join(&item.file);
        fs::create_dir_all(&folder).at(&folder)?;
        fs::copy(&cached, &target).at(&target)?;

        if item.source == Source::Hangar && item.project.starts_with(FROM_HANGAR) {
            records.0.insert(
                item.file.clone(),
                Record {
                    project: item.project.clone(),
                    version: item.number.clone(),
                },
            );
        }
    }

    util::write_fresh(&server.join(sources::FILE), &records.bytes())
}

/// Keep jars out of the repository, except the ones nothing can give back.
pub fn ignore(server: &Path, content: &str, unknown: &[String]) -> Result<()> {
    let mut block = vec![BEGIN.to_owned()];
    block.extend(IGNORED.iter().map(|l| (*l).to_owned()));
    block.extend(unknown.iter().map(|f| format!("!{content}/{f}")));
    block.push(END.to_owned());

    let path = server.join(GITIGNORE);
    let text = read_optional(&path)?;
    let mut lines = without_block(&text);

    if lines.last().is_some_and(|l| !l.is_empty()) {
        lines.push(String::new());
    }

    lines.extend(block);

    util::write_fresh(&path, (lines.join("\n") + "\n").as_bytes())
}

/// Stop keeping the list: the manifest goes, and so do the app's ignore rules.
pub fn remove(server: &Path) -> Result<()> {
    remove_file(&server.join(FILE))?;
    remove_file(&server.join(OLD_FILE))?;

    let path = server.join(GITIGNORE);
    let text = read_optional(&path)?;

    if text.contains(BEGIN) || text.contains(OLD_BEGIN) {
        let mut lines = without_block(&text);

        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }

        // A .gitignore with nothing of the user's in it was the app's alone.
        if lines.is_empty() {
            fs::remove_file(&path).at(&path)?;
        } else {
            util::write_fresh(&path, (lines.join("\n") + "\n").as_bytes())?;
        }
    }

    Ok(())
}

fn read_optional(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(Error::io(path, &e)),
    }
}

/// The user's own lines, without the app's block.
fn without_block(text: &str) -> Vec<String> {
    let mut inside = false;
    let mut lines = Vec::new();

    for line in text.lines() {
        if line == BEGIN || line == OLD_BEGIN {
            inside = true;
        } else if line == END || line == OLD_END {
            inside = false;
        } else if !inside {
            lines.push(line.to_owned());
        }
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Manifest {
        Manifest {
            schema: SCHEMA,
            platform: Platform::Paper,
            minecraft: "26.2".into(),
            loader: String::new(),
            content: vec![Item {
                name: "LuckPerms".into(),
                file: "LuckPerms-Bukkit-5.5.71.jar".into(),
                source: Source::Modrinth,
                project: "Vebnzrzj".into(),
                version: "abc".into(),
                number: "5.5.71".into(),
            }],
        }
    }

    #[test]
    fn paper_builds_are_pinned_by_the_jar_name() {
        let info = |platform, launcher: &str, loader: &str| ServerInfo {
            name: String::new(),
            platform,
            minecraft: "26.2".into(),
            loader: loader.into(),
            launcher: launcher.into(),
            pre: Vec::new(),
            args: Vec::new(),
        };

        assert_eq!(pin(&info(Platform::Paper, "paper-26.2-135.jar", "")), "135");
        assert_eq!(pin(&info(Platform::Purpur, "purpur-26.2-2633.jar", "")), "2633");
        assert_eq!(pin(&info(Platform::Paper, "server.jar", "")), "");
        assert_eq!(pin(&info(Platform::Fabric, "fabric-server.jar", "0.20.1")), "0.20.1");
    }

    #[test]
    fn a_manifest_comes_back_as_it_was_saved() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &sample()).unwrap();

        assert_eq!(load(dir.path()).unwrap(), Some(sample()));
        assert!(
            fs::read_to_string(dir.path().join(FILE))
                .unwrap()
                .contains("\"source\": \"modrinth\"")
        );
    }

    #[test]
    fn a_list_under_the_old_name_is_read_then_renamed() {
        let dir = tempfile::tempdir().unwrap();
        let text = serde_json::to_string(&sample()).unwrap();
        fs::write(dir.path().join(OLD_FILE), text).unwrap();

        assert_eq!(load(dir.path()).unwrap(), Some(sample()));

        save(dir.path(), &sample()).unwrap();
        assert!(dir.path().join(FILE).exists());
        assert!(!dir.path().join(OLD_FILE).exists());
    }

    #[test]
    fn no_file_is_no_manifest_and_a_newer_one_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), None);

        fs::write(dir.path().join(FILE), r#"{"schema": 9, "platform": "paper"}"#).unwrap();
        assert_eq!(load(dir.path()).unwrap_err().code, Code::Unsupported);
    }

    #[test]
    fn the_ignore_rules_keep_the_users_lines_and_let_unknown_jars_in() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(GITIGNORE), "secret.txt\n").unwrap();

        ignore(dir.path(), "plugins", &["Custom.jar".into()]).unwrap();
        ignore(dir.path(), "plugins", &[]).unwrap();
        let text = fs::read_to_string(dir.path().join(GITIGNORE)).unwrap();

        assert!(text.starts_with("secret.txt\n\n# Server Manager"));
        assert_eq!(text.matches(BEGIN).count(), 1, "written once, not twice");
        assert!(!text.contains("Custom.jar"), "the second scan knew no unknown jar");
        assert!(text.contains("*.jar\n"));

        remove(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(GITIGNORE)).unwrap(), "secret.txt\n");
    }

    #[test]
    fn rules_written_under_the_old_name_are_replaced_not_doubled() {
        let dir = tempfile::tempdir().unwrap();
        let old = format!("secret.txt\n\n{OLD_BEGIN}\n*.jar\n{OLD_END}\n");
        fs::write(dir.path().join(GITIGNORE), old).unwrap();

        ignore(dir.path(), "plugins", &[]).unwrap();
        let text = fs::read_to_string(dir.path().join(GITIGNORE)).unwrap();
        assert!(!text.contains("All Shall Align"));
        assert_eq!(text.matches(BEGIN).count(), 1);

        remove(dir.path()).unwrap();
        fs::write(dir.path().join(GITIGNORE), format!("secret.txt\n\n{OLD_BEGIN}\n*.jar\n{OLD_END}\n")).unwrap();
        remove(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(GITIGNORE)).unwrap(), "secret.txt\n");
    }

    #[test]
    fn a_gitignore_that_was_only_the_apps_goes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        ignore(dir.path(), "plugins", &[]).unwrap();
        remove(dir.path()).unwrap();

        assert!(!dir.path().join(GITIGNORE).exists());
    }

    #[test]
    fn unknown_jars_are_let_back_in() {
        let dir = tempfile::tempdir().unwrap();
        ignore(dir.path(), "mods", &["mine.jar".into()]).unwrap();

        assert!(
            fs::read_to_string(dir.path().join(GITIGNORE))
                .unwrap()
                .contains("!mods/mine.jar\n")
        );
    }

    #[test]
    fn missing_lists_what_the_folder_lacks() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("plugins")).unwrap();
        let manifest = sample();

        assert_eq!(missing(dir.path(), &manifest).len(), 1);
        fs::write(dir.path().join("plugins").join("LuckPerms-Bukkit-5.5.71.jar"), b"x").unwrap();
        assert!(missing(dir.path(), &manifest).is_empty());
    }
}
