//! Running the server: the real one and the copy used for trials.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{At, Code, Error, Result};

/// What the server prints once it accepts players.
pub const READY: &str = "Done (";

const SCRIPTS: [&str; 5] = ["start.bat", "start.cmd", "run.bat", "start.sh", "run.sh"];

/// Launcher scripts in the folder: the usual names first, then any other.
fn scripts(folder: &Path) -> Vec<String> {
    let mut found: Vec<String> = SCRIPTS
        .iter()
        .filter(|n| folder.join(n).is_file())
        .map(|n| (*n).to_owned())
        .collect();
    let mut others: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_script(n) && !found.contains(n))
        .collect();
    others.sort();
    found.extend(others);

    found
}

/// A launcher script's name, with nothing that could lead out of its folder.
pub fn is_script(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();

    [".bat", ".cmd", ".sh"]
        .iter()
        .any(|e| lower.ends_with(e) && lower.len() > e.len())
        && name.len() <= 64
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.starts_with('.')
}

#[derive(Debug, Clone)]
pub struct Launch {
    pub java: PathBuf,
    pub folder: PathBuf,
    /// JVM argument files that go before the memory setting.
    pub pre: Vec<String>,
    pub memory_mb: u32,
    pub flags: Vec<String>,
    /// What follows the JVM flags: a jar to run, or an arguments file.
    pub args: Vec<String>,
    /// The console command that stops it while saving.
    pub stop: String,
}

impl Launch {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.java);
        command
            .args(&self.pre)
            .arg(format!("-Xms{}M", self.memory_mb))
            .arg(format!("-Xmx{}M", self.memory_mb))
            .args(&self.flags)
            .args(["-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8"])
            .args(&self.args)
            .current_dir(&self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_window(&mut command);

        command
    }
}

/// A server that is running.
pub struct Running {
    child: Arc<Mutex<Child>>,
    stdin: ChildStdin,
    readers: Vec<JoinHandle<()>>,
    stop: String,
}

impl Running {
    /// Start it, handing over every line it prints.
    pub fn start(launch: &Launch, on_line: impl Fn(&str) + Send + Sync + 'static) -> Result<Self> {
        let mut child = launch.command().spawn().at(&launch.java)?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let on_line = Arc::new(on_line);
        let readers = vec![read_lines(stdout, Arc::clone(&on_line)), read_lines(stderr, on_line)];

        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            stdin,
            readers,
            stop: launch.stop.clone(),
        })
    }

    pub fn send(&mut self, command: &str) -> Result<()> {
        // One command per call: a line break would smuggle in a second one.
        let line = command.replace(['\r', '\n'], " ");

        writeln!(self.stdin, "{line}")
            .and_then(|()| self.stdin.flush())
            .map_err(|e| Error::new(Code::Io, e.to_string()))
    }

    pub fn stop(&mut self) -> Result<()> {
        let stop = self.stop.clone();
        self.send(&stop)
    }

    /// The exit code once it has ended.
    pub fn exited(&self) -> Option<i32> {
        let mut child = self.child.lock().ok()?;

        child.try_wait().ok()?.map(|s| s.code().unwrap_or(-1))
    }

    pub fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Wait for the end, forcing it when it takes too long.
    pub fn finish(mut self, patience: Duration) -> i32 {
        let deadline = Instant::now() + patience;

        let code = loop {
            if let Some(code) = self.exited() {
                break code;
            }

            if Instant::now() > deadline {
                self.kill();
                break -1;
            }

            std::thread::sleep(Duration::from_millis(50));
        };

        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }

        code
    }
}

fn read_lines(
    source: impl std::io::Read + Send + 'static,
    on_line: Arc<impl Fn(&str) + Send + Sync + 'static>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut source = BufReader::new(source);
        let mut line = Vec::new();

        // By bytes, because a mod may print something that is not UTF-8 and
        // that should not end the console.
        while matches!(source.read_until(b'\n', &mut line), Ok(n) if n > 0) {
            on_line(&plain(String::from_utf8_lossy(&line).trim_end()));
            line.clear();
        }
    })
}

/// Without the color codes some servers, like Velocity, print to a console.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();

    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
        } else if chars.next() == Some('[') {
            // A control sequence ends at its first letter.
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }

    out
}

pub fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    #[cfg(not(windows))]
    let _ = command;
}

/// Whether something else already has this server's world open.
pub fn world_in_use(folder: &Path) -> bool {
    let world = property(folder, "level-name").unwrap_or_else(|| "world".into());
    let lock = folder.join(world).join("session.lock");

    // The game holds a lock on this file for as long as it runs.
    matches!(fs::read(lock), Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

pub fn property(folder: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(folder.join("server.properties")).ok()?;

    text.lines()
        .find_map(|l| l.trim().strip_prefix(key)?.trim_start().strip_prefix('='))
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// The jar an existing launcher script runs.
pub fn script_jar(folder: &Path) -> Option<String> {
    scripts(folder).iter().find_map(|name| {
        let text = fs::read_to_string(folder.join(name)).ok()?;
        let mut words = text.split_whitespace();
        words.find(|w| *w == "-jar")?;

        words.next().map(|w| w.trim_matches('"').to_owned())
    })
}

/// Agree to the Minecraft EULA. Only ever called once the user has said yes.
pub fn accept_eula(folder: &Path) -> Result<()> {
    let path = folder.join("eula.txt");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim().starts_with("eula=")).collect();
    lines.push("eula=true");

    crate::util::write_fresh(&path, (lines.join("\n") + "\n").as_bytes())
}

/// Garbage collector tuning, as PaperMC's start script generator writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tuning {
    None,
    Aikar,
    Velocity,
}

impl Tuning {
    /// Aikar's flags suit game servers; a proxy has a set of its own.
    pub fn for_proxy(proxy: bool) -> Self {
        if proxy { Self::Velocity } else { Self::Aikar }
    }

    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Self::None => &[],
            Self::Aikar => &[
                "-XX:+AlwaysPreTouch",
                "-XX:+DisableExplicitGC",
                "-XX:+ParallelRefProcEnabled",
                "-XX:+PerfDisableSharedMem",
                "-XX:+UnlockExperimentalVMOptions",
                "-XX:+UseG1GC",
                "-XX:G1HeapRegionSize=8M",
                "-XX:G1HeapWastePercent=5",
                "-XX:G1MaxNewSizePercent=40",
                "-XX:G1MixedGCCountTarget=4",
                "-XX:G1MixedGCLiveThresholdPercent=90",
                "-XX:G1NewSizePercent=30",
                "-XX:G1RSetUpdatingPauseTimePercent=5",
                "-XX:G1ReservePercent=20",
                "-XX:InitiatingHeapOccupancyPercent=15",
                "-XX:MaxGCPauseMillis=200",
                "-XX:MaxTenuringThreshold=1",
                "-XX:SurvivorRatio=32",
                "-Dusing.aikars.flags=https://mcflags.emc.gs",
                "-Daikars.new.flags=true",
            ],
            Self::Velocity => &[
                "-XX:+AlwaysPreTouch",
                "-XX:+ParallelRefProcEnabled",
                "-XX:+UnlockExperimentalVMOptions",
                "-XX:+UseG1GC",
                "-XX:G1HeapRegionSize=4M",
                "-XX:MaxInlineLevel=15",
            ],
        }
    }
}

/// A launcher script that starts the server the way the app does, for when
/// it runs without the app. A `.sh` name makes one for Linux and macOS.
pub fn start_script(name: &str, launch: &Launch, tuning: Tuning, restart: bool) -> String {
    let windows = !name.ends_with(".sh");
    let java = if windows {
        format!("\"{}\"", launch.java.display())
    } else {
        "java".to_owned()
    };
    // Forge and NeoForge keep one arguments file for each system.
    let args: Vec<String> = launch
        .args
        .iter()
        .map(|a| {
            if windows {
                a.clone()
            } else {
                a.replace("win_args.txt", "unix_args.txt")
            }
        })
        .collect();
    let memory = format!("-Xms{0}M -Xmx{0}M", launch.memory_mb);
    let command = [java]
        .into_iter()
        .chain(launch.pre.iter().cloned())
        .chain([memory])
        .chain(tuning.flags().iter().map(|f| (*f).to_owned()))
        .chain(args)
        .collect::<Vec<_>>()
        .join(" ");

    // Started from anywhere, it still runs in its own folder.
    match (windows, restart) {
        (true, false) => format!("@echo off\r\ncd /d \"%~dp0\"\r\n\r\n{command}\r\n\r\npause\r\n"),
        (true, true) => format!(
            "@echo off\r\ncd /d \"%~dp0\"\r\n\r\n:start\r\n{command}\r\n\r\necho Server restarting...\r\necho Press CTRL + C to stop.\r\ngoto :start\r\n"
        ),
        (false, false) => format!("#!/usr/bin/env sh\ncd \"$(dirname \"$0\")\"\n\n{command}\n"),
        (false, true) => format!(
            "#!/usr/bin/env sh\ncd \"$(dirname \"$0\")\"\n\nwhile [ true ]; do\n    {command}\n    echo Server restarting...\n    echo Press CTRL + C to stop.\ndone\n"
        ),
    }
}

/// The launcher script the folder has, by the names the app looks for.
pub fn find_script(folder: &Path) -> Option<(String, String)> {
    scripts(folder).into_iter().find_map(|name| {
        let text = fs::read_to_string(folder.join(&name)).ok()?;
        Some((name, text))
    })
}

/// The JVM flags an existing launcher script uses, so tuning is not lost.
/// Memory is left out: the app has its own setting.
pub fn script_flags(folder: &Path) -> Vec<String> {
    for name in scripts(folder) {
        let Ok(text) = fs::read_to_string(folder.join(name)) else {
            continue;
        };
        let flags: Vec<String> = text
            .split_whitespace()
            .filter(|t| t.starts_with("-XX:") || t.starts_with("-D"))
            .filter(|t| !t.contains(['%', '$', '"', '&', '|', '<', '>']))
            .map(str::to_owned)
            .collect();

        if !flags.is_empty() {
            return flags;
        }
    }

    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(args: &[&str]) -> Launch {
        Launch {
            java: PathBuf::from(r"C:\Java\bin\java.exe"),
            folder: PathBuf::new(),
            pre: Vec::new(),
            memory_mb: 4096,
            flags: Vec::new(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            stop: "stop".into(),
        }
    }

    #[test]
    fn a_windows_script_runs_where_it_lives_with_the_chosen_flags() {
        let text = start_script(
            "start.bat",
            &launch(&["-jar", "paper.jar", "nogui"]),
            Tuning::Aikar,
            false,
        );

        assert!(text.starts_with("@echo off\r\ncd /d \"%~dp0\"\r\n"));
        assert!(text.contains(r#""C:\Java\bin\java.exe" -Xms4096M -Xmx4096M -XX:+AlwaysPreTouch"#));
        assert!(text.contains("-Daikars.new.flags=true -jar paper.jar nogui\r\n\r\npause"));
    }

    #[test]
    fn a_shell_script_restarts_and_takes_the_unix_arguments() {
        let text = start_script(
            "start.sh",
            &launch(&["@libraries/net/neoforged/neoforge/1/win_args.txt", "nogui"]),
            Tuning::None,
            true,
        );

        assert!(text.starts_with("#!/usr/bin/env sh\n"));
        assert!(text.contains(
            "while [ true ]; do\n    java -Xms4096M -Xmx4096M @libraries/net/neoforged/neoforge/1/unix_args.txt nogui\n"
        ));
    }

    #[test]
    fn a_written_script_gives_its_flags_back() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("start.bat"),
            start_script("start.bat", &launch(&["-jar", "velocity.jar"]), Tuning::Velocity, true),
        )
        .unwrap();

        assert_eq!(script_flags(dir.path()), Tuning::Velocity.flags());
        assert_eq!(find_script(dir.path()).unwrap().0, "start.bat");
    }

    #[test]
    fn a_renamed_script_is_still_found() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("iniciar.bat"), "java -XX:+UseG1GC -jar paper.jar").unwrap();

        assert_eq!(find_script(dir.path()).unwrap().0, "iniciar.bat");
        assert_eq!(script_jar(dir.path()).as_deref(), Some("paper.jar"));
        assert!(is_script("Start Server.cmd"));
        assert!(!is_script("../start.bat") && !is_script(".bat") && !is_script("start.exe"));
    }

    #[test]
    fn color_codes_are_left_out() {
        assert_eq!(
            plain("has disconnected: \u{1b}[38;5;9mSe ha producido un error.\u{1b}[0m"),
            "has disconnected: Se ha producido un error."
        );
        assert_eq!(plain("plain [text]"), "plain [text]");
    }

    #[test]
    fn flags_come_from_the_script_without_its_memory() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("start.bat"),
            "@echo off\r\n\"%JAVA%\" ^\r\n -Xms4G -Xmx4G ^\r\n -XX:+UseG1GC -Duser.language=es -Dx=%Y% ^\r\n -jar server.jar nogui\r\n",
        )
        .unwrap();

        assert_eq!(script_flags(dir.path()), ["-XX:+UseG1GC", "-Duser.language=es"]);
    }

    #[test]
    fn agreeing_to_the_eula_keeps_its_comments() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("eula.txt"), "#By changing\neula=false\n").unwrap();

        accept_eula(dir.path()).unwrap();

        assert_eq!(
            fs::read_to_string(dir.path().join("eula.txt")).unwrap(),
            "#By changing\neula=true\n"
        );
    }

    #[test]
    fn properties_are_read_by_exact_key() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("server.properties"),
            "level-name-x=a\nlevel-name=mundo\nmotd=\n",
        )
        .unwrap();

        assert_eq!(property(dir.path(), "level-name").as_deref(), Some("mundo"));
        assert_eq!(property(dir.path(), "motd"), None);
    }

    #[test]
    fn an_idle_world_is_not_in_use() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("world")).unwrap();
        fs::write(dir.path().join("world/session.lock"), "x").unwrap();

        assert!(!world_in_use(dir.path()));
    }
}
