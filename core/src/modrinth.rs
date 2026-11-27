use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{At, Code, Error, Result};
use crate::pack::Side;
use crate::util;

const API: &str = "https://api.modrinth.com/v2";
const CDN: &str = "https://cdn.modrinth.com/";
const AGENT: &str = concat!("all-shall-align/", env!("CARGO_PKG_VERSION"));
const HANGAR: &str = "https://hangar.papermc.io/api/v1";
const HANGAR_CDN: &str = "https://hangarcdn.papermc.io/";
/// Ids of projects from Hangar start with this; Modrinth ids never do.
pub const FROM_HANGAR: &str = "hangar:";

/// What a server can run: its loaders, game version, and Hangar platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub loaders: &'static [&'static str],
    /// Empty for a proxy, which takes plugins for any game version.
    pub minecraft: String,
    pub hangar: Option<&'static str>,
}

impl Target {
    pub fn of(info: &crate::pack::ServerInfo) -> Self {
        Self {
            loaders: info.platform.modrinth(),
            minecraft: info.minecraft.clone(),
            hangar: info.platform.hangar(),
        }
    }

    fn versions(&self) -> Vec<&str> {
        if self.minecraft.is_empty() {
            Vec::new()
        } else {
            vec![self.minecraft.as_str()]
        }
    }
}
const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_JAR: u64 = 512 * 1024 * 1024;

/// How to reach Modrinth. Tests answer from memory.
pub trait Fetch: Send + Sync {
    fn json(&self, url: &str, body: Option<&Value>) -> Result<Value>;
    fn bytes(&self, url: &str) -> Result<Vec<u8>>;
}

pub struct Http(ureq::Agent);

impl Default for Http {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .user_agent(AGENT)
            .build();

        Self(config.into())
    }
}

impl Fetch for Http {
    fn json(&self, url: &str, body: Option<&Value>) -> Result<Value> {
        let response = match body {
            Some(body) => self.0.post(url).send_json(body),
            None => self.0.get(url).call(),
        };

        response
            .map_err(reach)?
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_json()
            .map_err(|e| Error::new(Code::Modrinth, e.to_string()))
    }

    fn bytes(&self, url: &str) -> Result<Vec<u8>> {
        self.0
            .get(url)
            .call()
            .map_err(reach)?
            .body_mut()
            .with_config()
            .limit(MAX_JAR)
            .read_to_vec()
            .map_err(|e| Error::new(Code::Offline, e.to_string()))
    }
}

fn reach(e: ureq::Error) -> Error {
    match e {
        ureq::Error::StatusCode(404) => Error::new(Code::NoCompatibleVersion, ""),
        ureq::Error::StatusCode(code) => Error::new(Code::Modrinth, code.to_string()),
        other => Error::new(Code::Offline, other.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    pub version_number: String,
    pub version_type: String,
    pub date_published: String,
    #[serde(default)]
    pub environment: Option<String>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    pub files: Vec<RemoteFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Dependency {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub dependency_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RemoteFile {
    pub filename: String,
    pub url: String,
    pub size: u64,
    #[serde(default)]
    pub primary: bool,
    pub hashes: Hashes,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Hashes {
    #[serde(default)]
    pub sha1: String,
    #[serde(default)]
    pub sha512: String,
    /// Hangar publishes this one instead.
    #[serde(default)]
    pub sha256: String,
}

impl Hashes {
    fn key(&self) -> &str {
        let hash = if self.sha512.is_empty() {
            &self.sha256
        } else {
            &self.sha512
        };

        &hash[..16.min(hash.len())]
    }

    fn matches(&self, path: &Path) -> Result<bool> {
        if !self.sha512.is_empty() {
            return Ok(util::sha512(path)? == self.sha512);
        }

        if !self.sha256.is_empty() {
            return Ok(util::sha256(path)? == self.sha256);
        }

        // A file with no hash to check against cannot be trusted.
        Ok(false)
    }
}

impl Version {
    pub fn file(&self) -> Result<&RemoteFile> {
        self.files
            .iter()
            .find(|f| f.primary)
            .or_else(|| self.files.first())
            .ok_or_else(|| Error::new(Code::NoCompatibleVersion, &self.version_number))
    }

    pub fn side(&self) -> Side {
        side_of(self.environment.as_deref())
    }

    pub fn required(&self) -> impl Iterator<Item = &Dependency> {
        self.dependencies.iter().filter(|d| d.dependency_type == "required")
    }
}

/// Where a mod goes, from the environment its authors declared.
fn side_of(environment: Option<&str>) -> Side {
    match environment {
        Some("client_only" | "client_only_server_optional" | "singleplayer_only") => Side::Client,
        Some("server_only" | "server_only_client_optional" | "dedicated_server_only") => Side::Server,
        _ => Side::Both,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub project: String,
    pub title: String,
    pub icon: Option<String>,
    pub side: Side,
}

pub struct Modrinth {
    fetch: Box<dyn Fetch>,
    cache: PathBuf,
}

impl Modrinth {
    pub fn new(cache: PathBuf) -> Self {
        Self::with(Box::new(Http::default()), cache)
    }

    /// The same connection, for other services the app talks to.
    pub fn fetch(&self) -> &dyn Fetch {
        self.fetch.as_ref()
    }

    pub fn with(fetch: Box<dyn Fetch>, cache: PathBuf) -> Self {
        Self { fetch, cache }
    }

    /// The published version behind each known hash.
    pub fn identify(&self, hashes: &[String]) -> Result<HashMap<String, Version>> {
        if hashes.is_empty() {
            return Ok(HashMap::new());
        }

        self.post("/version_files", &json!({"hashes": hashes, "algorithm": "sha512"}))
    }

    /// The newest version for each hash, only where it is newer than `known`.
    pub fn updates(
        &self,
        known: &HashMap<String, Version>,
        target: &Target,
        beta: bool,
    ) -> Result<HashMap<String, Version>> {
        if known.is_empty() {
            return Ok(HashMap::new());
        }

        let hashes: Vec<&String> = known.keys().collect();
        let types: &[&str] = if beta {
            &["release", "beta", "alpha"]
        } else {
            &["release"]
        };
        let mut latest: HashMap<String, Version> = self.post(
            "/version_files/update",
            &json!({
                "hashes": hashes,
                "algorithm": "sha512",
                "loaders": target.loaders,
                "game_versions": target.versions(),
                "version_types": types,
            }),
        )?;

        // Asking for releases answers with one older than an installed beta.
        // Dates share one format, so they compare as text.
        latest.retain(|hash, v| {
            known
                .get(hash)
                .is_some_and(|now| v.id != now.id && v.date_published > now.date_published)
        });

        Ok(latest)
    }

    /// Search Modrinth, and Hangar too for plugins. Modrinth answers first.
    pub fn search(&self, text: &str, target: &Target) -> Result<Vec<Hit>> {
        let modrinth = self.search_modrinth(text, target)?;
        let hangar = match target.hangar {
            Some(platform) => self.search_hangar(text, target, platform).unwrap_or_default(),
            None => Vec::new(),
        };

        Ok(interleave(modrinth, hangar))
    }

    fn search_modrinth(&self, text: &str, target: &Target) -> Result<Vec<Hit>> {
        let supports = |p: &Value| {
            list(p, "loaders").any(|l| target.loaders.contains(&l))
                && (target.minecraft.is_empty() || list(p, "game_versions").any(|v| v == target.minecraft))
        };

        if let Some(slug) = slug_of(text) {
            let p = self.get(&format!("/project/{slug}"))?;

            return Ok(hit(&p, "id").filter(|_| supports(&p)).into_iter().collect());
        }

        let loaders: Vec<String> = target.loaders.iter().map(|l| format!("categories:{l}")).collect();
        let mut facets = vec![json!(loaders)];

        if !target.minecraft.is_empty() {
            facets.push(json!([format!("versions:{}", target.minecraft)]));
        }

        let found = self.get(&format!(
            "/search?limit=20&query={}&facets={}",
            encode(text.trim()),
            encode(&Value::from(facets).to_string())
        ))?;

        Ok(found
            .get("hits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|h| hit(h, "project_id"))
            .collect())
    }

    fn search_hangar(&self, text: &str, target: &Target, platform: &str) -> Result<Vec<Hit>> {
        let mut url = format!(
            "{HANGAR}/projects?limit=10&platform={platform}&q={}",
            encode(text.trim())
        );

        if !target.minecraft.is_empty() {
            url.push_str(&format!("&version={}", encode(&target.minecraft)));
        }

        let found = self.fetch.json(&url, None)?;

        Ok(found
            .get("result")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| {
                Some(Hit {
                    project: format!("{FROM_HANGAR}{}", p.get("namespace")?.get("slug")?.as_str()?),
                    title: string(p, "name")?,
                    icon: string(p, "avatarUrl").filter(|u| u.starts_with(HANGAR_CDN)),
                    side: Side::Server,
                })
            })
            .collect())
    }

    /// The version to install of a project: the newest release, or the newest
    /// beta when there is none, and an alpha only as a last resort.
    pub fn pick(&self, project: &str, target: &Target, beta: bool) -> Result<Version> {
        let versions = match project.strip_prefix(FROM_HANGAR) {
            Some(slug) => self.hangar_versions(slug, target)?,
            None => {
                let mut url = format!(
                    "/project/{}/version?loaders={}",
                    encode(project),
                    encode(&json!(target.loaders).to_string())
                );

                if !target.minecraft.is_empty() {
                    url.push_str(&format!(
                        "&game_versions={}",
                        encode(&json!(target.versions()).to_string())
                    ));
                }

                self.read(&url)?
            }
        };
        let newest = |kind: &str| {
            versions
                .iter()
                .filter(|v| v.version_type == kind)
                .max_by(|a, b| a.date_published.cmp(&b.date_published))
        };
        let any = versions.iter().max_by(|a, b| a.date_published.cmp(&b.date_published));

        (if beta {
            any
        } else {
            newest("release").or_else(|| newest("beta")).or(any)
        })
        .cloned()
        .ok_or_else(|| Error::new(Code::NoCompatibleVersion, project))
    }

    fn hangar_versions(&self, slug: &str, target: &Target) -> Result<Vec<Version>> {
        let platform = target
            .hangar
            .ok_or_else(|| Error::new(Code::NoCompatibleVersion, slug))?;
        let mut url = format!(
            "{HANGAR}/projects/{}/versions?limit=25&platform={platform}",
            encode(slug)
        );

        if !target.minecraft.is_empty() {
            url.push_str(&format!("&platformVersion={}", encode(&target.minecraft)));
        }

        let found = self.fetch.json(&url, None)?;

        Ok(found
            .get("result")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| hangar_version(slug, platform, v))
            .collect())
    }

    /// The Hangar version a jar is, when Modrinth does not know it. Hangar has
    /// no lookup by hash, so the jar's name finds the project and its SHA-256
    /// picks the version, among the latest few.
    pub fn hangar_match(&self, name: &str, sha256: &str, target: &Target) -> Option<Version> {
        let platform = target.hangar?;
        // A jar built for an older game version must be found too.
        let any = Target {
            minecraft: String::new(),
            ..target.clone()
        };
        let hits = self.search_hangar(name, &any, platform).ok()?;

        hits.iter()
            .filter(|h| h.title.eq_ignore_ascii_case(name))
            .take(2)
            .find_map(|h| {
                let slug = h.project.strip_prefix(FROM_HANGAR)?;

                self.hangar_versions(slug, &any)
                    .ok()?
                    .into_iter()
                    .find(|v| v.file().is_ok_and(|f| f.hashes.sha256.eq_ignore_ascii_case(sha256)))
            })
    }

    /// Projects whose authors require them on both sides. Asked per project:
    /// the environment of a version is often a guess made on upload.
    pub fn needed_on_both(&self, projects: &[&String]) -> Result<HashSet<String>> {
        let found = self.get(&format!("/projects?ids={}", encode(&json!(projects).to_string())))?;
        let required = |p: &Value, side: &str| p.get(side).and_then(Value::as_str) == Some("required");

        Ok(found
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| required(p, "client_side") && required(p, "server_side"))
            .filter_map(|p| string(p, "id"))
            .collect())
    }

    /// The picture of each project that has one, for jars without their own.
    /// Pictures are a nicety, so a project that cannot be asked is skipped.
    pub fn pictures(&self, projects: &[&String]) -> HashMap<String, String> {
        let (hangar, modrinth): (Vec<&String>, Vec<&String>) =
            projects.iter().partition(|p| p.starts_with(FROM_HANGAR));
        let mut found = HashMap::new();

        if !modrinth.is_empty()
            && let Ok(list) = self.get(&format!("/projects?ids={}", encode(&json!(modrinth).to_string())))
        {
            for p in list.as_array().into_iter().flatten() {
                if let (Some(id), Some(icon)) = (string(p, "id"), string(p, "icon_url").filter(|u| u.starts_with(CDN)))
                {
                    found.insert(id, icon);
                }
            }
        }

        for project in hangar {
            let slug = &project[FROM_HANGAR.len()..];

            if let Ok(p) = self.fetch.json(&format!("{HANGAR}/projects/{}", encode(slug)), None)
                && let Some(icon) = string(&p, "avatarUrl").filter(|u| u.starts_with(HANGAR_CDN))
            {
                found.insert(project.clone(), icon);
            }
        }

        found
    }

    pub fn version(&self, id: &str) -> Result<Version> {
        if let Some(rest) = id.strip_prefix(FROM_HANGAR) {
            let (slug, rest) = rest.split_once('@').ok_or_else(|| Error::new(Code::Stale, id))?;
            let (name, platform) = rest.rsplit_once('@').ok_or_else(|| Error::new(Code::Stale, id))?;
            let found = self.fetch.json(
                &format!("{HANGAR}/projects/{}/versions/{}", encode(slug), encode(name)),
                None,
            )?;

            return hangar_version(slug, platform, &found).ok_or_else(|| Error::new(Code::NoCompatibleVersion, id));
        }

        self.read(&format!("/version/{}", encode(id)))
    }

    pub fn title(&self, project: &str) -> Result<String> {
        let p = self.get(&format!("/project/{}", encode(project)))?;

        Ok(string(&p, "title").unwrap_or_else(|| project.to_owned()))
    }

    /// Download a version once and keep it by hash.
    pub fn download(&self, version: &Version) -> Result<PathBuf> {
        let file = version.file()?;
        let name = safe_name(&file.filename)?;
        let path = self.cache.join(file.hashes.key()).join(name);

        if path.is_file() && file.hashes.matches(&path)? {
            return Ok(path);
        }

        if !file.url.starts_with(CDN) && !file.url.starts_with(HANGAR_CDN) {
            return Err(Error::new(Code::BadDownload, &file.url));
        }

        let bytes = self.fetch.bytes(&file.url)?;
        let parent = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(parent).at(parent)?;
        util::write_fresh(&path, &bytes)?;

        if !file.hashes.matches(&path)? {
            let _ = fs::remove_file(&path);
            return Err(Error::new(Code::BadDownload, name));
        }

        Ok(path)
    }

    fn get(&self, path: &str) -> Result<Value> {
        self.fetch.json(&format!("{API}{path}"), None)
    }

    fn read<T: for<'a> Deserialize<'a>>(&self, path: &str) -> Result<T> {
        decode(self.get(path)?)
    }

    fn post<T: for<'a> Deserialize<'a>>(&self, path: &str, body: &Value) -> Result<T> {
        decode(self.fetch.json(&format!("{API}{path}"), Some(body))?)
    }
}

/// A Hangar version in the shape Modrinth uses, so the rest need not care.
fn hangar_version(slug: &str, platform: &str, v: &Value) -> Option<Version> {
    let name = string(v, "name")?;
    let download = v.get("downloads")?.get(platform)?;
    let info = download.get("fileInfo")?;
    // Files hosted elsewhere cannot be checked against a hash.
    let url = string(download, "downloadUrl")?;
    let channel = v
        .get("channel")
        .and_then(|c| string(c, "name"))
        .unwrap_or_default()
        .to_lowercase();

    Some(Version {
        id: format!("{FROM_HANGAR}{slug}@{name}@{platform}"),
        project_id: format!("{FROM_HANGAR}{slug}"),
        version_number: name,
        version_type: match channel.as_str() {
            "release" => "release",
            "alpha" | "snapshot" => "alpha",
            _ => "beta",
        }
        .to_owned(),
        date_published: string(v, "createdAt").unwrap_or_default(),
        environment: Some("server_only".to_owned()),
        dependencies: Vec::new(),
        files: vec![RemoteFile {
            filename: string(info, "name")?,
            url,
            size: info.get("sizeBytes").and_then(Value::as_u64).unwrap_or_default(),
            primary: true,
            hashes: Hashes {
                sha256: string(info, "sha256Hash")?,
                ..Hashes::default()
            },
        }],
    })
}

fn decode<T: for<'a> Deserialize<'a>>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|e| Error::new(Code::Modrinth, e.to_string()))
}

/// Both lists by rank, one from each in turn, so the best of each shows first.
/// A project published on both appears once.
fn interleave(a: Vec<Hit>, b: Vec<Hit>) -> Vec<Hit> {
    let mut out: Vec<Hit> = Vec::with_capacity(a.len() + b.len());
    let (mut a, mut b) = (a.into_iter(), b.into_iter());

    loop {
        let pair = [a.next(), b.next()];

        if pair.iter().all(Option::is_none) {
            return out;
        }

        for hit in pair.into_iter().flatten() {
            if !out.iter().any(|h| h.title.eq_ignore_ascii_case(&hit.title)) {
                out.push(hit);
            }
        }
    }
}

/// The project in a Modrinth link, if the text is one.
fn slug_of(text: &str) -> Option<String> {
    let rest = text.trim().split_once("modrinth.com/")?.1;
    let mut parts = rest.split(['/', '?', '#']);
    let kind = parts.next()?;
    let slug = parts.next()?;
    let ok = matches!(kind, "mod" | "plugin" | "datapack" | "project")
        && !slug.is_empty()
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'!'));

    ok.then(|| slug.to_owned())
}

/// Names come from the network and become paths, so nothing but a plain jar
/// name gets through.
fn safe_name(name: &str) -> Result<&str> {
    let bad = name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || !name.to_lowercase().ends_with(".jar");

    if bad {
        Err(Error::new(Code::BadDownload, name))
    } else {
        Ok(name)
    }
}

fn hit(value: &Value, id: &str) -> Option<Hit> {
    let client = string(value, "client_side").unwrap_or_default();
    let server = string(value, "server_side").unwrap_or_default();
    let environment = match value.get("environment") {
        Some(Value::String(s)) => Some(s.as_str()),
        Some(Value::Array(a)) => a.first().and_then(Value::as_str),
        _ => None,
    };
    let side = match (environment, client.as_str(), server.as_str()) {
        (Some(e), _, _) if e != "unknown" => side_of(Some(e)),
        (_, "unsupported", _) => Side::Server,
        (_, _, "unsupported") => Side::Client,
        _ => Side::Both,
    };

    Some(Hit {
        project: string(value, id)?,
        title: string(value, "title")?,
        icon: string(value, "icon_url").filter(|u| u.starts_with(CDN)),
        side,
    })
}

fn string(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

/// A pack's jars matched with what Modrinth knows about them.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub by_hash: HashMap<String, Version>,
}

impl Known {
    pub fn project(&self, sha512: &str) -> Option<&str> {
        self.by_hash.get(sha512).map(|v| v.project_id.as_str())
    }

    /// Project ids already in the pack, with the mod that carries each.
    pub fn projects(&self, mods: &[crate::pack::Mod]) -> BTreeMap<String, String> {
        mods.iter()
            .filter_map(|m| Some((self.project(&m.any()?.1.sha512)?.to_owned(), m.id.clone())))
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Answers from a table, and remembers nothing else.
    #[derive(Default)]
    pub struct Fake {
        pub answers: HashMap<String, Value>,
        pub files: HashMap<String, Vec<u8>>,
        pub asked: Mutex<Vec<String>>,
    }

    impl Fetch for Fake {
        fn json(&self, url: &str, _body: Option<&Value>) -> Result<Value> {
            let path = url.strip_prefix(API).unwrap_or(url).to_owned();
            self.asked.lock().unwrap().push(path.clone());
            let key = path.split('?').next().unwrap_or_default();

            self.answers
                .get(key)
                .cloned()
                .ok_or_else(|| Error::new(Code::NoCompatibleVersion, key))
        }

        fn bytes(&self, url: &str) -> Result<Vec<u8>> {
            self.files
                .get(url)
                .cloned()
                .ok_or_else(|| Error::new(Code::Offline, url))
        }
    }

    pub fn version(id: &str, project: &str, number: &str, date: &str, body: &[u8], needs: &[&str]) -> Value {
        use sha2::{Digest, Sha512};

        let deps: Vec<Value> = needs
            .iter()
            .map(|p| json!({"project_id": p, "version_id": null, "dependency_type": "required"}))
            .collect();

        json!({
            "id": id, "project_id": project, "version_number": number, "version_type": "release",
            "date_published": date, "environment": "client_and_server", "dependencies": deps,
            "files": [{
                "filename": format!("{project}-{number}.jar"), "url": format!("{CDN}{id}.jar"), "size": body.len(), "primary": true,
                "hashes": {"sha1": "", "sha512": util::hex(&Sha512::digest(body))},
            }],
        })
    }

    fn known(id: &str, date: &str) -> HashMap<String, Version> {
        let v = decode(version(id, "p", "1", date, b"x", &[])).unwrap();
        HashMap::from([("h".to_owned(), v)])
    }

    #[test]
    fn results_take_turns_and_appear_once() {
        let hit = |project: &str, title: &str| Hit {
            project: project.into(),
            title: title.into(),
            icon: None,
            side: Side::Server,
        };
        let merged = interleave(
            vec![hit("a", "LuckPerms"), hit("b", "Chunky"), hit("c", "Vault")],
            vec![hit("hangar:x", "luckperms"), hit("hangar:y", "Essentials")],
        );
        let titles: Vec<&str> = merged.iter().map(|h| h.title.as_str()).collect();

        assert_eq!(titles, ["LuckPerms", "Chunky", "Essentials", "Vault"]);
    }

    #[test]
    fn hangar_versions_look_like_modrinth_ones() {
        let v = json!({
            "name": "1.0.2", "createdAt": "2026-05-01T00:00:00Z", "channel": {"name": "Release"},
            "downloads": {"PAPER": {
                "fileInfo": {"name": "XFixes-1.0.2.jar", "sizeBytes": 88850, "sha256Hash": "94e9"},
                "externalUrl": null,
                "downloadUrl": "https://hangarcdn.papermc.io/plugins/Y/X/versions/1.0.2/PAPER/XFixes-1.0.2.jar"
            }}
        });
        let parsed = hangar_version("X", "PAPER", &v).unwrap();

        assert_eq!(parsed.id, "hangar:X@1.0.2@PAPER");
        assert_eq!(
            (
                parsed.version_type.as_str(),
                parsed.file().unwrap().hashes.sha256.as_str()
            ),
            ("release", "94e9")
        );

        let elsewhere = json!({"name": "2", "downloads": {"PAPER": {"fileInfo": null, "externalUrl": "https://github.com/x", "downloadUrl": null}}});
        assert!(hangar_version("X", "PAPER", &elsewhere).is_none());
    }

    #[test]
    fn a_beta_is_picked_before_an_alpha() {
        let mut beta = version("b", "p", "1-beta", "2026-01-01", b"b", &[]);
        beta["version_type"] = json!("beta");
        let mut alpha = version("a", "p", "2-alpha", "2026-02-01", b"a", &[]);
        alpha["version_type"] = json!("alpha");
        let fake = Fake {
            answers: HashMap::from([("/project/p/version".to_owned(), json!([beta, alpha]))]),
            ..Fake::default()
        };
        let m = Modrinth::with(Box::new(fake), PathBuf::new());
        let target = Target {
            loaders: &["fabric"],
            minecraft: "26.2".into(),
            hangar: None,
        };

        assert_eq!(m.pick("p", &target, false).unwrap().id, "b");
        assert_eq!(m.pick("p", &target, true).unwrap().id, "a");
    }

    fn target() -> Target {
        Target {
            loaders: &["fabric"],
            minecraft: "26.2".into(),
            hangar: None,
        }
    }

    #[test]
    fn an_older_release_is_not_an_update() {
        let fake = Fake {
            answers: HashMap::from([(
                "/version_files/update".to_owned(),
                json!({"h": version("old", "p", "0.9", "2026-01-01", b"x", &[])}),
            )]),
            ..Fake::default()
        };
        let m = Modrinth::with(Box::new(fake), PathBuf::new());

        assert!(
            m.updates(&known("now", "2026-02-01"), &target(), false)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            m.updates(&known("now", "2025-12-01"), &target(), false).unwrap().len(),
            1
        );
    }

    #[test]
    fn only_what_both_sides_require_is_needed_on_both() {
        let fake = Fake {
            answers: HashMap::from([(
                "/projects".to_owned(),
                json!([
                    {"id": "a", "client_side": "required", "server_side": "required"},
                    {"id": "b", "client_side": "optional", "server_side": "required"},
                    {"id": "c", "client_side": "unknown", "server_side": "unknown"},
                ]),
            )]),
            ..Fake::default()
        };
        let m = Modrinth::with(Box::new(fake), PathBuf::new());

        assert_eq!(m.needed_on_both(&[]).unwrap(), HashSet::from(["a".to_owned()]));
    }

    #[test]
    fn a_download_must_match_its_hash() {
        let dir = tempfile::tempdir().unwrap();
        let v: Version = decode(version("v", "p", "1", "2026", b"right", &[])).unwrap();
        let fake = Fake {
            files: HashMap::from([(format!("{CDN}v.jar"), b"wrong".to_vec())]),
            ..Fake::default()
        };
        let m = Modrinth::with(Box::new(fake), dir.path().into());

        assert_eq!(m.download(&v).unwrap_err().code, Code::BadDownload);
    }

    #[test]
    fn a_download_only_comes_from_modrinth() {
        let dir = tempfile::tempdir().unwrap();
        let mut v: Version = decode(version("v", "p", "1", "2026", b"x", &[])).unwrap();
        v.files[0].url = "https://example.com/x.jar".into();
        let m = Modrinth::with(Box::new(Fake::default()), dir.path().into());

        assert_eq!(m.download(&v).unwrap_err().code, Code::BadDownload);
    }

    #[test]
    fn names_cannot_become_paths() {
        for name in ["../a.jar", "a\\b.jar", "C:a.jar", ".jar", "a.exe", ""] {
            assert!(safe_name(name).is_err(), "{name}");
        }

        assert!(safe_name("Visible Traders-2.5.1-universal.jar").is_ok());
    }

    #[test]
    fn links_are_understood() {
        assert_eq!(
            slug_of("https://modrinth.com/mod/sodium?x=1").as_deref(),
            Some("sodium")
        );
        assert_eq!(slug_of("https://modrinth.com/mod/a/../b").as_deref(), Some("a"));
        assert_eq!(slug_of("https://modrinth.com/user/me"), None);
        assert_eq!(slug_of("sodium"), None);
    }
}
