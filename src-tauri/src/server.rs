use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use smm_core::diagnose::{self, Cause};
use smm_core::error::{Code, Error, Result};
use smm_core::process::{Launch, READY, Running};
use tauri::{AppHandle, Emitter};

use crate::state::lock;

/// Enough to scroll back through a session without growing forever.
const KEPT_LINES: usize = 2000;
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Stopped,
    Starting,
    Running,
    Stopping,
    Crashed,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub phase: Phase,
    pub players: BTreeSet<String>,
    pub cause: Option<Cause>,
}

#[derive(Clone, Serialize)]
struct Line<'a> {
    server: &'a PathBuf,
    line: &'a str,
}

#[derive(Clone, Serialize)]
struct Changed<'a> {
    server: &'a PathBuf,
    status: &'a Status,
}

/// One real server, when this app is the one running it.
#[derive(Default)]
pub struct Server {
    folder: PathBuf,
    running: Mutex<Option<Running>>,
    status: Mutex<Status>,
    log: Mutex<VecDeque<String>>,
}

impl Server {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            ..Self::default()
        }
    }

    pub fn live(&self) -> bool {
        lock(&self.running).is_some()
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    pub fn log(&self) -> Vec<String> {
        lock(&self.log).iter().cloned().collect()
    }

    pub fn start(self: &Arc<Self>, app: &AppHandle, launch: &Launch) -> Result<()> {
        let mut running = lock(&self.running);

        if running.is_some() {
            return Err(Error::new(Code::ServerRunning, ""));
        }

        lock(&self.log).clear();
        self.set(app, |s| {
            *s = Status {
                phase: Phase::Starting,
                ..Status::default()
            };
        });

        let (this, handle) = (Arc::clone(self), app.clone());
        let started = Running::start(launch, move |line| this.line(&handle, line));

        match started {
            Ok(server) => *running = Some(server),
            Err(e) => {
                self.set(app, |s| s.phase = Phase::Stopped);
                return Err(e);
            }
        }

        drop(running);
        let (this, handle) = (Arc::clone(self), app.clone());
        std::thread::spawn(move || this.watch(&handle));

        Ok(())
    }

    pub fn stop(&self, app: &AppHandle) -> Result<()> {
        let mut running = lock(&self.running);
        let Some(server) = running.as_mut() else {
            return Ok(());
        };

        // Until it listens to commands there is nothing to save either.
        if lock(&self.status).phase == Phase::Starting {
            server.kill();
        } else {
            server.stop()?;
        }

        self.set(app, |s| s.phase = Phase::Stopping);

        Ok(())
    }

    /// A start that failed says nothing about mods that have changed since.
    pub fn forget_crash(&self, app: &AppHandle) {
        if lock(&self.status).phase == Phase::Crashed {
            self.set(app, |s| *s = Status::default());
        }
    }

    pub fn send(&self, command: &str) -> Result<()> {
        match lock(&self.running).as_mut() {
            Some(server) => server.send(command),
            None => Ok(()),
        }
    }

    fn watch(&self, app: &AppHandle) {
        while lock(&self.running).as_ref().is_some_and(|s| s.exited().is_none()) {
            std::thread::sleep(POLL);
        }

        let ended = lock(&self.running).take();
        let code = ended.map_or(0, |server| server.finish(Duration::ZERO));

        let log = self.log();

        self.set(app, |s| {
            s.players.clear();

            if s.phase == Phase::Stopping {
                s.phase = Phase::Stopped;
            } else if s.phase == Phase::Starting
                || (code != 0
                    && !log
                        .iter()
                        .rev()
                        .take(40)
                        .any(|l| l.contains("All dimensions are saved")))
            {
                s.phase = Phase::Crashed;
                s.cause = Some(diagnose::cause(&log));
            } else {
                // Somebody stopped it from inside the game.
                s.phase = Phase::Stopped;
            }
        });
    }

    fn line(&self, app: &AppHandle, line: &str) {
        {
            let mut log = lock(&self.log);

            if log.len() == KEPT_LINES {
                log.pop_front();
            }

            log.push_back(line.to_owned());
        }

        let _ = app.emit(
            "server-line",
            Line {
                server: &self.folder,
                line,
            },
        );

        if line.contains(READY) {
            self.set(app, |s| {
                if s.phase == Phase::Starting {
                    s.phase = Phase::Running;
                }
            });
        } else if let Some(name) = joined(line) {
            self.set(app, |s| {
                s.players.insert(name.to_owned());
            });
        } else if let Some(name) = left(line) {
            self.set(app, |s| {
                s.players.remove(name);
            });
        }
    }

    fn set(&self, app: &AppHandle, change: impl FnOnce(&mut Status)) {
        let mut status = lock(&self.status);
        change(&mut status);
        let _ = app.emit(
            "server-status",
            Changed {
                server: &self.folder,
                status: &status,
            },
        );
    }
}

/// `[..]: Juyens[/127.0.0.1:58904] logged in with entity id 76 at (..)`, or
/// on a proxy `[..]: [connected player] Juyens (/127.0.0.1:65013) has connected`
fn joined(line: &str) -> Option<&str> {
    if let Some((before, _)) = line.split_once("] logged in with entity id") {
        return name(before.split_once("]: ")?.1.split_once('[')?.0);
    }

    proxied(line, ") has connected")
}

/// `[..]: Juyens lost connection: Disconnected`, or on a proxy
/// `[..]: [connected player] Juyens (/127.0.0.1:65013) has disconnected: ..`
fn left(line: &str) -> Option<&str> {
    if let Some((before, _)) = line.split_once(" lost connection:") {
        return name(before.split_once("]: ")?.1);
    }

    proxied(line, ") has disconnected")
}

fn proxied<'a>(line: &'a str, end: &str) -> Option<&'a str> {
    let (before, _) = line.split_once(end)?;

    name(before.split_once("]: [connected player] ")?.1.split_once(" (")?.0)
}

/// Chat can contain any text, so only a plain player name counts.
fn name(text: &str) -> Option<&str> {
    let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');

    plain.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_come_and_go() {
        assert_eq!(
            joined(
                "[21:17:40] [Server thread/INFO]: Juyens[/127.0.0.1:58904] logged in with entity id 76 at (-10.1, 142.5, 67.3)"
            ),
            Some("Juyens")
        );
        assert_eq!(
            left("[21:18:44] [Server thread/INFO]: Juyens lost connection: Disconnected"),
            Some("Juyens")
        );
        assert_eq!(
            left("[21:18:44] [Server thread/INFO]: <Luis> Juyens lost connection: lol"),
            None
        );
    }

    #[test]
    fn players_come_and_go_through_a_proxy() {
        assert_eq!(
            joined("[07:21:36 INFO]: [connected player] Tester (/127.0.0.1:65013) has connected"),
            Some("Tester")
        );
        assert_eq!(
            left("[07:21:36 INFO]: [connected player] Tester (/127.0.0.1:65013) has disconnected: bye"),
            Some("Tester")
        );
        assert_eq!(
            joined("[07:21:36 INFO]: [server connection] Tester -> lobby has connected"),
            None
        );
    }
}
