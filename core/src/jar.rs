use std::fs::File;
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};

use serde_json::Value;
use zip::ZipArchive;

use crate::error::{At, Code, Error, Result};
use crate::platform::Platform;
use crate::util;

const MANIFEST: &str = "fabric.mod.json";

/// How deep to follow jars inside jars. Real mods stop at two.
const MAX_DEPTH: u8 = 4;

/// What a mod or plugin jar says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jar {
    pub path: PathBuf,
    pub sha512: String,
    pub id: String,
    pub name: String,
    pub version: String,
    /// Ids this jar needs somewhere in the pack.
    pub needs: Vec<String>,
    /// Ids this jar brings, its own and the ones nested in it.
    pub provides: Vec<String>,
}

/// The part of a jar's own description that matters here.
#[derive(Debug, Default)]
struct About {
    id: String,
    name: String,
    version: String,
    needs: Vec<String>,
    provides: Vec<String>,
}

impl Jar {
    pub fn read(path: &Path, platform: Platform) -> Result<Self> {
        let sha512 = util::sha512(path)?;
        let file = File::open(path).at(path)?;
        let name = file_name(path);
        let mut jar = Self {
            path: path.to_path_buf(),
            sha512,
            id: name.clone(),
            name: name.trim_end_matches(".jar").to_owned(),
            version: String::new(),
            needs: Vec::new(),
            provides: Vec::new(),
        };

        // A jar nobody describes is still a file worth showing.
        let Ok(mut zip) = ZipArchive::new(file) else {
            return Ok(jar);
        };
        let Some(about) = describe(&mut zip, platform) else {
            return Ok(jar);
        };

        jar.id = about.id;
        jar.name = if about.name.is_empty() {
            jar.id.clone()
        } else {
            about.name
        };
        jar.version = about.version;
        jar.provides = about.provides;

        // Whatever a jar brings along is not something the pack has to have.
        let provides = jar.provides.clone();
        jar.needs = about
            .needs
            .into_iter()
            .filter(|n| !provides.contains(n) && !platform.built_in().contains(&n.as_str()))
            .collect();

        Ok(jar)
    }
}

/// Each platform describes its jars in its own file.
fn describe<R: Read + Seek>(zip: &mut ZipArchive<R>, platform: Platform) -> Option<About> {
    match platform {
        Platform::Fabric => fabric(zip),
        Platform::Forge | Platform::NeoForge => forge(zip, 0),
        Platform::Velocity => velocity(zip),
        _ => bukkit(zip),
    }
}

fn fabric<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<About> {
    let manifest = manifest(zip)?;
    let mut about = About {
        id: text(&manifest, "id")?,
        name: text(&manifest, "name").unwrap_or_default(),
        version: text(&manifest, "version").unwrap_or_default(),
        needs: keys(&manifest, "depends"),
        provides: Vec::new(),
    };
    collect(zip, &manifest, &mut about.provides, 0);

    Some(about)
}

/// META-INF/neoforge.mods.toml or META-INF/mods.toml, plus what jarjar nests.
fn forge<R: Read + Seek>(zip: &mut ZipArchive<R>, depth: u8) -> Option<About> {
    let raw = entry(zip, "META-INF/neoforge.mods.toml").or_else(|| entry(zip, "META-INF/mods.toml"))?;
    let doc: toml::Table = String::from_utf8(raw).ok()?.parse().ok()?;
    let mods = doc.get("mods")?.as_array()?;
    let first = mods.first()?.as_table()?;
    let get = |t: &toml::Table, k: &str| t.get(k).and_then(toml::Value::as_str).map(str::to_owned);
    let id = get(first, "modId")?;
    let mut version = get(first, "version").unwrap_or_default();

    // Most mods let the build fill the version in through the jar's manifest.
    if version.contains("${") {
        version = entry(zip, "META-INF/MANIFEST.MF")
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|m| {
                m.lines()
                    .find_map(|l| Some(l.strip_prefix("Implementation-Version:")?.trim().to_owned()))
            })
            .unwrap_or_default();
    }

    let mut about = About {
        name: get(first, "displayName").unwrap_or_default(),
        version,
        provides: mods.iter().filter_map(|m| get(m.as_table()?, "modId")).collect(),
        id,
        needs: Vec::new(),
    };

    for (owner, list) in doc
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
    {
        if !about.provides.contains(owner) {
            continue;
        }

        for dep in list.as_array().into_iter().flatten().filter_map(toml::Value::as_table) {
            let required = dep.get("mandatory").and_then(toml::Value::as_bool).unwrap_or(false)
                || get(dep, "type").is_some_and(|t| t.eq_ignore_ascii_case("required"));
            // A mod for the client only is not needed on the server, and the other way round.
            let side = get(dep, "side").unwrap_or_default();

            if required
                && side != "CLIENT"
                && let Some(id) = get(dep, "modId")
            {
                about.needs.push(id);
            }
        }
    }

    if depth < MAX_DEPTH
        && let Some(meta) = entry(zip, "META-INF/jarjar/metadata.json")
        && let Ok(meta) = serde_json::from_slice::<Value>(&meta)
    {
        let paths: Vec<String> = meta
            .get("jars")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|j| text(j, "path"))
            .collect();

        for path in paths {
            let Some(bytes) = entry(zip, &path) else { continue };
            let Ok(mut inner) = ZipArchive::new(Cursor::new(bytes)) else {
                continue;
            };

            if let Some(nested) = forge(&mut inner, depth + 1) {
                about.provides.extend(nested.provides);
            }
        }
    }

    Some(about)
}

/// plugin.yml or paper-plugin.yml. Plugins depend on each other by name.
fn bukkit<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<About> {
    let (raw, paper) = match entry(zip, "paper-plugin.yml") {
        Some(raw) => (raw, true),
        None => (entry(zip, "plugin.yml")?, false),
    };
    let text = String::from_utf8_lossy(&raw).replace('\t', "  ");
    let doc = yaml_rust2::YamlLoader::load_from_str(&text).ok()?.into_iter().next()?;
    let name = doc["name"].as_str()?.to_owned();
    let mut needs: Vec<String> = Vec::new();

    if paper {
        for kind in ["server", "bootstrap"] {
            for (key, dep) in doc["dependencies"][kind].as_hash().into_iter().flatten() {
                let required = dep["required"].as_bool().unwrap_or(true);

                if let (Some(key), true) = (key.as_str(), required) {
                    needs.push(key.to_owned());
                }
            }
        }
    } else {
        needs.extend(
            doc["depend"]
                .as_vec()
                .into_iter()
                .flatten()
                .filter_map(|d| d.as_str().map(str::to_owned)),
        );
    }

    needs.dedup();

    Some(About {
        id: name.clone(),
        version: yaml_text(&doc["version"]),
        provides: vec![name.clone()],
        name,
        needs,
    })
}

fn yaml_text(value: &yaml_rust2::Yaml) -> String {
    match value {
        yaml_rust2::Yaml::String(s) | yaml_rust2::Yaml::Real(s) => s.clone(),
        yaml_rust2::Yaml::Integer(i) => i.to_string(),
        _ => String::new(),
    }
}

/// velocity-plugin.json, which the annotation processor writes.
fn velocity<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<About> {
    let raw = entry(zip, "velocity-plugin.json")?;
    let doc: Value = serde_json::from_slice(&raw).ok()?;
    let id = text(&doc, "id")?;
    let needs = doc
        .get("dependencies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|d| !d.get("optional").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|d| text(d, "id"))
        .collect();

    Some(About {
        name: text(&doc, "name").unwrap_or_default(),
        version: text(&doc, "version").unwrap_or_default(),
        provides: vec![id.clone()],
        id,
        needs,
    })
}

/// The icon a jar ships, as PNG bytes.
pub fn icon(path: &Path) -> Option<Vec<u8>> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let manifest = manifest(&mut zip)?;
    let name = match manifest.get("icon")? {
        Value::String(s) => s.clone(),
        // Sizes map to files; the last one listed is the largest.
        Value::Object(sizes) => sizes.values().next_back()?.as_str()?.to_owned(),
        _ => return None,
    };

    let bytes = entry(&mut zip, name.trim_start_matches("./"))?;

    bytes.starts_with(b"\x89PNG").then_some(bytes)
}

/// Read one text file out of a jar, such as the launcher's properties.
pub fn read_text(path: &Path, name: &str) -> Result<String> {
    let mut zip = ZipArchive::new(File::open(path).at(path)?)
        .map_err(|e| Error::new(Code::Io, format!("{}: {e}", file_name(path))))?;

    entry(&mut zip, name)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| Error::new(Code::Io, format!("{}: no {name}", file_name(path))))
}

fn collect<R: Read + Seek>(zip: &mut ZipArchive<R>, manifest: &Value, out: &mut Vec<String>, depth: u8) {
    out.extend(text(manifest, "id"));

    if let Some(list) = manifest.get("provides").and_then(Value::as_array) {
        out.extend(list.iter().filter_map(Value::as_str).map(str::to_owned));
    }

    if depth >= MAX_DEPTH {
        return;
    }

    let nested: Vec<String> = manifest
        .get("jars")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|j| text(j, "file"))
        .collect();

    for name in nested {
        let Some(bytes) = entry(zip, &name) else { continue };
        let Ok(mut inner) = ZipArchive::new(Cursor::new(bytes)) else {
            continue;
        };

        if let Some(m) = self::manifest(&mut inner) {
            collect(&mut inner, &m, out, depth + 1);
        }
    }
}

fn manifest<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<Value> {
    let bytes = entry(zip, MANIFEST)?;
    let raw = String::from_utf8(bytes).ok()?;

    // Some mods ship raw line breaks inside strings, which Fabric tolerates.
    serde_json::from_str(&raw)
        .or_else(|_| serde_json::from_str(&raw.replace(['\n', '\r', '\t'], " ")))
        .ok()
}

fn entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    let mut file = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;

    Some(bytes)
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn keys(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_object)
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    /// Write a jar holding the given files.
    pub fn zip_file(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());

        for (name, body) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body).unwrap();
        }

        zip.finish().unwrap();
    }

    /// Write a mod that needs the given ids.
    pub fn mod_file(path: &Path, id: &str, version: &str, needs: &[&str]) {
        let depends: serde_json::Map<String, Value> =
            needs.iter().map(|n| ((*n).to_owned(), Value::from("*"))).collect();
        let json = serde_json::json!({"id": id, "name": id.to_uppercase(), "version": version, "depends": depends});
        zip_file(path, &[(MANIFEST, json.to_string().as_bytes())]);
    }

    #[test]
    fn reads_what_a_mod_declares() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jar");
        mod_file(&path, "a", "1.0", &["b", "minecraft", "java"]);

        let jar = Jar::read(&path, Platform::Fabric).unwrap();

        assert_eq!(
            (jar.id.as_str(), jar.name.as_str(), jar.version.as_str()),
            ("a", "A", "1.0")
        );
        assert_eq!(jar.needs, ["b"]);
    }

    #[test]
    fn nested_jars_count_as_provided() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("inner.jar");
        mod_file(&inner, "lib", "1.0", &[]);
        let bytes = std::fs::read(&inner).unwrap();
        let path = dir.path().join("a.jar");
        let json = br#"{"id":"a","version":"1","depends":{"lib":"*","other":"*"},"jars":[{"file":"META-INF/jars/inner.jar"}]}"#;
        zip_file(&path, &[(MANIFEST, json), ("META-INF/jars/inner.jar", &bytes)]);

        let jar = Jar::read(&path, Platform::Fabric).unwrap();

        assert_eq!(jar.needs, ["other"]);
        assert!(jar.provides.contains(&"lib".to_owned()));
    }

    #[test]
    fn forge_mods_read_their_toml_and_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jar");
        let toml = br#"modLoader="javafml"
[[mods]]
modId="create"
version="${file.jarVersion}"
displayName="Create"
[[dependencies.create]]
modId="neoforge"
type="required"
[[dependencies.create]]
modId="flywheel"
type="required"
[[dependencies.create]]
modId="jei"
type="optional"
[[dependencies.create]]
modId="sodium"
mandatory=true
side="CLIENT"
"#;
        zip_file(
            &path,
            &[
                ("META-INF/neoforge.mods.toml", toml),
                (
                    "META-INF/MANIFEST.MF",
                    b"Implementation-Version: 6.0.4
",
                ),
            ],
        );

        let jar = Jar::read(&path, Platform::NeoForge).unwrap();

        assert_eq!(
            (jar.id.as_str(), jar.name.as_str(), jar.version.as_str()),
            ("create", "Create", "6.0.4")
        );
        assert_eq!(jar.needs, ["flywheel"]);
    }

    #[test]
    fn plugins_depend_on_each_other_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let bukkit = dir.path().join("a.jar");
        zip_file(
            &bukkit,
            &[(
                "plugin.yml",
                b"name: EssentialsChat
version: 2.21.0
main: x.Y
depend: [Essentials]
softdepend:
  - Vault
",
            )],
        );
        let paper = dir.path().join("b.jar");
        zip_file(
            &paper,
            &[(
                "paper-plugin.yml",
                b"name: Thing
version: 1.0
dependencies:
  server:
    LuckPerms:
      load: BEFORE
    Vault:
      required: false
",
            )],
        );
        let velocity = dir.path().join("c.jar");
        zip_file(
            &velocity,
            &[("velocity-plugin.json", br#"{"id":"maintenance","name":"Maintenance","version":"4.3.0","dependencies":[{"id":"luckperms","optional":true},{"id":"protocolize","optional":false}]}"#)],
        );

        let a = Jar::read(&bukkit, Platform::Paper).unwrap();
        let b = Jar::read(&paper, Platform::Paper).unwrap();
        let c = Jar::read(&velocity, Platform::Velocity).unwrap();

        assert_eq!(
            (a.id.as_str(), a.version.as_str(), a.needs.as_slice()),
            ("EssentialsChat", "2.21.0", ["Essentials".to_owned()].as_slice())
        );
        assert_eq!(
            (b.version.as_str(), b.needs.as_slice()),
            ("1.0", ["LuckPerms".to_owned()].as_slice())
        );
        assert_eq!(
            (c.id.as_str(), c.needs.as_slice()),
            ("maintenance", ["protocolize".to_owned()].as_slice())
        );
    }

    #[test]
    fn a_file_that_is_not_a_mod_is_still_listed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("readme.jar");
        std::fs::write(&path, b"not a zip").unwrap();

        assert_eq!(Jar::read(&path, Platform::Fabric).unwrap().id, "readme.jar");
    }

    #[test]
    fn raw_line_breaks_in_the_manifest_are_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jar");
        zip_file(
            &path,
            &[(
                MANIFEST,
                b"{\"id\":\"a\",\"version\":\"1\",\"description\":\"two\nlines\"}",
            )],
        );

        assert_eq!(Jar::read(&path, Platform::Fabric).unwrap().id, "a");
    }
}
