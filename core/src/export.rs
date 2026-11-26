//! Write a .mrpack with what players need in their instance.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use serde_json::json;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::error::{At, Code, Error, Result};
use crate::modrinth::Known;
use crate::pack::{Pack, Root, Roots, jar_path};

/// Returns how many mods went in.
pub fn mrpack(roots: &Roots, pack: &Pack, known: &Known, to: &Path) -> Result<usize> {
    let mut files = Vec::new();
    let mut bundled = Vec::new();

    for m in &pack.mods {
        let Some(placed) = &m.instance else { continue };
        let remote = known
            .by_hash
            .get(&placed.sha512)
            .and_then(|v| v.files.iter().find(|f| f.hashes.sha512 == placed.sha512));

        match remote {
            Some(f) => files.push(json!({
                "path": format!("mods/{}", placed.file),
                "hashes": {"sha1": f.hashes.sha1, "sha512": f.hashes.sha512},
                "env": {
                    "client": "required",
                    "server": if m.server.is_some() { "required" } else { "unsupported" },
                },
                "downloads": [f.url],
                "fileSize": f.size,
            })),
            // Not published on Modrinth, so the jar itself has to travel.
            None => bundled.push(placed),
        }
    }

    let count = files.len() + bundled.len();
    let index = json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": "1.0.0",
        "name": pack.info.name,
        "files": files,
        "dependencies": {"minecraft": pack.info.minecraft, "fabric-loader": pack.info.loader},
    });

    let broken = |e: zip::result::ZipError| Error::new(Code::Io, e.to_string());
    let part = to.with_extension("mrpack-part");
    let mut zip = ZipWriter::new(File::create(&part).at(&part)?);
    let options = SimpleFileOptions::default();

    zip.start_file("modrinth.index.json", options).map_err(broken)?;
    zip.write_all(index.to_string().as_bytes()).at(&part)?;

    for placed in bundled {
        let path = jar_path(roots, Root::Instance, placed)?;
        zip.start_file(format!("overrides/mods/{}", placed.file), options)
            .map_err(broken)?;
        zip.write_all(&fs::read(&path).at(&path)?).at(&part)?;
    }

    zip.finish().map_err(broken)?;
    fs::rename(&part, to).at(to)?;

    Ok(count)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::jar;
    use crate::modrinth::tests::version;
    use crate::pack::tests::{folders, put};

    #[test]
    fn published_mods_are_links_and_the_rest_travel() {
        let (dir, roots) = folders();
        put(&roots, Root::Server, "pub", "1", &[]);
        put(&roots, Root::Instance, "pub", "1", &[]);
        put(&roots, Root::Instance, "own", "1", &[]);
        put(&roots, Root::Server, "srv", "1", &[]);
        let pack = Pack::load(&roots).unwrap();
        let placed = pack.get("pub").unwrap().instance.clone().unwrap();
        let body = fs::read(jar_path(&roots, Root::Instance, &placed).unwrap()).unwrap();
        let v = serde_json::from_value(version("v", "pub", "1", "2026", &body, &[])).unwrap();
        let known = Known {
            by_hash: HashMap::from([(placed.sha512, v)]),
        };
        let to = dir.path().join("pack.mrpack");

        assert_eq!(mrpack(&roots, &pack, &known, &to).unwrap(), 2);

        let index = jar::read_text(&to, "modrinth.index.json").unwrap();
        assert!(index.contains("cdn.modrinth.com/v.jar"));
        assert!(!index.contains("srv"));
        assert!(
            jar::read_text(&to, "overrides/mods/own-1.jar").is_err(),
            "a jar is not text"
        );
        let zip = zip::ZipArchive::new(File::open(&to).unwrap()).unwrap();
        assert!(zip.file_names().any(|n| n == "overrides/mods/own-1.jar"));
    }
}
