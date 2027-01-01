//! The kinds of a store: a TOML definition and a markdown template per kind, in `kinds/`.
//!
//! A kind chooses among behaviors that the program defines (D-07). The kinds `history` and
//! `source` keep a fixed form, because the size limit and the raw files depend on them.

mod read;
mod template;

pub(crate) use read::load;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

use serde::Deserialize;

use crate::page::finding::Finding;
use crate::page::front_matter::{self, GENERATED, SOURCES, USAGE_WINDOW, VERIFIED};

/// The folder of the kind files, at the store root.
pub(crate) const FOLDER: &str = "kinds";
/// The fields of every item, which no kind declares.
pub(crate) const COMMON_FIELDS: [&str; 6] = [
    "type",
    "title",
    "description",
    "created",
    GENERATED,
    "origin",
];
/// The fields of the Open Knowledge Format that every item can hold, which no kind declares.
const OPTIONAL_FIELDS: [&str; 4] = [TAGS, SOURCES, USAGE_WINDOW, STALE_AFTER];
/// The field with free words that hold for items of any kind.
pub(crate) const TAGS: &str = "tags";
/// The field with the time from which an item has to be looked at again.
pub(crate) const STALE_AFTER: &str = "stale_after";
/// The fields that `kuma new` fills itself, which its option `--field` may not set.
pub(crate) const SET_BY_NEW: [&str; 8] = [
    "type",
    "title",
    "description",
    "created",
    GENERATED,
    "origin",
    "status",
    VERIFIED,
];
/// The field that names the item which takes the place of this one.
pub(crate) const SUPERSEDED_BY: &str = "superseded_by";
/// The field of a source item that names its raw file.
pub(crate) const RESOURCE: &str = "resource";
/// The path fields that the Open Knowledge Format defines. They start with `/`, because another
/// reader takes a path without one from the folder of the item.
pub(crate) const ROOTED_PATHS: [&str; 2] = [SUPERSEDED_BY, RESOURCE];

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FieldType {
    /// Plain text, limited to `values` when the kind lists them.
    Text,
    /// A date written YYYY-MM-DD.
    Date,
    /// The path of a file in the store, written from the store root.
    Path,
    /// A SHA-256 as 64 lowercase hexadecimal digits.
    Sha256,
}

/// The lines of a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Lines {
    /// Any markdown.
    Free,
    /// Text that links to the items that it rests on, and that states no fact itself.
    Linked,
    /// Only dated lines.
    Dated,
    /// Only commitments.
    Commitments,
    /// Only relations: each line starts with a link, and can say after it what the link is for.
    Relation,
}

/// The order of the lines in a dated section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Order {
    /// The newest date on top.
    NewestFirst,
    /// The oldest date on top.
    OldestFirst,
}

impl Order {
    /// Sorts `lines` by their dates. Lines with one date keep their order.
    pub(crate) fn sort<T>(self, lines: &mut [T], date: impl Fn(&T) -> Option<String>) {
        lines.sort_by(|a, b| match self {
            Order::NewestFirst => date(b).cmp(&date(a)),
            Order::OldestFirst => date(a).cmp(&date(b)),
        });
    }
}

/// The rule for the file name of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FileName {
    /// `short-name.md`.
    ShortName,
    /// `YYYY-MM-DD-short-name.md`, with the date of `date_field`.
    Dated,
    /// `<folder>-<name>-<number>.md` after the page; only the kind `history`.
    Numbered,
}

/// What a path in a field or a relation may name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// Any item.
    Item,
    /// An item of the same kind.
    Same,
    /// An item of a page kind.
    Page,
    /// A raw file in `sources/`.
    Raw,
    /// An item of the named kind.
    Kind(String),
}

impl Target {
    /// Whether an item of kind `own` may name `found`, the kind of the item that its path or link
    /// leads to, or a raw file when `raw`.
    pub(crate) fn accepts(&self, own: &Kind, found: Option<&Kind>, raw: bool) -> bool {
        match self {
            Target::Raw => raw,
            Target::Item => found.is_some(),
            Target::Same => found.is_some_and(|found| found.name == own.name),
            Target::Page => found.is_some_and(|found| found.page),
            Target::Kind(name) => found.is_some_and(|found| found.name == *name),
        }
    }

    /// What an item of kind `own` may name, for messages.
    pub(crate) fn describe(&self, own: &Kind) -> String {
        match self {
            Target::Item => "an item".to_owned(),
            Target::Same => format!("a {} item", own.name),
            Target::Page => "a page".to_owned(),
            Target::Raw => "a raw file in `sources/`".to_owned(),
            Target::Kind(name) => format!("a {name}"),
        }
    }
}

/// The stamp of a kind that was copied from a default.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stamp {
    /// The name of the default kind.
    pub default: String,
    /// The revision of the default that was copied.
    pub revision: u32,
}

/// One field that a kind declares.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_field_names, reason = "`type` is a keyword")]
pub(crate) struct Field {
    /// What it holds.
    pub field_type: FieldType,
    /// Whether it holds a list, such as `[a, b]`, rather than one value.
    pub list: bool,
    /// Whether an item must give it a value.
    pub required: bool,
    /// The values that a text field allows; empty allows any text.
    pub values: Vec<String>,
    /// What a path may name.
    pub target: Target,
}

/// What the lines of a section of relations point to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Relations {
    /// What a link may name.
    pub target: Target,
    /// Whether the section holds any number of links, rather than one.
    pub list: bool,
    /// Whether an item must have a link here.
    pub required: bool,
}

/// One section that a kind declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Section {
    /// The text of its `##` heading.
    pub name: String,
    /// What its lines hold.
    pub lines: Lines,
    /// The order of its dated lines.
    pub order: Order,
    /// What goes in it, for Claude.
    pub about: String,
    /// The section that a line moves to when it stops being true.
    pub moves_to: Option<String>,
    /// Whether the date of a line is the day on which to look at something again.
    pub due: bool,
    /// What its links point to; only a section of relations has it.
    pub relations: Option<Relations>,
}

impl Section {
    /// The name of the section as a key of `kuma new --field`, such as `rests_on`.
    pub(crate) fn key(&self) -> String {
        self.name.to_lowercase().replace(' ', "_")
    }
}

/// One kind of item, read from its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kind {
    /// The name, which is the file name and the value of `type`.
    pub name: String,
    /// The default that the kind was copied from, if any.
    pub stamp: Option<Stamp>,
    /// What the kind is, naming the neighboring kind to use instead.
    pub what: String,
    /// When Claude creates one.
    pub when: String,
    /// The file name rule, in words.
    pub name_rule: String,
    /// The folder of its items.
    pub folder: String,
    /// Whether it is a page: a short current part on top and dated lines below.
    pub page: bool,
    /// Whether its items carry `status`.
    pub status: bool,
    /// Whether its items carry `verified`.
    pub verified: bool,
    /// The file name rule.
    pub file_name: FileName,
    /// The field whose date starts a dated file name.
    pub date_field: Option<String>,
    /// The fields that it adds to the common ones.
    pub fields: BTreeMap<String, Field>,
    /// Its sections, in order.
    pub sections: Vec<Section>,
    /// The text of the definition.
    pub definition: String,
    /// The text of the template, if the template can be read.
    pub template: Option<String>,
}

impl Kind {
    /// Whether an item of this kind may hold the field `key`.
    pub(crate) fn allows(&self, key: &str) -> bool {
        COMMON_FIELDS.contains(&key)
            || OPTIONAL_FIELDS.contains(&key)
            || front_matter::is_foreign(key)
            // A source that something newer replaces says so.
            || (key == "status" && (self.status || self.is_source()))
            || (key == VERIFIED && self.verified)
            || self.fields.contains_key(key)
    }

    /// The declared field `key`, if the kind has one.
    pub(crate) fn field(&self, key: &str) -> Option<&Field> {
        self.fields.get(key)
    }

    /// The section with this heading, if the kind declares one.
    pub(crate) fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|section| section.name == name)
    }

    /// What the links in the section with this heading point to, if it holds relations.
    pub(crate) fn relations(&self, name: &str) -> Option<&Relations> {
        self.section(name)?.relations.as_ref()
    }

    /// Whether a section holds linked text.
    pub(crate) fn has_linked_text(&self) -> bool {
        let mut sections = self.sections.iter();
        sections.any(|section| section.lines == Lines::Linked)
    }

    /// Whether its items are topic pages: they hold linked text, and no free text and no field
    /// with words, so that only their dated lines state facts.
    pub(crate) fn is_topic(&self) -> bool {
        let is_free = |section: &Section| section.lines == Lines::Free;
        let has_words = |field: &Field| {
            !field.list && matches!(field.field_type, FieldType::Text | FieldType::Date)
        };
        self.page
            && self.has_linked_text()
            && !self.sections.iter().any(is_free)
            && !self.fields.values().any(has_words)
    }

    /// The sections that take the lines that are no longer true.
    pub(crate) fn earlier(&self) -> BTreeSet<String> {
        let sections = self.sections.iter();
        sections.filter_map(|s| s.moves_to.clone()).collect()
    }

    /// Whether this is the kind `history`, whose items hold lines moved out of a page.
    pub(crate) fn is_history(&self) -> bool {
        self.name == "history"
    }

    /// Whether this is the kind `source`, whose items hold raw material.
    pub(crate) fn is_source(&self) -> bool {
        self.name == "source"
    }
}

/// The kinds of a store, and the findings on its kind files.
#[derive(Debug, Clone, Default)]
#[expect(
    clippy::struct_field_names,
    reason = "the field is the list that the struct is named for"
)]
pub(crate) struct Kinds {
    /// Every kind that could be read, sorted by name.
    pub kinds: Vec<Rc<Kind>>,
    /// The findings on the files in `kinds/`.
    pub findings: Vec<Finding>,
    /// The kind files that could not be read, so their items cannot be checked.
    pub unreadable: Vec<PathBuf>,
}

impl Kinds {
    /// The kind whose folder this is.
    pub(crate) fn by_folder(&self, folder: &str) -> Option<&Rc<Kind>> {
        self.kinds.iter().find(|kind| kind.folder == folder)
    }

    /// The kind with this name.
    pub(crate) fn by_name(&self, name: &str) -> Option<&Rc<Kind>> {
        self.kinds.iter().find(|kind| kind.name == name)
    }

    /// The same, with the reason when there is none.
    pub(crate) fn find(&self, name: &str) -> Result<&Rc<Kind>, NoKind> {
        if let Some(kind) = self.by_name(name) {
            return Ok(kind);
        }
        let definition = definition_path(name);
        if self.unreadable.contains(&definition) {
            return Err(NoKind::Unreadable(definition));
        }
        Err(NoKind::Unknown(name.to_owned(), self.names()))
    }

    /// The names of every kind, for messages.
    pub(crate) fn names(&self) -> String {
        let names: Vec<&str> = self.kinds.iter().map(|kind| kind.name.as_str()).collect();
        names.join(", ")
    }
}

/// Why [`Kinds::find`] returns no kind.
#[derive(Debug)]
pub(crate) enum NoKind {
    /// The store has no kind of this name; the second text names the ones that it has.
    Unknown(String, String),
    /// The kind file cannot be read.
    Unreadable(PathBuf),
}

impl fmt::Display for NoKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoKind::Unknown(kind, names) => {
                write!(f, "the store has no kind `{kind}`; its kinds are {names}")
            }
            NoKind::Unreadable(path) => write!(
                f,
                "{} cannot be read; run `kuma check` to see why",
                path.display()
            ),
        }
    }
}

/// The path of the definition of a kind, from the store root.
pub(crate) fn definition_path(name: &str) -> PathBuf {
    PathBuf::from(format!("{FOLDER}/{name}.toml"))
}

/// The path of the template of a kind, from the store root.
pub(crate) fn template_path(name: &str) -> PathBuf {
    PathBuf::from(format!("{FOLDER}/{name}.md"))
}

/// What to do about a field whose name in the file is not `name`.
pub(crate) fn wrong_name(name: &str) -> String {
    format!(
        "write this field as `{name}`: a field that the Open Knowledge Format does not define starts with `x-kuma-`"
    )
}
