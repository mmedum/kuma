//! The default kinds that `kuma init` copies into a store, and every revision that a stamp may
//! name, so that `kuma kinds` can tell an old default from one that the owner edited (D-05).

use crate::kinds::{self, Kind, KindFile};

/// One revision of one default kind.
#[derive(Debug, Clone, Copy)]
pub struct DefaultKind {
    /// The name of the kind.
    pub name: &'static str,
    /// The revision, counted from 1.
    pub revision: u32,
    /// The text of the definition.
    pub definition: &'static str,
    /// The text of the template.
    pub template: &'static str,
}

macro_rules! revision {
    ($name:literal, $revision:literal) => {
        DefaultKind {
            name: $name,
            revision: $revision,
            definition: include_str!(concat!("../kinds/", $name, ".toml")),
            template: include_str!(concat!("../kinds/", $name, ".md")),
        }
    };
    // An older revision, whose definition and template are in `kinds/old/`.
    ($name:literal, $revision:literal, $old:literal, $template:literal) => {
        DefaultKind {
            name: $name,
            revision: $revision,
            definition: include_str!(concat!("../kinds/old/", $old, ".toml")),
            template: include_str!(concat!("../kinds/old/", $template, ".md")),
        }
    };
}

/// Every revision of every default kind. A revision never changes once a store holds it; a
/// change to a default adds the next revision and keeps the old text here.
pub const REVISIONS: [DefaultKind; 16] = [
    revision!("concept", 1, "concept-1", "concept-1"),
    revision!("concept", 2, "concept-2", "concept-2"),
    revision!("concept", 3),
    revision!("decision", 1),
    revision!("fact", 1),
    revision!("history", 1, "history-1", "history-1"),
    revision!("history", 2),
    revision!("person", 1, "person-1", "person-1"),
    revision!("person", 2, "person-2", "person-2"),
    revision!("person", 3),
    revision!("project", 1, "project-1", "project-1"),
    revision!("project", 2, "project-2", "project-2"),
    revision!("project", 3),
    revision!("source", 1, "source-1", "source-2"),
    revision!("source", 2, "source-2", "source-2"),
    revision!("source", 3),
];

/// The latest revision of each default kind.
pub fn latest() -> Vec<DefaultKind> {
    let mut latest: Vec<DefaultKind> = Vec::new();
    for revision in REVISIONS {
        match latest.iter_mut().find(|known| known.name == revision.name) {
            Some(known) if known.revision < revision.revision => *known = revision,
            Some(_) => {}
            None => latest.push(revision),
        }
    }
    latest
}

/// The files of the latest default kinds, as `kuma init` writes them.
pub fn files() -> Vec<KindFile> {
    latest()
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
pub enum State {
    /// The kind has no stamp: the owner made it.
    Own,
    /// The kind is the latest revision of its default, unedited.
    Current,
    /// The kind is an older revision of its default, unedited.
    Old {
        /// The revision in the store.
        revision: u32,
        /// The latest revision.
        latest: u32,
    },
    /// The kind differs from the revision that its stamp names.
    Edited {
        /// The revision in the stamp.
        revision: u32,
        /// The latest revision.
        latest: u32,
    },
    /// The stamp names a default or a revision that this kuma does not know.
    Unknown,
}

/// How `kind` relates to the defaults. The definition is compared as TOML without its stamp and
/// the template by its lines, so a change of layout alone is no edit.
pub fn state(kind: &Kind) -> State {
    let Some(stamp) = &kind.stamp else {
        return State::Own;
    };
    let Some(latest) = latest()
        .into_iter()
        .find(|known| known.name == stamp.default)
    else {
        return State::Unknown;
    };
    let Some(copied) = REVISIONS
        .iter()
        .find(|known| known.name == stamp.default && known.revision == stamp.revision)
    else {
        return State::Unknown;
    };
    let same = same_definition(&kind.definition, copied.definition)
        && kind
            .template
            .as_deref()
            .is_some_and(|template| same_template(template, copied.template));
    match (same, stamp.revision == latest.revision) {
        (true, true) => State::Current,
        (true, false) => State::Old {
            revision: stamp.revision,
            latest: latest.revision,
        },
        (false, _) => State::Edited {
            revision: stamp.revision,
            latest: latest.revision,
        },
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
    use super::{State, files, state};
    use crate::kinds;

    #[test]
    fn the_defaults_load_without_findings_and_are_current() {
        let loaded = kinds::load(&files());
        assert_eq!(loaded.findings, Vec::new());
        assert_eq!(loaded.kinds.len(), 7);
        for kind in &loaded.kinds {
            assert_eq!(state(kind), State::Current, "{}", kind.name);
        }
    }
}
