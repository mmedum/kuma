//! A file of the store as it was read once, and what its fields, lines and links say.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::page::body::{self, Body, LinkForm};
use crate::page::files::{self, Place, normalize};
use crate::page::finding::{Finding, Rule, finding_at};
use crate::page::front_matter::{self, FrontMatter, ParseError, Value};
use crate::page::kinds::{FieldType, Kind, Kinds, Lines};
use crate::page::line;
use crate::text::{self, is_text};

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
    pub kind_names: Vec<String>,
}

impl Document {
    /// Reads the field block and the body of `text`, the file at `path` in a store with these kinds.
    pub(crate) fn new(path: PathBuf, text: String, utf8: bool, kinds: &Kinds) -> Document {
        let (front_matter, body) = parts(&text);
        Document {
            place: files::place(&path, kinds),
            kind: files::kind_of(&path, kinds).cloned(),
            kind_names: kinds.kinds.iter().map(|kind| kind.name.clone()).collect(),
            path,
            text,
            utf8,
            front_matter,
            body,
        }
    }

    /// The same file with another text.
    pub(crate) fn with_text(&self, text: String) -> Document {
        let (front_matter, body) = parts(&text);
        Document {
            path: self.path.clone(),
            place: self.place,
            text,
            utf8: true,
            front_matter,
            body,
            kind: self.kind.clone(),
            kind_names: self.kind_names.clone(),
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

/// The field block of a text and the body below it.
fn parts(text: &str) -> (Result<FrontMatter, ParseError>, Option<Body>) {
    let front_matter = front_matter::parse(text);
    let body = front_matter.as_ref().ok();
    let body = body.map(|fields| body::below(text, fields));
    (front_matter, body)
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

impl Index {
    /// The kind of the item at a path from the store root; `None` for any other file.
    pub(crate) fn kind_of(&self, path: &Path) -> Option<&Kind> {
        match self.places.get(path)? {
            Place::Item(position) => self.kinds.get(*position).map(Rc::as_ref),
            _ => None,
        }
    }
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
            line::sources(body)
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
