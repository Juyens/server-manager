//! Make a new server from nothing: the right jar, its first start, its port.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{At, Code, Error, Result};
use crate::modrinth::Fetch;
use crate::network;
use crate::pack::ServerInfo;
use crate::platform::Platform;
use crate::process::{self, Launch, READY, Running};
use crate::util;

const FILL: &str = "https://fill.papermc.io/v3/projects";
const PURPUR: &str = "https://api.purpurmc.org/v2/purpur";
const FABRIC: &str = "https://meta.fabricmc.net/v2/versions";
const FORGE_PROMOTIONS: &str = "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const FORGE_MAVEN: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";

/// A first start downloads the game and generates every file.
const FIRST_START: Duration = Duration::from_secs(600);
const INSTALL: Duration = Duration::from_secs(900);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blueprint {
    pub platform: Platform,
    /// Ignored for a proxy, which serves several versions.
    pub minecraft: String,
    pub folder: PathBuf,
    pub port: u16,
    /// Whether the server checks Minecraft accounts itself.
    pub online_mode: bool,
    /// Only true when the user agreed to the Minecraft EULA.
    pub eula: bool,
    /// The loader's or the proxy's version to install; empty for the newest.
    #[serde(default)]
    pub loader: String,
}

/// Game versions a platform has servers for, newest first.
/// The first version whose server jar lists what it holds in `META-INF/versions.list`.
const OLDEST_PAPERCLIP: &str = "1.18";

pub fn versions(fetch: &dyn Fetch, platform: Platform) -> Result<Vec<String>> {
    let mut list: Vec<String> = match platform {
        Platform::Paper | Platform::Folia => {
            let project = fetch.json(&format!("{FILL}/{}", fill_name(platform)), None)?;
            project
                .get("versions")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|groups| groups.values())
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        }
        Platform::Purpur => {
            let found = fetch.json(PURPUR, None)?;
            strings(found.get("versions"))
        }
        Platform::Fabric => {
            let found = fetch.json(&format!("{FABRIC}/game"), None)?;
            found
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| v.get("stable").and_then(Value::as_bool) == Some(true))
                .filter_map(|v| Some(v.get("version")?.as_str()?.to_owned()))
                .collect()
        }
        Platform::Forge => {
            let found = fetch.json(FORGE_PROMOTIONS, None)?;
            let mut list: Vec<String> = Vec::new();

            for key in found
                .get("promos")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|p| p.keys())
            {
                let mc = key.rsplit_once('-').map_or(key.as_str(), |(mc, _)| mc).to_owned();

                if !list.contains(&mc) {
                    list.push(mc);
                }
            }

            list
        }
        Platform::NeoForge => {
            let mut list: Vec<String> = Vec::new();

            for v in neoforge_versions(fetch)? {
                let mc = neoforge_minecraft(&v);

                if !list.contains(&mc) {
                    list.push(mc);
                }
            }

            list
        }
        Platform::Velocity => return Ok(Vec::new()),
    };

    // Release candidates and snapshots are not for a server people play on.
    list.retain(|v| v.bytes().all(|b| b.is_ascii_digit() || b == b'.'));

    // Older Paper jars are not the Paperclip this app knows how to read.
    if platform.plugins() {
        list.retain(|v| compare(v, OLDEST_PAPERCLIP).is_ge());
    }

    // Newest first, which is what people want most of the time.
    list.sort_by(|a, b| compare(b, a));
    list.dedup();

    Ok(list)
}

/// Download and install the server, then start it once so it writes its files.
pub fn create(
    fetch: &dyn Fetch,
    plan: &Blueprint,
    java: &Path,
    step: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<ServerInfo> {
    let folder = &plan.folder;

    if fs::read_dir(folder).is_ok_and(|mut d| d.next().is_some()) {
        return Err(Error::new(Code::FolderNotEmpty, folder.display().to_string()));
    }

    download(fetch, plan, java, step, cancel)?;

    if plan.eula {
        util::write_fresh(
            &folder.join("eula.txt"),
            b"# Agreed in Server Manager. https://aka.ms/MinecraftEULA\neula=true\n",
        )?;
    }

    if !plan.platform.proxy() {
        network::set_property(folder, "server-port", &plan.port.to_string())?;
        network::set_property(folder, "online-mode", &plan.online_mode.to_string())?;
    }

    let info = ServerInfo::read(folder)?;

    // Without the EULA the game stops right away, and there is nothing to generate.
    if plan.eula || plan.platform.proxy() {
        step("first_start");
        first_start(folder, &info, java, cancel)?;
    }

    if plan.platform.proxy() {
        network::set_bind(&folder.join(network::VELOCITY), &format!("0.0.0.0:{}", plan.port))?;
        network::configure_proxy(folder, plan.online_mode)?;
    }

    Ok(info)
}

/// Put another server, or another version of it, where one is. What the old
/// one leaves goes to a folder beside it, returned for the caller to throw
/// away; on failure everything goes back as it was.
pub fn reinstall(
    fetch: &dyn Fetch,
    plan: &Blueprint,
    keep_world: bool,
    java: &Path,
    step: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    let folder = &plan.folder;
    let old = ServerInfo::read(folder)?;

    if old.platform.proxy() || plan.platform.proxy() {
        return Err(Error::new(Code::Unsupported, format!("{:?}", plan.platform)));
    }

    let aside = aside(folder);
    fs::create_dir(&aside).at(&aside)?;
    let worlds = worlds(folder);
    let keep = Keep {
        worlds: &worlds,
        world: keep_world,
        // Plugins move from one Paper to another; mods are made for one version.
        swap: old.platform.plugins() && plan.platform.plugins(),
    };
    let before: Vec<OsString> = fs::read_dir(folder)
        .at(folder)?
        .flatten()
        .map(|e| e.file_name())
        .collect();
    let mut moved: Vec<OsString> = Vec::new();
    let mut joined: Vec<(PathBuf, PathBuf)> = Vec::new();

    let done = (|| -> Result<()> {
        for name in &before {
            if !keep.stays(&name.to_string_lossy()) {
                fs::rename(folder.join(name), aside.join(name)).at(&folder.join(name))?;
                moved.push(name.clone());
            }
        }

        download(fetch, plan, java, step, cancel)?;

        if keep_world && old.platform.plugins() && !plan.platform.plugins() {
            joined = join_dimensions(folder, &worlds)?;
        }

        if plan.eula {
            step("first_start");
            first_start(folder, &ServerInfo::read(folder)?, java, cancel)?;
        }

        Ok(())
    })();

    match done {
        Ok(()) => Ok(aside),
        Err(e) => {
            let kept: Vec<OsString> = before.into_iter().filter(|n| !moved.contains(n)).collect();
            put_back(folder, &aside, &kept, &moved, &joined);
            Err(e)
        }
    }
}

/// What stays in the folder when another server goes in.
const KEPT: &[&str] = &[
    "server.properties",
    "eula.txt",
    "ops.json",
    "whitelist.json",
    "banned-players.json",
    "banned-ips.json",
    "usercache.json",
    "server-icon.png",
    crate::manifest::FILE,
];

/// What a Paper-like server makes for itself beside its jar.
const INSTALLED: &[&str] = &["cache", "libraries", "versions", "logs", "crash-reports"];

struct Keep<'a> {
    worlds: &'a [String],
    world: bool,
    swap: bool,
}

impl Keep<'_> {
    fn stays(&self, name: &str) -> bool {
        if self.worlds.iter().any(|w| w == name) {
            return self.world;
        }

        if self.swap {
            !(name.to_lowercase().ends_with(".jar") || INSTALLED.contains(&name) || process::is_script(name))
        } else {
            // A folder kept in git stays one.
            name.starts_with(".git") || KEPT.contains(&name)
        }
    }
}

/// The world's folders, with the nether and the end as Paper keeps them apart.
fn worlds(folder: &Path) -> Vec<String> {
    let level = process::property(folder, "level-name").unwrap_or_else(|| "world".into());
    let level = level.split(['/', '\\']).next().unwrap_or("world").to_owned();

    vec![format!("{level}_nether"), format!("{level}_the_end"), level]
}

/// A folder beside the server's that no one has yet.
fn aside(folder: &Path) -> PathBuf {
    let name = crate::jar::file_name(folder);

    (1..)
        .map(|n| {
            let suffix = if n == 1 { String::new() } else { format!("-{n}") };
            folder.with_file_name(format!("{name}-before-reinstall{suffix}"))
        })
        .find(|p| !p.exists())
        .unwrap_or_default()
}

/// Paper splits the nether and the end out of the world; a modded server looks
/// for them inside it. Returns what moved, to move it back.
fn join_dimensions(folder: &Path, worlds: &[String]) -> Result<Vec<(PathBuf, PathBuf)>> {
    let [nether, end, level] = worlds else {
        return Ok(Vec::new());
    };
    let mut joined = Vec::new();

    for (split, dim) in [(nether, "DIM-1"), (end, "DIM1")] {
        let from = folder.join(split).join(dim);
        let to = folder.join(level).join(dim);

        if from.is_dir() && !to.exists() && folder.join(level).is_dir() {
            fs::rename(&from, &to).at(&from)?;
            joined.push((from, to));
        }
    }

    Ok(joined)
}

/// Undo a reinstall halfway: the new files out, the old ones back.
fn put_back(folder: &Path, aside: &Path, kept: &[OsString], moved: &[OsString], joined: &[(PathBuf, PathBuf)]) {
    for (from, to) in joined.iter().rev() {
        let _ = fs::rename(to, from);
    }

    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if kept.contains(&entry.file_name()) {
            continue;
        }

        let path = entry.path();

        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }

    for name in moved {
        let _ = fs::rename(aside.join(name), folder.join(name));
    }

    let _ = fs::remove_dir(aside);
}

/// Put the server's own files in its folder: its jar, or what its installer
/// makes. Whatever else the folder holds stays.
pub fn download(
    fetch: &dyn Fetch,
    plan: &Blueprint,
    java: &Path,
    step: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<()> {
    let folder = &plan.folder;
    fs::create_dir_all(folder).at(folder)?;
    step("download");

    match plan.platform {
        Platform::Paper | Platform::Folia | Platform::Velocity => fill(fetch, plan, folder),
        Platform::Purpur => purpur(fetch, plan, folder),
        Platform::Fabric => fabric(fetch, plan, folder),
        Platform::Forge | Platform::NeoForge => {
            let installer = installer(fetch, plan, folder)?;
            step("install");
            install(java, folder, &installer, plan.platform, cancel)
        }
    }
}

/// Start it, wait for it to be ready, and stop it again.
pub fn first_start(folder: &Path, info: &ServerInfo, java: &Path, cancel: &AtomicBool) -> Result<()> {
    let launch = Launch {
        java: java.to_path_buf(),
        folder: folder.to_path_buf(),
        pre: info.pre.clone(),
        memory_mb: 2048,
        flags: Vec::new(),
        args: info.args.clone(),
        stop: info.platform.stop().to_owned(),
    };
    let ready = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&ready);
    let mut server = Running::start(&launch, move |line| {
        if line.contains(READY) {
            seen.store(true, Ordering::Relaxed);
        }
    })?;
    let deadline = Instant::now() + FIRST_START;

    loop {
        if ready.load(Ordering::Relaxed) {
            server.stop()?;
            server.finish(Duration::from_secs(60));
            return Ok(());
        }

        if cancel.load(Ordering::Relaxed) || Instant::now() > deadline || server.exited().is_some() {
            server.kill();
            server.finish(Duration::ZERO);

            return Err(if cancel.load(Ordering::Relaxed) {
                Error::new(Code::Cancelled, "")
            } else {
                Error::new(
                    Code::FirstStart,
                    folder.join("logs").join("latest.log").display().to_string(),
                )
            });
        }

        std::thread::sleep(Duration::from_millis(100));
    }
}

fn fill_name(platform: Platform) -> &'static str {
    match platform {
        Platform::Folia => "folia",
        Platform::Velocity => "velocity",
        _ => "paper",
    }
}

/// Paper, Folia and Velocity builds, checked against their SHA-256.
fn fill(fetch: &dyn Fetch, plan: &Blueprint, folder: &Path) -> Result<()> {
    let project = fill_name(plan.platform);
    let version = if plan.platform.proxy() && !plan.loader.is_empty() {
        plan.loader.clone()
    } else if plan.platform.proxy() {
        velocity_version(fetch)?
    } else {
        plan.minecraft.clone()
    };
    let builds = fetch.json(&format!("{FILL}/{project}/versions/{version}/builds"), None)?;
    let builds = builds
        .as_array()
        .ok_or_else(|| Error::new(Code::NoCompatibleVersion, &version))?;
    let stable = |b: &&Value| matches!(b.get("channel").and_then(Value::as_str), Some("STABLE" | "RECOMMENDED"));
    // A game server's loader field pins its build, to install the same jar again.
    let pinned = (!plan.platform.proxy() && !plan.loader.is_empty()).then_some(plan.loader.as_str());
    let build = match pinned {
        Some(id) => builds
            .iter()
            .find(|b| b.get("id").and_then(Value::as_u64).is_some_and(|n| id.parse() == Ok(n))),
        None => builds.iter().find(stable).or_else(|| builds.first()),
    }
    .ok_or_else(|| Error::new(Code::NoCompatibleVersion, format!("{version} {}", plan.loader)))?;
    let file = build
        .get("downloads")
        .and_then(|d| d.get("server:default"))
        .ok_or_else(|| Error::new(Code::NoCompatibleVersion, &version))?;
    let name = text(file, "name")?;
    let url = text(file, "url")?;
    let sha256 = file
        .get("checksums")
        .and_then(|c| c.get("sha256"))
        .and_then(Value::as_str)
        .ok_or_else(|| Error::new(Code::BadDownload, &name))?;

    save(fetch, &url, &folder.join(safe(&name)?), Some(sha256))
}

/// Velocity 4 drops plugins made for 3, so the line its authors recommend wins.
fn velocity_version(fetch: &dyn Fetch) -> Result<String> {
    let project = fetch.json(&format!("{FILL}/velocity"), None)?;
    let mut lines: Vec<&Value> = project
        .get("versions")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|g| g.values())
        .collect();
    lines.sort_by_key(|l| l.as_array().map(|a| a.len()).unwrap_or_default());

    for list in project
        .get("versions")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|g| g.values())
    {
        for v in list.as_array().into_iter().flatten().filter_map(Value::as_str) {
            if v.contains("SNAPSHOT") {
                continue;
            }

            let builds = fetch.json(&format!("{FILL}/velocity/versions/{v}/builds"), None)?;

            if builds
                .as_array()
                .into_iter()
                .flatten()
                .any(|b| b.get("channel").and_then(Value::as_str) == Some("RECOMMENDED"))
            {
                return Ok(v.to_owned());
            }
        }
    }

    Err(Error::new(Code::NoCompatibleVersion, "velocity"))
}

fn purpur(fetch: &dyn Fetch, plan: &Blueprint, folder: &Path) -> Result<()> {
    let build = if plan.loader.is_empty() {
        let latest = fetch.json(&format!("{PURPUR}/{}/latest", plan.minecraft), None)?;
        latest
            .get("build")
            .and_then(|b| {
                b.as_str()
                    .map(str::to_owned)
                    .or_else(|| b.as_u64().map(|n| n.to_string()))
            })
            .ok_or_else(|| Error::new(Code::NoCompatibleVersion, &plan.minecraft))?
    } else {
        plan.loader.clone()
    };
    let url = format!("{PURPUR}/{}/{build}/download", plan.minecraft);

    // Purpur publishes only an MD5, which cannot vouch for a file.
    save(
        fetch,
        &url,
        &folder.join(format!("purpur-{}-{build}.jar", plan.minecraft)),
        None,
    )
}

fn fabric(fetch: &dyn Fetch, plan: &Blueprint, folder: &Path) -> Result<()> {
    let stable = |list: Value, path: &[&str]| -> Option<String> {
        list.as_array()?.iter().find_map(|v| {
            let item = path.iter().try_fold(v, |v, k| v.get(*k))?;
            (item.get("stable")?.as_bool()? || path.is_empty())
                .then(|| item.get("version")?.as_str().map(str::to_owned))?
        })
    };
    let loader = if plan.loader.is_empty() {
        stable(
            fetch.json(&format!("{FABRIC}/loader/{}", plan.minecraft), None)?,
            &["loader"],
        )
        .ok_or_else(|| Error::new(Code::NoCompatibleVersion, &plan.minecraft))?
    } else {
        plan.loader.clone()
    };
    let installer = stable(fetch.json(&format!("{FABRIC}/installer"), None)?, &[])
        .ok_or_else(|| Error::new(Code::NoCompatibleVersion, "fabric installer"))?;
    let url = format!("{FABRIC}/loader/{}/{loader}/{installer}/server/jar", plan.minecraft);

    save(fetch, &url, &folder.join("fabric-server.jar"), None)
}

fn installer(fetch: &dyn Fetch, plan: &Blueprint, folder: &Path) -> Result<PathBuf> {
    let (url, name) = if plan.platform == Platform::Forge {
        let promos = fetch.json(FORGE_PROMOTIONS, None)?;
        let pick = |kind: &str| {
            promos
                .get("promos")?
                .get(format!("{}-{kind}", plan.minecraft))?
                .as_str()
                .map(str::to_owned)
        };
        let forge = Some(plan.loader.clone())
            .filter(|l| !l.is_empty())
            .or_else(|| pick("recommended"))
            .or_else(|| pick("latest"))
            .ok_or_else(|| Error::new(Code::NoCompatibleVersion, &plan.minecraft))?;
        let full = format!("{}-{forge}", plan.minecraft);

        (
            format!("{FORGE_MAVEN}/{full}/forge-{full}-installer.jar"),
            format!("forge-{full}-installer.jar"),
        )
    } else {
        let version = if plan.loader.is_empty() {
            neoforge_versions(fetch)?
                .into_iter()
                .filter(|v| neoforge_minecraft(v) == plan.minecraft && !v.contains("beta"))
                .max_by(|a, b| compare(a, b))
                .ok_or_else(|| Error::new(Code::NoCompatibleVersion, &plan.minecraft))?
        } else {
            plan.loader.clone()
        };

        (
            format!("{NEOFORGE_MAVEN}/{version}/neoforge-{version}-installer.jar"),
            format!("neoforge-{version}-installer.jar"),
        )
    };

    let path = folder.join(name);
    save(fetch, &url, &path, None)?;

    Ok(path)
}

/// Run the installer, which fetches the game and the loader's libraries.
fn install(java: &Path, folder: &Path, installer: &Path, platform: Platform, cancel: &AtomicBool) -> Result<()> {
    let flag = if platform == Platform::Forge {
        "--installServer"
    } else {
        "--install-server"
    };
    let mut command = Command::new(java);
    command
        .arg("-jar")
        .arg(installer)
        .arg(flag)
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    process::hide_window(&mut command);
    let mut child = command.spawn().at(java)?;
    let deadline = Instant::now() + INSTALL;

    let status = loop {
        if let Some(status) = child.try_wait().at(installer)? {
            break status;
        }

        if cancel.load(Ordering::Relaxed) || Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(Code::Cancelled, ""));
        }

        std::thread::sleep(Duration::from_millis(200));
    };

    if !status.success() {
        return Err(Error::new(Code::Install, crate::jar::file_name(installer)));
    }

    // The installer leaves itself and its log behind; neither is needed again.
    let _ = fs::remove_file(installer);
    let _ = fs::remove_file(installer.with_extension("jar.log"));

    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().ends_with("installer.jar.log") {
            let _ = fs::remove_file(entry.path());
        }
    }

    Ok(())
}

fn neoforge_versions(fetch: &dyn Fetch) -> Result<Vec<String>> {
    // The Maven listing is XML, served as text.
    let raw = fetch.bytes(&format!("{NEOFORGE_MAVEN}/maven-metadata.xml"))?;
    let text = String::from_utf8_lossy(&raw);

    Ok(text
        .split("<version>")
        .skip(1)
        .filter_map(|s| s.split("</version>").next())
        .map(str::to_owned)
        .collect())
}

/// 21.1.77 is for 1.21.1; 26.1.2.130 is for 26.1.2; 26.3.0.118 for 26.3.
fn neoforge_minecraft(version: &str) -> String {
    let parts: Vec<&str> = version.split(['.', '-']).collect();

    match parts.as_slice() {
        [major, minor, ..] if major.parse::<u32>().is_ok_and(|m| m < 25) => {
            if *minor == "0" {
                format!("1.{major}")
            } else {
                format!("1.{major}.{minor}")
            }
        }
        [major, minor, patch, _, ..] => {
            if *patch == "0" {
                format!("{major}.{minor}")
            } else {
                format!("{major}.{minor}.{patch}")
            }
        }
        _ => version.to_owned(),
    }
}

/// Compare dotted versions by their numbers.
fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();

    parts(a).cmp(&parts(b))
}

fn save(fetch: &dyn Fetch, url: &str, path: &Path, sha256: Option<&str>) -> Result<()> {
    let bytes = fetch.bytes(url)?;

    if let Some(expected) = sha256
        && util::hex(&Sha256::digest(&bytes)) != expected
    {
        return Err(Error::new(Code::BadDownload, crate::jar::file_name(path)));
    }

    let mut file = fs::File::create(path).at(path)?;
    file.write_all(&bytes).at(path)
}

fn safe(name: &str) -> Result<&str> {
    let ok = name.ends_with(".jar") && !name.contains(['/', '\\', ':']) && !name.starts_with('.');

    if ok {
        Ok(name)
    } else {
        Err(Error::new(Code::BadDownload, name))
    }
}

fn text(value: &Value, key: &str) -> Result<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::new(Code::Modrinth, key))
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neoforge_versions_name_their_game() {
        assert_eq!(neoforge_minecraft("21.1.77"), "1.21.1");
        assert_eq!(neoforge_minecraft("21.0.10-beta"), "1.21");
        assert_eq!(neoforge_minecraft("26.1.2.130"), "26.1.2");
        assert_eq!(neoforge_minecraft("26.3.0.118"), "26.3");
    }

    #[test]
    fn versions_compare_by_number() {
        let mut list = vec!["1.21.10", "26.2", "1.21.4", "1.9"];
        list.sort_by(|a, b| compare(b, a));

        assert_eq!(list, ["26.2", "1.21.10", "1.21.4", "1.9"]);
    }

    #[test]
    fn paper_versions_come_newest_first_and_readable() {
        struct Fill;
        impl Fetch for Fill {
            fn json(&self, _: &str, _: Option<&Value>) -> Result<Value> {
                // As serde_json hands it over: groups in name order.
                Ok(serde_json::json!({ "versions": {
                    "1.12": ["1.12.2"],
                    "1.21": ["1.21.11", "1.21.11-rc3", "1.21.4"],
                    "26.2": ["26.2", "26.2-rc-2"],
                    "26.3": ["26.3"],
                }}))
            }
            fn bytes(&self, _: &str) -> Result<Vec<u8>> {
                unreachable!()
            }
        }

        assert_eq!(
            versions(&Fill, Platform::Paper).unwrap(),
            ["26.3", "26.2", "1.21.11", "1.21.4"]
        );
    }

    #[test]
    fn a_reinstall_keeps_the_world_and_the_players() {
        let worlds = worlds(Path::new("nowhere"));
        let fresh = Keep {
            worlds: &worlds,
            world: true,
            swap: false,
        };

        for name in [
            "world",
            "world_nether",
            "server.properties",
            "ops.json",
            ".git",
            "manager.manifest.json",
        ] {
            assert!(fresh.stays(name), "{name}");
        }
        for name in [
            "mods",
            "config",
            "libraries",
            "fabric-server.jar",
            "start.bat",
            ".fabric",
        ] {
            assert!(!fresh.stays(name), "{name}");
        }

        let swap = Keep {
            worlds: &worlds,
            world: false,
            swap: true,
        };

        for name in ["plugins", "config", "bukkit.yml", "server.properties"] {
            assert!(swap.stays(name), "{name}");
        }
        for name in [
            "world",
            "world_the_end",
            "paper-1.21.4-232.jar",
            "cache",
            "libraries",
            "run.sh",
        ] {
            assert!(!swap.stays(name), "{name}");
        }
    }

    #[test]
    fn a_modded_server_finds_the_nether_paper_kept_apart() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("world_nether/DIM-1/region")).unwrap();
        fs::create_dir_all(root.join("world_the_end/DIM1")).unwrap();
        fs::create_dir_all(root.join("world/DIM1")).unwrap();

        let joined = join_dimensions(root, &worlds(root)).unwrap();

        assert_eq!(joined.len(), 1);
        assert!(root.join("world/DIM-1/region").is_dir());
        // The end the world already had is left as it is.
        assert!(root.join("world_the_end/DIM1").is_dir());

        put_back(
            root,
            &root.join("missing"),
            &["world".into(), "world_nether".into(), "world_the_end".into()],
            &[],
            &joined,
        );

        assert!(root.join("world_nether/DIM-1/region").is_dir());
        assert!(!root.join("world/DIM-1").exists());
    }

    #[test]
    fn a_folder_with_files_is_not_reused() {
        struct Never;
        impl Fetch for Never {
            fn json(&self, _: &str, _: Option<&Value>) -> Result<Value> {
                panic!("nothing should be fetched")
            }
            fn bytes(&self, _: &str) -> Result<Vec<u8>> {
                panic!("nothing should be fetched")
            }
        }

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("world.txt"), "mine").unwrap();
        let plan = Blueprint {
            platform: Platform::Paper,
            minecraft: "26.2".into(),
            folder: dir.path().into(),
            port: 25565,
            online_mode: true,
            eula: true,
            loader: String::new(),
        };

        let e = create(&Never, &plan, Path::new("java"), &|_| {}, &AtomicBool::new(false)).unwrap_err();

        assert_eq!(e.code, Code::FolderNotEmpty);
    }
}
