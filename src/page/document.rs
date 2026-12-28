//! A file of the store as it was read once, and what its fields, lines and links say.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

use regex::Regex;

use crate::page::body::{self, Body, COMMENTS, Item, LinkForm};
use crate::page::files::{self, Place, normalize};
use crate::page::finding::{Finding, Rule, finding_at};
use crate::page::front_matter::{self, FrontMatter, ParseError, Value};
use crate::page::kind::{CommitmentState, is_date};
use crate::page::kinds::{FieldType, Kind, Lines};
use crate::text::{self, is_text};

/// The marks that may end a dated line.
pub(crate) const MARKS: [&str; 3] = ["proposed", "set-aside", "claimed"];

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
pub(crate) static DATE_SHAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").expect("a valid pattern"));

/// The largest raw file, in bytes: 50 MiB, above which GitHub warns.
/// <https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github>
pub const RAW_BYTES: u64 = 50 * 1024 * 1024;
/// The most characters in the extension of a raw file.
pub(crate) const EXTENSION_CHARS: usize = 16;
/// The raw types that hold no text, whatever their bytes look like.
pub(crate) const BINARY_TYPES: [&str; 9] = [
    "pdf", "png", "jpg", "jpeg", "webp", "gif", "heic", "mp3", "m4a",
];
/// The raw types that hold text, whatever their bytes look like.
pub(crate) const TEXT_TYPES: [&str; 5] = ["txt", "csv", "eml", "html", "json"];

/// One markdown file of the store, read and placed.
#[derive(Debug)]
pub(crate) struct Document {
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
    pub(crate) fn new(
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
    pub(crate) fn readable_body(&self) -> Option<&Body> {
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
pub(crate) struct RawFile {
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
    pub(crate) fn extension(&self) -> &str {
        self.path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
    }

    /// Whether the check reads a file of this extension and content as text.
    pub(crate) fn holds_text(extension: &str, content: &[u8]) -> bool {
        TEXT_TYPES.contains(&extension) || (!BINARY_TYPES.contains(&extension) && is_text(content))
    }

    /// Whether the check finds what the file says. A coded file can hold no zero byte, and the
    /// check then reads it as text that says nothing.
    pub(crate) fn is_readable(extension: &str, content: &[u8]) -> bool {
        !BINARY_TYPES.contains(&extension) && is_plain(&text::decode_text(content))
    }
}

/// Whether `text`, read from a file, is one that a person can read, and not a coded or packed file.
/// Old texts, manuals and logs of a terminal hold some control characters, such as the end mark of
/// DOS, and no text holds the others.
pub(crate) fn is_plain(text: &str) -> bool {
    !text
        .chars()
        .any(|c| matches!(c, '\0'..='\u{06}' | '\u{10}'..='\u{19}' | '\u{1C}'..='\u{1F}'))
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

/// The name of the history items of a page, without the number.
pub(crate) fn history_stem(page: &str) -> String {
    page.strip_suffix(".md").unwrap_or(page).replace('/', "-")
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
pub(crate) static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([a-z][a-z0-9+.-]*://|mailto:)[^\s|]+$").expect("a valid pattern")
});

/// Whether `value` is a plain path from the store root to a file, such as `people/jane-doe.md`.
pub(crate) fn is_store_path(value: &str) -> bool {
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

/// The files of the store that a path in a field may name.
#[derive(Debug, Default)]
pub(crate) struct Index {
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
    /// The kinds, which `Place::Item` indexes.
    pub kinds: Vec<Rc<Kind>>,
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
pub(crate) fn percent_decoded(text: &str) -> Cow<'_, str> {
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

/// Whether the body is the raw text of a source, which is no writing of Claude, so a link in it is
/// no relation.
pub(crate) fn holds_raw_text(doc: &Document) -> bool {
    !doc.holds_notes()
        && (doc.kind().is_some_and(Kind::is_source) || files::is_raw_place(&doc.path))
}

/// Every file that `doc` points to, with the place where it does.
pub(crate) fn targets(doc: &Document) -> Vec<(String, PathBuf)> {
    let mut targets = Vec::new();
    if let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) {
        for field in &fm.fields {
            if kind
                .field(&field.key)
                .is_none_or(|declared| declared.field_type != FieldType::Path)
            {
                continue;
            }
            let values = match &field.value {
                Value::Empty => &[],
                Value::Text(value) => std::slice::from_ref(value),
                Value::List(values) => values.as_slice(),
            };
            targets.extend(values.iter().map(|value| {
                (
                    field.key.clone(),
                    files::portable(&normalize(Path::new(value))),
                )
            }));
        }
    }
    if let Some(body) = doc.body.as_ref().filter(|_| !holds_raw_text(doc)) {
        let folder = doc.path.parent().unwrap_or_else(|| Path::new(""));
        for link in &body.links {
            if link.form == LinkForm::DoubleBracket {
                continue;
            }
            if let Some(target) = resolve_link(folder, &link.target) {
                let place = if link.section.is_empty() {
                    "link".to_owned()
                } else {
                    // A tab or a line break in a heading would split the line.
                    let words: Vec<&str> = link.section.split_whitespace().collect();
                    format!("## {}", words.join(" "))
                };
                targets.push((place, target));
            }
        }
        targets.extend(
            sources(body)
                .into_iter()
                .map(|path| ("source".to_owned(), path)),
        );
    }
    targets
}

pub(crate) fn is_linked(kind: &Kind, section: &str) -> bool {
    kind.section(section)
        .is_some_and(|section| section.lines == Lines::Linked)
}

/// The title and the aliases of an item in lowercase, with runs of whitespace read as one.
pub(crate) fn names(fields: &FrontMatter) -> BTreeSet<String> {
    let aliases = match fields.get("aliases").map(|field| &field.value) {
        Some(Value::List(aliases)) => aliases.as_slice(),
        _ => &[],
    };
    fields
        .text("title")
        .into_iter()
        .chain(aliases.iter().map(String::as_str))
        .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
        .map(|name| name.to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}
