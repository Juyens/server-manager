//! Apply a plan so that it either happens whole or not at all, and can be
//! taken back afterwards.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{At, Code, Error, Result};
use crate::pack::Roots;
use crate::plan::Op;
use crate::util;

#[derive(Debug)]
enum Step {
    /// A file that was here moved to the backup.
    Moved { path: PathBuf, backup: PathBuf },
    /// A file that was not here appeared.
    Made { path: PathBuf },
}

/// What it takes to put everything back.
#[derive(Debug)]
pub struct Undo {
    steps: Vec<Step>,
    backup: PathBuf,
}

/// Run the plan. The backup folder must be new or empty.
pub fn apply(roots: &Roots, ops: &[Op], backup: &Path) -> Result<Undo> {
    let mut undo = Undo {
        steps: Vec::new(),
        backup: backup.to_path_buf(),
    };

    match run(roots, ops, &mut undo) {
        Ok(()) => Ok(undo),
        Err(e) => {
            undo.revert()?;
            Err(e)
        }
    }
}

fn run(roots: &Roots, ops: &[Op], undo: &mut Undo) -> Result<()> {
    // Read every source first: a jar being copied between folders may be one
    // of the files about to move away.
    let mut new = Vec::new();

    for op in ops {
        match op {
            Op::Put { source, .. } => new.push(Some(fs::read(source).at(source)?)),
            Op::Write { bytes, .. } => new.push(Some(bytes.clone())),
            Op::Delete { .. } => new.push(None),
        }
    }

    // Then move everything that goes away, which is where a running server or
    // game shows up as a locked file.
    for op in ops {
        let path = target(roots, op)?;

        if path.exists() {
            let backup = undo.backup.join(undo.steps.len().to_string());
            relocate(&path, &backup)?;
            undo.steps.push(Step::Moved { path, backup });
        }
    }

    for (op, bytes) in ops.iter().zip(new) {
        if let Some(bytes) = bytes {
            let path = target(roots, op)?;
            undo.steps.push(Step::Made { path: path.clone() });
            util::write_fresh(&path, &bytes)?;
        }
    }

    Ok(())
}

impl Undo {
    /// Put everything back, newest step first.
    pub fn revert(self) -> Result<()> {
        let mut first = None;

        for step in self.steps.into_iter().rev() {
            let done = match &step {
                Step::Made { path } => match fs::remove_file(path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::io(path, &e)),
                    _ => Ok(()),
                },
                Step::Moved { path, backup } => relocate(backup, path),
            };

            // Keep going: one stubborn file should not strand the others.
            if let Err(e) = done {
                first.get_or_insert(e);
            }
        }

        match first {
            Some(e) => Err(e),
            None => {
                let _ = fs::remove_dir_all(&self.backup);
                Ok(())
            }
        }
    }
}

fn target(roots: &Roots, op: &Op) -> Result<PathBuf> {
    let safe = op
        .rel()
        .split('/')
        .all(|part| !matches!(part, "" | "." | "..") && !part.contains([':', '\\']));

    if !safe {
        return Err(Error::new(Code::BadDownload, op.rel()));
    }

    Ok(roots.path(op.root())?.join(op.rel()))
}

/// Move a file, across drives if it has to.
fn relocate(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).at(parent)?;
    }

    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            fs::copy(from, to).at(from)?;
            fs::remove_file(from).at(from).inspect_err(|_| {
                let _ = fs::remove_file(to);
            })
        }
        Err(e) => Err(Error::io(from, &e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Root;
    use crate::pack::tests::folders;

    fn put(rel: &str, source: &Path) -> Op {
        Op::Put {
            root: Root::Server,
            rel: rel.into(),
            source: source.into(),
            origin: None,
        }
    }

    fn delete(rel: &str) -> Op {
        Op::Delete {
            root: Root::Server,
            rel: rel.into(),
        }
    }

    fn files(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn applies_and_takes_back() {
        let (dir, roots) = folders();
        let mods = roots.server.join("mods");
        fs::write(mods.join("a-1.jar"), "old").unwrap();
        fs::write(dir.path().join("a-2.jar"), "new").unwrap();
        let backup = dir.path().join("backup");

        let undo = apply(
            &roots,
            &[
                delete("mods/a-1.jar"),
                put("mods/a-2.jar", &dir.path().join("a-2.jar")),
                Op::Write {
                    root: Root::Server,
                    rel: "config/a.json".into(),
                    bytes: b"{}".to_vec(),
                },
            ],
            &backup,
        )
        .unwrap();

        assert_eq!(files(&mods), ["a-2.jar"]);

        undo.revert().unwrap();

        assert_eq!(files(&mods), ["a-1.jar"]);
        assert_eq!(fs::read_to_string(mods.join("a-1.jar")).unwrap(), "old");
        assert!(!roots.server.join("config/a.json").exists());
        assert!(!backup.exists());
    }

    #[test]
    fn a_failure_halfway_leaves_everything_as_it_was() {
        let (dir, roots) = folders();
        let mods = roots.server.join("mods");
        fs::write(mods.join("a.jar"), "old").unwrap();
        // A folder where a file has to go makes the second half fail.
        fs::create_dir_all(mods.join("b.jar.smm/x")).unwrap();
        fs::write(dir.path().join("b.jar"), "new").unwrap();
        fs::create_dir_all(mods.join("b.smm-part")).unwrap();

        let e = apply(
            &roots,
            &[delete("mods/a.jar"), put("mods/b.jar", &dir.path().join("b.jar"))],
            &dir.path().join("backup"),
        );

        assert!(e.is_err());
        assert_eq!(fs::read_to_string(mods.join("a.jar")).unwrap(), "old");
        assert!(!mods.join("b.jar").exists());
    }

    #[test]
    fn swapping_jars_between_folders_reads_them_first() {
        let (dir, roots) = folders();
        let mods = roots.server.join("mods");
        fs::write(mods.join("a.jar"), "old").unwrap();

        apply(
            &roots,
            &[
                delete("mods/a.jar"),
                Op::Put {
                    root: Root::Instance,
                    rel: "mods/a.jar".into(),
                    source: mods.join("a.jar"),
                    origin: None,
                },
            ],
            &dir.path().join("backup"),
        )
        .unwrap();

        let moved = roots.instance.unwrap().join("mods/a.jar");
        assert_eq!(fs::read_to_string(moved).unwrap(), "old");
        assert!(!mods.join("a.jar").exists());
    }

    #[test]
    fn nothing_lands_outside_the_folders() {
        let (dir, roots) = folders();
        fs::write(dir.path().join("x.jar"), "x").unwrap();

        let e = apply(
            &roots,
            &[put("mods/../../x2.jar", &dir.path().join("x.jar"))],
            &dir.path().join("backup"),
        );

        assert!(e.is_err());
        assert!(!dir.path().join("x2.jar").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_jar_is_reported_as_in_use() {
        use std::os::windows::fs::OpenOptionsExt;

        let (dir, roots) = folders();
        let jar = roots.server.join("mods/a.jar");
        fs::write(&jar, "old").unwrap();
        let _held = fs::OpenOptions::new().read(true).share_mode(1).open(&jar).unwrap();

        let e = apply(&roots, &[delete("mods/a.jar")], &dir.path().join("backup")).unwrap_err();

        assert_eq!(e.code, Code::FileInUse);
        assert!(jar.exists());
    }
}
