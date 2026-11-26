use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{self, ConfigRef};
use crate::error::{At, Code, Error, Result};
use crate::jar::{self, Jar};
use crate::platform::{self, Platform};
use crate::process;

pub const MODS: &str = "mods";
pub const CONFIG: &str = "config";


#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Root {
    Server,
    Instance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Both,
    Client,
    Server,
}

impl Side {
    pub fn has(self, root: Root) -> bool {
        match root {
            Root::Server => self != Side::Client,
            Root::Instance => self != Side::Server,
        }
    }

    fn of(server: bool, instance: bool) -> Self {
        match (server, instance) {
            (true, true) => Side::Both,
            (false, _) => Side::Client,
            (true, false) => Side::Server,
        }
    }
}

/// The folders one pack lives in.
#[derive(Debug, Clone)]
pub struct Roots {
    pub server: PathBuf,
    pub instance: Option<PathBuf>,
    /// The server's folders for jars and their settings.
    pub content: &'static str,
    pub config: &'static str,
}

impl Roots {
    /// Folders for the server there, which decides where its jars go.
    pub fn new(server: PathBuf, instance: Option<PathBuf>) -> Self {
        let platform = ServerInfo::read(&server).map_or(Platform::Fabric, |i| i.platform);
        // Plugins have no client side, so an instance means nothing to them.
        let instance = instance.filter(|_| !platform.plugins());

        Self {
            server,
            instance,
            content: platform.content(),
            config: platform.config(),
        }
    }

    pub fn content(&self, root: Root) -> &'static str {
        match root {
            Root::Server => self.content,
            Root::Instance => MODS,
        }
    }

    pub fn config(&self, root: Root) -> &'static str {
        match root {
            Root::Server => self.config,
            Root::Instance => CONFIG,
        }
    }

    pub fn path(&self, root: Root) -> Result<&Path> {
        match root {
            Root::Server => Ok(&self.server),
            Root::Instance => self
                .instance
                .as_deref()
                .ok_or_else(|| Error::new(Code::NotAnInstance, "")),
        }
    }
}

/// What kind of server a folder holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerInfo {
    pub name: String,
    pub platform: Platform,
    /// Empty for a proxy, which serves several versions.
    pub minecraft: String,
    /// The loader's or the proxy's own version.
    pub loader: String,
    #[serde(skip)]
    pub launcher: String,
    #[serde(skip)]
    pub pre: Vec<String>,
    #[serde(skip)]
    pub args: Vec<String>,
}

impl ServerInfo {
    /// Any name will do for the launcher: what it holds is what counts.
    pub fn read(folder: &Path) -> Result<Self> {
        let found = platform::detect(folder, &launchers(folder))
            .ok_or_else(|| Error::new(Code::NotAServer, folder.display().to_string()))?;

        Ok(Self {
            name: jar::file_name(folder),
            platform: found.platform,
            minecraft: found.minecraft,
            loader: found.loader,
            launcher: found.launcher,
            pre: found.pre,
            args: found.args,
        })
    }
}

/// The jars in a folder, the one its start script runs first.
fn launchers(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().ends_with(".jar"))
        .collect();
    let scripted = process::script_jar(folder);
    names.sort_by_key(|n| (scripted.as_ref() != Some(n), n.to_lowercase()));

    names
}

/// One jar where it sits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Placed {
    pub file: String,
    pub version: String,
    pub sha512: String,
}

/// One mod, seen from both folders at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mod {
    pub id: String,
    pub name: String,
    pub side: Side,
    pub server: Option<Placed>,
    pub instance: Option<Placed>,
    /// Ids of other mods in the pack this one relies on.
    pub needs: Vec<String>,
    /// Ids it relies on that nothing in the same folder brings.
    pub missing: Vec<String>,
    pub configs: Vec<ConfigRef>,
}

impl Mod {
    pub fn placed(&self, root: Root) -> Option<&Placed> {
        match root {
            Root::Server => self.server.as_ref(),
            Root::Instance => self.instance.as_ref(),
        }
    }

    /// The jar that speaks for this mod when only one is needed.
    pub fn any(&self) -> Option<(Root, &Placed)> {
        self.server
            .as_ref()
            .map(|p| (Root::Server, p))
            .or_else(|| self.instance.as_ref().map(|p| (Root::Instance, p)))
    }

    pub fn differs(&self) -> bool {
        matches!((&self.server, &self.instance), (Some(a), Some(b)) if a.sha512 != b.sha512 && a.version != b.version)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Pack {
    pub info: ServerInfo,
    pub mods: Vec<Mod>,
}

impl Pack {
    pub fn load(roots: &Roots) -> Result<Self> {
        let info = ServerInfo::read(&roots.server)?;
        let server = scan(&roots.server.join(roots.content), info.platform)?;
        let instance = match &roots.instance {
            Some(folder) => scan(&folder.join(MODS), info.platform)?,
            None => BTreeMap::new(),
        };
        let mut ids: BTreeSet<&String> = server.keys().collect();
        ids.extend(instance.keys());

        let in_server = provided(&server);
        let in_instance = provided(&instance);
        let owners = owners(&server, &instance);

        let mut mods: Vec<Mod> = ids
            .into_iter()
            .map(|id| {
                let (a, b) = (server.get(id), instance.get(id));
                let mut missing: BTreeSet<String> = BTreeSet::new();

                missing.extend(lacking(a, &in_server));
                missing.extend(lacking(b, &in_instance));

                // The server's jar speaks for the mod, since it is the one that has to boot.
                let lead = a.or(b).expect("an id comes from one of the two folders");
                let needs: BTreeSet<String> = lead
                    .needs
                    .iter()
                    .filter_map(|n| owners.get(n.as_str()).map(|s| (*s).to_owned()))
                    .filter(|n| n != id)
                    .collect();

                Mod {
                    id: id.clone(),
                    name: lead.name.clone(),
                    side: Side::of(a.is_some(), b.is_some()),
                    server: a.map(place),
                    instance: b.map(place),
                    needs: needs.into_iter().collect(),
                    missing: missing.into_iter().collect(),
                    configs: Vec::new(),
                }
            })
            .collect();

        config::attach(roots, &mut mods)?;
        mods.sort_by_key(|m| m.name.to_lowercase());

        Ok(Self { info, mods })
    }

    pub fn get(&self, id: &str) -> Result<&Mod> {
        self.mods
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| Error::new(Code::Stale, id))
    }
}

pub fn jar_path(roots: &Roots, root: Root, placed: &Placed) -> Result<PathBuf> {
    Ok(roots.path(root)?.join(roots.content(root)).join(&placed.file))
}

fn scan(folder: &Path, platform: Platform) -> Result<BTreeMap<String, Jar>> {
    let mut found = BTreeMap::new();

    if !folder.is_dir() {
        return Ok(found);
    }

    let mut paths: Vec<PathBuf> = Vec::new();

    for entry in fs::read_dir(folder).at(folder)? {
        let path = entry.at(folder)?.path();

        if path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")) {
            paths.push(path);
        }
    }

    paths.sort();

    // Hashing is most of the work and every jar is independent of the others.
    let jars: Vec<Result<Jar>> = std::thread::scope(|scope| {
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        let size = paths.len().div_ceil(workers).max(1);
        let handles: Vec<_> = paths
            .chunks(size)
            .map(|chunk| scope.spawn(move || chunk.iter().map(|p| Jar::read(p, platform)).collect::<Vec<_>>()))
            .collect();

        handles
            .into_iter()
            .flat_map(|h| h.join().expect("reading a jar does not panic"))
            .collect()
    });

    for jar in jars {
        let jar = jar?;

        // Two jars of one mod: keep both visible instead of hiding a conflict.
        let key = if found.contains_key(&jar.id) {
            jar::file_name(&jar.path)
        } else {
            jar.id.clone()
        };
        found.insert(key, jar);
    }

    Ok(found)
}

fn provided(jars: &BTreeMap<String, Jar>) -> BTreeSet<&str> {
    jars.values()
        .flat_map(|j| j.provides.iter().map(String::as_str))
        .collect()
}

/// Which listed mod brings each id. An id several mods carry nested belongs to
/// none of them: removing any one would not take it away.
fn owners<'a>(a: &'a BTreeMap<String, Jar>, b: &'a BTreeMap<String, Jar>) -> BTreeMap<&'a str, &'a str> {
    let mut carriers: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();

    for (key, jar) in a.iter().chain(b) {
        for id in &jar.provides {
            carriers.entry(id).or_default().insert(key);
        }
    }

    let mut map: BTreeMap<&str, &str> = carriers
        .into_iter()
        .filter(|(_, keys)| keys.len() == 1)
        .filter_map(|(id, keys)| Some((id, keys.into_iter().next()?)))
        .collect();

    // A mod installed on its own wins over a copy nested in another one.
    for key in a.keys().chain(b.keys()) {
        map.insert(key.as_str(), key.as_str());
    }

    map
}

fn lacking(jar: Option<&Jar>, provided: &BTreeSet<&str>) -> Vec<String> {
    jar.into_iter()
        .flat_map(|j| &j.needs)
        .filter(|n| !provided.contains(n.as_str()))
        .cloned()
        .collect()
}

fn place(jar: &Jar) -> Placed {
    Placed {
        file: jar::file_name(&jar.path),
        version: jar.version.clone(),
        sha512: jar.sha512.clone(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::jar::tests::{mod_file, zip_file};

    /// A server and an instance folder with no mods yet.
    pub fn folders() -> (tempfile::TempDir, Roots) {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots {
            server: dir.path().join("server"),
            instance: Some(dir.path().join("instance")),
            content: MODS,
            config: CONFIG,
        };

        for folder in [&roots.server, roots.instance.as_ref().unwrap()] {
            fs::create_dir_all(folder.join(MODS)).unwrap();
            fs::create_dir_all(folder.join(CONFIG)).unwrap();
        }

        zip_file(
            &roots.server.join("server.jar"),
            &[(
                "install.properties",
                b"fabric-loader-version=0.19.3\ngame-version=26.2\n",
            )],
        );

        (dir, roots)
    }

    pub fn put(roots: &Roots, root: Root, id: &str, version: &str, needs: &[&str]) {
        let folder = roots.path(root).unwrap().join(MODS);
        mod_file(&folder.join(format!("{id}-{version}.jar")), id, version, needs);
    }

    #[test]
    fn reads_the_server_kind() {
        let (_dir, roots) = folders();
        let info = ServerInfo::read(&roots.server).unwrap();

        assert_eq!((info.minecraft.as_str(), info.loader.as_str()), ("26.2", "0.19.3"));
        assert_eq!(
            ServerInfo::read(roots.instance.as_ref().unwrap()).unwrap_err().code,
            Code::NotAServer
        );
    }

    #[test]
    fn the_launcher_may_have_any_name() {
        let (dir, _roots) = folders();
        let folder = dir.path().join("other");
        fs::create_dir(&folder).unwrap();
        zip_file(&folder.join("a-plugin.jar"), &[("x", b"")]);
        zip_file(
            &folder.join("fabric.jar"),
            &[("install.properties", b"fabric-loader-version=0.20.1\ngame-version=26.2")],
        );

        assert_eq!(ServerInfo::read(&folder).unwrap().launcher, "fabric.jar");
    }

    #[test]
    fn the_start_script_decides_between_two_launchers() {
        let (_dir, roots) = folders();
        zip_file(
            &roots.server.join("a-old.jar"),
            &[("install.properties", b"fabric-loader-version=0.1\ngame-version=1.20")],
        );
        fs::write(roots.server.join("start.bat"), "java -Xmx4G -jar server.jar nogui").unwrap();

        assert_eq!(ServerInfo::read(&roots.server).unwrap().launcher, "server.jar");
    }

    #[test]
    fn a_server_made_by_the_installer_is_recognized() {
        let (dir, _roots) = folders();
        let folder = dir.path().join("other");
        fs::create_dir(&folder).unwrap();
        zip_file(
            &folder.join("fabric-server-launch.jar"),
            &[
                ("fabric-server-launch.properties", b"launch.mainClass=x"),
                (
                    "META-INF/MANIFEST.MF",
                    b"Class-Path: libraries/net/fabricmc/fabric-loader/0.19.3/fabric-lo\r\n ader-0.19.3.jar libraries/b.jar\r\n",
                ),
            ],
        );
        zip_file(&folder.join("server.jar"), &[("version.json", br#"{"id":"1.21.4"}"#)]);

        let info = ServerInfo::read(&folder).unwrap();

        assert_eq!(
            (info.launcher.as_str(), info.minecraft.as_str(), info.loader.as_str()),
            ("fabric-server-launch.jar", "1.21.4", "0.19.3")
        );
    }

    #[test]
    fn sides_come_from_where_the_jars_are() {
        let (_dir, roots) = folders();
        put(&roots, Root::Server, "both", "1", &[]);
        put(&roots, Root::Instance, "both", "1", &[]);
        put(&roots, Root::Server, "srv", "1", &[]);
        put(&roots, Root::Instance, "cli", "1", &[]);

        let pack = Pack::load(&roots).unwrap();

        assert_eq!(pack.get("both").unwrap().side, Side::Both);
        assert_eq!(pack.get("srv").unwrap().side, Side::Server);
        assert_eq!(pack.get("cli").unwrap().side, Side::Client);
        assert!(!pack.get("both").unwrap().differs());
    }

    #[test]
    fn different_versions_are_noticed() {
        let (_dir, roots) = folders();
        put(&roots, Root::Server, "a", "1", &[]);
        put(&roots, Root::Instance, "a", "2", &[]);

        assert!(Pack::load(&roots).unwrap().get("a").unwrap().differs());
    }

    #[test]
    fn a_dependency_must_be_in_the_same_folder() {
        let (_dir, roots) = folders();
        put(&roots, Root::Server, "a", "1", &["lib"]);
        put(&roots, Root::Instance, "lib", "1", &[]);

        let pack = Pack::load(&roots).unwrap();

        assert_eq!(pack.get("a").unwrap().missing, ["lib"]);
        assert_eq!(pack.get("a").unwrap().needs, ["lib"]);
    }

    #[test]
    fn an_id_nested_in_several_mods_belongs_to_none() {
        let (_dir, roots) = folders();
        let mods = roots.server.join(MODS);
        mod_file(&mods.join("inner.jar"), "perms", "1", &[]);
        let inner = fs::read(mods.join("inner.jar")).unwrap();
        fs::remove_file(mods.join("inner.jar")).unwrap();

        for id in ["a", "b"] {
            let json = format!(r#"{{"id":"{id}","version":"1","jars":[{{"file":"p.jar"}}]}}"#);
            zip_file(
                &mods.join(format!("{id}.jar")),
                &[("fabric.mod.json", json.as_bytes()), ("p.jar", &inner)],
            );
        }

        put(&roots, Root::Server, "user", "1", &["perms"]);
        let pack = Pack::load(&roots).unwrap();

        assert!(pack.get("user").unwrap().needs.is_empty());
        assert!(pack.get("user").unwrap().missing.is_empty());
    }

    #[test]
    fn an_instance_is_optional() {
        let (_dir, mut roots) = folders();
        roots.instance = None;
        put(&roots, Root::Server, "a", "1", &[]);

        assert_eq!(Pack::load(&roots).unwrap().get("a").unwrap().side, Side::Server);
    }
}
