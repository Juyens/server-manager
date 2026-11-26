//! What kind of server a folder holds, and what follows from it.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::jar;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Fabric,
    Forge,
    NeoForge,
    Paper,
    Purpur,
    Folia,
    Velocity,
}

impl Platform {
    pub const ALL: [Platform; 7] = [
        Platform::Paper,
        Platform::Purpur,
        Platform::Folia,
        Platform::Fabric,
        Platform::Forge,
        Platform::NeoForge,
        Platform::Velocity,
    ];

    /// Where its jars go.
    pub fn content(self) -> &'static str {
        if self.plugins() { "plugins" } else { "mods" }
    }

    /// Where the settings of those jars live.
    pub fn config(self) -> &'static str {
        if self.plugins() { "plugins" } else { "config" }
    }

    /// Plugins run on the server only; mods have a client side too.
    pub fn plugins(self) -> bool {
        matches!(
            self,
            Platform::Paper | Platform::Purpur | Platform::Folia | Platform::Velocity
        )
    }

    pub fn proxy(self) -> bool {
        self == Platform::Velocity
    }

    /// Names Modrinth files compatible versions under, best first.
    pub fn modrinth(self) -> &'static [&'static str] {
        match self {
            Platform::Fabric => &["fabric"],
            Platform::Forge => &["forge"],
            Platform::NeoForge => &["neoforge"],
            Platform::Paper => &["paper", "spigot", "bukkit"],
            Platform::Purpur => &["purpur", "paper", "spigot", "bukkit"],
            Platform::Folia => &["folia"],
            Platform::Velocity => &["velocity"],
        }
    }

    /// The platform Hangar files it under, if Hangar has it at all.
    pub fn hangar(self) -> Option<&'static str> {
        match self {
            Platform::Paper | Platform::Purpur | Platform::Folia => Some("PAPER"),
            Platform::Velocity => Some("VELOCITY"),
            _ => None,
        }
    }

    /// The console command that stops it while saving.
    pub fn stop(self) -> &'static str {
        if self.proxy() { "shutdown" } else { "stop" }
    }

    /// Ids every jar may depend on without them being in the folder.
    pub fn built_in(self) -> &'static [&'static str] {
        match self {
            Platform::Fabric => &["minecraft", "java", "fabricloader", "mixinextras"],
            Platform::Forge => &["minecraft", "java", "forge", "javafml", "lowcodefml"],
            Platform::NeoForge => &["minecraft", "java", "neoforge", "javafml", "lowcodefml"],
            Platform::Velocity => &["velocity"],
            _ => &[],
        }
    }
}

/// How one server is started, besides memory and tuning flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub platform: Platform,
    pub minecraft: String,
    pub loader: String,
    /// The file that starts it, copied into trials.
    pub launcher: String,
    /// Read by the JVM before the memory setting, so the app's memory wins.
    pub pre: Vec<String>,
    pub args: Vec<String>,
}

/// Recognize the server in a folder by what its files contain, not their names.
pub fn detect(folder: &Path, jars: &[String]) -> Option<Detected> {
    installer_made(folder).or_else(|| jars.iter().find_map(|j| single_jar(folder, j)))
}

fn single_jar(folder: &Path, name: &str) -> Option<Detected> {
    let path = folder.join(name);
    let with = |platform, minecraft: String, loader: String| {
        let mut args = vec!["-jar".to_owned(), name.to_owned()];

        if platform != Platform::Velocity {
            args.push("nogui".to_owned());
        }

        Some(Detected {
            platform,
            minecraft,
            loader,
            launcher: name.to_owned(),
            pre: Vec::new(),
            args,
        })
    };

    // Paperclip names what it unpacks: 26.2/paper-26.2.jar, purpur-, folia-.
    if let Ok(list) = jar::read_text(&path, "META-INF/versions.list") {
        let line = list.lines().next()?;
        let mut cols = line.split('\t');
        let (_, minecraft, file) = (cols.next()?, cols.next()?, cols.next()?);
        let platform = match file.rsplit('/').next()?.split('-').next()? {
            "purpur" => Platform::Purpur,
            "folia" => Platform::Folia,
            _ => Platform::Paper,
        };

        return with(platform, minecraft.to_owned(), String::new());
    }

    if let Ok(manifest) = jar::read_text(&path, "META-INF/MANIFEST.MF")
        && manifest.contains("com.velocitypowered.proxy.Velocity")
    {
        let version = header(&manifest, "Implementation-Version").unwrap_or_default();

        return with(Platform::Velocity, String::new(), version);
    }

    let (minecraft, loader) = fabric_single(&path).or_else(|| fabric_installed(folder, &path))?;

    with(Platform::Fabric, minecraft, loader)
}

/// The single jar from the Fabric site, which carries its own versions.
fn fabric_single(launcher: &Path) -> Option<(String, String)> {
    let props = jar::read_text(launcher, "install.properties").ok()?;
    let get = |key: &str| {
        props
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().to_owned())
    };

    Some((get("game-version")?, get("fabric-loader-version")?))
}

/// What the Fabric installer leaves: a small launcher next to the game's jar.
fn fabric_installed(folder: &Path, launcher: &Path) -> Option<(String, String)> {
    jar::read_text(launcher, "fabric-server-launch.properties").ok()?;

    let game = jar::read_text(&folder.join("server.jar"), "version.json").ok()?;
    let game: serde_json::Value = serde_json::from_str(&game).ok()?;
    let manifest = jar::read_text(launcher, "META-INF/MANIFEST.MF").ok()?;
    let manifest = manifest.replace("\r\n ", "").replace("\n ", "");
    let loader = manifest.split("fabric-loader-").nth(1)?.split(".jar").next()?;

    Some((game.get("id")?.as_str()?.to_owned(), loader.to_owned()))
}

/// Forge and NeoForge installers leave an arguments file under libraries.
fn installer_made(folder: &Path) -> Option<Detected> {
    let args = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
    let kinds = [
        (Platform::NeoForge, "libraries/net/neoforged/neoforge"),
        (Platform::Forge, "libraries/net/minecraftforge/forge"),
    ];

    for (platform, base) in kinds {
        let mut versions: Vec<String> = fs::read_dir(folder.join(base))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join(args).is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        versions.sort();
        let Some(version) = versions.pop() else { continue };

        // Forge folders are named <minecraft>-<forge>; NeoForge ones only carry
        // their own version, so the game's comes from its library folder.
        let (minecraft, loader) = match version.split_once('-') {
            Some((mc, loader)) if platform == Platform::Forge => (mc.to_owned(), loader.to_owned()),
            _ => (game_library(folder)?, version.clone()),
        };
        let mut pre = Vec::new();

        if folder.join("user_jvm_args.txt").is_file() {
            pre.push("@user_jvm_args.txt".to_owned());
        }

        return Some(Detected {
            platform,
            minecraft,
            loader,
            launcher: String::new(),
            pre,
            args: vec![format!("@{base}/{version}/{args}"), "nogui".to_owned()],
        });
    }

    None
}

/// libraries/net/minecraft/server/<minecraft>-<build date>
fn game_library(folder: &Path) -> Option<String> {
    let entry = fs::read_dir(folder.join("libraries/net/minecraft/server"))
        .ok()?
        .flatten()
        .next()?;
    let name = entry.file_name().to_string_lossy().into_owned();

    Some(name.split('-').next()?.to_owned())
}

fn header(manifest: &str, key: &str) -> Option<String> {
    manifest
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
        .map(|v| v.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jar::tests::zip_file;

    #[test]
    fn paper_purpur_and_velocity_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        zip_file(
            &d.join("a.jar"),
            &[("META-INF/versions.list", b"x\t26.2\t26.2/purpur-26.2.jar")],
        );
        zip_file(
            &d.join("b.jar"),
            &[("META-INF/versions.list", b"x\t1.21.4\t1.21.4/paper-1.21.4.jar")],
        );
        zip_file(
            &d.join("c.jar"),
            &[(
                "META-INF/MANIFEST.MF",
                b"Implementation-Version: 3.5.1\r\nMain-Class: com.velocitypowered.proxy.Velocity\r\n",
            )],
        );

        let a = single_jar(d, "a.jar").unwrap();
        let b = single_jar(d, "b.jar").unwrap();
        let c = single_jar(d, "c.jar").unwrap();

        assert_eq!((a.platform, a.minecraft.as_str()), (Platform::Purpur, "26.2"));
        assert_eq!((b.platform, b.minecraft.as_str()), (Platform::Paper, "1.21.4"));
        assert_eq!((c.platform, c.loader.as_str()), (Platform::Velocity, "3.5.1"));
        assert_eq!(c.args, ["-jar", "c.jar"]);
        assert_eq!(b.args, ["-jar", "b.jar", "nogui"]);
    }

    #[test]
    fn forge_and_neoforge_come_from_their_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let args = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
        fs::create_dir_all(d.join("libraries/net/minecraftforge/forge/26.2-65.1.5")).unwrap();
        fs::write(d.join("libraries/net/minecraftforge/forge/26.2-65.1.5").join(args), "").unwrap();
        fs::write(d.join("user_jvm_args.txt"), "").unwrap();

        let forge = detect(d, &[]).unwrap();

        assert_eq!(
            (forge.platform, forge.minecraft.as_str(), forge.loader.as_str()),
            (Platform::Forge, "26.2", "65.1.5")
        );
        assert_eq!(forge.pre, ["@user_jvm_args.txt"]);
        assert_eq!(
            forge.args[0],
            format!("@libraries/net/minecraftforge/forge/26.2-65.1.5/{args}")
        );

        let neo = tempfile::tempdir().unwrap();
        let n = neo.path();
        fs::create_dir_all(n.join("libraries/net/neoforged/neoforge/21.1.77")).unwrap();
        fs::write(n.join("libraries/net/neoforged/neoforge/21.1.77").join(args), "").unwrap();
        fs::create_dir_all(n.join("libraries/net/minecraft/server/1.21.1-20240808.144430")).unwrap();

        let neo = detect(n, &[]).unwrap();

        assert_eq!(
            (neo.platform, neo.minecraft.as_str(), neo.loader.as_str()),
            (Platform::NeoForge, "1.21.1", "21.1.77")
        );
    }
}
