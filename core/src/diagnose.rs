//! Find out from the log why a server did not start.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Cause {
    /// A mod needs another one that is not there, or not in the right version.
    Needs {
        id: String,
        name: String,
        needs: String,
        wrong_version: bool,
    },
    /// Two mods do not work together.
    Conflict { id: String, name: String, with: String },
    /// A mod broke while loading.
    Broken { id: String },
    /// Nobody has agreed to the Minecraft EULA yet.
    Eula,
    /// It never finished starting.
    Timeout,
    /// The last thing that looked like an error.
    Unknown { line: String },
}

// Fabric Loader's own wording, e.g.: Mod 'Just Enough Items' (jei) 30.48.0.244
// requires version 0.6.3 or later of mezz_config, which is missing!
static NEEDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"[Mm]od '([^']+)' \(([^)\s]+)\) .*?requires .*? of (?:mod )?(?:'[^']+' \(([^)\s]+)\)|([\w-]+)), (which is missing|but only the wrong version)",
    )
    .expect("the pattern is fixed")
});
// The resolver's own notes, which stay in English whatever the language, e.g.:
// Reason: [HARD_DEP_NO_CANDIDATE invitation 0.3.1 {depends sqlite-jdbc @ [*]}]
static RESOLVER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"HARD_DEP(_NO_CANDIDATE|_INCOMPATIBLE\w*)? ([\w-]+) \S+ \{depends ([\w-]+) @")
        .expect("the pattern is fixed")
});
static CONFLICT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[Mm]od '([^']+)' \(([^)\s]+)\) .*?is incompatible with .*?(?:'[^']+' \(([^)\s]+)\)|of ([\w-]+),)")
        .expect("the pattern is fixed")
});
static BROKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:provided by '|from mod |Mixin apply for mod )([\w-]+)").expect("the pattern is fixed")
});

/// Lines after which a server never becomes ready, even if its process stays.
pub fn is_fatal(line: &str) -> bool {
    [
        "Failed to start the minecraft server",
        "Failed to load datapacks, can't proceed",
        "Encountered an unexpected exception",
        "Incompatible mods found",
        "Could not execute entrypoint stage",
        "This crash report has been saved to",
    ]
    .iter()
    .any(|f| line.contains(f))
}

pub fn cause(log: &[String]) -> Cause {
    if log.iter().any(|l| l.contains("You need to agree to the EULA")) {
        return Cause::Eula;
    }

    for line in log {
        if let Some(c) = NEEDS.captures(line) {
            return Cause::Needs {
                name: c[1].into(),
                id: c[2].into(),
                needs: c.get(3).or(c.get(4)).map_or("", |m| m.as_str()).into(),
                wrong_version: &c[5] != "which is missing",
            };
        }

        if let Some(c) = CONFLICT.captures(line) {
            return Cause::Conflict {
                name: c[1].into(),
                id: c[2].into(),
                with: c.get(3).or(c.get(4)).map_or("", |m| m.as_str()).into(),
            };
        }
    }

    for line in log {
        if let Some(c) = RESOLVER.captures(line) {
            return Cause::Needs {
                id: c[2].into(),
                name: c[2].into(),
                needs: c[3].into(),
                wrong_version: c.get(1).is_some_and(|m| m.as_str().starts_with("_INCOMPATIBLE")),
            };
        }
    }

    for line in log {
        if let Some(c) = BROKEN.captures(line)
            && (line.contains("entrypoint") || line.contains("failed") || line.contains("Mixin apply"))
        {
            return Cause::Broken { id: c[1].into() };
        }
    }

    let telling = |l: &&String| {
        let trace = l.trim_start().starts_with("at ") || l.trim_start().starts_with("...");

        !trace
            && (l.contains("Caused by:")
                || l.contains("/ERROR]")
                || l.contains("/FATAL]")
                || l.contains("Exception")
                || l.contains("Error:"))
    };

    Cause::Unknown {
        line: log
            .iter()
            .rev()
            .find(telling)
            .or_else(|| log.last())
            .cloned()
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(lines: &[&str]) -> Cause {
        cause(&lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn a_missing_mod() {
        let c = of(&[
            "\t - Mod 'Just Enough Items' (jei) 30.48.0.244 requires version 0.6.3 or later of mezz_config, which is missing!",
        ]);

        assert_eq!(
            c,
            Cause::Needs {
                id: "jei".into(),
                name: "Just Enough Items".into(),
                needs: "mezz_config".into(),
                wrong_version: false
            }
        );
    }

    #[test]
    fn a_wrong_version_of_a_named_mod() {
        let c = of(&[
            "\t - Mod 'Arc' (arc) 21.2.8 requires version 21.2.10 or later of mod 'Knot' (knot), but only the wrong version is present: 21.2.2!",
        ]);

        assert!(matches!(c, Cause::Needs { needs, wrong_version: true, .. } if needs == "knot"));
    }

    #[test]
    fn a_missing_mod_explained_in_another_language() {
        let c = of(&[
            "[main/INFO]: Immediate reason: [HARD_DEP_NO_CANDIDATE invitation 0.3.1 {depends sqlite-jdbc @ [*]}, ROOT_FORCELOAD_SINGLE invitation 0.3.1]",
            "\t - El mod 'Invitation' (invitation) 0.3.1 requiere cualquier versi\u{f3}n de sqlite-jdbc, \u{a1}que no est\u{e1} presente!",
        ]);

        assert!(
            matches!(c, Cause::Needs { id, needs, wrong_version: false, .. } if id == "invitation" && needs == "sqlite-jdbc")
        );
    }

    #[test]
    fn an_eula_nobody_agreed_to() {
        assert_eq!(
            of(&[
                "[main/INFO]: You need to agree to the EULA in order to run the server. Go to eula.txt for more info."
            ]),
            Cause::Eula
        );
    }

    #[test]
    fn fatal_lines_are_told_from_noise() {
        assert!(is_fatal(
            "[main/WARN]: Failed to load datapacks, can't proceed with server load."
        ));
        assert!(!is_fatal("[main/WARN]: Error loading class: a/B"));
    }

    #[test]
    fn a_broken_entrypoint() {
        let c = of(&[
            "[main/INFO]: Loading 138 mods",
            "java.lang.RuntimeException: Could not execute entrypoint stage 'main' due to errors, provided by 'arc' at 'x.Y'!",
        ]);

        assert_eq!(c, Cause::Broken { id: "arc".into() });
    }

    #[test]
    fn otherwise_the_last_error() {
        let c = of(&["fine", "[main/ERROR]: bad thing", "bye"]);

        assert_eq!(
            c,
            Cause::Unknown {
                line: "[main/ERROR]: bad thing".into()
            }
        );
    }
}
