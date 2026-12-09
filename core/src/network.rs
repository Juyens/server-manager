//! A Velocity proxy and the servers behind it, joined by a shared code.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::{Array, DocumentMut, Item, value};

use crate::config::{self, FieldValue, Scalar};
use crate::error::{At, Code, Error, Result};
use crate::platform::Platform;
use crate::util;

pub const VELOCITY: &str = "velocity.toml";
const SECRET_FILE: &str = "forwarding.secret";
const PAPER_GLOBAL: &str = "config/paper-global.yml";
const FABRIC_PROXY: &str = "config/FabricProxy-Lite.toml";

/// Letters that cannot be mistaken for each other when read aloud or copied.
const CODE_LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    /// host:port the proxy connects to.
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Network {
    /// Where players connect, host:port.
    pub bind: String,
    pub online_mode: bool,
    pub code: String,
    pub servers: Vec<Member>,
    /// Servers tried in order when a player joins.
    pub order: Vec<String>,
}

pub fn read(proxy: &Path) -> Result<Network> {
    let doc = load(proxy)?;
    let text = |key: &str| doc.get(key).and_then(Item::as_str).unwrap_or_default().to_owned();
    let servers = doc
        .get("servers")
        .and_then(Item::as_table)
        .into_iter()
        .flat_map(|t| t.iter())
        .filter_map(|(name, item)| {
            Some(Member {
                name: name.to_owned(),
                address: item.as_str()?.to_owned(),
            })
        })
        .collect();
    let order = doc
        .get("servers")
        .and_then(|t| t.get("try"))
        .and_then(Item::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();

    Ok(Network {
        bind: text("bind"),
        online_mode: doc.get("online-mode").and_then(Item::as_bool).unwrap_or(true),
        code: fs::read_to_string(proxy.join(secret_file(&doc)))
            .unwrap_or_default()
            .trim()
            .to_owned(),
        servers,
        order,
    })
}

/// Set up modern forwarding with a code, keeping one if there is one.
pub fn configure_proxy(proxy: &Path, online_mode: bool) -> Result<String> {
    let mut doc = load(proxy)?;
    doc["player-info-forwarding-mode"] = value("modern");
    doc["online-mode"] = value(online_mode);
    let file = secret_file(&doc);
    doc["forwarding-secret-file"] = value(file.clone());

    let path = proxy.join(&file);
    let code = match fs::read_to_string(&path) {
        Ok(code) if code.trim().len() >= 8 => code.trim().to_owned(),
        _ => {
            let code = new_code()?;
            util::write_fresh(&path, code.as_bytes())?;
            code
        }
    };

    // Velocity ships example servers; they only confuse a fresh network.
    if let Some(servers) = doc.get_mut("servers").and_then(Item::as_table_mut) {
        for example in ["lobby", "factions", "minigames"] {
            if servers
                .get(example)
                .and_then(Item::as_str)
                .is_some_and(|a| matches!(a, "127.0.0.1:30066" | "127.0.0.1:30067" | "127.0.0.1:30068"))
            {
                servers.remove(example);
            }
        }
    }

    sync_order(&mut doc);
    save(proxy, &doc)?;

    Ok(code)
}

/// A new code, for when the old one leaked. Every server must get it again.
pub fn new_secret(proxy: &Path) -> Result<String> {
    let doc = load(proxy)?;
    let code = new_code()?;
    util::write_fresh(&proxy.join(secret_file(&doc)), code.as_bytes())?;

    Ok(code)
}

pub fn set_bind(velocity: &Path, bind: &str) -> Result<()> {
    let folder = velocity.parent().unwrap_or(Path::new("."));
    let mut doc = load(folder)?;
    doc["bind"] = value(bind);

    save(folder, &doc)
}

/// Add or move a server. The first one becomes where players arrive.
pub fn put_server(proxy: &Path, name: &str, address: &str) -> Result<()> {
    check_name(name)?;
    check_address(address)?;
    let mut doc = load(proxy)?;
    let servers = servers(&mut doc);
    servers[name] = value(address);
    sync_order(&mut doc);

    save(proxy, &doc)
}

pub fn remove_server(proxy: &Path, name: &str) -> Result<()> {
    let mut doc = load(proxy)?;
    servers(&mut doc).remove(name);
    sync_order(&mut doc);

    save(proxy, &doc)
}

/// Where players arrive first, then the rest in the order given.
/// Whether the proxy checks Minecraft accounts. Servers behind it must be told too.
pub fn set_online_mode(proxy: &Path, online_mode: bool) -> Result<()> {
    let mut doc = load(proxy)?;
    doc["online-mode"] = value(online_mode);

    save(proxy, &doc)
}

pub fn set_order(proxy: &Path, order: &[String]) -> Result<()> {
    let mut doc = load(proxy)?;
    let mut list = Array::new();

    for name in order {
        list.push(name.as_str());
    }

    servers(&mut doc)["try"] = value(list);
    sync_order(&mut doc);

    save(proxy, &doc)
}

/// Make a server accept players only through the proxy that has this code.
/// Whether the server already lets a proxy in.
pub fn linked(server: &Path, platform: Platform) -> bool {
    match platform {
        Platform::Paper | Platform::Purpur | Platform::Folia => fs::read_to_string(server.join(PAPER_GLOBAL))
            .is_ok_and(|text| {
                config::parse(PAPER_GLOBAL, &text)
                    .iter()
                    .any(|f| f.section == "proxies.velocity" && f.key == "enabled" && f.value == Scalar::Bool(true))
            }),
        Platform::Fabric => server.join(FABRIC_PROXY).is_file(),
        _ => false,
    }
}

/// The code and the proxy's online mode a linked server has, to link it again.
pub fn link_of(server: &Path, platform: Platform) -> Option<(String, bool)> {
    match platform {
        Platform::Paper | Platform::Purpur | Platform::Folia => {
            let text = fs::read_to_string(server.join(PAPER_GLOBAL)).ok()?;
            let fields = config::parse(PAPER_GLOBAL, &text);
            let get = |key: &str| {
                fields
                    .iter()
                    .find(|f| f.section == "proxies.velocity" && f.key == key)
                    .map(|f| &f.value)
            };

            match (get("enabled"), get("secret"), get("online-mode")) {
                (Some(Scalar::Bool(true)), Some(Scalar::Text(code)), online) => {
                    Some((code.clone(), online != Some(&Scalar::Bool(false))))
                }
                _ => None,
            }
        }
        Platform::Fabric => {
            let doc: DocumentMut = fs::read_to_string(server.join(FABRIC_PROXY)).ok()?.parse().ok()?;
            let code = doc.get("secret")?.as_str()?.to_owned();
            let online = doc.get("hackOnlineMode").and_then(Item::as_bool).unwrap_or(true);

            Some((code, online))
        }
        _ => None,
    }
}

pub fn link(server: &Path, platform: Platform, code: &str, proxy_online: bool, local: bool) -> Result<()> {
    match platform {
        Platform::Paper | Platform::Purpur | Platform::Folia => {
            let path = server.join(PAPER_GLOBAL);
            let text = fs::read_to_string(&path).map_err(|_| Error::new(Code::NotStarted, PAPER_GLOBAL))?;
            let set = |key: &str, value: Scalar| FieldValue {
                section: "proxies.velocity".into(),
                key: key.into(),
                value,
            };
            let text = config::apply(
                "paper-global.yml",
                &text,
                &[
                    set("enabled", Scalar::Bool(true)),
                    set("online-mode", Scalar::Bool(proxy_online)),
                    set("secret", Scalar::Text(code.into())),
                ],
            )?;
            util::write_fresh(&path, text.as_bytes())?;
        }
        Platform::Fabric => {
            let path = server.join(FABRIC_PROXY);
            let mut doc: DocumentMut = fs::read_to_string(&path)
                .unwrap_or_default()
                .parse()
                .map_err(|e| Error::new(Code::BadConfig, format!("{FABRIC_PROXY}: {e}")))?;
            doc["secret"] = value(code);
            doc["hackOnlineMode"] = value(proxy_online);
            util::write_fresh(&path, doc.to_string().as_bytes())?;
        }
        _ => return Err(Error::new(Code::Unsupported, format!("{platform:?}"))),
    }

    // The proxy checks accounts; the server trusts what the proxy forwards.
    set_property(server, "online-mode", "false")?;

    if local {
        // Only the proxy on this machine may reach it, or anyone could skip it.
        set_property(server, "server-ip", "127.0.0.1")?;
    }

    Ok(())
}

/// Let players in directly again after the server leaves a network.
pub fn unlink(server: &Path, platform: Platform, online_mode: bool) -> Result<()> {
    match platform {
        Platform::Paper | Platform::Purpur | Platform::Folia => {
            let path = server.join(PAPER_GLOBAL);
            let text = fs::read_to_string(&path).at(&path)?;
            let off = FieldValue {
                section: "proxies.velocity".into(),
                key: "enabled".into(),
                value: Scalar::Bool(false),
            };
            util::write_fresh(&path, config::apply("paper-global.yml", &text, &[off])?.as_bytes())?;
        }
        // FabricProxy-Lite keeps asking for the proxy until the mod is taken out,
        // which is the user's call in the mod list.
        Platform::Fabric => {}
        _ => return Ok(()),
    }

    set_property(server, "online-mode", if online_mode { "true" } else { "false" })?;
    set_property(server, "server-ip", "")
}

pub fn set_property(server: &Path, key: &str, value: &str) -> Result<()> {
    let path = server.join("server.properties");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    let mut done = false;

    for line in text.lines() {
        if line.split('=').next().is_some_and(|k| k.trim() == key) {
            if !done {
                lines.push(format!("{key}={value}"));
            }
            done = true;
        } else {
            lines.push(line.to_owned());
        }
    }

    if !done {
        lines.push(format!("{key}={value}"));
    }

    util::write_fresh(&path, (lines.join("\n") + "\n").as_bytes())
}

pub fn port(server: &Path) -> Option<u16> {
    crate::process::property(server, "server-port")?.parse().ok()
}

fn load(proxy: &Path) -> Result<DocumentMut> {
    let path = proxy.join(VELOCITY);
    let text = fs::read_to_string(&path).map_err(|_| Error::new(Code::NotStarted, VELOCITY))?;

    text.parse()
        .map_err(|e| Error::new(Code::BadConfig, format!("{VELOCITY}: {e}")))
}

fn save(proxy: &Path, doc: &DocumentMut) -> Result<()> {
    let path = proxy.join(VELOCITY);
    util::write_fresh(&path, doc.to_string().as_bytes()).inspect_err(|_| {
        let _ = fs::metadata(&path).at(&path);
    })
}

fn secret_file(doc: &DocumentMut) -> String {
    let name = doc
        .get("forwarding-secret-file")
        .and_then(Item::as_str)
        .unwrap_or(SECRET_FILE);

    // The code stays inside the proxy's folder.
    if name.contains(['/', '\\', ':']) || name.starts_with('.') {
        SECRET_FILE.to_owned()
    } else {
        name.to_owned()
    }
}

fn servers(doc: &mut DocumentMut) -> &mut toml_edit::Table {
    if !doc.contains_table("servers") {
        doc["servers"] = toml_edit::table();
    }

    doc["servers"].as_table_mut().expect("just made sure it is a table")
}

/// Keep the try list made of servers that exist, and never empty when some do.
fn sync_order(doc: &mut DocumentMut) {
    let servers = servers(doc);
    let names: Vec<String> = servers
        .iter()
        .filter(|(k, v)| *k != "try" && v.is_str())
        .map(|(k, _)| k.to_owned())
        .collect();
    let mut order: Vec<String> = servers
        .get("try")
        .and_then(Item::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .filter(|n| names.contains(n))
        .collect();

    if order.is_empty()
        && let Some(first) = names.first()
    {
        order.push(first.clone());
    }

    let mut list = Array::new();

    for name in &order {
        list.push(name.as_str());
    }

    // "try" goes last so the servers stay together above it.
    servers.remove("try");
    servers.insert("try", value(list));

    // Velocity refuses to start while a host points at a server that is gone.
    if let Some(hosts) = doc.get_mut("forced-hosts").and_then(Item::as_table_mut) {
        hosts.retain(|_, v| {
            v.as_array().is_some_and(|a| {
                a.iter()
                    .all(|s| s.as_str().is_some_and(|s| names.iter().any(|n| n == s)))
            })
        });
    }
}

fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name != "try"
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));

    if ok {
        Ok(())
    } else {
        Err(Error::new(Code::BadConfig, name))
    }
}

fn check_address(address: &str) -> Result<()> {
    let ok = address.rsplit_once(':').is_some_and(|(host, port)| {
        !host.is_empty() && !host.contains(['"', ' ', '\n']) && port.parse::<u16>().is_ok()
    });

    if ok {
        Ok(())
    } else {
        Err(Error::new(Code::BadConfig, address))
    }
}

fn new_code() -> Result<String> {
    let mut bytes = [0u8; CODE_LENGTH];
    getrandom::fill(&mut bytes).map_err(|e| Error::new(Code::Io, e.to_string()))?;

    Ok(bytes
        .iter()
        .map(|b| char::from(CODE_LETTERS[usize::from(*b) % CODE_LETTERS.len()]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VELOCITY_DEFAULT: &str = r#"# Config version. Do not change this
config-version = "2.7"
bind = "0.0.0.0:25565"
online-mode = true
player-info-forwarding-mode = "NONE"
forwarding-secret-file = "forwarding.secret"

[servers]
# Configure your servers here.
lobby = "127.0.0.1:30066"
factions = "127.0.0.1:30067"
minigames = "127.0.0.1:30068"
try = [
    "lobby"
]

[forced-hosts]
"lobby.example.com" = [
    "lobby"
]
"factions.example.com" = [
    "factions"
]
"minigames.example.com" = [
    "minigames"
]
"#;

    fn proxy() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(VELOCITY), VELOCITY_DEFAULT).unwrap();
        dir
    }

    #[test]
    fn a_fresh_proxy_gets_a_code_and_loses_the_examples() {
        let dir = proxy();
        let code = configure_proxy(dir.path(), false).unwrap();
        let net = read(dir.path()).unwrap();

        assert_eq!(code.len(), CODE_LENGTH);
        assert_eq!(net.code, code);
        assert!(!net.online_mode);
        assert!(net.servers.is_empty());
        assert_eq!(configure_proxy(dir.path(), false).unwrap(), code, "the code is kept");

        let text = fs::read_to_string(dir.path().join(VELOCITY)).unwrap();
        assert!(text.contains("player-info-forwarding-mode = \"modern\""));
        assert!(text.contains("# Config version. Do not change this"), "comments stay");
        assert!(!text.contains("example.com"));
    }

    #[test]
    fn servers_come_and_go_and_the_first_is_tried() {
        let dir = proxy();
        configure_proxy(dir.path(), true).unwrap();

        put_server(dir.path(), "lobby", "127.0.0.1:25566").unwrap();
        let mut doc = load(dir.path()).unwrap();
        doc["forced-hosts"]["play.example.com"] = value(Array::from_iter(["lobby"]));
        save(dir.path(), &doc).unwrap();
        put_server(dir.path(), "survival", "192.168.1.20:25567").unwrap();
        assert_eq!(read(dir.path()).unwrap().order, ["lobby"]);

        set_order(dir.path(), &["survival".into(), "lobby".into()]).unwrap();
        remove_server(dir.path(), "survival").unwrap();
        let net = read(dir.path()).unwrap();

        assert_eq!(
            net.servers,
            [Member {
                name: "lobby".into(),
                address: "127.0.0.1:25566".into()
            }]
        );
        assert_eq!(net.order, ["lobby"]);
        assert!(
            fs::read_to_string(dir.path().join(VELOCITY))
                .unwrap()
                .contains("play.example.com"),
            "a host of a real server stays"
        );
        assert!(put_server(dir.path(), "try", "127.0.0.1:1").is_err());
        assert!(put_server(dir.path(), "x", "nope").is_err());
        assert!(put_server(dir.path(), "a\"b", "127.0.0.1:1").is_err());
    }

    #[test]
    fn a_paper_server_joins_with_the_code() {
        let dir = tempfile::tempdir().unwrap();
        let server = dir.path();
        fs::create_dir(server.join("config")).unwrap();
        fs::write(
            server.join(PAPER_GLOBAL),
            "_version: 31\nproxies:\n  bungee-cord:\n    online-mode: true\n  velocity:\n    enabled: false\n    online-mode: true\n    secret: ''\nscoreboards:\n  x: 1\n",
        )
        .unwrap();
        fs::write(
            server.join("server.properties"),
            "online-mode=true\nserver-port=25566\n",
        )
        .unwrap();
        assert!(!linked(server, Platform::Paper));

        link(server, Platform::Paper, "ABC123", false, true).unwrap();

        assert!(linked(server, Platform::Paper));
        let paper = fs::read_to_string(server.join(PAPER_GLOBAL)).unwrap();
        assert!(paper.contains("  velocity:\n    enabled: true\n    online-mode: false\n    secret: 'ABC123'\n"));
        assert!(
            paper.contains("  bungee-cord:\n    online-mode: true\n"),
            "other settings stay"
        );
        assert_eq!(
            crate::process::property(server, "online-mode").as_deref(),
            Some("false")
        );
        assert_eq!(
            crate::process::property(server, "server-ip").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(port(server), Some(25566));

        unlink(server, Platform::Paper, true).unwrap();

        assert!(!linked(server, Platform::Paper));
        assert_eq!(crate::process::property(server, "online-mode").as_deref(), Some("true"));
        assert_eq!(
            crate::process::property(server, "server-ip"),
            None,
            "empty, so it listens everywhere"
        );
    }

    #[test]
    fn a_server_that_never_started_cannot_join_yet() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(
            link(dir.path(), Platform::Paper, "x", true, true).unwrap_err().code,
            Code::NotStarted
        );
    }
}
