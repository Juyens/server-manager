//! Config files as editable fields. Every field remembers where its value sits
//! in the text, so an edit replaces that value and nothing else: comments,
//! order and spacing survive.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{At, Code, Error, Result};
use crate::pack::{Mod, Root, Roots};

/// Larger files are data, not settings.
const MAX_SIZE: u64 = 256 * 1024;

const MAX_DEPTH: u8 = 3;

const KNOWN: [&str; 9] = [
    "json",
    "json5",
    "properties",
    "toml",
    "yaml",
    "yml",
    "conf",
    "cfg",
    "ini",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ConfigRef {
    pub root: Root,
    /// Path under the config folder, with forward slashes.
    pub file: String,
    /// Under the server's own folder instead, like `server.properties`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub top: bool,
}

impl ConfigRef {
    /// The file's path from the root it lives in.
    pub fn rel(&self, roots: &Roots) -> String {
        if self.top {
            self.file.clone()
        } else {
            format!("{}/{}", roots.config(self.root), self.file)
        }
    }
}

/// The server's own settings files, the most edited first. Only the ones the
/// folder has are offered.
const SERVER_FILES: &[&str] = &[
    "server.properties",
    "velocity.toml",
    "bukkit.yml",
    "spigot.yml",
    "config/paper-global.yml",
    "config/paper-world-defaults.yml",
    "purpur.yml",
    "commands.yml",
];

pub fn server_files(server: &Path) -> Vec<ConfigRef> {
    SERVER_FILES
        .iter()
        .filter(|f| server.join(f).is_file())
        .map(|f| ConfigRef {
            root: Root::Server,
            file: (*f).to_owned(),
            top: true,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    pub section: String,
    pub key: String,
    pub value: Scalar,
    pub hint: String,
    #[serde(skip)]
    start: usize,
    #[serde(skip)]
    end: usize,
    #[serde(skip)]
    quote: Quote,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    Bool(bool),
    Number(serde_json::Number),
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Quote {
    #[default]
    None,
    Json,
    Single,
}

/// What the user wants a file to say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Edit {
    Fields { values: Vec<FieldValue> },
    Text { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldValue {
    pub section: String,
    pub key: String,
    pub value: Scalar,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Document {
    pub text: String,
    pub fields: Vec<Field>,
}

pub fn path(roots: &Roots, at: &ConfigRef) -> Result<PathBuf> {
    let safe = !at.file.is_empty()
        && at
            .file
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.contains([':', '\\']));

    if !safe {
        return Err(Error::new(Code::BadConfig, &at.file));
    }

    Ok(roots.path(at.root)?.join(at.rel(roots)))
}

pub fn open(roots: &Roots, at: &ConfigRef) -> Result<Document> {
    let path = path(roots, at)?;
    let text = read(&path)?;
    let fields = parse(&at.file, &text);

    Ok(Document { text, fields })
}

/// The new contents of a file, without writing them.
pub fn edited(roots: &Roots, at: &ConfigRef, edit: &Edit) -> Result<Vec<u8>> {
    let path = path(roots, at)?;

    match edit {
        Edit::Text { text } => Ok(text.clone().into_bytes()),
        Edit::Fields { values } => {
            let text = read(&path)?;
            apply(&at.file, &text, values).map(String::into_bytes)
        }
    }
}

fn read(path: &Path) -> Result<String> {
    let bytes = fs::read(path).at(path)?;

    String::from_utf8(bytes).map_err(|_| Error::new(Code::BadConfig, crate::jar::file_name(path)))
}

/// Set some values in the text of a file, leaving everything else as it was.
pub fn apply(file: &str, text: &str, values: &[FieldValue]) -> Result<String> {
    let fields = parse(file, text);
    let mut edits = Vec::new();

    for value in values {
        let field = fields
            .iter()
            .find(|f| f.section == value.section && f.key == value.key)
            .ok_or_else(|| Error::new(Code::Stale, format!("{file}: {}", value.key)))?;

        edits.push((field, render(&value.value, field.quote)?));
    }

    // From the end backwards, so earlier positions stay valid.
    edits.sort_by_key(|(f, _)| std::cmp::Reverse(f.start));
    let mut out = text.to_owned();

    for (field, rendered) in edits {
        out.replace_range(field.start..field.end, &rendered);
    }

    Ok(out)
}

fn render(value: &Scalar, quote: Quote) -> Result<String> {
    let text = match value {
        Scalar::Bool(b) => return Ok(b.to_string()),
        Scalar::Number(n) => return Ok(n.to_string()),
        Scalar::Text(t) => t,
    };

    match quote {
        Quote::Json => Ok(Value::from(text.as_str()).to_string()),
        Quote::Single if !text.contains(['\'', '\n']) => Ok(format!("'{text}'")),
        Quote::None if !text.contains('\n') => Ok(text.clone()),
        _ => Err(Error::new(Code::BadConfig, text.clone())),
    }
}

pub(crate) fn parse(file: &str, text: &str) -> Vec<Field> {
    let ext = file.rsplit('.').next().unwrap_or_default().to_lowercase();

    match ext.as_str() {
        "json" => json(text),
        "properties" => lines(
            text,
            &Style {
                sections: false,
                spaced: false,
            },
        ),
        "toml" | "ini" => lines(
            text,
            &Style {
                sections: true,
                spaced: true,
            },
        ),
        "yaml" | "yml" => yaml(text),
        _ => Vec::new(),
    }
}

fn scalar(raw: &str) -> Scalar {
    match raw {
        "true" => Scalar::Bool(true),
        "false" => Scalar::Bool(false),
        _ => {
            let plain = !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'.'));

            match plain.then(|| serde_json::from_str::<serde_json::Number>(raw)) {
                Some(Ok(n)) => Scalar::Number(n),
                _ => Scalar::Text(raw.to_owned()),
            }
        }
    }
}

/// Split a raw value into what it says and how it was quoted.
fn unquote(raw: &str) -> Option<(Scalar, Quote)> {
    if raw.starts_with('"') {
        return match serde_json::from_str::<String>(raw) {
            Ok(text) => Some((Scalar::Text(text), Quote::Json)),
            Err(_) => None,
        };
    }

    if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        return Some((Scalar::Text(raw[1..raw.len() - 1].to_owned()), Quote::Single));
    }

    Some((scalar(raw), Quote::None))
}

struct Style {
    sections: bool,
    /// Whether a value may be a list or table, which have no single field.
    spaced: bool,
}

/// `key = value` files: properties, and the plain part of TOML and INI.
fn lines(text: &str, style: &Style) -> Vec<Field> {
    let mut fields = Vec::new();
    let mut hint: Vec<&str> = Vec::new();
    let mut section = String::new();
    let mut offset = 0;

    for full in text.split_inclusive('\n') {
        let start = offset;
        offset += full.len();
        let line = full.trim();

        if let Some(comment) = line.strip_prefix('#').or_else(|| line.strip_prefix(';')) {
            hint.push(comment.trim());
            continue;
        }

        if style.sections && line.starts_with('[') && line.ends_with(']') {
            section = line.trim_matches(['[', ']']).to_owned();
            hint.clear();
            continue;
        }

        if let Some((key, value)) = line.split_once('=') {
            let body = start + full.find('=').expect("the line has one") + 1;
            let raw = value.trim();
            let lead = full[body - start..].len() - full[body - start..].trim_start_matches([' ', '\t']).len();
            let compound = style.spaced && (raw.starts_with(['[', '{']) || raw.is_empty() || raw.starts_with("\"\"\""));
            // A trailing comment cannot be told from the value safely, so skip those.
            let commented = style.spaced && !raw.starts_with('"') && raw.contains('#');

            if !compound
                && !commented
                && let Some((value, quote)) = unquote(raw)
            {
                fields.push(Field {
                    section: section.clone(),
                    key: key.trim().to_owned(),
                    value,
                    hint: hint.join(" ").trim().to_owned(),
                    start: body + lead,
                    end: body + lead + raw.len(),
                    quote,
                });
            }
        }

        hint.clear();
    }

    fields
}

/// Block YAML with scalar leaves, which is what mods write. A value may sit on
/// the line after its key, which some config libraries do.
fn yaml(text: &str) -> Vec<Field> {
    let mut fields: Vec<Field> = Vec::new();
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut hint: Vec<&str> = Vec::new();
    let mut waiting = false;
    let mut offset = 0;

    for full in text.split_inclusive('\n') {
        let start = offset;
        offset += full.len();
        let line = full.trim();
        let indent = full.len() - full.trim_start_matches(' ').len();

        if line.is_empty() || line == "---" {
            continue;
        }

        if let Some(comment) = line.strip_prefix('#') {
            hint.push(comment.trim());
            continue;
        }

        if let Some((key, rest)) = key_of(line) {
            while path.last().is_some_and(|(i, _)| *i >= indent) {
                path.pop();
            }

            path.push((indent, key.to_owned()));
            let raw = rest.trim();

            if raw.is_empty() {
                waiting = true;
                hint.clear();
                continue;
            }

            waiting = false;
            push_yaml(&mut fields, &path, &hint, raw, start + indent + line.len() - raw.len());
        } else if waiting && path.last().is_some_and(|(i, _)| indent > *i) {
            push_yaml(&mut fields, &path, &hint, line, start + indent);
            waiting = false;
        } else {
            waiting = false;
        }

        hint.clear();
    }

    fields
}

fn key_of(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = line.split_once(':')?;
    let plain = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));

    (plain && (rest.is_empty() || rest.starts_with(' '))).then_some((key, rest))
}

fn push_yaml(fields: &mut Vec<Field>, path: &[(usize, String)], hint: &[&str], raw: &str, start: usize) {
    // Lists, maps, anchors and block text are not one value.
    if raw.starts_with(['[', '{', '-', '&', '*', '!', '|', '>', '%', '@', '`']) && !is_number(raw) {
        return;
    }

    if !raw.starts_with(['"', '\'']) && raw.contains(" #") {
        return;
    }

    let Some((value, quote)) = unquote(raw) else { return };
    let (last, parents) = path.split_last().expect("a value always has a key");

    fields.push(Field {
        section: parents.iter().map(|(_, k)| k.as_str()).collect::<Vec<_>>().join("."),
        key: last.1.clone(),
        value,
        hint: hint.join(" ").trim().to_owned(),
        start,
        end: start + raw.len(),
        quote,
    });
}

fn is_number(raw: &str) -> bool {
    matches!(scalar(raw), Scalar::Number(_))
}

/// JSON scalars inside objects. Lists are left to the text view.
fn json(text: &str) -> Vec<Field> {
    // Only walk what is known to be valid, so the scanner can stay small.
    if serde_json::from_str::<Value>(text).is_err() {
        return Vec::new();
    }

    let mut scan = JsonScan {
        bytes: text.as_bytes(),
        text,
        at: 0,
        fields: Vec::new(),
    };
    scan.space();

    if scan.peek() == b'{' {
        scan.object(&mut Vec::new());
    }

    scan.fields
}

struct JsonScan<'a> {
    bytes: &'a [u8],
    text: &'a str,
    at: usize,
    fields: Vec<Field>,
}

impl JsonScan<'_> {
    fn peek(&self) -> u8 {
        self.bytes.get(self.at).copied().unwrap_or_default()
    }

    fn space(&mut self) {
        while matches!(self.peek(), b' ' | b'\n' | b'\r' | b'\t') {
            self.at += 1;
        }
    }

    fn object(&mut self, path: &mut Vec<String>) {
        self.at += 1;

        loop {
            self.space();

            match self.peek() {
                b'}' => {
                    self.at += 1;
                    return;
                }
                b',' => {
                    self.at += 1;
                    continue;
                }
                _ => {}
            }

            let start = self.at;
            self.string();
            let key: String = serde_json::from_str(&self.text[start..self.at]).unwrap_or_default();
            self.space();
            self.at += 1; // the colon
            self.space();

            if self.peek() == b'{' {
                path.push(key);
                self.object(path);
                path.pop();
            } else {
                self.value(path, key);
            }
        }
    }

    fn value(&mut self, path: &[String], key: String) {
        let start = self.at;

        match self.peek() {
            b'"' => self.string(),
            b'[' => return self.list(),
            _ => {
                while !matches!(self.peek(), b',' | b'}' | b' ' | b'\n' | b'\r' | b'\t') {
                    self.at += 1;
                }
            }
        }

        let raw = &self.text[start..self.at];
        let comment = key.contains("comment") || key.ends_with("dont_modify");

        if raw == "null" || comment {
            return;
        }

        if let Some((value, quote)) = unquote(raw) {
            self.fields.push(Field {
                section: path.join("."),
                key,
                value,
                hint: String::new(),
                start,
                end: self.at,
                quote,
            });
        }
    }

    fn string(&mut self) {
        self.at += 1;

        while self.peek() != b'"' {
            self.at += if self.peek() == b'\\' { 2 } else { 1 };
        }

        self.at += 1;
    }

    fn list(&mut self) {
        let mut depth = 0;

        loop {
            match self.peek() {
                b'"' => {
                    self.string();
                    continue;
                }
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth -= 1,
                _ => {}
            }

            self.at += 1;

            if depth == 0 {
                return;
            }
        }
    }
}

/// Give every mod the config files that carry its name.
pub fn attach(roots: &Roots, mods: &mut [Mod]) -> Result<()> {
    let mut seen: Vec<String> = Vec::new();

    for root in [Root::Server, Root::Instance] {
        let Ok(folder) = roots.path(root) else { continue };
        let mut files = Vec::new();
        walk(&folder.join(roots.config(root)), "", 0, &mut files);
        files.sort();

        for file in files {
            // The server's copy is the one that decides how the game plays.
            if seen.contains(&file) {
                continue;
            }

            let Some(i) = owner(&file, mods) else { continue };

            if mods[i].placed(root).is_some() {
                mods[i].configs.push(ConfigRef {
                    root,
                    file: file.clone(),
                    top: false,
                });
                seen.push(file);
            }
        }
    }

    Ok(())
}

fn walk(folder: &Path, prefix: &str, depth: u8, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(folder) else { return };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let Ok(meta) = entry.metadata() else { continue };

        if meta.is_dir() {
            let generated = matches!(
                name.as_str(),
                "cache"
                    | "backup"
                    | "backups"
                    | "lang"
                    | "languages"
                    | "locales"
                    | "translations"
                    | "tmp"
                    | "players"
                    | "skins"
                    | "icons"
            );

            if depth < MAX_DEPTH && !generated {
                walk(&entry.path(), &rel, depth + 1, out);
            }
        } else if meta.len() <= MAX_SIZE
            && name
                .rsplit_once('.')
                .is_some_and(|(_, e)| KNOWN.contains(&e.to_lowercase().as_str()))
        {
            out.push(rel);
        }
    }
}

/// The mod whose id or name best matches the first part of a config path.
fn owner(file: &str, mods: &[Mod]) -> Option<usize> {
    let top = file.split('/').next()?;
    let stem = squash(top.split('.').next()?);

    if stem.len() < 2 {
        return None;
    }

    let mut best: Option<(usize, usize)> = None;

    for (i, m) in mods.iter().enumerate() {
        for name in [squash(&m.id), squash(&m.name)] {
            if name.len() < 2 {
                continue;
            }

            let score = if name == stem {
                usize::MAX
            } else if stem.starts_with(&name) || name.starts_with(&stem) {
                name.len().min(stem.len())
            } else {
                continue;
            };

            if best.is_none_or(|(_, s)| score > s) {
                best = Some((i, score));
            }
        }
    }

    // A two letter prefix says nothing; an exact match always counts.
    best.filter(|(_, score)| *score >= 3).map(|(i, _)| i)
}

fn squash(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Pack, tests::folders, tests::put};

    fn set(section: &str, key: &str, value: Scalar) -> FieldValue {
        FieldValue {
            section: section.into(),
            key: key.into(),
            value,
        }
    }

    fn text(value: &str) -> Scalar {
        Scalar::Text(value.into())
    }

    fn number(value: i64) -> Scalar {
        Scalar::Number(value.into())
    }

    #[test]
    fn properties_keep_their_comments() {
        let raw = "# The port\n# to use\nport=24454\nbind_address=\nenabled = true\r\n";
        let fields = parse("a.properties", raw);

        assert_eq!(fields[0].hint, "The port to use");
        assert_eq!(fields[1].value, text(""));

        let out = apply(
            "a.properties",
            raw,
            &[
                set("", "port", number(1)),
                set("", "bind_address", text("*")),
                set("", "enabled", Scalar::Bool(false)),
            ],
        )
        .unwrap();

        assert_eq!(out, "# The port\n# to use\nport=1\nbind_address=*\nenabled = false\r\n");
    }

    #[test]
    fn json_changes_one_value_only() {
        let raw = "{\n  \"a\": {\"b\": 2, \"list\": [1, \"}\", {\"x\": 1}], \"c\": \"say \\\"hi\\\"\"},\n  \"_comment\": \"no\",\n  \"d\": null, \"e\": true\n}\n";
        let fields = parse("a.json", raw);
        let names: Vec<_> = fields.iter().map(|f| format!("{}.{}", f.section, f.key)).collect();

        assert_eq!(names, ["a.b", "a.c", ".e"]);

        let out = apply(
            "a.json",
            raw,
            &[set("a", "c", text("ñ \"x\"")), set("", "e", Scalar::Bool(false))],
        )
        .unwrap();

        assert_eq!(
            out,
            raw.replace("say \\\"hi\\\"", "ñ \\\"x\\\"").replace("true", "false")
        );
    }

    #[test]
    fn broken_json_has_no_fields() {
        assert!(parse("a.json", "{\"a\": ").is_empty());
    }

    #[test]
    fn yaml_values_may_sit_on_the_next_line() {
        let raw = "jobs:\n  max_jobs:\n    #how many\n    #Default value: 1000\n    1000\n  excluded:\n    []\n  formula:\n    100 + level\nother: 'x'\nneg: -3\n";
        let fields = parse("a.yaml", raw);
        let names: Vec<_> = fields.iter().map(|f| format!("{}.{}", f.section, f.key)).collect();

        assert_eq!(names, ["jobs.max_jobs", "jobs.formula", ".other", ".neg"]);
        assert_eq!(fields[0].hint, "how many Default value: 1000");

        let out = apply(
            "a.yaml",
            raw,
            &[set("jobs", "max_jobs", number(3)), set("", "other", text("y"))],
        )
        .unwrap();

        assert_eq!(out, raw.replace("    1000\n", "    3\n").replace("'x'", "'y'"));
    }

    #[test]
    fn toml_sections_and_quotes() {
        let raw = "version = 3\n[fixes]\n\t# why\n\tenabled = \"default\"\n\tlist = [1]\n\tn = 4 # trailing\n";
        let fields = parse("a.toml", raw);
        let names: Vec<_> = fields.iter().map(|f| format!("{}.{}", f.section, f.key)).collect();

        assert_eq!(names, [".version", "fixes.enabled"]);

        let out = apply("a.toml", raw, &[set("fixes", "enabled", text("off"))]).unwrap();

        assert_eq!(out, raw.replace("\"default\"", "\"off\""));
    }

    #[test]
    fn a_field_that_is_gone_is_reported() {
        let e = apply("a.properties", "a=1\n", &[set("", "b", number(1))]).unwrap_err();

        assert_eq!(e.code, Code::Stale);
    }

    #[test]
    fn a_line_break_cannot_sneak_into_a_plain_value() {
        let e = apply("a.properties", "a=1\n", &[set("", "a", text("1\nop=true"))]).unwrap_err();

        assert_eq!(e.code, Code::BadConfig);
    }

    #[test]
    fn paths_cannot_leave_the_config_folder() {
        let (_dir, roots) = folders();

        for file in ["../server.properties", "a/../../x", "C:/x", "", "a\\..\\x"] {
            let at = ConfigRef {
                root: Root::Server,
                file: file.into(),
                top: false,
            };
            assert_eq!(path(&roots, &at).unwrap_err().code, Code::BadConfig, "{file}");
        }
    }

    #[test]
    fn server_files_live_in_the_server_folder() {
        let (dir, roots) = folders();
        fs::write(roots.server.join("server.properties"), "server-port=25565\n").unwrap();
        let files = server_files(&roots.server);

        assert_eq!(files.len(), 1);
        assert_eq!(path(&roots, &files[0]).unwrap(), roots.server.join("server.properties"));
        assert_eq!(files[0].rel(&roots), "server.properties");
        drop(dir);
    }

    #[test]
    fn configs_find_their_mod() {
        let (_dir, roots) = folders();

        for id in ["jobsplus", "jobsplustools", "styled-chat"] {
            put(&roots, Root::Server, id, "1", &[]);
        }

        let config = roots.server.join(crate::pack::CONFIG);
        fs::create_dir_all(config.join("jobsplus")).unwrap();
        fs::write(config.join("jobsplus/jobsplus-common.yaml"), "a: 1\n").unwrap();
        fs::write(config.join("styled-chat.json"), "{}").unwrap();
        fs::write(config.join("unrelated.json"), "{}").unwrap();

        let pack = Pack::load(&roots).unwrap();

        assert_eq!(
            pack.get("jobsplus").unwrap().configs[0].file,
            "jobsplus/jobsplus-common.yaml"
        );
        assert!(pack.get("jobsplustools").unwrap().configs.is_empty());
        assert_eq!(pack.get("styled-chat").unwrap().configs.len(), 1);
    }
}
