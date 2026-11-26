//! Turn what the user asked for into file operations, without touching files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::{self, ConfigRef, Edit};
use crate::error::{Code, Error, Result};
use crate::modrinth::{FROM_HANGAR, Known, Modrinth, Target, Version};
use crate::pack::{Mod, Pack, Root, Roots, Side, jar_path};
use crate::sources::{self, Record, Sources};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// Move to a published version wherever the mod is installed.
    Update {
        id: String,
        version: String,
    },
    /// Keep the jar of one folder in both.
    Match {
        id: String,
        keep: Root,
    },
    Add {
        project: String,
        side: Side,
    },
    Remove {
        id: String,
    },
    Side {
        id: String,
        side: Side,
    },
    Config {
        at: ConfigRef,
        edit: Edit,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Put {
        root: Root,
        rel: String,
        source: PathBuf,
        /// Where it came from, when only a record can tell later.
        origin: Option<Record>,
    },
    Delete {
        root: Root,
        rel: String,
    },
    Write {
        root: Root,
        rel: String,
        bytes: Vec<u8>,
    },
}

impl Op {
    pub fn root(&self) -> Root {
        match self {
            Op::Put { root, .. } | Op::Delete { root, .. } | Op::Write { root, .. } => *root,
        }
    }

    pub fn rel(&self) -> &str {
        match self {
            Op::Put { rel, .. } | Op::Delete { rel, .. } | Op::Write { rel, .. } => rel,
        }
    }
}

pub struct Planner<'a> {
    pub roots: &'a Roots,
    pub pack: &'a Pack,
    pub known: &'a Known,
    pub modrinth: &'a Modrinth,
    pub beta: bool,
}

impl Planner<'_> {
    pub fn plan(&self, changes: &[Change]) -> Result<Vec<Op>> {
        let mut ops = Vec::new();
        let mut present = self.known.projects(&self.pack.mods);

        // What is added or removed decides which dependencies are still needed.
        for change in changes {
            if let Change::Remove { id } = change {
                present.retain(|_, m| m != id);
            }
        }

        for change in changes {
            match change {
                Change::Update { id, version } => {
                    let m = self.pack.get(id)?;
                    let v = self.modrinth.version(version)?;

                    self.replace(m, &v, &mut ops)?;
                    self.dependencies(&v, m.side, &mut present, &mut ops)?;
                }
                Change::Match { id, keep } => self.keep(self.pack.get(id)?, *keep, &mut ops)?,
                Change::Add { project, side } => self.add(project, None, *side, &mut present, &mut ops)?,
                Change::Remove { id } => {
                    let m = self.pack.get(id)?;

                    for root in [Root::Server, Root::Instance] {
                        delete(self.roots, m, root, &mut ops);
                    }
                }
                Change::Side { id, side } => self.relocate(self.pack.get(id)?, *side, &mut ops)?,
                Change::Config { at, edit } => ops.push(Op::Write {
                    root: at.root,
                    rel: format!("{}/{}", self.roots.config(at.root), at.file),
                    bytes: config::edited(self.roots, at, edit)?,
                }),
            }
        }

        let mut ops = settle(ops)?;
        self.record(&mut ops);

        Ok(ops)
    }

    /// Keep the record of Hangar jars in step with the jars themselves.
    fn record(&self, ops: &mut Vec<Op>) {
        let before = Sources::load(&self.roots.server);
        let mut after = before.clone();

        for op in ops.iter().filter(|o| o.root() == Root::Server) {
            let file = op.rel().rsplit('/').next().unwrap_or_default().to_owned();

            match op {
                Op::Delete { .. } => {
                    after.0.remove(&file);
                }
                Op::Put { origin: Some(r), .. } => {
                    after.0.insert(file, r.clone());
                }
                _ => {}
            }
        }

        if after != before {
            ops.push(Op::Write {
                root: Root::Server,
                rel: sources::FILE.to_owned(),
                bytes: after.bytes(),
            });
        }
    }

    fn replace(&self, m: &Mod, v: &Version, ops: &mut Vec<Op>) -> Result<()> {
        let source = self.modrinth.download(v)?;

        for root in [Root::Server, Root::Instance] {
            if m.placed(root).is_some() {
                delete(self.roots, m, root, ops);
                put(self.roots, root, &source, Some(v), ops);
            }
        }

        Ok(())
    }

    fn keep(&self, m: &Mod, keep: Root, ops: &mut Vec<Op>) -> Result<()> {
        let placed = m.placed(keep).ok_or_else(|| Error::new(Code::Stale, &m.id))?;
        let source = jar_path(self.roots, keep, placed)?;
        let other = match keep {
            Root::Server => Root::Instance,
            Root::Instance => Root::Server,
        };

        delete(self.roots, m, other, ops);
        put(self.roots, other, &source, None, ops);

        Ok(())
    }

    fn relocate(&self, m: &Mod, side: Side, ops: &mut Vec<Op>) -> Result<()> {
        let (from, placed) = m.any().ok_or_else(|| Error::new(Code::Stale, &m.id))?;
        let source = jar_path(self.roots, from, placed)?;

        for root in [Root::Server, Root::Instance] {
            match (side.has(root), m.placed(root).is_some()) {
                (true, false) => put(self.roots, root, &source, None, ops),
                (false, true) => delete(self.roots, m, root, ops),
                _ => {}
            }
        }

        Ok(())
    }

    fn add(
        &self,
        project: &str,
        version: Option<&str>,
        side: Side,
        present: &mut BTreeMap<String, String>,
        ops: &mut Vec<Op>,
    ) -> Result<()> {
        let v = match version {
            Some(id) => self.modrinth.version(id)?,
            None => self.modrinth.pick(project, &Target::of(&self.pack.info), self.beta)?,
        };

        if present.contains_key(&v.project_id) {
            return Ok(());
        }

        present.insert(v.project_id.clone(), v.project_id.clone());
        let source = self.modrinth.download(&v)?;

        for root in [Root::Server, Root::Instance] {
            if side.has(root) && (root == Root::Server || self.roots.instance.is_some()) {
                put(self.roots, root, &source, Some(&v), ops);
            }
        }

        self.dependencies(&v, side, present, ops)
    }

    /// Bring what a version needs, in the folders its dependent lives in.
    fn dependencies(
        &self,
        v: &Version,
        side: Side,
        present: &mut BTreeMap<String, String>,
        ops: &mut Vec<Op>,
    ) -> Result<()> {
        for d in v.required() {
            let (project, version) = match (&d.project_id, &d.version_id) {
                (Some(p), _) if present.contains_key(p) => {
                    self.spread(&present[p], side, ops)?;
                    continue;
                }
                (Some(p), version) => (p.clone(), version.clone()),
                (None, Some(version)) => (self.modrinth.version(version)?.project_id, Some(version.clone())),
                (None, None) => continue,
            };

            self.add(&project, version.as_deref(), side, present, ops)?;
        }

        Ok(())
    }

    /// An installed library may be missing from the folder that now needs it.
    fn spread(&self, id: &str, side: Side, ops: &mut Vec<Op>) -> Result<()> {
        let Some(m) = self.pack.mods.iter().find(|m| m.id == id) else {
            return Ok(());
        };

        for root in [Root::Server, Root::Instance] {
            if side.has(root)
                && m.placed(root).is_none()
                && self.roots.path(root).is_ok()
                && let Some((from, placed)) = m.any()
            {
                put(self.roots, root, &jar_path(self.roots, from, placed)?, None, ops);
            }
        }

        Ok(())
    }
}

fn delete(roots: &Roots, m: &Mod, root: Root, ops: &mut Vec<Op>) {
    if let Some(p) = m.placed(root) {
        ops.push(Op::Delete {
            root,
            rel: format!("{}/{}", roots.content(root), p.file),
        });
    }
}

fn put(roots: &Roots, root: Root, source: &std::path::Path, from: Option<&Version>, ops: &mut Vec<Op>) {
    let origin = from.filter(|v| v.project_id.starts_with(FROM_HANGAR)).map(|v| Record {
        project: v.project_id.clone(),
        version: v.version_number.clone(),
    });

    ops.push(Op::Put {
        root,
        rel: format!("{}/{}", roots.content(root), crate::jar::file_name(source)),
        source: source.to_path_buf(),
        origin,
    });
}

/// Drop repeats and refuse plans that fight over one file.
fn settle(ops: Vec<Op>) -> Result<Vec<Op>> {
    let mut out: Vec<Op> = Vec::new();
    let mut written: BTreeSet<(Root, String)> = BTreeSet::new();

    for op in ops {
        if out.contains(&op) {
            continue;
        }

        let makes = !matches!(op, Op::Delete { .. });

        if makes && !written.insert((op.root(), op.rel().to_lowercase())) {
            return Err(Error::new(Code::Stale, op.rel()));
        }

        out.push(op);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::{Value, json};

    use super::*;
    use crate::modrinth::tests::{Fake, version};
    use crate::pack::tests::{folders, put as place};

    struct Case {
        dir: tempfile::TempDir,
        roots: Roots,
        fake: Fake,
        known: Known,
    }

    impl Case {
        fn new() -> Self {
            let (dir, roots) = folders();
            Self {
                dir,
                roots,
                fake: Fake::default(),
                known: Known::default(),
            }
        }

        fn publish(&mut self, id: &str, project: &str, needs: &[&str]) {
            let v = version(id, project, "2", "2026", id.as_bytes(), needs);
            self.fake
                .files
                .insert(format!("https://cdn.modrinth.com/{id}.jar"), id.as_bytes().to_vec());
            self.fake.answers.insert(format!("/version/{id}"), v.clone());
            self.fake
                .answers
                .insert(format!("/project/{project}/version"), Value::Array(vec![v]));
        }

        fn run(self, changes: &[Change]) -> Result<Vec<String>> {
            let pack = Pack::load(&self.roots).unwrap();
            let modrinth = Modrinth::with(Box::new(self.fake), self.dir.path().join("cache"));
            let planner = Planner {
                roots: &self.roots,
                pack: &pack,
                known: &self.known,
                modrinth: &modrinth,
                beta: false,
            };

            Ok(planner
                .plan(changes)?
                .iter()
                .map(|op| {
                    let sign = match op {
                        Op::Put { .. } => '+',
                        Op::Delete { .. } => '-',
                        Op::Write { .. } => '~',
                    };
                    format!("{sign}{:?} {}", op.root(), op.rel())
                })
                .collect())
        }
    }

    #[test]
    fn an_update_reaches_every_folder_that_has_the_mod() {
        let mut case = Case::new();
        place(&case.roots, Root::Server, "a", "1", &[]);
        place(&case.roots, Root::Instance, "a", "1", &[]);
        case.publish("v2", "a", &[]);

        let ops = case
            .run(&[Change::Update {
                id: "a".into(),
                version: "v2".into(),
            }])
            .unwrap();

        assert_eq!(
            ops,
            [
                "-Server mods/a-1.jar",
                "+Server mods/a-2.jar",
                "-Instance mods/a-1.jar",
                "+Instance mods/a-2.jar"
            ]
        );
    }

    #[test]
    fn adding_brings_what_it_needs_once() {
        let mut case = Case::new();
        case.publish("a2", "a", &["lib", "lib2"]);
        case.publish("l2", "lib", &["lib2"]);
        case.publish("m2", "lib2", &[]);

        let ops = case
            .run(&[Change::Add {
                project: "a".into(),
                side: Side::Server,
            }])
            .unwrap();

        assert_eq!(
            ops,
            [
                "+Server mods/a-2.jar",
                "+Server mods/lib-2.jar",
                "+Server mods/lib2-2.jar"
            ]
        );
    }

    #[test]
    fn a_library_present_on_one_side_is_copied_to_the_other() {
        let mut case = Case::new();
        place(&case.roots, Root::Server, "lib", "1", &[]);
        let pack = Pack::load(&case.roots).unwrap();
        let sha = pack.get("lib").unwrap().server.as_ref().unwrap().sha512.clone();
        let v = serde_json::from_value(version("l1", "libp", "1", "2025", b"x", &[])).unwrap();
        case.known.by_hash = HashMap::from([(sha, v)]);
        case.publish("a2", "a", &["libp"]);

        let ops = case
            .run(&[Change::Add {
                project: "a".into(),
                side: Side::Both,
            }])
            .unwrap();

        assert_eq!(
            ops,
            [
                "+Server mods/a-2.jar",
                "+Instance mods/a-2.jar",
                "+Instance mods/lib-1.jar"
            ]
        );
    }

    #[test]
    fn matching_copies_the_chosen_side() {
        let case = Case::new();
        place(&case.roots, Root::Server, "a", "1", &[]);
        place(&case.roots, Root::Instance, "a", "2", &[]);

        let ops = case
            .run(&[Change::Match {
                id: "a".into(),
                keep: Root::Instance,
            }])
            .unwrap();

        assert_eq!(ops, ["-Server mods/a-1.jar", "+Server mods/a-2.jar"]);
    }

    #[test]
    fn moving_sides_copies_and_deletes() {
        let case = Case::new();
        place(&case.roots, Root::Server, "a", "1", &[]);

        let ops = case
            .run(&[Change::Side {
                id: "a".into(),
                side: Side::Client,
            }])
            .unwrap();

        assert_eq!(ops, ["-Server mods/a-1.jar", "+Instance mods/a-1.jar"]);
    }

    #[test]
    fn a_mod_that_is_gone_is_reported() {
        let case = Case::new();

        assert_eq!(
            case.run(&[Change::Remove { id: "x".into() }]).unwrap_err().code,
            Code::Stale
        );
    }

    #[test]
    fn changes_arrive_from_the_window_as_json() {
        let change: Change = serde_json::from_value(json!({
            "kind": "config",
            "at": {"root": "server", "file": "a.json"},
            "edit": {"kind": "fields", "values": [{"section": "", "key": "k", "value": true}]},
        }))
        .unwrap();

        assert!(matches!(change, Change::Config { .. }));
    }
}
