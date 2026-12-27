//! The rules of Kuma's own check, one function per rule.
//!
//! Each function reads one file and returns its findings. The rules for paths in fields, for links
//! on a page and for the links between source items and raw files read the whole store, because a
//! change to one file breaks rules in files that did not change.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

use pulldown_cmark::HeadingLevel;
use regex::Regex;

use crate::body::{self, Body, COMMENTS, Item, Link, LinkForm};
use crate::check;
use crate::finding::{Finding, Rule, Severity};
use crate::front_matter::{self, FrontMatter, ParseError, Value};
use crate::kind::{CommitmentState, Origin, Status, is_date};
use crate::kinds::{FieldType, FileName, Kind, Lines, Order, Target};
use crate::linked;
use crate::links;
use crate::store::{self, Place};

/// The most lines that a page may hold, the field block included.
pub const PAGE_LINES: usize = 500;
/// The most characters that a page may hold.
pub const PAGE_CHARS: usize = 40_000;
/// The most lines that the core may hold.
pub const CORE_LINES: usize = 200;
/// The largest raw file, in bytes: 50 MiB, above which GitHub warns.
/// <https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github>
pub const RAW_BYTES: u64 = 50 * 1024 * 1024;
/// The most characters in the extension of a raw file.
const EXTENSION_CHARS: usize = 16;
/// The raw types that hold no text, whatever their bytes look like.
const BINARY_TYPES: [&str; 9] = [
    "pdf", "png", "jpg", "jpeg", "webp", "gif", "heic", "mp3", "m4a",
];
/// The raw types that hold text, whatever their bytes look like.
const TEXT_TYPES: [&str; 5] = ["txt", "csv", "eml", "html", "json"];

/// The date fields that the program defines; a kind adds its own.
const DATE_FIELDS: [&str; 3] = ["created", "updated", "verified"];

/// One markdown file of the store, read and placed.
#[derive(Debug)]
pub struct Document {
    /// The path from the store root.
    pub path: PathBuf,
    /// Where the file sits, which decides the rules that apply.
    pub place: Place,
    /// The whole text. Bytes that are not UTF-8 read as U+FFFD.
    pub text: String,
    /// Whether the file is valid UTF-8.
    pub utf8: bool,
    /// The field block, or why it cannot be read.
    pub front_matter: Result<FrontMatter, ParseError>,
    /// The body, when the field block can be read.
    pub body: Option<Body>,
    /// The kind of an item.
    pub kind: Option<Rc<Kind>>,
    /// The names of every kind of the store.
    pub kind_names: Rc<Vec<String>>,
}

impl Document {
    /// Reads the field block and the body of `text`.
    pub fn new(
        path: PathBuf,
        place: Place,
        text: String,
        utf8: bool,
        kind: Option<Rc<Kind>>,
        kind_names: Rc<Vec<String>>,
    ) -> Document {
        let front_matter = front_matter::parse(&text);
        let body = front_matter.as_ref().ok().map(|fm| {
            let start = text
                .split_inclusive('\n')
                .take(fm.body_line - 1)
                .map(str::len)
                .sum();
            body::read(&text, start)
        });
        Document {
            path,
            place,
            text,
            utf8,
            front_matter,
            body,
            kind,
            kind_names,
        }
    }

    pub(crate) fn finding(&self, line: usize, rule: Rule, message: String) -> Finding {
        finding_at(&self.path, line, rule, message)
    }

    pub(crate) fn kind(&self) -> Option<&Kind> {
        self.kind.as_deref()
    }

    /// Whether the item is a source whose body is notes.
    pub(crate) fn holds_notes(&self) -> bool {
        self.kind().is_some_and(Kind::is_source)
            && self.front_matter.as_ref().is_ok_and(holds_notes)
    }

    /// The body, for the rules that read the body: the core, the erased list and every item
    /// except a source that holds its raw text.
    fn readable_body(&self) -> Option<&Body> {
        match (self.place, self.kind()) {
            (Place::Core | Place::Erased, _) => self.body.as_ref(),
            (Place::Item(_), Some(kind)) if !kind.is_source() || self.holds_notes() => {
                self.body.as_ref()
            }
            _ => None,
        }
    }
}

/// One file of the store that is not markdown.
#[derive(Debug)]
pub struct RawFile {
    /// The path from the store root.
    pub path: PathBuf,
    /// Whether it sits directly in `sources/`, the only place for raw files.
    pub in_sources: bool,
    /// The size in bytes.
    pub bytes: u64,
    /// The SHA-256 as lowercase hexadecimal digits, unless the file is over [`RAW_BYTES`].
    pub sha256: Option<String>,
    /// The text of a file that holds text, with bytes that are not UTF-8 as U+FFFD.
    pub text: Option<String>,
}

impl RawFile {
    fn extension(&self) -> &str {
        self.path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
    }

    /// Whether the check reads a file of this extension and content as text.
    pub fn holds_text(extension: &str, content: &[u8]) -> bool {
        TEXT_TYPES.contains(&extension) || (!BINARY_TYPES.contains(&extension) && is_text(content))
    }

    /// Whether the check finds what the file says. A coded file can hold no zero byte, and the
    /// check then reads it as text that says nothing.
    pub fn is_readable(extension: &str, content: &[u8]) -> bool {
        !BINARY_TYPES.contains(&extension) && is_plain(&check::decode_text(content))
    }
}

/// Whether `text`, read from a file, is one that a person can read, and not a coded or packed file.
/// Old texts, manuals and logs of a terminal hold some control characters, such as the end mark of
/// DOS, and no text holds the others.
fn is_plain(text: &str) -> bool {
    !text
        .chars()
        .any(|c| matches!(c, '\0'..='\u{06}' | '\u{10}'..='\u{19}' | '\u{1C}'..='\u{1F}'))
}

/// Whether the bytes of a file of an unknown type are text: none is zero, or a byte order mark
/// says that they are UTF-16.
pub(crate) fn is_text(content: &[u8]) -> bool {
    !content.contains(&0) || matches!(content, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..])
}

/// Whether a raw file may have this extension. Any type is kept, and the form keeps its path plain.
pub(crate) fn is_raw_extension(extension: &str) -> bool {
    (1..=EXTENSION_CHARS).contains(&extension.len())
        && extension
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// Whether the body of a source item is notes of Claude, and not the raw text of the source.
pub(crate) fn holds_notes(fields: &FrontMatter) -> bool {
    fields.text("body") == Some("notes")
}

fn finding_at(path: &Path, line: usize, rule: Rule, message: String) -> Finding {
    Finding {
        severity: Severity::Error,
        path: path.to_path_buf(),
        line,
        rule,
        message,
    }
}

/// K001: the field block is missing or cannot be read.
pub fn field_block(doc: &Document) -> Vec<Finding> {
    match &doc.front_matter {
        Ok(_) => Vec::new(),
        Err(error) => vec![doc.finding(error.line, Rule::FieldBlock, error.message.clone())],
    }
}

/// K016: the file is not UTF-8 text.
pub fn not_utf8(doc: &Document) -> Vec<Finding> {
    if doc.utf8 {
        return Vec::new();
    }
    let line = doc
        .text
        .lines()
        .position(|line| line.contains('\u{FFFD}'))
        .map_or(1, |index| index + 1);
    vec![doc.finding(
        line,
        Rule::NotUtf8,
        "the file is not UTF-8 text; save it as UTF-8, or keep text in another encoding as a raw `.txt` file beside a source item".to_owned(),
    )]
}

/// K003: a required field is missing or empty.
pub fn missing_fields(doc: &Document) -> Vec<Finding> {
    let Ok(fm) = &doc.front_matter else {
        return Vec::new();
    };
    let required: Vec<&str> = match (doc.place, doc.kind()) {
        (Place::Core | Place::Erased, _) => vec!["title"],
        (Place::Item(_), Some(kind)) => {
            let mut fields = vec!["type", "title", "summary", "created", "updated", "origin"];
            if kind.status {
                fields.push("status");
            }
            if kind.verified && fm.text("status") == Some("current") {
                fields.push("verified");
            }
            fields.extend(
                kind.fields
                    .iter()
                    .filter(|(_, field)| field.required)
                    .map(|(key, _)| key.as_str()),
            );
            if kind.is_source() && fm.text("file").is_some() {
                fields.push("sha256");
            }
            fields
        }
        _ => Vec::new(),
    };
    required
        .into_iter()
        .filter(|key| match fm.get(key).map(|field| &field.value) {
            Some(Value::Text(_)) => fm.text(key).is_none(),
            Some(Value::List(items)) => items.is_empty(),
            _ => true,
        })
        .map(|key| {
            let line = fm.get(key).map_or(1, |field| field.line);
            let message = match key {
                "verified" => "`verified` is required when `status` is `current`".to_owned(),
                "sha256" => "`sha256` is required when `file` names a raw file".to_owned(),
                _ => format!("the field `{key}` is missing or empty"),
            };
            doc.finding(line, Rule::MissingField, message)
        })
        .collect()
}

/// Whether `value` is a SHA-256 written as 64 lowercase hexadecimal digits.
fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// K004: a field holds a value outside its fixed set, or a date that does not exist.
pub fn unknown_values(doc: &Document) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for field in &fm.fields {
        let key = field.key.as_str();
        let declared = kind.field(key);
        let list = declared.is_some_and(|declared| declared.list);
        let shape = match (&field.value, list) {
            _ if !kind.allows(key) => None,
            (Value::Text(_), true) => Some("a list, such as `[a, b]`"),
            (Value::List(_), false) => Some("one value, not a list"),
            _ => None,
        };
        if let Some(shape) = shape {
            findings.push(doc.finding(
                field.line,
                Rule::UnknownValue,
                format!("`{key}` holds {shape}"),
            ));
        }
        if let (Value::List(items), Some(declared)) = (&field.value, declared)
            && !declared.values.is_empty()
            && let Some(item) = items.iter().find(|item| !declared.values.contains(item))
        {
            findings.push(doc.finding(
                field.line,
                Rule::UnknownValue,
                format!(
                    "the list item `{item}` in `{key}` is not allowed; use {}",
                    quoted(&declared.values)
                ),
            ));
        }
        let Value::Text(value) = &field.value else {
            continue;
        };
        if kind.is_source() && key == "sha256" && fm.text("file").is_none() {
            findings.push(doc.finding(
                field.line,
                Rule::UnknownValue,
                "`sha256` has a value only when `file` names a raw file".to_owned(),
            ));
        }
        let field_type = declared.map(|declared| declared.field_type);
        let values = declared.map_or(&[][..], |declared| declared.values.as_slice());
        let allowed: Option<String> = match key {
            "type" if !doc.kind_names.contains(value) => Some(doc.kind_names.join(", ")),
            "status" if Status::parse(value).is_none() => {
                Some("proposed, current, replaced, rejected or set-aside".to_owned())
            }
            "origin" if Origin::parse(value).is_none() => {
                Some("owner, claude or external".to_owned())
            }
            _ if field_type == Some(FieldType::Sha256) && !is_sha256(value) => {
                Some("64 lowercase hexadecimal digits".to_owned())
            }
            _ if (DATE_FIELDS.contains(&key) || field_type == Some(FieldType::Date))
                && !is_date(value) =>
            {
                Some("a date that exists, as YYYY-MM-DD".to_owned())
            }
            _ if !values.is_empty() && !values.contains(value) => Some(quoted(values)),
            _ => None,
        };
        if let Some(allowed) = allowed {
            findings.push(doc.finding(
                field.line,
                Rule::UnknownValue,
                format!("the value of `{key}` is not allowed; use {allowed}"),
            ));
        }
    }
    findings
}

/// The values of a field for a message, each in backticks, so that no comma joins a value.
fn quoted(values: &[String]) -> String {
    let quoted: Vec<String> = values.iter().map(|value| format!("`{value}`")).collect();
    quoted.join(", ")
}

/// K005: the file is not where the store keeps its kind.
pub fn wrong_folder(doc: &Document) -> Vec<Finding> {
    match (doc.place, &doc.front_matter) {
        (Place::Misplaced, _) => vec![doc.finding(
            1,
            Rule::WrongFolder,
            "an item belongs directly in the folder of its kind, such as `people/`".to_owned(),
        )],
        (Place::Item(_), Ok(fm)) => match (fm.get("type"), doc.kind()) {
            (Some(field), Some(kind)) => match &field.value {
                Value::Text(value) if *value != kind.name && doc.kind_names.contains(value) => {
                    vec![doc.finding(
                        field.line,
                        Rule::WrongFolder,
                        format!("`type` does not match the folder `{}/`", kind.folder),
                    )]
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// K014: a field that the kind does not have.
pub fn unknown_fields(doc: &Document) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    fm.fields
        .iter()
        .filter(|field| !kind.allows(&field.key))
        .map(|field| {
            doc.finding(
                field.line,
                Rule::UnknownField,
                format!("a {} has no field `{}`", kind.name, field.key),
            )
        })
        .collect()
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("a valid pattern"));

/// The date at the start of a name such as `2026-12-20-short-name`, if the name has one.
fn dated_name(stem: &str) -> Option<&str> {
    let (date, rest) = (stem.get(..10)?, stem.get(10..)?);
    (is_date(date) && rest.len() > 1 && rest.starts_with('-')).then_some(date)
}

/// Why `stem`, the file name without its extension, breaks the rule of its place, if it does.
fn name_problem(
    place: Place,
    kind: Option<&Kind>,
    stem: &str,
    fm: Option<&FrontMatter>,
) -> Option<String> {
    if !NAME.is_match(stem) {
        return Some("a file name is lowercase letters, digits and hyphens".to_owned());
    }
    let field = |key: &str| fm.and_then(|fm| fm.text(key));
    let dated = |field_name: &str| -> Option<String> {
        match (dated_name(stem), field(field_name)) {
            (None, _) => Some(format!(
                "the file name starts with the `{field_name}` date, as `YYYY-MM-DD-short-name`"
            )),
            (Some(date), Some(value)) if is_date(value) && date != value => Some(format!(
                "the date in the file name differs from `{field_name}`"
            )),
            _ => None,
        }
    };
    let rule = match (place, kind) {
        (Place::Item(_), Some(kind)) => kind.file_name,
        _ => return None,
    };
    match rule {
        FileName::Dated => dated(
            kind.and_then(|kind| kind.date_field.as_deref())
                .unwrap_or("created"),
        ),
        FileName::Numbered => {
            let page = field("page")?;
            page.strip_suffix(".md")?;
            let prefix = history_stem(page);
            let number = stem
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.strip_prefix('-'));
            let numbered = number.is_some_and(|n| {
                !n.is_empty() && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
            });
            (!numbered).then(|| format!("name the file `{prefix}-<number>.md`, after its page"))
        }
        FileName::ShortName => None,
    }
}

/// The name of the history items of a page, without the number.
pub(crate) fn history_stem(page: &str) -> String {
    page.strip_suffix(".md").unwrap_or(page).replace('/', "-")
}

/// K017: a file name does not follow the naming rule of its folder.
pub fn file_name(doc: &Document) -> Vec<Finding> {
    if !matches!(doc.place, Place::Item(_)) {
        return Vec::new();
    }
    let stem = doc
        .path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    name_problem(doc.place, doc.kind(), stem, doc.front_matter.as_ref().ok())
        .map(|message| doc.finding(1, Rule::FileName, message))
        .into_iter()
        .collect()
}

/// K018: a markdown file directly in a folder that no kind declares. `unreadable` names the kind
/// files that cannot be read, one of which may declare the folder.
pub fn no_kind(doc: &Document, unreadable: &[PathBuf]) -> Vec<Finding> {
    if doc.place != Place::NoKind {
        return Vec::new();
    }
    let folder = doc
        .path
        .parent()
        .map_or_else(String::new, |folder| folder.display().to_string());
    let mut message = format!(
        "no kind declares the folder `{folder}/`; put the item in the folder of its kind, or add the kind in `kinds/`"
    );
    if !unreadable.is_empty() {
        let files: Vec<String> = unreadable
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        let _ = write!(
            message,
            ", and fix {}, which cannot be read",
            files.join(" and ")
        );
    }
    vec![doc.finding(1, Rule::NoKind, message)]
}

/// K002: the body has a level-1 heading, in any form.
pub fn level_one_heading(doc: &Document) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    body.headings
        .iter()
        .filter(|heading| heading.level == HeadingLevel::H1)
        .map(|heading| {
            doc.finding(
                heading.line,
                Rule::LevelOneHeading,
                "the title belongs in the `title` field; use `##` for a section".to_owned(),
            )
        })
        .collect()
}

/// K007: a link in double-bracket form, outside code.
pub fn double_bracket_links(doc: &Document) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    body.links
        .iter()
        .filter(|link| link.form == LinkForm::DoubleBracket)
        .map(|link| {
            doc.finding(
                link.line,
                Rule::DoubleBracketLink,
                "use a relative markdown link, such as `[Jane Doe](../people/jane-doe.md)`"
                    .to_owned(),
            )
        })
        .collect()
}

/// K008: more links in a section than its kind allows. Images do not count.
pub fn too_many_related(doc: &Document) -> Vec<Finding> {
    let (Some(body), Some(kind)) = (doc.readable_body(), doc.kind()) else {
        return Vec::new();
    };
    kind.sections
        .iter()
        .filter_map(|section| {
            let most = section.links?;
            let link = body
                .links
                .iter()
                .filter(|link| link.section == section.name && link.form != LinkForm::Image)
                .nth(most)?;
            Some(doc.finding(
                link.line,
                Rule::TooManyRelated,
                format!("the section `{}` holds at most {most} links", section.name),
            ))
        })
        .collect()
}

/// The form that a dated line must have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineForm {
    /// `- YYYY-MM-DD | text | source`.
    Plain,
    /// `- YYYY-MM-DD | open, done YYYY-MM-DD or dropped YYYY-MM-DD | what | source`.
    Commitment,
    /// Either form; a history item holds commitments that were done or dropped.
    Either,
}

/// The marks that may end a dated line.
const MARKS: [&str; 3] = ["proposed", "set-aside", "claimed"];

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([a-z][a-z0-9+.-]*://|mailto:)[^\s|]+$").expect("a valid pattern")
});

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static DATE_SHAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").expect("a valid pattern"));

/// The form that the lines of `doc` must have where `section` holds them, if they are dated.
fn line_form(doc: &Document, section: &str) -> Option<LineForm> {
    match (doc.place, doc.kind()) {
        (Place::Erased, _) => Some(LineForm::Plain),
        (Place::Item(_), Some(kind)) if kind.is_history() => Some(LineForm::Either),
        (Place::Item(_), Some(kind)) => match kind.section(section).map(|section| section.lines) {
            Some(Lines::Dated) => Some(LineForm::Plain),
            Some(Lines::Commitments) => Some(LineForm::Commitment),
            _ => None,
        },
        _ => None,
    }
}

/// K009: a list item that must be a dated line is not a valid one.
///
/// Every item in a dated section of a page, every item of a history item and of `erased.md` is
/// a dated line, nested items included.
pub fn invalid_dated_lines(doc: &Document) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    body.items
        .iter()
        .filter_map(|item| {
            let form = line_form(doc, &item.section)?;
            dated_line_error(&COMMENTS.replace_all(&item.text, ""), form)
                .map(|message| doc.finding(item.line, Rule::InvalidDatedLine, message))
        })
        .collect()
}

/// K021: a section of dated lines or a history item holds a block that is not a list, such as
/// a paragraph or a table.
pub fn dated_section_content(doc: &Document) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    let whole_file = doc.kind().is_some_and(Kind::is_history);
    // On a page, the words of such a text are guarded like those of free text.
    let below = body.items.iter().filter_map(|item| item.below);
    let below = below.filter(|_| whole_file).map(|line| {
        doc.finding(
            line,
            Rule::DatedSectionContent,
            "this file holds only dated lines; remove the text below a nested list".to_owned(),
        )
    });
    let blocks = body.blocks.iter().filter_map(|block| {
        let message = if whole_file {
            format!("this file holds only dated lines; remove {}", block.what)
        } else if doc.place != Place::Erased && line_form(doc, &block.section).is_some() {
            format!(
                "the section \"{}\" holds only dated lines; move {} to another section",
                block.section, block.what
            )
        } else {
            return None;
        };
        Some(doc.finding(block.line, Rule::DatedSectionContent, message))
    });
    blocks.chain(below).collect()
}

/// K022: the dated lines of a section are not in the order that its kind declares.
///
/// Only the lines of a top-level list count, and a line without a valid date is K009's.
pub fn line_order(doc: &Document) -> Vec<Finding> {
    let (Some(body), Some(kind), Place::Item(_)) = (doc.readable_body(), doc.kind(), doc.place)
    else {
        return Vec::new();
    };
    if kind.is_history() {
        return Vec::new();
    }
    let mut previous: BTreeMap<&str, &str> = BTreeMap::new();
    let mut findings = Vec::new();
    for item in body.items.iter().filter(|item| item.depth == 0) {
        let Some(section) = kind
            .section(&item.section)
            .filter(|section| matches!(section.lines, Lines::Dated | Lines::Commitments))
        else {
            continue;
        };
        let Some(date) = item
            .text
            .strip_prefix("- ")
            .and_then(|rest| rest.split('|').next())
            .map(str::trim)
            .filter(|date| is_date(date))
        else {
            continue;
        };
        if let Some(&before) = previous.get(item.section.as_str()) {
            let (wrong, order) = match section.order {
                Order::NewestFirst => (date > before, "newest first"),
                Order::OldestFirst => (date < before, "oldest first"),
            };
            if wrong {
                findings.push(doc.finding(
                    item.line,
                    Rule::LineOrder,
                    format!(
                        "the lines of \"{}\" go {order}, by their first date; move this line",
                        item.section
                    ),
                ));
                continue;
            }
        }
        previous.insert(&item.section, date);
    }
    findings
}

/// K029: a `##` heading names no section that the kind declares.
///
/// The rules for dated lines and linked text find their section by its name, so a misspelled
/// heading would turn them off. A kind without sections, such as `history`, allows every heading.
pub fn unknown_sections(doc: &Document) -> Vec<Finding> {
    let (Some(body), Some(kind), Place::Item(_)) = (doc.readable_body(), doc.kind(), doc.place)
    else {
        return Vec::new();
    };
    if kind.sections.is_empty() {
        return Vec::new();
    }
    let names: Vec<String> = kind.sections.iter().map(|s| s.name.clone()).collect();
    body.headings
        .iter()
        .filter(|heading| heading.level == HeadingLevel::H2 && kind.section(&heading.text).is_none())
        .map(|heading| {
            doc.finding(
                heading.line,
                Rule::UnknownSection,
                format!(
                    "a {} has no section with this heading; use {}, or a smaller heading in free text",
                    kind.name,
                    quoted(&names)
                ),
            )
        })
        .collect()
}

/// K031: `updated` lies before `created` or `verified`. A date that does not exist is K004's.
pub fn date_order(doc: &Document) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let date = |key: &str| fm.text(key).filter(|date| is_date(date));
    let (Some(field), Some(updated)) = (fm.get("updated"), date("updated")) else {
        return Vec::new();
    };
    ["created", "verified"]
        .into_iter()
        .filter(|key| kind.allows(key) && date(key).is_some_and(|date| date > updated))
        .map(|key| {
            doc.finding(
                field.line,
                Rule::DateOrder,
                format!("`updated` lies before `{key}`; correct the date that is wrong"),
            )
        })
        .collect()
}

/// K024: a proposed line repeats another proposed line of the same item word for word.
///
/// Claude withdraws a proposal that repeats another in other words with `kuma save --withdraw`
/// (D-24); an exact repeat has no place in the item at all.
pub fn duplicate_proposals(doc: &Document) -> Vec<Finding> {
    let (Some(body), Place::Item(_)) = (doc.readable_body(), doc.place) else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    body.items
        .iter()
        .filter(|item| line_form(doc, &item.section).is_some())
        .filter_map(|item| {
            // Each part with comments removed and runs of whitespace read as one.
            let parts: Vec<String> = COMMENTS
                .replace_all(&item.text, "")
                .split('|')
                .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect();
            let proposed = parts.last().is_some_and(|mark| mark == "proposed");
            (proposed && !seen.insert(parts)).then(|| {
                doc.finding(
                    item.line,
                    Rule::DuplicateProposal,
                    "this proposed line repeats one above word for word; delete it".to_owned(),
                )
            })
        })
        .collect()
}

/// Whether `value` is a plain path from the store root to a file, such as `people/jane-doe.md`.
fn is_store_path(value: &str) -> bool {
    let parts: Vec<&str> = value.split('/').collect();
    parts.iter().all(|part| {
        !part.is_empty() && *part != "." && *part != ".." && !part.contains(char::is_whitespace)
    }) && parts
        .last()
        .and_then(|name| name.rsplit_once('.'))
        .is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && !extension.is_empty()
                && extension
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// The address that the source of a dated line gives, without the `<` and `>` that markdown needs
/// around it.
///
/// One without them is valid here, because rumdl refuses it (MD034) and takes a bare `mailto:`.
pub(crate) fn address(source: &str) -> Option<&str> {
    let inner = source
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'));
    match inner {
        Some(inner) => (URL.is_match(inner) && !inner.contains(['<', '>'])).then_some(inner),
        None => URL.is_match(source).then_some(source),
    }
}

/// Whether `value` is a source of a dated line: `owner`, `claude`, a path in the store, or an
/// address (D-22).
pub(crate) fn is_source(value: &str) -> bool {
    value == "owner" || value == "claude" || address(value).is_some() || is_store_path(value)
}

/// The state of a commitment, or why the text is not a state; `None` for text that is not
/// written as a state, such as "open house", which a plain line may hold.
pub(crate) fn read_state(text: &str) -> Option<Result<CommitmentState, ()>> {
    let (word, date) = text
        .split_once(' ')
        .map_or((text, None), |(word, date)| (word, Some(date.trim())));
    let state = CommitmentState::parse(word)?;
    if date.is_some_and(|date| !DATE_SHAPE.is_match(date)) {
        return None;
    }
    Some(match (state, date) {
        (CommitmentState::Open, None) => Ok(state),
        (CommitmentState::Done | CommitmentState::Dropped, Some(date)) if is_date(date) => {
            Ok(state)
        }
        _ => Err(()),
    })
}

/// Why `line` is not a valid dated line of this form, if it is not.
///
/// The line is read from both ends: the date on the left, the mark and the source on the right,
/// so the text between them may hold a `|` (D-22).
fn dated_line_error(line: &str, form: LineForm) -> Option<String> {
    let expected = match form {
        LineForm::Plain => "`- YYYY-MM-DD | text | source`",
        LineForm::Commitment => {
            "`- YYYY-MM-DD | open | what | source`, with `done YYYY-MM-DD` or `dropped YYYY-MM-DD` in place of `open`"
        }
        LineForm::Either => {
            "`- YYYY-MM-DD | text | source` or `- YYYY-MM-DD | done YYYY-MM-DD | what | source`"
        }
    };
    let Some(rest) = line.strip_prefix("- ") else {
        return Some(format!("a dated line starts with `- `: {expected}"));
    };
    let mut parts: Vec<&str> = rest.split('|').map(str::trim).collect();
    if !is_date(parts[0]) {
        return Some(format!(
            "a dated line starts with a date that exists, as YYYY-MM-DD: {expected}"
        ));
    }
    let write = Some(format!("write the line as {expected}"));
    let claimed = parts.last() == Some(&"claimed");
    if parts.iter().any(|part| part.is_empty()) {
        return write;
    }
    if parts.len() > 3 && parts.last().is_some_and(|last| MARKS.contains(last)) {
        parts.pop();
    }
    if parts.len() < 3 {
        return write;
    }
    if !parts.last().is_some_and(|source| is_source(source)) {
        return Some(format!(
            "the source is `owner`, `claude`, the path of a file in the store, or an address such as `<https://example.com/page>`: {expected}"
        ));
    }
    if claimed && matches!(parts.last(), Some(&("owner" | "claude"))) {
        return Some(CLAIM.to_owned());
    }
    let middle = &parts[1..parts.len() - 1];
    let state = if middle.len() > 1 {
        read_state(middle[0])
    } else {
        None
    };
    let valid = match (form, state) {
        (LineForm::Commitment, Some(Ok(_))) | (LineForm::Plain | LineForm::Either, None) => true,
        (LineForm::Either, Some(Ok(state))) => state != CommitmentState::Open,
        _ => false,
    };
    if claimed && valid && matches!(state, Some(Ok(_))) {
        return Some(
            "a commitment cannot carry the mark `claimed`; write what the source says as a line without a state in another section".to_owned(),
        );
    }
    if valid { None } else { write }
}

/// The message for a claim whose source is nothing that claims.
const CLAIM: &str = "the source of a line with the mark `claimed` is a file in `sources/`, an address or a topic page, such as one in `concepts/`; mark what Claude infers `proposed`";

/// K009: the source of a line with the mark `claimed` is a page that is no topic.
pub fn claims_without_source(doc: &Document, index: &Index) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    let is_topic = |source: &str| match index.places.get(Path::new(source)) {
        // The owner can give the default kind free text, and its pages still claim.
        Some(Place::Item(kind)) => {
            let kind = &index.kinds[*kind];
            kind.name == "concept" || kind.is_topic()
        }
        _ => false,
    };
    body.items
        .iter()
        .filter_map(|item| {
            let form = line_form(doc, &item.section)?;
            let line = COMMENTS.replace_all(&item.text, "");
            if dated_line_error(&line, form).is_some() {
                return None;
            }
            let mut parts = line.rsplit('|').map(str::trim);
            let claimed = parts.next() == Some("claimed");
            let source = parts.next()?;
            // A path that names no file is K025's.
            let wrong = index.files.contains(Path::new(source))
                && !source.starts_with("sources/")
                && !is_topic(source);
            (claimed && wrong)
                .then(|| doc.finding(item.line, Rule::InvalidDatedLine, CLAIM.to_owned()))
        })
        .collect()
}

/// The files of the store that the dated lines of `body` name as their source.
///
/// A line counts in every section and also when K009 rejects it, because a relation that is left
/// out looks like none.
pub(crate) fn sources(body: &Body) -> Vec<PathBuf> {
    body.items.iter().filter_map(source_of).collect()
}

/// The path in the store that a dated line names as its source.
pub(crate) fn source_of(item: &Item) -> Option<PathBuf> {
    let line = COMMENTS.replace_all(&item.text, "");
    let (_, line) = line.split_once(' ')?;
    let mut parts: Vec<&str> = line.split('|').map(str::trim).collect();
    while parts.last().is_some_and(|last| MARKS.contains(last)) {
        parts.pop();
    }
    let source = *parts.last()?;
    (parts.len() >= 3
        && DATE_SHAPE.is_match(parts[0])
        && !source.contains(':')
        && is_store_path(source))
    .then(|| PathBuf::from(source))
}

/// K012: a page over 500 lines or 40,000 characters.
pub fn page_too_long(doc: &Document) -> Vec<Finding> {
    if !doc.kind().is_some_and(|kind| kind.page) {
        return Vec::new();
    }
    let lines = doc.text.lines().count();
    let chars = doc.text.chars().count();
    if lines > PAGE_LINES || chars > PAGE_CHARS {
        vec![doc.finding(
            1,
            Rule::PageTooLong,
            format!(
                "the page has {lines} lines and {chars} characters, over {PAGE_LINES} or {PAGE_CHARS}; move its oldest entries to a history item"
            ),
        )]
    } else {
        Vec::new()
    }
}

/// K013: the core over 200 lines.
pub fn core_too_long(doc: &Document) -> Vec<Finding> {
    let lines = doc.text.lines().count();
    if doc.place == Place::Core && lines > CORE_LINES {
        vec![doc.finding(
            1,
            Rule::CoreTooLong,
            format!("the core has {lines} lines, over {CORE_LINES}"),
        )]
    } else {
        Vec::new()
    }
}

/// Every rule that reads one markdown file.
pub const DOCUMENT_RULES: [fn(&Document) -> Vec<Finding>; 19] = [
    field_block,
    not_utf8,
    missing_fields,
    unknown_values,
    wrong_folder,
    unknown_fields,
    file_name,
    level_one_heading,
    double_bracket_links,
    too_many_related,
    invalid_dated_lines,
    dated_section_content,
    line_order,
    duplicate_proposals,
    unknown_sections,
    date_order,
    half_replacement,
    page_too_long,
    core_too_long,
];

/// K005, K015 and K017 on one raw file: its place, its type, its size and its name.
pub fn raw_file(raw: &RawFile) -> Vec<Finding> {
    let at = |rule: Rule, message: String| finding_at(&raw.path, 1, rule, message);
    if !raw.in_sources {
        return vec![at(
            Rule::WrongFolder,
            "only markdown items belong here; a raw file goes in `sources/`, beside the source item that names it".to_owned(),
        )];
    }
    let mut findings = Vec::new();
    if !is_raw_extension(raw.extension()) {
        findings.push(at(
            Rule::RawFile,
            format!(
                "a raw file has an extension of 1 to {EXTENSION_CHARS} lowercase letters and digits, such as `pdf`"
            ),
        ));
    }
    if raw.bytes > RAW_BYTES {
        findings.push(at(
            Rule::RawFile,
            format!(
                "the file has {} bytes, over the limit of {RAW_BYTES}",
                raw.bytes
            ),
        ));
    }
    let stem = raw
        .path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    if !NAME.is_match(stem) || dated_name(stem).is_none() {
        findings.push(at(
            Rule::FileName,
            "name a raw file `YYYY-MM-DD-short-name` in lowercase, with the `created` date of its item".to_owned(),
        ));
    }
    findings
}

/// K005 on a symlink or a special file, such as a pipe, which the check does not read.
pub fn not_a_file(path: &Path) -> Finding {
    finding_at(
        path,
        1,
        Rule::WrongFolder,
        "a symlink or a special file is no part of the store; put the file itself here".to_owned(),
    )
}

/// K015 across the store: every raw file in `sources/` is named by one source item, and the
/// SHA-256 in that item matches the file.
pub fn raw_links(docs: &[Document], raws: &[RawFile]) -> Vec<Finding> {
    let mut named: BTreeMap<PathBuf, usize> = BTreeMap::new();
    let mut findings = Vec::new();
    for doc in docs {
        let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
            continue;
        };
        if !kind.is_source() {
            continue;
        }
        let Some(file) = fm.text("file") else {
            continue;
        };
        // `Path` compares by components, so `sources/./x.pdf` counts as `sources/x.pdf`.
        *named.entry(PathBuf::from(file)).or_default() += 1;
        let raw = raws.iter().find(|raw| raw.path == Path::new(file));
        let raw_date = raw
            .and_then(|raw| raw.path.file_stem())
            .and_then(|stem| stem.to_str())
            .and_then(dated_name);
        if let (Some(raw), Some(date), Some(created)) = (raw, raw_date, fm.text("created"))
            && is_date(created)
            && date != created
        {
            findings.push(finding_at(
                &raw.path,
                1,
                Rule::FileName,
                "the date in the file name differs from `created` in the source item that names it"
                    .to_owned(),
            ));
        }
        if let (Some(actual), Some(field)) =
            (raw.and_then(|raw| raw.sha256.as_deref()), fm.get("sha256"))
            && let Value::Text(written) = &field.value
            && is_sha256(written)
            && written != actual
        {
            findings.push(doc.finding(
                field.line,
                Rule::RawFile,
                format!("the raw file has the SHA-256 {actual}; a raw file stays byte for byte as it was added"),
            ));
        }
    }
    for raw in raws.iter().filter(|raw| raw.in_sources) {
        let count = named.get(&raw.path).copied().unwrap_or(0);
        let message = match count {
            0 => "no source item names this file in its `file` field",
            1 => continue,
            _ => "more than one source item names this file in its `file` field",
        };
        findings.push(finding_at(&raw.path, 1, Rule::RawFile, message.to_owned()));
    }
    findings
}

/// Whether a path in a field of an item of kind `own` may name `found`, the kind of the item
/// that it names, or a raw file when `raw`.
fn accepts(target: &Target, own: &Kind, found: Option<&Kind>, raw: bool) -> bool {
    match target {
        Target::Raw => raw,
        Target::Item => found.is_some(),
        Target::Same => found.is_some_and(|found| found.name == own.name),
        Target::Page => found.is_some_and(|found| found.page),
        Target::Kind(name) => found.is_some_and(|found| found.name == *name),
    }
}

fn describe(target: &Target, own: &Kind) -> String {
    match target {
        Target::Item => "an item".to_owned(),
        Target::Same => format!("a {} item", own.name),
        Target::Page => "a page".to_owned(),
        Target::Raw => "a raw file in `sources/`".to_owned(),
        Target::Kind(name) => format!("a {name}"),
    }
}

/// The files of the store that a path in a field may name.
#[derive(Debug, Default)]
pub struct Index {
    /// The place of every markdown file.
    pub places: BTreeMap<PathBuf, Place>,
    /// The `origin` of every item that has one.
    pub origins: BTreeMap<PathBuf, String>,
    /// Every item that waits for the owner's answer, or that the owner rejected.
    pub unconfirmed: BTreeSet<PathBuf>,
    /// Every raw file in `sources/`.
    pub raws: BTreeSet<PathBuf>,
    /// Every file, hidden ones included, which a dated line may name as its source.
    pub files: BTreeSet<PathBuf>,
    /// The kinds, which [`Place::Item`] indexes.
    pub kinds: Vec<Rc<Kind>>,
}

/// The status of `doc`, when its kind carries one.
fn status(doc: &Document) -> Option<&str> {
    doc.kind().filter(|kind| kind.status)?;
    doc.front_matter.as_ref().ok()?.text("status")
}

/// The paths in the field `key` of `doc`, when its kind declares it as a path.
fn paths_in<'a>(doc: &'a Document, key: &str) -> Vec<&'a Path> {
    let declared = doc.kind().and_then(|kind| kind.field(key));
    let (Some(FieldType::Path), Ok(fm)) =
        (declared.map(|field| field.field_type), &doc.front_matter)
    else {
        return Vec::new();
    };
    match fm.get(key).map(|field| &field.value) {
        Some(Value::Text(path)) => vec![Path::new(path)],
        Some(Value::List(paths)) => paths.iter().map(Path::new).collect(),
        _ => Vec::new(),
    }
}

/// K030: an item names itself in `replaces` or `replaced_by`, or is `replaced` and names no item
/// that took its place.
pub fn half_replacement(doc: &Document) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let finding = |key: &str, message: String| {
        let line = fm.get(key).map_or(1, |field| field.line);
        doc.finding(line, Rule::Replacement, message)
    };
    let mut findings: Vec<Finding> = ["replaces", "replaced_by"]
        .into_iter()
        .filter(|key| paths_in(doc, key).contains(&doc.path.as_path()))
        .map(|key| finding(key, format!("`{key}` names the item itself")))
        .collect();
    let names_new = kind
        .field("replaced_by")
        .is_some_and(|field| field.field_type == FieldType::Path);
    if status(doc) == Some("replaced") && names_new && paths_in(doc, "replaced_by").is_empty() {
        findings.push(finding(
            "status",
            "a replaced item names the item that took its place in `replaced_by`; when there is none, delete this item, or ask the owner which status it takes"
                .to_owned(),
        ));
    }
    findings
}

/// K030: an item is `current` although another `current` item names it in `replaces`.
///
/// The finding stands in the old item, so that `kuma new` can create the new one first. A proposed
/// item may name a current one, because the old one holds until the owner's yes.
pub fn two_current(docs: &[Document]) -> Vec<Finding> {
    let current: BTreeMap<&Path, &Document> = docs
        .iter()
        .filter(|doc| status(doc) == Some("current"))
        .map(|doc| (doc.path.as_path(), doc))
        .collect();
    let mut findings = Vec::new();
    for new in current.values() {
        for old in paths_in(new, "replaces") {
            let Some(old) = current.get(old).filter(|old| old.path != new.path) else {
                continue;
            };
            // A target of another kind is K006's.
            let accepted = match (new.kind(), old.kind()) {
                (Some(kind), found) => kind
                    .field("replaces")
                    .is_some_and(|field| accepts(&field.target, kind, found, false)),
                _ => false,
            };
            if !accepted {
                continue;
            }
            let fields = old.front_matter.as_ref().ok();
            let line = fields.and_then(|fields| fields.get("status"));
            findings.push(old.finding(
                line.map_or(1, |field| field.line),
                Rule::Replacement,
                format!(
                    "this item and `{}`, which replaces it, are both `current`; one of them takes another status",
                    store::portable(&new.path).display()
                ),
            ));
        }
    }
    findings
}

/// K023: a path in `rests_on` has no link in the section that the kind declares for it, such as
/// "Sources" on a concept page. A path that names no file is K006's.
pub fn unlisted_rests_on(doc: &Document, index: &Index) -> Vec<Finding> {
    let (Some(kind), Ok(fm), Some(body)) = (doc.kind(), &doc.front_matter, doc.readable_body())
    else {
        return Vec::new();
    };
    let (Some(section), Some(field), Some(declared)) = (
        kind.sections.iter().find(|section| section.lists_rests_on),
        fm.fields.iter().find(|field| field.key == "rests_on"),
        kind.field("rests_on"),
    ) else {
        return Vec::new();
    };
    let folder = doc.path.parent().unwrap_or_else(|| Path::new(""));
    let linked: BTreeSet<PathBuf> = body
        .links
        .iter()
        .filter(|link| link.section == section.name && link.form == LinkForm::Markdown)
        .filter_map(|link| resolve_link(folder, &link.target))
        .collect();
    let paths: Vec<&String> = match &field.value {
        Value::Empty => Vec::new(),
        Value::Text(value) => vec![value],
        Value::List(values) => values.iter().collect(),
    };
    paths
        .into_iter()
        .map(PathBuf::from)
        // A path that K006 rejects gets no second finding here.
        .filter(|path| is_plain_path(&path.to_string_lossy()))
        .filter(|path| {
            let found = match index.places.get(path) {
                Some(Place::Item(position)) => index.kinds.get(*position).map(Rc::as_ref),
                _ => None,
            };
            // Only `file` on a source may name a raw file (K019), so `rests_on` never does.
            accepts(&declared.target, kind, found, false)
        })
        .filter(|path| !linked.contains(path))
        .map(|_| {
            // A message names the field, not the value, because a value may hold a secret.
            doc.finding(
                field.line,
                Rule::UnlistedRestsOn,
                format!(
                    "a path in `rests_on` has no link under \"{}\"; link it there with the passage that it supports",
                    section.name
                ),
            )
        })
        .collect()
}

/// The path from the store root that a relative link in a file of `folder` names, if it names
/// one; a URL, an absolute path, a link above the store root or one with a `\` names none.
pub(crate) fn resolve_link(folder: &Path, target: &str) -> Option<PathBuf> {
    let target = target.split(['#', '?']).next().unwrap_or_default();
    if target.is_empty() || target.starts_with('/') || target.contains(':') {
        return None;
    }
    let mut parts: Vec<String> = folder
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    for part in target.split('/').map(percent_decoded) {
        match part.as_ref() {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            // Only Windows reads it as a separator, so the link would name a file there only.
            part if part.contains('\\') => return None,
            _ => parts.push(part.into_owned()),
        }
    }
    Some(PathBuf::from(parts.join("/")))
}

/// The text with each `%2D` and the like as its character, or as written when that is no UTF-8.
fn percent_decoded(text: &str) -> Cow<'_, str> {
    if !text.contains('%') {
        return Cow::Borrowed(text);
    }
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = tail
            .get(..2)
            .filter(|hex| first == b'%' && hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(hex.unwrap_or(first));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8(bytes).map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Whether `value` is written plainly: no empty part, `.` or `..`, no `/` at either end and no `\`,
/// which separates folders on Windows only.
///
/// It reads the text, not `Path::components`, which drops a `.` inside a path.
pub(crate) fn is_plain_path(value: &str) -> bool {
    !value.contains('\\')
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// K006: a path in a field names no file, or a file of the wrong kind.
pub fn missing_paths(doc: &Document, index: &Index) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for field in &fm.fields {
        let Some(declared) = kind
            .field(&field.key)
            .filter(|declared| declared.field_type == FieldType::Path)
        else {
            continue;
        };
        let target = &declared.target;
        let values: Vec<&String> = match &field.value {
            Value::Empty => Vec::new(),
            Value::Text(value) => vec![value],
            Value::List(values) => values.iter().collect(),
        };
        for value in values {
            let path = Path::new(value.as_str());
            let place = index.places.get(path).copied();
            let found = match place {
                Some(Place::Item(position)) => index.kinds.get(position).map(Rc::as_ref),
                _ => None,
            };
            let raw = index.raws.contains(path);
            let plain = is_plain_path(value);
            // A message names the field, not the value, because a value may hold a secret.
            let key = &field.key;
            let message = if !plain {
                Some(format!(
                    "write the path in `{key}` plainly, without `.`, `..`, `\\` or a `/` at either end"
                ))
            } else if place.is_none() && !raw {
                Some(format!("a path in `{key}` names no file in the store"))
            } else if !accepts(target, kind, found, raw) {
                Some(format!("`{key}` names {}", describe(target, kind)))
            } else {
                None
            };
            if let Some(message) = message {
                findings.push(doc.finding(field.line, Rule::MissingPath, message));
            }
        }
    }
    findings
}

/// K025: the source of a dated line is the path of a file that the store does not hold.
pub fn missing_sources(doc: &Document, index: &Index) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    body.items
        .iter()
        .filter_map(|item| {
            let form = line_form(doc, &item.section)?;
            let line = COMMENTS.replace_all(&item.text, "");
            // A line that K009 rejects gets no second finding here.
            if dated_line_error(&line, form).is_some() {
                return None;
            }
            let mut parts: Vec<&str> = line.split('|').map(str::trim).collect();
            if parts.len() > 3 && parts.last().is_some_and(|last| MARKS.contains(last)) {
                parts.pop();
            }
            let source = *parts.last()?;
            let is_path = !matches!(source, "owner" | "claude") && address(source).is_none();
            (is_path && !index.files.contains(Path::new(source))).then(|| {
                // The path is left out, because it may hold a secret.
                doc.finding(
                    item.line,
                    Rule::MissingSource,
                    "the source of this line is a path that names no file in the store; correct the path, and write an address as `<https://example.com/page>`. When the file was deleted, delete the line too, or name `owner` as the source when the owner confirms it".to_owned(),
                )
            })
        })
        .collect()
}

/// K032: a link on a page names a file that the store does not hold. K027 reads the notes of a
/// source, and K028 reads linked text.
///
/// With `selected`, a page outside it is reported only for a link to a selected file or its folder,
/// because a deletion breaks links in files that did not change.
pub fn missing_links(doc: &Document, index: &Index, selected: Option<&[PathBuf]>) -> Vec<Finding> {
    let Some(body) = doc
        .body
        .as_ref()
        .filter(|_| !doc.holds_notes() && !links::holds_raw_text(doc))
    else {
        return Vec::new();
    };
    let folder = doc.path.parent().unwrap_or_else(|| Path::new(""));
    let selected = selected.filter(|paths| !paths.contains(&doc.path));
    let is_linked_text = |link: &Link| {
        doc.kind()
            .is_some_and(|kind| linked::is_linked(kind, &link.section))
    };
    let is_missing = |target: &PathBuf| {
        // A link can name a folder of the store.
        !index.files.iter().any(|file| file.starts_with(target))
            && selected.is_none_or(|paths| paths.iter().any(|path| path.starts_with(target)))
    };
    body.links
        .iter()
        .filter(|link| link.form != LinkForm::DoubleBracket && !is_linked_text(link))
        .filter(|link| match resolve_link(folder, &link.target) {
            Some(path) => is_missing(&path),
            // An HTML link has an empty target, and an address and a place on the page name no file.
            None => {
                selected.is_none()
                    && !link.target.is_empty()
                    && !link.target.contains(':')
                    && !link.target.starts_with('#')
            }
        })
        .map(|link| {
            // The path is left out, because it may hold a secret.
            doc.finding(
                link.line,
                Rule::MissingLink,
                "a link on this page names no file in the store; correct it, such as `[Jane Doe](../people/jane-doe.md)`, write an address as `<https://example.com/page>`, or delete the link when the file was deleted".to_owned(),
            )
        })
        .collect()
}

/// K027: a link in the notes of a source names a file that the store does not hold. rumdl does not
/// read `sources/`.
pub fn missing_note_links(doc: &Document, index: &Index) -> Vec<Finding> {
    let Some(body) = doc.body.as_ref().filter(|_| doc.holds_notes()) else {
        return Vec::new();
    };
    let folder = doc.path.parent().unwrap_or_else(|| Path::new(""));
    body.links
        .iter()
        .filter(|link| link.form != LinkForm::DoubleBracket)
        .filter(|link| match resolve_link(folder, &link.target) {
            Some(target) => !index.files.contains(&target),
            // An address and a place on the same page name no file, and an HTML link has no target.
            None => !link.target.contains(':') && !link.target.starts_with('#'),
        })
        .map(|link| {
            // The path is left out, because it may hold a secret.
            doc.finding(
                link.line,
                Rule::MissingNoteLink,
                "a link in these notes names no file in the store; correct it, such as `[Jane Doe](../people/jane-doe.md)`, or delete it when the file was deleted".to_owned(),
            )
        })
        .collect()
}

/// K004 across the store: a history item takes `origin` from its page.
pub fn history_origin(doc: &Document, index: &Index) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    if !kind.is_history() {
        return Vec::new();
    }
    let (Some(field), Some(page)) = (fm.get("origin"), fm.text("page")) else {
        return Vec::new();
    };
    match (&field.value, index.origins.get(Path::new(page))) {
        (Value::Text(origin), Some(page_origin)) if origin != page_origin => {
            vec![doc.finding(
                field.line,
                Rule::UnknownValue,
                format!("a history item takes `origin` from its page, which has `{page_origin}`"),
            )]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{LineForm, dated_line_error};

    /// Lines with their form and whether they are valid, from "Dated lines" in docs/format.md.
    const DATED_LINES: [(&str, LineForm, bool); 53] = [
        (
            "- 2026-12-01 | x | <https://a.example/b>",
            LineForm::Plain,
            true,
        ),
        (
            "- 2026-12-01 | x | <mailto:jane@example.com>",
            LineForm::Plain,
            true,
        ),
        (
            "- 2026-12-01 | x | <https://a.example/b",
            LineForm::Plain,
            false,
        ),
        (
            "- 2026-12-01 | x | <https://a.example/b>c>",
            LineForm::Plain,
            false,
        ),
        (
            "- 2026-12-01 | x | <people/jane-doe.md>",
            LineForm::Plain,
            false,
        ),
        (
            "- 2026-12-01 | x | [a](https://a.example/b)",
            LineForm::Plain,
            false,
        ),
        (
            "- 2026-12-01 | x | www.example.com/b",
            LineForm::Plain,
            false,
        ),
        ("- 2026-12-01 | text | owner", LineForm::Plain, true),
        (
            "- 2026-12-01 | text | owner | proposed",
            LineForm::Plain,
            true,
        ),
        (
            "- 2026-12-01 | text | owner | set-aside",
            LineForm::Plain,
            true,
        ),
        ("- 2026-12-01 | a | b | owner", LineForm::Plain, true),
        (
            "- 2026-12-01 | text | https://mail.example/m/1",
            LineForm::Plain,
            true,
        ),
        (
            "- 2026-12-01 | text | sources/2026-12-20-letter.md",
            LineForm::Plain,
            true,
        ),
        ("- 2026-12-01 | text | session", LineForm::Plain, false),
        ("- 2026-12-01 | text | claude", LineForm::Plain, true),
        (
            "- 2026-12-01 | open | what | claude",
            LineForm::Commitment,
            true,
        ),
        (
            "- 2026-12-01 | done 2026-12-02 | what | claude",
            LineForm::Either,
            true,
        ),
        (
            "- 2026-12-01 | text | owner | maybe",
            LineForm::Plain,
            false,
        ),
        ("- 2026-12-01 | text | owner |", LineForm::Plain, false),
        ("- 2026-12-01 |  | owner", LineForm::Plain, false),
        ("- 2026-12-01 | text", LineForm::Plain, false),
        ("* 2026-12-01 | text | owner", LineForm::Plain, false),
        ("- 2026-02-30 | text | owner", LineForm::Plain, false),
        (
            "- 2026-12-01 | done 2026-12-02 | boards | owner",
            LineForm::Plain,
            false,
        ),
        (
            "- 2026-12-01 | open | boards | owner",
            LineForm::Commitment,
            true,
        ),
        (
            "- 2026-12-01 | open | boards | owner | proposed",
            LineForm::Commitment,
            true,
        ),
        (
            "- 2026-12-01 | open | a | b | owner",
            LineForm::Commitment,
            true,
        ),
        (
            "- 2026-12-01 | done 2026-12-02 | boards | owner",
            LineForm::Commitment,
            true,
        ),
        (
            "- 2026-12-01 | dropped 2026-12-02 | boards | owner",
            LineForm::Commitment,
            true,
        ),
        (
            "- 2026-12-01 | done | boards | owner",
            LineForm::Commitment,
            false,
        ),
        (
            "- 2026-12-01 | done 2026-02-30 | boards | owner",
            LineForm::Commitment,
            false,
        ),
        (
            "- 2026-12-01 | maybe | boards | owner",
            LineForm::Commitment,
            false,
        ),
        ("- 2026-12-01 | text | owner", LineForm::Commitment, false),
        ("- 2026-12-01 | text | owner", LineForm::Either, true),
        (
            "- 2026-12-01 | done 2026-12-02 | boards | owner",
            LineForm::Either,
            true,
        ),
        (
            "- 2026-12-01 | dropped 2026-12-02 | boards | owner",
            LineForm::Either,
            true,
        ),
        (
            "- 2026-12-01 | open | boards | owner",
            LineForm::Either,
            false,
        ),
        (
            "- 2026-12-01 | done | boards | owner",
            LineForm::Either,
            false,
        ),
        (
            "- 2026-12-01 | open house | Saturday | owner",
            LineForm::Plain,
            true,
        ),
        (
            "- 2026-12-01 | done with it | for now | owner",
            LineForm::Either,
            true,
        ),
        ("- 2026-12-01 | x | Jane.Doe", LineForm::Plain, false),
        ("- 2026-12-01 | x | note:asked", LineForm::Plain, false),
        (
            "- 2026-12-01 | x | mailto:jane@example.com",
            LineForm::Plain,
            true,
        ),
        ("- 2026-12-01 | x | https://a b", LineForm::Plain, false),
        ("- 2026-12-01 | x | 1a://x", LineForm::Plain, false),
        ("- 2026-12-01 | x | a//b.md", LineForm::Plain, false),
        ("- 2026-12-01 | x | ../x.md", LineForm::Plain, false),
        ("- 2026-12-01 | x | a b.md", LineForm::Plain, false),
        ("- 2026-12-01 | x | a.", LineForm::Plain, false),
        ("- 2026-12-01 | x | a.m-d", LineForm::Plain, false),
        ("- 2026-12-01 | owner", LineForm::Plain, false),
        (
            "- 2026-12-01 | open 2026-12-02 | boards | owner",
            LineForm::Commitment,
            false,
        ),
        ("- 2026-12-01 | open | owner", LineForm::Commitment, false),
    ];

    #[test]
    fn dated_lines_follow_their_form() {
        let cases = DATED_LINES;
        for (line, form, valid) in cases {
            assert_eq!(
                dated_line_error(line, form).is_none(),
                valid,
                "{line:?} as {form:?}: {:?}",
                dated_line_error(line, form)
            );
        }
    }
}
