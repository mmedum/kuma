//! The never rules: K010 for secrets, at the level and with the allowance list that `.kuma.toml`
//! sets (D-18, D-20).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::check::betterleaks;
use crate::page::files::{self, STORE_FILE};
use crate::page::finding::{Finding, Rule, Severity};
use crate::text::hex;

/// What a finding of one category does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Level {
    /// The finding refuses the save.
    Block,
    /// The finding shows, and the save goes ahead.
    Warn,
    /// The category is not checked.
    Off,
}

/// The `[never]` table of `.kuma.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Settings {
    /// The level of the keys, tokens and passwords.
    pub secrets: Level,
    /// The SHA-256 of each matched text that the owner allowed as a false alarm.
    pub allowed: BTreeSet<String>,
}

impl Settings {
    /// The rules that no other rules are stricter than: secrets block, and nothing is allowed.
    pub(crate) fn strictest() -> Settings {
        Settings {
            secrets: Level::Block,
            allowed: BTreeSet::new(),
        }
    }
}

#[derive(Deserialize)]
struct StoreFile {
    never: Option<Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    secrets: Level,
    #[serde(default)]
    allowed: Vec<Allowed>,
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Allowed(String);

impl TryFrom<String> for Allowed {
    type Error = String;

    fn try_from(value: String) -> Result<Self, String> {
        if value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            Ok(Allowed(value))
        } else {
            Err(
                "each value of `allowed` must be a SHA-256 as 64 lowercase hex characters"
                    .to_owned(),
            )
        }
    }
}

/// Reads the `[never]` table of the store's `.kuma.toml`.
///
/// A missing or broken table is an error, never the defaults (D-31). The message names the line.
pub(crate) fn read(store_dir: &Path) -> Result<Settings, String> {
    let file = store_dir.join(STORE_FILE);
    let text = fs::read_to_string(&file).map_err(|error| error.to_string())?;
    parse(&text)
}

/// Reads the `[never]` table from the text of a `.kuma.toml`.
pub(crate) fn parse(text: &str) -> Result<Settings, String> {
    let parsed: StoreFile = toml::from_str(text).map_err(|error| error.to_string())?;
    let table = parsed.never.ok_or_else(|| {
        "the table `[never]` is missing; it sets `secrets` to block, warn or off".to_owned()
    })?;
    Ok(Settings {
        secrets: table.secrets,
        allowed: table
            .allowed
            .into_iter()
            .map(|Allowed(hash)| hash)
            .collect(),
    })
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Block => "block",
            Level::Warn => "warn",
            Level::Off => "off",
        }
    }

    fn strength(self) -> u8 {
        match self {
            Level::Off => 0,
            Level::Warn => 1,
            Level::Block => 2,
        }
    }
}

/// How `new` loosens the never rules against `old`: a lower level, or a hash added to
/// `allowed`. Tightening is not listed, because it cannot let a secret in (D-32).
pub(crate) fn loosened(old: &Settings, new: &Settings) -> Vec<String> {
    let mut changes = Vec::new();
    if new.secrets.strength() < old.secrets.strength() {
        changes.push(format!(
            "secrets goes from {} to {}",
            old.secrets.name(),
            new.secrets.name()
        ));
    }
    for hash in new.allowed.difference(&old.allowed) {
        changes.push(format!("`allowed` gains {hash}"));
    }
    changes
}

/// The `.kuma.toml` of a store that two sides changed: the stricter level, each allowed hash that a side
/// added, and none that a side took away. The rest stands as in `other`. `None` when a version cannot
/// be read.
pub(crate) fn joined(old: Option<&str>, this: &str, other: &str) -> Option<String> {
    let old = old.map_or(Ok(Settings::strictest()), parse).ok()?;
    let (one, two) = (parse(this).ok()?, parse(other).ok()?);
    let secrets = if one.secrets.strength() > two.secrets.strength() {
        one.secrets
    } else {
        two.secrets
    };
    let taken = |hash: &&String| {
        old.allowed.contains(*hash) && !(one.allowed.contains(*hash) && two.allowed.contains(*hash))
    };
    let allowed = one.allowed.union(&two.allowed);
    let allowed: toml_edit::Array = allowed.filter(|hash| !taken(hash)).collect();
    let mut document: toml_edit::DocumentMut = other.parse().ok()?;
    document["never"]["secrets"] = toml_edit::value(secrets.name());
    document["never"]["allowed"] = toml_edit::value(allowed);
    Some(document.to_string())
}

/// The text that takes the place of a message with a value that the never rules found.
pub(crate) const LEFT_OUT: &str = "the text is left out, because it can repeat a secret";

/// The values that the never rules found, so that no message repeats one.
#[derive(Debug, Default)]
pub struct Values {
    values: BTreeSet<String>,
    /// The kind files with a value, without their extension.
    kinds: BTreeSet<PathBuf>,
}

impl Values {
    /// Whether the message of `finding` must leave its text out: it holds one of the values, or
    /// it is about a kind whose files hold one. A parser can print such a value in another form,
    /// without the cue that the never rules need.
    pub(crate) fn hide(&self, finding: &Finding) -> bool {
        self.kinds.contains(&finding.path.with_extension("")) || self.are_in(&finding.message)
    }

    /// Whether `message` holds one of the values. A value of at least 8 letters and digits also
    /// counts when its spaces, its punctuation or its case differ. An error can
    /// print a value escaped.
    pub(crate) fn are_in(&self, message: &str) -> bool {
        let plain = plain(message);
        self.values.iter().any(|value| {
            let short = self::plain(value);
            message.contains(value.as_str())
                || message.contains(&value.escape_debug().to_string())
                || (short.chars().count() >= 8 && plain.contains(&short))
        })
    }
}

fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

struct Candidate {
    text: usize,
    line: usize,
    what: String,
    value: String,
}

/// K010 in each text, as paths from the store root with their text, and the values that
/// they are about.
///
/// The values in `messages`, the messages of the other findings, are added without a finding. A
/// message can print a value decoded, in a form that no file holds.
///
/// Betterleaks runs only when `secrets` is not off, so a store with secrets off needs no
/// betterleaks.
pub(crate) fn findings(
    texts: &[(&Path, &str)],
    messages: &[&str],
    settings: &Settings,
) -> Result<(Vec<Finding>, Values), betterleaks::Error> {
    let bodies: Vec<&str> = texts
        .iter()
        .map(|(_, text)| *text)
        .chain(messages.iter().copied())
        .collect();
    let mut candidates = Vec::new();
    if settings.secrets != Level::Off {
        for hit in betterleaks::scan(&bodies)? {
            candidates.push(Candidate {
                text: hit.text,
                line: hit.line,
                what: format!("a secret that the Betterleaks rule `{}` matches", hit.rule),
                value: hit.value,
            });
        }
    }
    let mut values = Values::default();
    let findings = candidates
        .into_iter()
        .filter_map(|candidate| {
            let hash = hex(&Sha256::digest(candidate.value.as_bytes()));
            if settings.allowed.contains(&hash) {
                return None;
            }
            values.values.insert(candidate.value);
            let (path, _) = texts.get(candidate.text)?;
            if files::is_kind_file(path) {
                values.kinds.insert(path.with_extension(""));
            }
            Some(Finding {
                path: path.to_path_buf(),
                line: candidate.line,
                rule: Rule::Secret,
                severity: if settings.secrets == Level::Block {
                    Severity::Error
                } else {
                    Severity::Warning
                },
                message: format!(
                    "the line seems to hold {}; keep it in the password manager, and change it at its source; for a false alarm, add \"{hash}\" to `allowed` under [never] in {STORE_FILE}, with the owner's yes",
                    candidate.what
                ),
            })
        })
        .collect();
    Ok((findings, values))
}

#[cfg(test)]
mod tests {
    use super::Values;

    #[test]
    fn a_message_that_prints_a_short_value_escaped_holds_it() {
        let values = Values {
            values: ["a1\"\\b2".to_owned()].into(),
            ..Values::default()
        };
        for (message, held) in [
            (r#"unknown value a1"\b2 here"#, true),
            (r#"unknown value "a1\"\\b2" here"#, true),
            (r#"unknown value "a1b3" here"#, false),
        ] {
            assert_eq!(values.are_in(message), held, "{message}");
        }
    }
}
