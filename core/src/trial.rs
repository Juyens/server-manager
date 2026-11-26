//! Start a copy of the server with the changes on, to see whether it boots
//! before the real one is touched.

use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::diagnose::{self, Cause};
use crate::error::{At, Code, Error, Result};
use crate::pack::{CONFIG, Root, Roots, ServerInfo};
use crate::plan::Op;
use crate::process::{self, Launch, READY, Running};
use crate::{transaction, util};

const BOOT: Duration = Duration::from_secs(300);
const STOP: Duration = Duration::from_secs(60);

/// A server that failed may keep its process alive through some mod's thread.
const LINGER: Duration = Duration::from_secs(10);

/// What a server needs to start. The world is not copied: it may be huge, and
/// half a world does not load. Only its datapacks go, onto a fresh one.
/// Paper keeps its own settings in config/ too, next to the plugins'.
const FOLDERS: [&str; 5] = [CONFIG, "libraries", "versions", ".fabric", "cache"];
const FILES: [&str; 14] = [
    "eula.txt",
    "server.properties",
    "fabric-server-launcher.properties",
    "server.jar",
    "user_jvm_args.txt",
    "bukkit.yml",
    "spigot.yml",
    "commands.yml",
    "permissions.yml",
    "help.yml",
    "velocity.toml",
    "forwarding.secret",
    "ops.json",
    "whitelist.json",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Boots,
    Fails(Cause),
}

/// Copy the server into an empty folder and start it there with the plan on.
pub fn run(
    server: &Path,
    info: &ServerInfo,
    ops: &[Op],
    launch: &Launch,
    scratch: &Path,
    cancel: &AtomicBool,
) -> Result<Outcome> {
    let copy = scratch.join("server");
    prepare(server, info, &copy)?;
    check(cancel)?;

    let ops: Vec<Op> = ops.iter().filter(|o| o.root() == Root::Server).cloned().collect();
    let roots = Roots::new(copy.clone(), None);
    transaction::apply(&roots, &ops, &scratch.join("replaced"))?;

    let mut launch = Launch {
        folder: copy,
        ..launch.clone()
    };
    // Fabric explains failures in the system's language; the last flag wins.
    launch
        .flags
        .extend(["-Duser.language=en", "-Duser.country=US"].map(str::to_owned));

    boot(&launch, cancel)
}

fn prepare(server: &Path, info: &ServerInfo, copy: &Path) -> Result<()> {
    fs::create_dir_all(copy).at(copy)?;

    for name in FOLDERS.iter().copied().chain([info.platform.content()]) {
        let from = server.join(name);

        if from.is_dir() {
            util::copy_tree(&from, &copy.join(name))?;
        }
    }

    for name in FILES
        .iter()
        .copied()
        .chain([info.launcher.as_str()])
        .filter(|n| !n.is_empty())
    {
        let from = server.join(name);

        if from.is_file() {
            util::copy(&from, &copy.join(name))?;
        }
    }

    let world = process::property(server, "level-name").unwrap_or_else(|| "world".into());

    // A world outside the folder is somebody's own arrangement; leave it alone.
    if !world.contains(['/', '\\', ':']) && world != ".." {
        let from = server.join(&world);
        let packs = from.join("datapacks");

        if packs.is_dir() {
            util::copy_tree(&packs, &copy.join(&world).join("datapacks"))?;
        }
    }

    isolate(copy)
}

/// Keep the copy off the real ports and off the network.
fn isolate(copy: &Path) -> Result<()> {
    let velocity = copy.join("velocity.toml");

    if velocity.is_file() {
        let port = free_port();
        crate::network::set_bind(&velocity, &format!("127.0.0.1:{port}"))?;
    }

    isolate_properties(copy)
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map_or(25599, |a| a.port())
}

fn isolate_properties(copy: &Path) -> Result<()> {
    if !copy.join("server.properties").is_file() {
        return Ok(());
    }

    let path = copy.join("server.properties");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let port = TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map_or(25599, |a| a.port())
        .to_string();
    let wanted = [
        ("server-ip", "127.0.0.1"),
        ("server-port", port.as_str()),
        ("query.port", port.as_str()),
        ("enable-query", "false"),
        ("enable-rcon", "false"),
        ("management-server-enabled", "false"),
        // Nobody will walk around in it.
        ("view-distance", "3"),
        ("simulation-distance", "3"),
    ];
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| {
            let key = l.split('=').next().unwrap_or_default().trim();
            !wanted.iter().any(|(k, _)| *k == key)
        })
        .map(str::to_owned)
        .collect();
    lines.extend(wanted.iter().map(|(k, v)| format!("{k}={v}")));

    fs::write(&path, lines.join("\n") + "\n").at(&path)
}

fn boot(launch: &Launch, cancel: &AtomicBool) -> Result<Outcome> {
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let ready = Arc::new(AtomicBool::new(false));
    let fatal = Arc::new(AtomicBool::new(false));
    let (log_in, ready_in, fatal_in) = (Arc::clone(&log), Arc::clone(&ready), Arc::clone(&fatal));
    let mut server = Running::start(launch, move |line| {
        if line.contains(READY) {
            ready_in.store(true, Ordering::Relaxed);
        }

        if diagnose::is_fatal(line) {
            fatal_in.store(true, Ordering::Relaxed);
        }

        if let Ok(mut log) = log_in.lock() {
            log.push(line.to_owned());
        }
    })?;
    let deadline = Instant::now() + BOOT;
    let mut failed_at = None;

    loop {
        if fatal.load(Ordering::Relaxed) {
            failed_at.get_or_insert_with(Instant::now);
        }

        if ready.load(Ordering::Relaxed) {
            // It is up, which is all a trial asks for.
            let _ = server.stop();
            server.finish(STOP);
            return Ok(Outcome::Boots);
        }

        if server.exited().is_some() || failed_at.is_some_and(|t| t.elapsed() > LINGER) {
            server.kill();
            server.finish(STOP);
            let log = log.lock().map(|l| l.clone()).unwrap_or_default();
            return Ok(Outcome::Fails(diagnose::cause(&log)));
        }

        if cancel.load(Ordering::Relaxed) {
            server.kill();
            server.finish(STOP);
            return Err(Error::new(Code::Cancelled, ""));
        }

        if Instant::now() > deadline {
            server.kill();
            server.finish(STOP);
            return Ok(Outcome::Fails(Cause::Timeout));
        }

        std::thread::sleep(Duration::from_millis(100));
    }
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(Error::new(Code::Cancelled, ""))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::tests::folders;

    #[test]
    fn the_copy_is_isolated_and_has_no_world_data() {
        let (dir, roots) = folders();
        let world = roots.server.join("world");
        fs::create_dir_all(world.join("datapacks/fixes")).unwrap();
        fs::create_dir_all(world.join("region")).unwrap();
        fs::write(world.join("region/r.mca"), "big").unwrap();
        fs::write(
            roots.server.join("server.properties"),
            "server-port=25565\nenable-rcon=true\nrcon.password=x\nmotd=hi\n",
        )
        .unwrap();
        let info = ServerInfo::read(&roots.server).unwrap();
        let copy = dir.path().join("copy");

        prepare(&roots.server, &info, &copy).unwrap();

        assert!(copy.join("server.jar").is_file());
        assert!(copy.join("world/datapacks/fixes").is_dir());
        assert!(!copy.join("world/region").exists());
        assert_eq!(process::property(&copy, "server-ip").as_deref(), Some("127.0.0.1"));
        assert_ne!(process::property(&copy, "server-port").as_deref(), Some("25565"));
        assert_eq!(process::property(&copy, "enable-rcon").as_deref(), Some("false"));
        assert_eq!(process::property(&copy, "motd").as_deref(), Some("hi"));
        assert_eq!(
            process::property(&roots.server, "server-port").as_deref(),
            Some("25565")
        );
    }
}
