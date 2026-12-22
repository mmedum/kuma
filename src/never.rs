//! The never rules: K010 for secrets and K011 for personal numbers, at the levels and with the
//! allowance list that `.kuma.toml` sets (D-18, D-20).

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::betterleaks;
use crate::check::hex;
use crate::finding::{Finding, Rule, Severity};
use crate::location::STORE_FILE;
use crate::secrets;

/// What a finding of one category does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// The finding refuses the save.
    Block,
    /// The finding shows, and the save goes ahead.
    Warn,
    /// The category is not checked.
    Off,
}

/// The `[never]` table of `.kuma.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The level of the keys, tokens and passwords.
    pub secrets: Level,
    /// The level of card, IBAN and national identity numbers.
    pub personal_numbers: Level,
    /// The SHA-256 of each matched text that the owner allowed as a false alarm.
    pub allowed: BTreeSet<String>,
}

#[derive(Deserialize)]
struct StoreFile {
    never: Option<Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    secrets: Level,
    personal_numbers: Level,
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
pub fn read(store_dir: &Path) -> Result<Settings, String> {
    let file = store_dir.join(STORE_FILE);
    let text = fs::read_to_string(&file).map_err(|error| error.to_string())?;
    parse(&text)
}

/// Reads the `[never]` table from the text of a `.kuma.toml`.
pub fn parse(text: &str) -> Result<Settings, String> {
    let parsed: StoreFile = toml::from_str(text).map_err(|error| error.to_string())?;
    let table = parsed.never.ok_or_else(|| {
        "the table `[never]` is missing; it sets `secrets` and `personal_numbers` to block, warn or off".to_owned()
    })?;
    Ok(Settings {
        secrets: table.secrets,
        personal_numbers: table.personal_numbers,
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
pub fn loosened(old: &Settings, new: &Settings) -> Vec<String> {
    let mut changes = Vec::new();
    for (name, before, after) in [
        ("secrets", old.secrets, new.secrets),
        (
            "personal_numbers",
            old.personal_numbers,
            new.personal_numbers,
        ),
    ] {
        if after.strength() < before.strength() {
            changes.push(format!(
                "{name} goes from {} to {}",
                before.name(),
                after.name()
            ));
        }
    }
    for hash in new.allowed.difference(&old.allowed) {
        changes.push(format!("`allowed` gains {hash}"));
    }
    changes
}

/// The text that takes the place of a message with a value that the never rules found.
pub const LEFT_OUT: &str =
    "the text is left out, because it can repeat a secret or a personal number";

/// The values that the never rules found, so that no message repeats one.
#[derive(Debug, Default)]
pub struct Values(Vec<String>);

impl Values {
    /// Whether `message` holds one of the values. A value of at least 8 letters and digits also
    /// counts when its spaces, its punctuation or its case differ.
    pub fn are_in(&self, message: &str) -> bool {
        let plain = plain(message);
        self.0.iter().any(|value| {
            let short = self::plain(value);
            message.contains(value.as_str())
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
    rule: Rule,
    what: String,
    value: String,
}

/// K010 and K011 in each text, as paths from the store root with their text, and the values that
/// they are about.
///
/// Betterleaks runs only when `secrets` is not off, so a store with secrets off needs no
/// betterleaks.
pub fn findings(
    texts: &[(&Path, &str)],
    settings: &Settings,
) -> Result<(Vec<Finding>, Values), betterleaks::Error> {
    let mut candidates = Vec::new();
    if settings.secrets != Level::Off {
        let bodies: Vec<&str> = texts.iter().map(|(_, text)| *text).collect();
        for hit in betterleaks::scan(&bodies)? {
            candidates.push(Candidate {
                text: hit.text,
                line: hit.line,
                rule: Rule::Secret,
                what: format!("a secret that the Betterleaks rule `{}` matches", hit.rule),
                value: hit.value,
            });
        }
    }
    for (index, (_, text)) in texts.iter().enumerate() {
        for (number, line) in text.lines().enumerate() {
            if settings.secrets != Level::Off {
                for value in secrets::passwords(line) {
                    candidates.push(Candidate {
                        text: index,
                        line: number + 1,
                        rule: Rule::Secret,
                        what: "a password".to_owned(),
                        value: value.to_owned(),
                    });
                }
            }
            if settings.personal_numbers != Level::Off {
                for (name, value) in secrets::personal_numbers(line) {
                    candidates.push(Candidate {
                        text: index,
                        line: number + 1,
                        rule: Rule::PersonalNumber,
                        what: name.to_owned(),
                        value,
                    });
                }
            }
        }
    }
    let mut values = Vec::new();
    let findings = candidates
        .into_iter()
        .filter_map(|candidate| {
            let hash = hex(&Sha256::digest(candidate.value.as_bytes()));
            if settings.allowed.contains(&hash) {
                return None;
            }
            let (level, advice) = match candidate.rule {
                Rule::Secret => (
                    settings.secrets,
                    "keep it in the password manager, and change it at its source",
                ),
                _ => (settings.personal_numbers, "keep it only if the owner stated it"),
            };
            values.push(candidate.value);
            Some(Finding {
                path: texts[candidate.text].0.to_path_buf(),
                line: candidate.line,
                rule: candidate.rule,
                severity: if level == Level::Block {
                    Severity::Error
                } else {
                    Severity::Warning
                },
                message: format!(
                    "the line seems to hold {}; {advice}; for a false alarm, add \"{hash}\" to `allowed` under [never] in {STORE_FILE}, with the owner's yes",
                    candidate.what
                ),
            })
        })
        .collect();
    Ok((findings, Values(values)))
}
