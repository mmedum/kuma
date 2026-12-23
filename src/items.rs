//! `kuma new`, `kuma list` and `kuma kinds`: create an item from its template, list the items,
//! and describe the kinds.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::check;
use crate::defaults::{self, State};
use crate::finding::{Finding, Severity};
use crate::front_matter::{self, Value};
use crate::kind::{Origin, is_date};
use crate::kinds::{self, FieldType, FileName, Kind, Kinds, Lines, Target};
use crate::store::{self, Place};

/// What `kuma new` creates.
#[derive(Debug, Clone)]
pub struct NewItem<'a> {
    /// The name of the kind.
    pub kind: &'a str,
    /// The title.
    pub title: &'a str,
    /// The one-line summary.
    pub summary: &'a str,
    /// Who supplied it: `owner`, `claude` or `external`.
    pub origin: &'a str,
    /// Values of the fields that the kind adds, such as `decided`.
    pub fields: &'a [(String, String)],
    /// The short name of the file, instead of one made from the title.
    pub name: Option<&'a str>,
    /// Today's date, as YYYY-MM-DD.
    pub today: &'a str,
}

/// Why `kuma new` created no item.
#[derive(Debug)]
pub enum NewError {
    /// The store or its kinds could not be read.
    Check(check::Error),
    /// The store has no kind of this name.
    UnknownKind(String, String),
    /// The kind file cannot be read.
    UnreadableKind(PathBuf),
    /// The kind has no template that can be read.
    NoTemplate(String),
    /// A history item is made only when a page is split.
    History,
    /// The origin is not one of the three.
    Origin(String),
    /// A value given for a field cannot be used.
    Field(String),
    /// The file name cannot be made.
    Name(String),
    /// The folder of the kind is a symlink or a file, so the item would land outside the store.
    NotAFolder(PathBuf),
    /// The file could not be written or removed.
    Io(PathBuf, io::Error),
    /// The new item breaks rules of the check; it was removed again.
    Refused(Vec<Finding>),
}

impl fmt::Display for NewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NewError::Check(error) => write!(f, "{error}"),
            NewError::UnknownKind(kind, names) => {
                write!(f, "the store has no kind `{kind}`; its kinds are {names}")
            }
            NewError::UnreadableKind(path) => write!(
                f,
                "{} cannot be read; run `kuma check` to see why",
                path.display()
            ),
            NewError::NoTemplate(kind) => write!(
                f,
                "the kind `{kind}` has no template that can be read: `kinds/{kind}.md`"
            ),
            NewError::History => write!(
                f,
                "a history item is made when a page grows past its limit, not by `kuma new`"
            ),
            NewError::Origin(origin) => write!(
                f,
                "the origin `{origin}` is not allowed; use owner, claude or external"
            ),
            NewError::Field(message) | NewError::Name(message) => write!(f, "{message}"),
            NewError::NotAFolder(path) => write!(
                f,
                "{} is not a folder of the store; make it a plain folder",
                path.display()
            ),
            NewError::Io(path, error) => write!(f, "cannot write {}: {error}", path.display()),
            NewError::Refused(findings) => {
                write!(
                    f,
                    "the new item breaks {} rules, so it was not kept",
                    findings.len()
                )
            }
        }
    }
}

impl std::error::Error for NewError {}

/// The fields that `kuma new` fills itself, which `--field` may not set.
const SET_BY_NEW: [&str; 8] = [
    "type", "title", "summary", "created", "updated", "origin", "status", "verified",
];

/// Creates an item of a kind from its template, and returns its path from the store root.
///
/// The item starts `current`, with `verified` today, when the owner supplied it, and `proposed`
/// otherwise. The file name never replaces a file: a taken name gets `-2`, `-3` and so on.
/// The new item is checked, and removed again when it breaks a rule.
pub fn new_item(store_dir: &Path, request: &NewItem<'_>) -> Result<PathBuf, NewError> {
    let kinds = check::load_kinds(store_dir).map_err(NewError::Check)?;
    let kind = find_kind(&kinds, request.kind)?;
    if kind.is_history() {
        return Err(NewError::History);
    }
    let origin =
        Origin::parse(request.origin).ok_or_else(|| NewError::Origin(request.origin.to_owned()))?;
    let template = kind
        .template
        .as_deref()
        .ok_or_else(|| NewError::NoTemplate(kind.name.clone()))?;
    let mut values: Vec<(String, String)> = vec![
        ("title".to_owned(), request.title.to_owned()),
        ("summary".to_owned(), request.summary.to_owned()),
        ("created".to_owned(), request.today.to_owned()),
        ("updated".to_owned(), request.today.to_owned()),
        ("origin".to_owned(), request.origin.to_owned()),
    ];
    if kind.status {
        let status = if origin == Origin::Owner {
            "current"
        } else {
            "proposed"
        };
        values.push(("status".to_owned(), status.to_owned()));
    }
    if kind.verified && origin == Origin::Owner {
        values.push(("verified".to_owned(), request.today.to_owned()));
    }
    for (key, value) in request.fields {
        if SET_BY_NEW.contains(&key.as_str()) {
            return Err(NewError::Field(format!(
                "`kuma new` sets `{key}` itself; give the title, summary and origin as options"
            )));
        }
        if !kind.allows(key) {
            return Err(NewError::Field(format!(
                "a {} has no field `{key}`",
                kind.name
            )));
        }
        values.retain(|(known, _)| known != key);
        values.push((key.clone(), value.clone()));
    }
    let text = fill(template, &values)?;
    let stem = file_stem(kind, request, &values)?;
    let folder = store_dir.join(&kind.folder);
    match fs::symlink_metadata(&folder) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(NewError::NotAFolder(folder)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(&folder).map_err(|error| NewError::Io(folder.clone(), error))?;
        }
        Err(error) => return Err(NewError::Io(folder, error)),
    }
    let relative = create_new(store_dir, &kind.folder, &stem, &text)?;
    let full = store_dir.join(&relative);
    let report = check::run(store_dir, Some(std::slice::from_ref(&relative)));
    let refused: Vec<Finding> = match report {
        Ok(report) => report
            .findings
            .into_iter()
            .filter(|finding| finding.path == relative && finding.severity == Severity::Error)
            .collect(),
        Err(error) => {
            remove(&full)?;
            return Err(NewError::Check(error));
        }
    };
    if refused.is_empty() {
        Ok(relative)
    } else {
        remove(&full)?;
        Err(NewError::Refused(refused))
    }
}

/// The other pages of the same kind that share a title or an alias with the page at `path`, whatever
/// their case. Two people can share a name, so this refuses nothing. An item that is no page has none.
pub fn namesakes(store_dir: &Path, path: &Path) -> Result<Vec<PathBuf>, check::Error> {
    let kinds = check::load_kinds(store_dir)?;
    let Some(kind) = kind_of(path, &kinds).filter(|kind| kind.page) else {
        return Ok(Vec::new());
    };
    let names = |path: &Path| -> Result<BTreeSet<String>, check::Error> {
        let full = store_dir.join(path);
        let bytes = fs::read(&full).map_err(|error| check::Error::Io(full, error))?;
        let Ok(fields) = front_matter::parse(&String::from_utf8_lossy(&bytes)) else {
            return Ok(BTreeSet::new());
        };
        let aliases = match fields.get("aliases").map(|field| &field.value) {
            Some(Value::List(aliases)) => aliases.as_slice(),
            _ => &[],
        };
        Ok(fields
            .text("title")
            .into_iter()
            .chain(aliases.iter().map(String::as_str))
            .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
            .map(|name| name.to_lowercase())
            .filter(|name| !name.is_empty())
            .collect())
    };
    let own = names(path)?;
    let mut found = Vec::new();
    for item in list(store_dir, Some(&kind.name), None)? {
        if item.path != path && !own.is_disjoint(&names(&item.path)?) {
            found.push(item.path);
        }
    }
    Ok(found)
}

fn kind_of<'a>(path: &Path, kinds: &'a Kinds) -> Option<&'a Kind> {
    match store::place(path, kinds) {
        Place::Item(position) => kinds.kinds.get(position).map(Rc::as_ref),
        _ => None,
    }
}

fn remove(full: &Path) -> Result<(), NewError> {
    fs::remove_file(full).map_err(|error| NewError::Io(full.to_path_buf(), error))
}

fn find_kind<'a>(kinds: &'a Kinds, name: &str) -> Result<&'a Kind, NewError> {
    if let Some(kind) = kinds.by_name(name) {
        return Ok(kind);
    }
    let definition = kinds::definition_path(name);
    if kinds.unreadable.contains(&definition) {
        return Err(NewError::UnreadableKind(definition));
    }
    Err(NewError::UnknownKind(name.to_owned(), kinds.names()))
}

/// The template with the values written into its field block. A field that the template lacks
/// goes at the end of the block.
fn fill(template: &str, values: &[(String, String)]) -> Result<String, NewError> {
    let mut lines: Vec<String> = template.lines().map(str::to_owned).collect();
    let Some(close) = lines
        .iter()
        .skip(1)
        .position(|line| line == "---")
        .map(|index| index + 1)
    else {
        return Err(NewError::Field(
            "the template has no field block".to_owned(),
        ));
    };
    let mut missing = Vec::new();
    for (key, value) in values {
        let line = render(key, value)?;
        match lines[1..close].iter().position(|existing| {
            existing
                .split_once(':')
                .is_some_and(|(name, _)| name == key)
        }) {
            Some(index) => lines[index + 1] = line,
            None => missing.push(line),
        }
    }
    let tail = lines.split_off(close);
    lines.extend(missing);
    lines.extend(tail);
    Ok(lines.join("\n") + "\n")
}

/// The field line `key: value`, in double quotes when a YAML reader would read the plain value
/// as something else.
fn render(key: &str, value: &str) -> Result<String, NewError> {
    if value.contains(['\n', '\r']) {
        return Err(NewError::Field(format!("the value of `{key}` is one line")));
    }
    let reads_back = |line: &str| {
        front_matter::parse(&format!("---\n{line}\n---\n")).is_ok_and(|fm| {
            fm.get(key).is_some_and(|field| match &field.value {
                Value::Text(text) => text == value,
                Value::List(_) => value.starts_with('['),
                Value::Empty => value.is_empty(),
            })
        })
    };
    let plain = format!("{key}: {value}");
    if reads_back(&plain) {
        return Ok(plain);
    }
    let quoted = format!("{key}: \"{value}\"");
    if reads_back(&quoted) {
        return Ok(quoted);
    }
    Err(NewError::Field(format!(
        "the value of `{key}` cannot be written in the field block; leave out `\"` and `\\`"
    )))
}

/// The file name without `.md`: the short name, with the date first for a dated kind. A short
/// name that already starts with that date keeps one.
fn file_stem(
    kind: &Kind,
    request: &NewItem<'_>,
    values: &[(String, String)],
) -> Result<String, NewError> {
    let short = match request.name {
        Some(name) => {
            let slug = slug(name);
            if slug != name {
                return Err(NewError::Name(format!(
                    "the name `{name}` is not lowercase letters, digits and hyphens; use `{slug}`"
                )));
            }
            slug
        }
        None => slug(request.title),
    };
    if short.is_empty() {
        return Err(NewError::Name(
            "the title gives no file name; give one with `--name`".to_owned(),
        ));
    }
    match kind.file_name {
        FileName::ShortName | FileName::Numbered => Ok(short),
        FileName::Dated => {
            let field = kind.date_field.as_deref().unwrap_or("created");
            let date = values
                .iter()
                .find(|(key, _)| key == field)
                .map(|(_, value)| value.as_str())
                .filter(|value| is_date(value))
                .ok_or_else(|| {
                    NewError::Field(format!(
                        "a {} is named after `{field}`; give it with `--field {field}=YYYY-MM-DD`",
                        kind.name
                    ))
                })?;
            let rest = match short.strip_prefix(date) {
                Some("") => "",
                Some(rest) => rest.strip_prefix('-').unwrap_or(&short),
                None => &short,
            };
            if rest.is_empty() {
                return Err(NewError::Name(format!(
                    "only the date is left for the file name, and `{field}` gives that already; give one with `--name`"
                )));
            }
            if request.name.is_some() && rest == short && starts_with_date(rest) {
                return Err(NewError::Name(format!(
                    "the file name starts with the date in `{field}`, {date}; leave the date out of the name `{short}`"
                )));
            }
            Ok(format!("{date}-{rest}"))
        }
    }
}

fn starts_with_date(short: &str) -> bool {
    short
        .split_at_checked(10)
        .is_some_and(|(date, rest)| is_date(date) && (rest.is_empty() || rest.starts_with('-')))
}

/// Lowercase letters, digits and single hyphens, made from free text. Danish and other Latin
/// letters become their plain spelling.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars() {
        let plain = match c {
            'æ' | 'ä' => "ae",
            'ø' | 'ö' | 'œ' => "oe",
            'å' => "aa",
            'ü' => "ue",
            'ß' => "ss",
            'á' | 'à' | 'â' | 'ã' => "a",
            'é' | 'è' | 'ê' | 'ë' => "e",
            'í' | 'ì' | 'î' | 'ï' => "i",
            'ó' | 'ò' | 'ô' | 'õ' => "o",
            'ú' | 'ù' | 'û' => "u",
            'ñ' => "n",
            'ç' => "c",
            c if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => "-",
        };
        out.push_str(plain);
    }
    let parts: Vec<&str> = out.split('-').filter(|part| !part.is_empty()).collect();
    let mut slug = String::new();
    for part in parts {
        // A long title gives a long name; 60 characters keep a path readable.
        if !slug.is_empty() && slug.len() + 1 + part.len() > 60 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(part);
    }
    slug
}

/// Creates `folder/stem.md`, or `stem-2.md` and so on when the name is taken, and never
/// replaces a file.
fn create_new(store_dir: &Path, folder: &str, stem: &str, text: &str) -> Result<PathBuf, NewError> {
    use std::io::Write as _;
    for number in 1..=1000 {
        let name = if number == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem}-{number}.md")
        };
        let relative = PathBuf::from(format!("{folder}/{name}"));
        let full = store_dir.join(&relative);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&full)
        {
            Ok(mut file) => {
                file.write_all(text.as_bytes())
                    .map_err(|error| NewError::Io(full.clone(), error))?;
                return Ok(relative);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(NewError::Io(full, error)),
        }
    }
    Err(NewError::Name(format!(
        "the names `{stem}` to `{stem}-1000` are all taken; give another with `--name`"
    )))
}

/// One item in `kuma list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The path from the store root.
    pub path: PathBuf,
    /// The kind.
    pub kind: String,
    /// The status, `-` for a kind without one, `no kind` when no readable kind declares the
    /// folder, or `unreadable` when the field block cannot be read.
    pub status: String,
    /// The title.
    pub title: String,
}

impl fmt::Display for Listed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}\t{}\t{}\t{}",
            // The field parser rejects tabs and line breaks in a title, but a file name can hold one.
            self.path
                .display()
                .to_string()
                .replace(char::is_control, " "),
            self.kind,
            self.status,
            self.title
        )
    }
}

/// Every item of the store, sorted by path, limited to a kind and a status when given.
pub fn list(
    store_dir: &Path,
    kind: Option<&str>,
    status: Option<&str>,
) -> Result<Vec<Listed>, check::Error> {
    let kinds = check::load_kinds(store_dir)?;
    let all = store::files(store_dir)
        .map_err(|error| check::Error::Io(store_dir.to_path_buf(), error))?;
    let mut items = Vec::new();
    for path in all {
        // An item in a folder that no readable kind declares is listed, so the list stays whole.
        let found = match store::place(&path, &kinds) {
            Place::Item(position) => kinds.kinds.get(position),
            Place::NoKind => None,
            _ => continue,
        };
        if kind.is_some_and(|kind| found.is_none_or(|found| kind != found.name)) {
            continue;
        }
        let full = store_dir.join(&path);
        if !fs::symlink_metadata(&full)
            .map_err(|error| check::Error::Io(full.clone(), error))?
            .is_file()
        {
            continue;
        }
        let bytes = fs::read(&full).map_err(|error| check::Error::Io(full.clone(), error))?;
        let text = String::from_utf8_lossy(&bytes);
        let item = listed(path, found.map(Rc::as_ref), &text);
        if status.is_some_and(|status| status != item.status) {
            continue;
        }
        items.push(item);
    }
    Ok(items)
}

/// The columns of the item at `path`, of a kind that a readable kind file declares or of none.
pub(crate) fn listed(path: PathBuf, kind: Option<&Kind>, text: &str) -> Listed {
    let (status, title) = match (front_matter::parse(text), kind) {
        (Err(_), _) => ("unreadable".to_owned(), String::new()),
        (Ok(fm), None) => (
            "no kind".to_owned(),
            fm.text("title").unwrap_or("").to_owned(),
        ),
        (Ok(fm), Some(kind)) => (
            if kind.status {
                fm.text("status").unwrap_or("").to_owned()
            } else {
                "-".to_owned()
            },
            fm.text("title").unwrap_or("").to_owned(),
        ),
    };
    Listed {
        path,
        kind: kind.map_or_else(|| "-".to_owned(), |kind| kind.name.clone()),
        status,
        title,
    }
}

/// The columns of a file that is no item, such as a raw file or the core.
pub(crate) fn no_item(path: PathBuf) -> Listed {
    Listed {
        path,
        kind: "-".to_owned(),
        status: "-".to_owned(),
        title: String::new(),
    }
}

/// The texts, fields and sections of a kind, and how it relates to the defaults, for Claude.
pub fn describe(kind: &Kind) -> String {
    let mut out = String::new();
    let form = if kind.page { "page" } else { "single item" };
    let _ = writeln!(out, "## {}", kind.name);
    let _ = writeln!(out);
    let _ = writeln!(out, "- Folder: `{}/`, one {form} per file", kind.folder);
    let _ = writeln!(out, "- What: {}", kind.what);
    let _ = writeln!(out, "- When: {}", kind.when);
    let _ = writeln!(out, "- File name: {}", kind.name_rule);
    let mut fields: Vec<String> = Vec::new();
    if kind.status {
        fields.push("`status` (required)".to_owned());
    }
    if kind.verified {
        fields.push("`verified` (date; required when `status` is `current`)".to_owned());
    }
    for (key, field) in &kind.fields {
        let mut parts = vec![
            match field.field_type {
                FieldType::Text => "text",
                FieldType::Date => "date",
                FieldType::Path => "path",
                FieldType::Sha256 => "SHA-256",
            }
            .to_owned(),
        ];
        if field.list {
            parts.push("list".to_owned());
        }
        if field.required {
            parts.push("required".to_owned());
        }
        if !field.values.is_empty() {
            parts.push(format!("one of {}", field.values.join(", ")));
        }
        if field.field_type == FieldType::Path {
            parts.push(match &field.target {
                Target::Item => "to any item".to_owned(),
                Target::Same => format!("to a {}", kind.name),
                Target::Page => "to a page".to_owned(),
                Target::Raw => "to a raw file".to_owned(),
                Target::Kind(name) => format!("to a {name}"),
            });
        }
        fields.push(format!("`{key}` ({})", parts.join("; ")));
    }
    let _ = writeln!(
        out,
        "- Fields beyond the common ones: {}",
        if fields.is_empty() {
            "none".to_owned()
        } else {
            fields.join(", ")
        }
    );
    for section in &kind.sections {
        let lines = match section.lines {
            Lines::Free => String::new(),
            Lines::Dated => " (dated lines)".to_owned(),
            Lines::Commitments => " (commitments)".to_owned(),
        };
        let _ = writeln!(
            out,
            "- Section \"{}\"{lines}: {}",
            section.name, section.about
        );
    }
    let state = match defaults::state(kind) {
        State::Own => "made in this store".to_owned(),
        State::Current => "the latest default, unedited".to_owned(),
        State::Old { revision, latest } => format!(
            "default revision {revision}, unedited; revision {latest} is newer, so propose the update to the owner"
        ),
        State::Edited { revision, latest } if revision < latest => format!(
            "edited from default revision {revision}; revision {latest} is newer, so show the owner both and propose a merge"
        ),
        State::Edited { revision, .. } => format!("edited from default revision {revision}"),
        State::Unknown => {
            "the stamp names a default that this kuma does not know; a newer kuma may".to_owned()
        }
    };
    let _ = writeln!(out, "- Default: {state}");
    out
}
