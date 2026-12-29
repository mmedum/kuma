//! The words of the facts outside the dated lines, which change only with the owner's yes (D-42).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pulldown_cmark::HeadingLevel;

use crate::page::blocks::{sections, visible};
use crate::page::body::{Body, after_fields};
use crate::page::document;
use crate::page::files::{self, Place};
use crate::page::front_matter::{FrontMatter, Value};
use crate::page::kind::Status;
use crate::page::kinds::{FieldType, Kind, Kinds, Lines, SUPERSEDED_BY};
use crate::page::link;
use crate::page::relation::{self, REPLACES, Relation};

/// What tells which words of a file are facts.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Reader<'a> {
    /// No words outside the dated lines, as in the core.
    Nothing,
    /// The kind of the item.
    Kind(&'a Kind),
    /// A source item.
    Source,
    /// An item whose kind is not known: all of its words.
    Unknown,
}

impl<'a> Reader<'a> {
    /// The reader of the file at this path from the store root. Without the kinds, every item
    /// counts with all of its words.
    pub(crate) fn of(path: &Path, kinds: Option<&'a Kinds>) -> Reader<'a> {
        if path.starts_with("sources") {
            return Reader::Source;
        }
        if let Some(kind) = kinds.and_then(|kinds| files::kind_of(path, kinds)) {
            return Reader::Kind(kind);
        }
        match files::place(path, kinds.unwrap_or(&Kinds::default())) {
            Place::NoKind => Reader::Unknown,
            _ => Reader::Nothing,
        }
    }
}

/// How the words of a file count.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Guard {
    #[default]
    Nothing,
    /// The item is one statement, such as a decision or a fact.
    Statement,
    /// A page: its sections without dated lines, and its fields.
    Page,
    /// The raw text and the raw file of a source.
    Source,
}

/// The words of one version of a file that change only with a yes.
#[derive(Debug, Default, Clone)]
pub(crate) struct Words {
    guard: Guard,
    status: Option<Status>,
    replaced_by: Option<PathBuf>,
    /// What the item replaces.
    replaces: Vec<PathBuf>,
    /// Whether its kind has a section for what the item replaces, or is not known.
    names_replaced: bool,
    /// The values of the fields, each with its key.
    fields: BTreeSet<(String, String)>,
    /// The text of each section, block by block.
    texts: BTreeMap<String, Vec<String>>,
}

/// What a commit does to the words of one file.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Change {
    /// Words that went away.
    pub(crate) gone: usize,
    /// Words that are new or changed, and a `status` that stops being `stable`.
    pub(crate) changed: usize,
}

/// The fields that hold no words of an item whose kind is not known.
const NO_WORDS: [&str; 6] = [
    "created",
    "origin",
    "status",
    "type",
    "stale_after",
    "sha256",
];

impl Words {
    /// Reads the words of the file at `path`, in which `dated` holds the line that each dated line
    /// starts on.
    pub(crate) fn read(
        path: &Path,
        text: &str,
        front_matter: &FrontMatter,
        body: &Body,
        dated: &[usize],
        reader: Reader,
    ) -> Words {
        let (guard, kind) = match reader {
            Reader::Source => (Guard::Source, None),
            Reader::Kind(kind) if kind.page => (Guard::Page, Some(kind)),
            // The lines of a history item have their own rules, because they move there and back.
            Reader::Kind(kind) if !kind.is_history() => (Guard::Statement, Some(kind)),
            Reader::Kind(_) | Reader::Nothing => (Guard::Nothing, None),
            Reader::Unknown => (Guard::Statement, None),
        };
        let mut words = Words {
            guard,
            status: front_matter.status(),
            replaced_by: front_matter.text(SUPERSEDED_BY).and_then(link::in_field),
            replaces: relation::targets(path, body, REPLACES),
            names_replaced: kind.is_none_or(|kind| kind.relations(REPLACES).is_some()),
            ..Words::default()
        };
        match guard {
            Guard::Nothing => {}
            Guard::Source => words.read_source(text, front_matter),
            Guard::Statement | Guard::Page => {
                words.read_fields(front_matter, kind);
                let relations = kind.map_or_else(BTreeMap::new, |kind| relations(kind, path, body));
                words.read_texts(text, front_matter.body_line, dated, &relations, kind);
            }
        }
        words
    }

    /// The raw text of a source, and the hash that stands for its raw file. Notes are no raw text.
    fn read_source(&mut self, text: &str, front_matter: &FrontMatter) {
        if let Some(hash) = front_matter.text("sha256") {
            self.fields.insert(("sha256".to_owned(), hash.to_owned()));
        }
        if !document::holds_notes(front_matter) {
            let raw = after_fields(text, front_matter.body_line).trim();
            if !raw.is_empty() {
                self.texts.insert(String::new(), vec![raw.to_owned()]);
            }
        }
    }

    fn read_fields(&mut self, front_matter: &FrontMatter, kind: Option<&Kind>) {
        for field in &front_matter.fields {
            let Value::Text(value) = &field.value else {
                continue;
            };
            let key = field.key.as_str();
            let holds_words = match (kind, kind.and_then(|kind| kind.field(key))) {
                (_, Some(declared)) => {
                    matches!(declared.field_type, FieldType::Text | FieldType::Date)
                }
                // Claude keeps the title and the description of a page in step with its lines.
                (Some(_), None) => {
                    self.guard == Guard::Statement && matches!(key, "title" | "description")
                }
                (None, None) => {
                    !NO_WORDS.contains(&key)
                        && Path::new(value).extension().is_none_or(|end| end != "md")
                }
            };
            if holds_words {
                self.fields
                    .insert((key.to_owned(), value.trim().to_owned()));
            }
        }
    }

    /// Reads the texts of the sections, in which `relations` holds what each relation says.
    fn read_texts(
        &mut self,
        text: &str,
        body_line: usize,
        dated: &[usize],
        relations: &BTreeMap<usize, Relation>,
        kind: Option<&Kind>,
    ) {
        for (section, block) in sections(text, body_line) {
            let declared = kind.and_then(|kind| kind.section(&section));
            if block.heading == Some(HeadingLevel::H2) {
                // A heading that the kind does not name says something itself.
                if declared.is_none() {
                    self.add_text(&section, format!("## {section}"));
                }
                continue;
            }
            // Linked text says what the linked items say, and is no fact itself.
            if declared.is_some_and(|section| section.lines == Lines::Linked) {
                continue;
            }
            // A relation names a file, which needs no yes, and only its reason says something.
            if let Some(relation) = relations.get(&block.line) {
                if !relation.reason.is_empty() {
                    let reason = visible(&relation.reason);
                    self.add_text(&section, format!("{}: {reason}", relation.target.display()));
                }
                continue;
            }
            // The dated lines have their own rules, and a link alone is no statement.
            let is_dated = dated.contains(&block.line);
            let is_heading = block.heading.is_some() && !block.text.is_empty();
            if !is_dated && (block.says || is_heading) {
                self.add_text(&section, block.text);
            }
        }
    }

    fn add_text(&mut self, section: &str, text: String) {
        self.texts.entry(section.to_owned()).or_default().push(text);
    }

    /// A `status` that is missing counts as `stable`, because nothing says that the item waits.
    fn is_current(&self) -> bool {
        matches!(self.status, None | Some(Status::Stable))
    }

    /// Whether this version, which is `deprecated`, names a `stable` item of the commit that
    /// replaces the item at `path`.
    fn is_replaced(&self, path: &Path, files: &[Pair]) -> bool {
        self.status == Some(Status::Deprecated)
            && files.iter().any(|(other, _, new)| {
                self.replaced_by.as_deref() == Some(*other)
                    && new.is_some_and(|new| {
                        new.is_current()
                            && (!new.names_replaced || new.replaces.iter().any(|old| old == path))
                    })
            })
    }

    /// Whether both versions hold the same words.
    pub(crate) fn are_same(&self, other: &Words) -> bool {
        self.fields == other.fields && self.texts == other.texts
    }

    /// Whether no text of the version needs a yes.
    pub(crate) fn has_no_text(&self) -> bool {
        self.texts.is_empty()
    }

    fn holds(&self, section: &str, text: &str) -> bool {
        let texts = self.texts.get(section);
        texts.is_some_and(|texts| texts.iter().any(|other| other == text))
    }
}

/// The relations of the file at `path`, each with the line that it starts on.
fn relations(kind: &Kind, path: &Path, body: &Body) -> BTreeMap<usize, Relation> {
    let folder = link::folder_of(path);
    let items = body.items.iter();
    items
        .filter(|item| kind.relations(&item.section).is_some())
        .filter_map(|item| Some((item.line, relation::read(folder, &item.text)?)))
        .collect()
}

/// The texts of `a` that `b` lacks, each counted as often as it stands there, and the other ones.
fn split<'a>(a: &'a [String], b: &[String]) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut rest: Vec<&String> = b.iter().collect();
    a.iter().map(String::as_str).partition(|text| {
        let found = rest.iter().position(|other| other == text);
        found.map(|index| rest.remove(index)).is_none()
    })
}

/// One file of a commit: its path, and its words before and after.
pub(crate) type Pair<'a> = (&'a Path, Option<&'a Words>, Option<&'a Words>);

/// What the commit `files` does to the words of its file at `index`.
pub(crate) fn change(files: &[Pair], index: usize) -> Change {
    let (path, old, new) = files[index];
    let Some(old) = old else {
        return Change::default();
    };
    match (old.guard, new) {
        (Guard::Nothing, _) => Change::default(),
        // A source can go away with its file, but what it holds stays as it was added.
        (Guard::Source, new) => {
            let same = new.is_none_or(|new| {
                let texts = &new.texts;
                old.fields.is_subset(&new.fields) && (old.texts.is_empty() || old.texts == *texts)
            });
            Change {
                gone: 0,
                changed: usize::from(!same),
            }
        }
        (Guard::Statement | Guard::Page, _) if !old.is_current() => Change::default(),
        (Guard::Statement, None) => {
            // Two items with the same words can become one.
            let kept = files.iter().filter_map(|(_, _, new)| *new).any(|new| {
                new.guard == old.guard
                    && new.is_current()
                    && new.fields == old.fields
                    && new.texts == old.texts
            });
            Change {
                gone: usize::from(!kept),
                changed: 0,
            }
        }
        (Guard::Statement | Guard::Page, new) => {
            let mut change = compare(files, index, old, new.unwrap_or(&Words::default()));
            if new.is_some_and(|new| !new.is_current() && !new.is_replaced(path, files)) {
                change.changed += 1;
            }
            change
        }
    }
}

/// Compares the fields and the texts of the file at `index`.
fn compare(files: &[Pair], index: usize, old: &Words, new: &Words) -> Change {
    let mut change = Change::default();
    let others = || {
        let all = files.iter().enumerate();
        all.filter(move |(other, _)| *other != index && old.guard == Guard::Page)
            .map(|(_, (_, old, new))| (page(*old), page(*new)))
    };
    let deleted = files[index].2.is_none();
    for field in old.fields.difference(&new.fields) {
        // The page that takes over a deleted one holds the same value.
        let kept =
            deleted && others().any(|(_, new)| new.is_some_and(|w| w.fields.contains(field)));
        change.gone += usize::from(!kept);
    }
    change.changed += new.fields.difference(&old.fields).count();

    let none = Vec::new();
    let sections: BTreeSet<&String> = old.texts.keys().chain(new.texts.keys()).collect();
    for section in sections {
        let before = old.texts.get(section).unwrap_or(&none);
        let after = new.texts.get(section).unwrap_or(&none);
        let (gone, stayed) = split(before, after);
        let (added, still) = split(after, before);
        // The order tells what a text belongs to, such as an item below a heading.
        change.changed += usize::from(stayed != still);
        // A text moved when another page of the commit holds it under the same heading.
        let arrived =
            |text: &&&str| others().any(|(_, new)| new.is_some_and(|new| new.holds(section, text)));
        let left = |text: &&&str| {
            others().any(|(old, new)| {
                old.is_some_and(|old| old.holds(section, text))
                    && new.is_none_or(|new| !new.holds(section, text))
            })
        };
        change.gone += gone.iter().filter(|text| !arrived(text)).count();
        change.changed += added.iter().filter(|text| !left(text)).count();
    }
    change
}

/// The words when they are the facts of a page.
fn page(words: Option<&Words>) -> Option<&Words> {
    words.filter(|words| words.guard == Guard::Page && words.is_current())
}
