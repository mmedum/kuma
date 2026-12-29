//! The default kinds that `kuma init` copies into a store (D-05).

use std::path::PathBuf;

use crate::page::kinds::{self, Kind};

/// One default kind.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DefaultKind {
    /// The name of the kind.
    pub name: &'static str,
    /// The revision, counted from 1.
    pub revision: u32,
    /// The text of the definition.
    pub definition: &'static str,
    /// The text of the template.
    pub template: &'static str,
}

macro_rules! default {
    ($name:literal, $revision:literal) => {
        DefaultKind {
            name: $name,
            revision: $revision,
            definition: include_str!(concat!("../../kinds/", $name, ".toml")),
            template: include_str!(concat!("../../kinds/", $name, ".md")),
        }
    };
}

/// The default kinds. A change to one raises its revision, so that `kuma kinds` can name an older copy.
pub(crate) const KINDS: [DefaultKind; 7] = [
    default!("concept", 4),
    default!("decision", 2),
    default!("fact", 2),
    default!("history", 3),
    default!("person", 4),
    default!("project", 4),
    default!("source", 4),
];

/// The default kinds, as a store without changes holds them.
#[cfg(test)]
pub(crate) fn loaded() -> kinds::Kinds {
    let files: Vec<(PathBuf, String)> = KINDS
        .into_iter()
        .flat_map(|kind| {
            [
                (
                    kinds::definition_path(kind.name),
                    kind.definition.to_owned(),
                ),
                (kinds::template_path(kind.name), kind.template.to_owned()),
            ]
        })
        .collect();
    let files = files.iter();
    kinds::load(files.map(|(path, text)| (path.as_path(), Some(text.as_str()))))
}

/// The files of the default kinds, as `kuma init` writes them.
pub fn files() -> Vec<(PathBuf, Vec<u8>)> {
    KINDS
        .into_iter()
        .flat_map(|kind| {
            [
                (
                    kinds::definition_path(kind.name),
                    kind.definition.as_bytes().to_vec(),
                ),
                (
                    kinds::template_path(kind.name),
                    kind.template.as_bytes().to_vec(),
                ),
            ]
        })
        .collect()
}

/// How a kind of a store relates to the defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// The kind has no stamp: the owner made it.
    Own,
    /// The kind is the latest revision of its default, unedited.
    Current,
    /// The kind comes from an older revision of its default, edited or not.
    Older {
        /// The revision in the stamp.
        revision: u32,
        /// The latest revision.
        latest: u32,
    },
    /// The kind differs from the latest revision, which its stamp names.
    Edited {
        /// The revision in the stamp.
        revision: u32,
    },
    /// The stamp names a default or a revision that this kuma does not know.
    Unknown,
}

/// How `kind` relates to the defaults. The definition is compared as TOML without its stamp and
/// the template by its lines, so a change of layout alone is no edit.
pub(crate) fn state(kind: &Kind) -> State {
    let Some(stamp) = &kind.stamp else {
        return State::Own;
    };
    let Some(default) = KINDS
        .iter()
        .find(|known| known.name == stamp.default && known.revision >= stamp.revision)
    else {
        return State::Unknown;
    };
    let revision = stamp.revision;
    if revision < default.revision {
        return State::Older {
            revision,
            latest: default.revision,
        };
    }
    let is_same = same_definition(&kind.definition, default.definition)
        && kind
            .template
            .as_deref()
            .is_some_and(|template| same_template(template, default.template));
    if is_same {
        State::Current
    } else {
        State::Edited { revision }
    }
}

fn same_definition(store: &str, default: &str) -> bool {
    let read = |text: &str| {
        text.parse::<toml::Table>().ok().map(|mut table| {
            table.remove("stamp");
            table
        })
    };
    matches!((read(store), read(default)), (Some(a), Some(b)) if a == b)
}

fn same_template(store: &str, default: &str) -> bool {
    let lines = |text: &str| -> Vec<String> {
        let mut lines: Vec<String> = text
            .lines()
            .map(|line| line.trim_end().to_owned())
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    };
    lines(store) == lines(default)
}

#[cfg(test)]
mod tests {
    use super::{State, state};

    #[test]
    fn the_defaults_load_without_findings_and_are_current() {
        let loaded = super::loaded();
        assert_eq!(loaded.findings, Vec::new());
        assert_eq!(loaded.kinds.len(), 7);
        for kind in &loaded.kinds {
            assert_eq!(state(kind), State::Current, "{}", kind.name);
        }
    }
}
