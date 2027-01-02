//! The rules of Kuma's own check, one function per rule.
//!
//! Each function reads one file and returns its findings. The rules for paths in fields, for links
//! on a page and for the links between source items and raw files read the whole store, because a
//! change to one file breaks rules in files that did not change.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use pulldown_cmark::HeadingLevel;
use regex::Regex;

use crate::check::relations;
use crate::page::body::{Item, Link, LinkForm};
use crate::page::document::{
    self, Document, EXTENSION_CHARS, Index, RAW_BYTES, RawFile, history_stem, is_raw_extension,
};
use crate::page::files::{self, FRONT_PAGE, OKF_VERSION, Place, RESERVED_NAMES};
use crate::page::finding::{Finding, Rule, finding_at};
use crate::page::front_matter::{
    self, Field, FrontMatter, GENERATED, SOURCES, USAGE_WINDOW, VERIFIED, Value,
};
use crate::page::kind::{CommitmentState, Origin, Status, is_date};
use crate::page::kinds::{
    self, FieldType, FileName, Kind, Lines, RESOURCE, ROOTED_PATHS, SUPERSEDED_BY,
};
use crate::page::line::{self, Line};
use crate::page::link;
use crate::page::relation::{self, REPLACES};

/// The most lines that a page may hold, the field block included.
pub(crate) const PAGE_LINES: usize = 500;
/// The most characters that a page may hold.
pub const PAGE_CHARS: usize = 40_000;
/// The most lines that the core may hold.
pub(crate) const CORE_LINES: usize = 200;

/// The date fields that the program defines; a kind adds its own.
const DATE_FIELDS: [&str; 1] = ["created"];

/// K001: the field block is missing or cannot be read.
pub(crate) fn field_block(doc: &Document) -> Vec<Finding> {
    match &doc.front_matter {
        Ok(_) => Vec::new(),
        Err(error) => vec![doc.finding(error.line, Rule::FieldBlock, error.message.clone())],
    }
}

/// K016: the file is not UTF-8 text.
pub(crate) fn not_utf8(doc: &Document) -> Vec<Finding> {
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
pub(crate) fn missing_fields(doc: &Document) -> Vec<Finding> {
    let Ok(fm) = &doc.front_matter else {
        return Vec::new();
    };
    let required: Vec<&str> = match (doc.place, doc.kind()) {
        (Place::Core | Place::Erased | Place::Unsettled, _) => vec!["title"],
        (Place::Front, _) => vec!["title", OKF_KEY],
        (Place::Item(_), Some(kind)) => {
            let mut fields = vec![
                "type",
                "title",
                "description",
                "created",
                GENERATED,
                "origin",
            ];
            if kind.status {
                fields.push("status");
            }
            if kind.verified && fm.status() == Some(Status::Stable) {
                fields.push(VERIFIED);
            }
            fields.extend(
                kind.fields
                    .iter()
                    .filter(|(_, field)| field.required)
                    .map(|(key, _)| key.as_str()),
            );
            if kind.is_source() && fm.text(RESOURCE).is_some() {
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
            Some(Value::Map(_) | Value::Maps(_)) => false,
            _ => true,
        })
        .map(|key| {
            let line = fm.get(key).map_or(1, |field| field.line);
            let message = match key {
                VERIFIED => {
                    format!(
                        "`verified` is required when `status` is `stable`: {}",
                        confirmed_form()
                    )
                }
                "sha256" => {
                    "`x-kuma-sha256` is required when `resource` names a raw file".to_owned()
                }
                _ => format!(
                    "the field `{}` is missing or empty",
                    front_matter::written(key)
                ),
            };
            doc.finding(line, Rule::MissingField, message)
        })
        .collect()
}

/// The form of `verified`, for messages.
fn confirmed_form() -> String {
    let example = front_matter::confirmed_at("2026-12-20T09:30:00Z");
    format!("write who confirmed it and when, as `{example}`")
}

/// Whether `value` is a SHA-256 written as 64 lowercase hexadecimal digits.
fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// K004: a field holds a value outside its fixed set, or a date that does not exist.
pub(crate) fn unknown_values(doc: &Document) -> Vec<Finding> {
    if doc.place == Place::Front {
        return unknown_version(doc);
    }
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for field in &fm.fields {
        let problems = match okf_problem(field) {
            Some(problem) => vec![problem],
            None => [
                wrong_shape(kind, field),
                wrong_list_item(kind, field),
                sha256_without_file(kind, fm, field),
                wrong_value(doc, kind, fm, field),
            ]
            .into_iter()
            .flatten()
            .collect(),
        };
        for problem in problems {
            findings.push(doc.finding(field.line, Rule::UnknownValue, problem));
        }
    }
    findings
}

/// A list where the kind takes one value, or one value where it takes a list.
fn wrong_shape(kind: &Kind, field: &Field) -> Option<String> {
    let key = field.key.as_str();
    if !kind.allows(key) || front_matter::is_foreign(key) {
        return None;
    }
    let takes_list = kind.field(key).is_some_and(|declared| declared.list)
        || [kinds::TAGS, SOURCES].contains(&key);
    let shape = match (&field.value, takes_list) {
        (Value::Text(_), true) => "a list, such as `[a, b]`",
        (Value::List(_), false) => "one value, not a list",
        _ => return None,
    };
    Some(format!("`{}` holds {shape}", front_matter::written(key)))
}

/// An item of a list that the kind does not name.
fn wrong_list_item(kind: &Kind, field: &Field) -> Option<String> {
    let Value::List(items) = &field.value else {
        return None;
    };
    let allowed = &kind.field(&field.key)?.values;
    if allowed.is_empty() {
        return None;
    }
    let item = items.iter().find(|item| !allowed.contains(item))?;
    Some(format!(
        "the list item `{item}` in `{}` is not allowed; use {}",
        front_matter::written(&field.key),
        quoted(allowed)
    ))
}

/// The checksum of a raw file that the source does not name.
fn sha256_without_file(kind: &Kind, fm: &FrontMatter, field: &Field) -> Option<String> {
    let is_left_over = kind.is_source()
        && field.key == "sha256"
        && matches!(field.value, Value::Text(_))
        && fm.text(RESOURCE).is_none();
    is_left_over
        .then(|| "`x-kuma-sha256` has a value only when `resource` names a raw file".to_owned())
}

/// A single value that the program or the kind does not take.
fn wrong_value(doc: &Document, kind: &Kind, fm: &FrontMatter, field: &Field) -> Option<String> {
    let Value::Text(value) = &field.value else {
        return None;
    };
    let key = field.key.as_str();
    let declared = kind.field(key);
    let field_type = declared.map(|declared| declared.field_type);
    let values = declared.map_or(&[][..], |declared| declared.values.as_slice());
    let allowed = match key {
        "type" if !doc.kind_names.contains(value) => doc.kind_names.join(", "),
        "status" if kind.is_source() && fm.status() != Some(Status::Deprecated) => {
            "deprecated, or leave the field out".to_owned()
        }
        "status" if fm.status().is_none() => {
            "draft, stable, deprecated, rejected or set-aside".to_owned()
        }
        "origin" if Origin::parse(value).is_none() => "owner, claude or external".to_owned(),
        _ if field_type == Some(FieldType::Sha256) && !is_sha256(value) => {
            "64 lowercase hexadecimal digits".to_owned()
        }
        _ if (DATE_FIELDS.contains(&key) || field_type == Some(FieldType::Date))
            && !is_date(value) =>
        {
            "a date that exists, as YYYY-MM-DD".to_owned()
        }
        _ if !values.is_empty() && !values.contains(value) => quoted(values),
        _ => return None,
    };
    Some(format!(
        "the value of `{}` is not allowed; use {allowed}",
        front_matter::written(key)
    ))
}

/// What is wrong with a field whose form the Open Knowledge Format gives.
fn okf_problem(field: &Field) -> Option<String> {
    const TIME: &str = "a time that exists, such as `\"2026-12-20T09:30:00Z\"`, or a date";
    if field.value == Value::Empty {
        return None;
    }
    let key = field.key.as_str();
    match (key, &field.value) {
        (VERIFIED, value) => front_matter::confirmation_time(value).is_none().then(|| {
            format!(
                "the value of `{key}` is not allowed; {}, with a time that exists",
                confirmed_form()
            )
        }),
        (GENERATED, value) => front_matter::time_of(value).is_none().then(|| {
            let example = front_matter::written_at("2026-12-20T09:30:00Z");
            format!("`{key}` says who wrote the text and when, as `{example}`")
        }),
        (kinds::STALE_AFTER, Value::Text(text)) if front_matter::is_time(text) => None,
        (kinds::STALE_AFTER, _) => Some(format!("`{key}` holds {TIME}")),
        (USAGE_WINDOW, value) => window_problem(value),
        (SOURCES, Value::List(items)) if items.is_empty() => None,
        (SOURCES, Value::Maps(sources)) => sources.iter().find_map(source_problem),
        (SOURCES, _) => Some(format!(
            "`{key}` is a list of maps, such as `[{{ resource: \"https://example.com/larch\" }}]`"
        )),
        _ => None,
    }
}

/// What is wrong with one entry of `sources`.
fn source_problem(source: &Value) -> Option<String> {
    let Value::Map(entries) = source else {
        return Some("each entry of `sources` is a map".to_owned());
    };
    let Some(resource) = source.entry_text("resource") else {
        return Some("each entry of `sources` names its `resource`, such as an address".to_owned());
    };
    if resource.starts_with('/') || line::is_store_path(resource) {
        return Some(
            "`sources` names what lies outside the store; write a link to an item of the store in the text, such as under \"Rests on\", and a file of the computer as `file:///…`".to_owned(),
        );
    }
    entries.iter().find_map(|(name, value)| {
        let text = source.entry_text(name).unwrap_or("");
        match name.as_str() {
            "resource" | "id" | "title" => None,
            "author" => (!front_matter::is_actor(text)).then(|| {
                "the `author` in `sources` says what it is, such as `human:ann-lee` or `team:oak-weekly`"
                    .to_owned()
            }),
            "last_modified" => (!front_matter::is_time(text))
                .then(|| "the `last_modified` in `sources` is a date or a time that exists".to_owned()),
            "usage_count" => text
                .parse::<u64>()
                .is_err()
                .then(|| "the `usage_count` in `sources` is a whole number".to_owned()),
            USAGE_WINDOW => window_problem(value),
            _ if front_matter::is_foreign(name) => None,
            _ => Some(format!(
                "an entry of `sources` has no `{name}`; it holds resource, id, title, author, last_modified, usage_count and {USAGE_WINDOW}"
            )),
        }
    })
}

/// What is wrong with the time over which uses were counted.
fn window_problem(value: &Value) -> Option<String> {
    let is_time = |name| value.entry_text(name).is_some_and(front_matter::is_time);
    (!is_time("from") || !is_time("to"))
        .then(|| format!("`{USAGE_WINDOW}` is a map with the times `from` and `to`"))
}

/// The field of the front page with the version of the Open Knowledge Format.
const OKF_KEY: &str = "okf_version";

/// K004: the front page names another version than the one that the store format follows.
fn unknown_version(doc: &Document) -> Vec<Finding> {
    let fields = doc.front_matter.as_ref().ok();
    let field = fields.and_then(|fields| fields.get(OKF_KEY));
    let is_other = |value: &Value| !matches!(value, Value::Empty) && value.texts() != [OKF_VERSION];
    field
        .filter(|field| is_other(&field.value))
        .map(|field| {
            doc.finding(
                field.line,
                Rule::UnknownValue,
                format!("the value of `{OKF_KEY}` is not allowed; use \"{OKF_VERSION}\""),
            )
        })
        .into_iter()
        .collect()
}

/// K034: the store has no front page.
pub(crate) fn missing_front_page(index: &Index) -> Option<Finding> {
    let path = Path::new(FRONT_PAGE);
    (!index.files.contains(path)).then(|| {
        finding_at(
            path,
            1,
            Rule::MissingFrontPage,
            format!(
                "the store has no front page, which the Open Knowledge Format needs; put `{FRONT_PAGE}` back from the git history, or write one with the fields `title` and `{OKF_KEY}: \"{OKF_VERSION}\"`"
            ),
        )
    })
}

/// The values of a field for a message, each in backticks, so that no comma joins a value.
fn quoted(values: &[String]) -> String {
    let quoted: Vec<String> = values.iter().map(|value| format!("`{value}`")).collect();
    quoted.join(", ")
}

/// K005: the file is not where the store keeps its kind.
pub(crate) fn wrong_folder(doc: &Document) -> Vec<Finding> {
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
pub(crate) fn unknown_fields(doc: &Document) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let problem = |field: &Field| {
        if !kind.allows(&field.key) {
            return Some(format!("a {} has no field `{}`", kind.name, field.name()));
        }
        field.right_name().map(|name| kinds::wrong_name(&name))
    };
    fm.fields
        .iter()
        .filter_map(|field| Some(doc.finding(field.line, Rule::UnknownField, problem(field)?)))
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
    if RESERVED_NAMES.contains(&stem) {
        return Some(format!(
            "the Open Knowledge Format keeps the name `{stem}.md` for a file that is no item; choose another"
        ));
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

/// K017: a file name does not follow the naming rule of its folder.
pub(crate) fn file_name(doc: &Document) -> Vec<Finding> {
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
pub(crate) fn no_kind(doc: &Document, unreadable: &[PathBuf]) -> Vec<Finding> {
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

/// K007: a link in double-bracket form, outside code.
pub(crate) fn double_bracket_links(doc: &Document) -> Vec<Finding> {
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
pub(crate) fn invalid_dated_lines(doc: &Document) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    body.items
        .iter()
        .filter_map(|item| {
            let form = line_form(doc, &item.section)?;
            dated_line_error(link::folder_of(&doc.path), &item.text, form)
                .map(|message| doc.finding(item.line, Rule::InvalidDatedLine, message))
        })
        .collect()
}

/// K021: a section of dated lines or a history item holds a block that is not a list, such as
/// a paragraph or a table.
pub(crate) fn dated_section_content(doc: &Document) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    let whole_file = doc.kind().is_some_and(Kind::is_history);
    let opening = relations::opening_line(doc);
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
        if opening
            .as_ref()
            .is_some_and(|(line, _)| *line == block.line)
        {
            return None;
        }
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

/// K029: a `##` heading names no section that the kind declares.
///
/// The rules for dated lines and linked text find their section by its name, so a misspelled
/// heading would turn them off. A kind without sections, such as `history`, or with
/// sections for relations only, allows every heading.
pub(crate) fn unknown_sections(doc: &Document) -> Vec<Finding> {
    let (Some(body), Some(kind), Place::Item(_)) = (doc.readable_body(), doc.kind(), doc.place)
    else {
        return Vec::new();
    };
    if kind
        .sections
        .iter()
        .all(|section| section.relations.is_some())
    {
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

/// Why `text`, a list item, is not a valid dated line of this form, if it is not.
fn dated_line_error(folder: &Path, text: &str, form: LineForm) -> Option<String> {
    let expected = match form {
        LineForm::Plain => "`- YYYY-MM-DD | text | source`",
        LineForm::Commitment => {
            "`- YYYY-MM-DD | open | what | source`, with `done YYYY-MM-DD` or `dropped YYYY-MM-DD` in place of `open`"
        }
        LineForm::Either => {
            "`- YYYY-MM-DD | text | source` or `- YYYY-MM-DD | done YYYY-MM-DD | what | source`"
        }
    };
    if !text.starts_with("- ") {
        return Some(format!("a dated line starts with `- `: {expected}"));
    }
    if line::date_of(text).is_none() {
        return Some(format!(
            "a dated line starts with a date that exists, as YYYY-MM-DD: {expected}"
        ));
    }
    let write = Some(format!("write the line as {expected}"));
    let Some(line) = Line::read(folder, "", text) else {
        return write;
    };
    let source = line.source();
    if !line::is_source(source) {
        return Some(format!(
            "the source is `owner`, `claude`, a link to an item such as `[Larch article](../sources/2026-12-01-larch-article.md)`, the path of another file in the store, or an address such as `<https://example.com/page>`: {expected}"
        ));
    }
    if line.claims_nothing() {
        return Some(CLAIM.to_owned());
    }
    let state = line.state();
    // Only inside the text can two `|` stand together, as in `a || b`.
    let what = &line.says()[usize::from(state.is_some())..];
    let ends = [what.first(), what.last()];
    if ends.into_iter().flatten().any(String::is_empty) {
        return write;
    }
    let valid = match (form, state) {
        (LineForm::Commitment, Some(Ok(_))) | (LineForm::Plain | LineForm::Either, None) => true,
        (LineForm::Either, Some(Ok(state))) => state != CommitmentState::Open,
        _ => false,
    };
    if line.claimed && valid && matches!(state, Some(Ok(_))) {
        return Some(
            "a commitment cannot carry the mark `claimed`; write what the source says as a line without a state in another section".to_owned(),
        );
    }
    if valid { None } else { write }
}

/// The item as a dated line, when its place asks for one and K009 finds nothing wrong with it.
fn valid_line(doc: &Document, item: &Item) -> Option<Line> {
    let form = line_form(doc, &item.section)?;
    let folder = link::folder_of(&doc.path);
    if dated_line_error(folder, &item.text, form).is_some() {
        return None;
    }
    Line::read(folder, &item.section, &item.text)
}

/// The message for a claim whose source is nothing that claims.
const CLAIM: &str = "the source of a line with the mark `claimed` is a file in `sources/`, an address or a topic page, such as one in `concepts/`; mark what Claude infers `proposed`";

/// K009: the source of a line with the mark `claimed` is a page that is no topic.
pub(crate) fn claims_without_source(doc: &Document, index: &Index) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    let is_topic = |source: &str| {
        // The owner can give the default kind free text, and its pages still claim.
        let kind = index.kind_of(Path::new(source));
        kind.is_some_and(|kind| kind.name == "concept" || kind.is_topic())
    };
    body.items
        .iter()
        .filter_map(|item| {
            let line = valid_line(doc, item)?;
            let source = line.source();
            // A path that names no file is K025's.
            let wrong = index.files.contains(Path::new(source))
                && !source.starts_with("sources/")
                && !is_topic(source);
            (line.claimed && wrong)
                .then(|| doc.finding(item.line, Rule::InvalidDatedLine, CLAIM.to_owned()))
        })
        .collect()
}

/// K009: the source of a dated line is a raw file, or an item that the line names by a plain path. No
/// other reader of the store takes that path for a link, and the item says what a raw file is.
pub(crate) fn unlinked_sources(doc: &Document, index: &Index) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    let items = body.items.iter().filter(|item| {
        let source = valid_line(doc, item).map(|line| PathBuf::from(line.source()));
        source.is_some_and(|source| {
            let is_item = index.kind_of(&source).is_some();
            index.raws.contains(&source) || (is_item && !line::has_linked_source(item))
        })
    });
    items
        .map(|item| {
            doc.finding(
                item.line,
                Rule::InvalidDatedLine,
                "the source of this line is an item or its raw file, so link to the item, such as `[Larch article](../sources/2026-12-01-larch-article.md)`".to_owned(),
            )
        })
        .collect()
}

/// K012: a page over 500 lines or 40,000 characters.
pub(crate) fn page_too_long(doc: &Document) -> Vec<Finding> {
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
pub(crate) fn core_too_long(doc: &Document) -> Vec<Finding> {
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
pub(crate) const DOCUMENT_RULES: [fn(&Document) -> Vec<Finding>; 14] = [
    field_block,
    not_utf8,
    missing_fields,
    unknown_values,
    wrong_folder,
    unknown_fields,
    file_name,
    double_bracket_links,
    invalid_dated_lines,
    dated_section_content,
    unknown_sections,
    half_replacement,
    page_too_long,
    core_too_long,
];

/// K005, K015 and K017 on one raw file: its place, its type, its size and its name.
pub(crate) fn raw_file(raw: &RawFile) -> Vec<Finding> {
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
            "name a raw file `YYYY-MM-DD-short-name` in lowercase, with the date in `x-kuma-created` of its item".to_owned(),
        ));
    }
    findings
}

/// K005 on a symlink or a special file, such as a pipe, which the check does not read.
pub(crate) fn not_a_file(path: &Path) -> Finding {
    finding_at(
        path,
        1,
        Rule::WrongFolder,
        "a symlink or a special file is no part of the store; put the file itself here".to_owned(),
    )
}

/// K015 across the store: every raw file in `sources/` is named by one source item, and the
/// SHA-256 in that item matches the file.
pub(crate) fn raw_links(docs: &[Document], raws: &[RawFile]) -> Vec<Finding> {
    let mut named: BTreeMap<PathBuf, usize> = BTreeMap::new();
    let mut findings = Vec::new();
    for doc in docs {
        let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
            continue;
        };
        if !kind.is_source() {
            continue;
        }
        let Some(file) = fm.text(RESOURCE).and_then(link::in_field) else {
            continue;
        };
        let raw = raws.iter().find(|raw| raw.path == file);
        *named.entry(file).or_default() += 1;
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
                "the date in the file name differs from `x-kuma-created` in the source item that names it"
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
            0 => "no source item names this file in its `resource` field",
            1 => continue,
            _ => "more than one source item names this file in its `resource` field",
        };
        findings.push(finding_at(&raw.path, 1, Rule::RawFile, message.to_owned()));
    }
    findings
}

/// The status of `doc`, when its kind carries one.
fn status(doc: &Document) -> Option<Status> {
    doc.kind().filter(|kind| kind.allows("status"))?;
    doc.front_matter.as_ref().ok()?.status()
}

/// The items that `doc` replaces, when its kind has a section for them.
fn replaced_by(doc: &Document) -> Vec<PathBuf> {
    let relations = doc.kind().and_then(|kind| kind.relations(REPLACES));
    match doc.body.as_ref().filter(|_| relations.is_some()) {
        Some(body) => relation::targets(&doc.path, body, REPLACES),
        None => Vec::new(),
    }
}

/// K030: an item names itself as the one that it replaces or that takes its place, or it has only one
/// of the status `deprecated` and the item that took its place.
pub(crate) fn half_replacement(doc: &Document) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let finding = |key: &str, message: String| {
        let line = fm.get(key).map_or(1, |field| field.line);
        doc.finding(line, Rule::Replacement, message)
    };
    let mut findings = Vec::new();
    if replaced_by(doc).contains(&doc.path) {
        let body = doc.body.as_ref();
        let item = body.and_then(|body| relation::items(body, REPLACES).next());
        findings.push(doc.finding(
            item.map_or(1, |item| item.line),
            Rule::Replacement,
            format!("the section \"{REPLACES}\" names the item itself"),
        ));
    }
    if kind.field(SUPERSEDED_BY).is_none() {
        return findings;
    }
    let newer = fm.text(SUPERSEDED_BY).and_then(link::in_field);
    let is_not_deprecated = kind.allows("status") && fm.status() != Some(Status::Deprecated);
    if newer.as_ref() == Some(&doc.path) {
        findings.push(finding(
            SUPERSEDED_BY,
            format!("`{SUPERSEDED_BY}` names the item itself"),
        ));
    } else if newer.is_some() && is_not_deprecated {
        findings.push(finding(
            SUPERSEDED_BY,
            format!("an item with `{SUPERSEDED_BY}` also has `status: deprecated`, because other readers follow the one only with the other; set the status, or take the path out while this item still holds"),
        ));
    }
    // A value that is no path in the store is K006's.
    if status(doc) == Some(Status::Deprecated) && fm.text(SUPERSEDED_BY).is_none() {
        findings.push(finding(
            "status",
            "a deprecated item names the item that took its place in `superseded_by`; when there is none, delete this item, or ask the owner which status it takes"
                .to_owned(),
        ));
    }
    findings
}

/// K030: an item is `stable` although another `stable` item names it under "Replaces".
///
/// The finding stands in the old item, so that `kuma new` can create the new one first. A draft may
/// name a stable one, because the old one holds until the owner's yes.
pub(crate) fn two_stable(docs: &[Document]) -> Vec<Finding> {
    let stable: BTreeMap<&Path, &Document> = docs
        .iter()
        .filter(|doc| status(doc) == Some(Status::Stable))
        .map(|doc| (doc.path.as_path(), doc))
        .collect();
    let mut findings = Vec::new();
    for new in stable.values() {
        for old in replaced_by(new) {
            let Some(old) = stable.get(old.as_path()).filter(|old| old.path != new.path) else {
                continue;
            };
            // A target of another kind is K006's.
            let accepted = match (new.kind(), old.kind()) {
                (Some(kind), found) => kind
                    .relations(REPLACES)
                    .is_some_and(|section| section.target.accepts(kind, found, false)),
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
                    "this item and `{}`, which replaces it, are both `stable`; one of them takes another status",
                    files::portable(&new.path).display()
                ),
            ));
        }
    }
    findings
}

/// K006: a path in a field names no file, or a file of the wrong kind.
pub(crate) fn missing_paths(doc: &Document, index: &Index) -> Vec<Finding> {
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
        // A message names the field, not the value, because a value may hold a secret.
        let key = field.name();
        let is_rooted = ROOTED_PATHS.contains(&field.key.as_str());
        for value in field.value.texts() {
            let path = link::in_field(value).unwrap_or_default();
            let found = index.kind_of(&path);
            let raw = index.raws.contains(&path);
            let message = if is_rooted && !value.starts_with('/') {
                Some(format!(
                    "write the path in `{key}` from the root of the store, with a `/` in front, as in `/decisions/2026-12-20-example.md`"
                ))
            } else if is_rooted && !link::is_plain_path(&value[1..]) {
                Some(format!(
                    "write the path in `{key}` plainly, without `.`, `..`, `\\` or a `/` at the end"
                ))
            } else if !is_rooted && !link::is_plain_path(value) {
                Some(format!(
                    "write the path in `{key}` plainly, without `.`, `..`, `\\` or a `/` at either end"
                ))
            } else if !index.places.contains_key(&path) && !raw {
                Some(format!("a path in `{key}` names no file in the store"))
            } else if !target.accepts(kind, found, raw) {
                Some(format!("`{key}` names {}", target.describe(kind)))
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
pub(crate) fn missing_sources(doc: &Document, index: &Index) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    body.items
        .iter()
        .filter_map(|item| {
            // A line that K009 rejects gets no second finding here.
            let line = valid_line(doc, item)?;
            let source = line.source();
            let is_path = !matches!(source, "owner" | "claude") && line::address(source).is_none();
            (is_path && !index.files.contains(Path::new(source))).then(|| {
                // The path is left out, because it may hold a secret.
                doc.finding(
                    item.line,
                    Rule::MissingSource,
                    "the source of this line is a path that names no file in the store; correct the path or the link, and write an address as `<https://example.com/page>`. When the file was deleted, delete the line too, or name `owner` as the source when the owner confirms it".to_owned(),
                )
            })
        })
        .collect()
}

/// K032 and K027: a link on a page, or in the notes of a source, names a file that the store does not
/// hold. K028 reads linked text.
///
/// With `links_of`, a page outside it is reported only for a link to one of its files or their
/// folder, because a deletion breaks links in files that did not change. rumdl does not read
/// `sources/`, so notes are always reported.
pub(crate) fn missing_links(
    doc: &Document,
    index: &Index,
    links_of: Option<&[PathBuf]>,
) -> Vec<Finding> {
    let Some(body) = doc.body.as_ref().filter(|_| !document::holds_raw_text(doc)) else {
        return Vec::new();
    };
    let in_notes = doc.holds_notes();
    let (rule, message) = if in_notes {
        (
            Rule::MissingNoteLink,
            "a link in these notes names no file in the store; correct it, such as `[Jane Doe](../people/jane-doe.md)`, or delete it when the file was deleted",
        )
    } else {
        (
            Rule::MissingLink,
            "a link on this page names no file in the store; correct it, such as `[Jane Doe](../people/jane-doe.md)`, write an address as `<https://example.com/page>`, or delete the link when the file was deleted",
        )
    };
    let folder = link::folder_of(&doc.path);
    let others = links_of.filter(|paths| !in_notes && !paths.contains(&doc.path));
    let is_linked_text = |link: &Link| {
        doc.kind()
            .is_some_and(|kind| document::is_linked(kind, &link.section))
    };
    // K025 reports the source of a valid line, and the rules for relations their links.
    let read_elsewhere = body
        .items
        .iter()
        .filter(|item| valid_line(doc, item).is_some());
    let relations = relations::links(doc, body);
    let is_missing = |target: &PathBuf| {
        // A link can name a folder of the store, and its files come next in the order of paths.
        let next = index.files.range::<PathBuf, _>(target..).next();
        !next.is_some_and(|file| file.starts_with(target))
            && others.is_none_or(|paths| paths.iter().any(|path| path.starts_with(target)))
    };
    document::links_in_text(doc, body, read_elsewhere)
        .into_iter()
        .filter(|link| link.form != LinkForm::DoubleBracket && !is_linked_text(link))
        .filter(|link| {
            !relations
                .iter()
                .any(|relation| std::ptr::eq(*relation, *link))
        })
        .filter(|link| match link::resolve(folder, &link.target) {
            Some(path) => is_missing(&path),
            // An address and a place on the page name no file. An HTML link has an empty target, and
            // notes take none, because nothing else says that it leads nowhere.
            None => {
                others.is_none()
                    && (in_notes || !link.target.is_empty())
                    && !link.target.contains(':')
                    && !link.target.starts_with('#')
            }
        })
        // The path is left out, because it may hold a secret.
        .map(|link| doc.finding(link.line, rule, message.to_owned()))
        .collect()
}

/// K004 across the store: a history item takes `origin` from its page.
pub(crate) fn history_origin(doc: &Document, index: &Index) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    if !kind.is_history() {
        return Vec::new();
    }
    let (Some(field), Some(page)) = (fm.get("origin"), fm.text("page").and_then(link::in_field))
    else {
        return Vec::new();
    };
    match (&field.value, index.origins.get(&page)) {
        (Value::Text(origin), Some(page_origin)) if origin != page_origin => {
            vec![doc.finding(
                field.line,
                Rule::UnknownValue,
                format!(
                    "a history item takes `x-kuma-origin` from its page, which has `{page_origin}`"
                ),
            )]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{LineForm, dated_line_error};

    /// Lines with their form and whether they are valid, from "Dated lines" in docs/format.md.
    const DATED_LINES: [(&str, LineForm, bool); 61] = [
        ("- 2026-12-01 | a || b | owner", LineForm::Plain, true),
        (
            "- 2026-12-01 | open | run a || b | owner | proposed",
            LineForm::Commitment,
            true,
        ),
        ("- 2026-12-01 | | a | owner", LineForm::Plain, false),
        ("- 2026-12-01 | a | | owner", LineForm::Plain, false),
        (
            "- 2026-12-01 | open | | a | owner",
            LineForm::Commitment,
            false,
        ),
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
        (
            "- 2026-12-01 | text | [Letter](../sources/2026-12-20-letter.md)",
            LineForm::Plain,
            true,
        ),
        (
            "- 2026-12-01 | text | [Letter](../../2026-12-20-letter.md)",
            LineForm::Plain,
            false,
        ),
        (
            "- 2026-12-01 | text | see [Letter](../sources/2026-12-20-letter.md)",
            LineForm::Plain,
            false,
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
            let error = dated_line_error(Path::new("people"), line, form);
            assert_eq!(error.is_none(), valid, "{line:?} as {form:?}: {error:?}");
        }
    }
}
