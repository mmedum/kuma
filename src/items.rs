//! `kuma new`, `kuma list` and `kuma kinds`: create an item from its template, list the items,
//! and describe the kinds.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

use crate::check;
use crate::defaults::{self, State};
use crate::finding::{Finding, Severity};
use crate::front_matter::{self, FrontMatter, Value};
use crate::kind::{Origin, Status, is_date};
use crate::kinds::{self, FieldType, FileName, Kind, Kinds, Lines, Target};
use crate::rules::{self, RAW_BYTES, RawFile};
use crate::save;
use crate::store::{self, Place};
use crate::web_page;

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
    /// A file that the item keeps as its raw file; only a source takes one.
    pub file: Option<Handed<'a>>,
    /// Today's date, as YYYY-MM-DD.
    pub today: &'a str,
}

/// A file that a source keeps, and how.
#[derive(Debug, Clone, Copy)]
pub enum Handed<'a> {
    /// The file byte for byte.
    File(&'a Path),
    /// The text that a person sees on the web page in this file.
    WebPage(&'a Path),
}

/// What `kuma new` created, as paths from the store root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    /// The item.
    pub item: PathBuf,
    /// The copy of the file that the owner handed over.
    pub raw: Option<PathBuf>,
    /// Whether the check cannot read what the copy holds, because it is no text.
    pub unread: bool,
    /// The number of characters that the web page hides, which the copy leaves out.
    pub hidden: usize,
    /// What the check warns of in the two files.
    pub warnings: Vec<Finding>,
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
    /// The file for the item cannot be taken in.
    File(String),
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
                "`kuma new` makes no history item; when a page is past its limit, copy `kinds/history.md` into `history/` and move the oldest dated lines of the page there"
            ),
            NewError::Origin(origin) => write!(
                f,
                "the origin `{origin}` is not allowed; use owner, claude or external"
            ),
            NewError::Field(message) | NewError::File(message) | NewError::Name(message) => {
                write!(f, "{message}")
            }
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

/// Creates an item of a kind from its template, with a copy of the file that the request names.
///
/// The item starts `current`, with `verified` today, when the owner supplied it, and `proposed`
/// otherwise; a topic page of Claude starts `current` too. The file name never replaces a file: a taken name gets `-2`, `-3` and so on.
/// The new item and the copy are checked, and removed again when one breaks a rule.
pub fn new_item(store_dir: &Path, request: &NewItem<'_>) -> Result<Created, NewError> {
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
        // A topic page states no fact, so it can be in use without the owner's answer.
        let states_nothing = kind.is_topic() && origin == Origin::Claude;
        let status = if origin == Origin::Owner || states_nothing {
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
        if request.file.is_some() && ["file", "sha256"].contains(&key.as_str()) {
            return Err(NewError::Field(format!(
                "`--file` sets `{key}` itself; leave out the field"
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
    let raw = match request.file {
        Some(_) if !kind.is_source() => {
            return Err(NewError::File(format!(
                "a {} keeps no file; make a source with `--file`, and name it in the item that uses it",
                kind.name
            )));
        }
        Some(Handed::File(file)) => Some(read_raw(store_dir, file)?),
        Some(Handed::WebPage(file)) => {
            if !values
                .iter()
                .any(|(key, value)| key == "location" && !value.trim().is_empty())
            {
                return Err(NewError::Field(
                    "give the address of the page with `--field 'location=https://…'`".to_owned(),
                ));
            }
            Some(read_web_page(store_dir, file)?)
        }
        None => None,
    };
    if let Some(raw) = &raw {
        values.push(("sha256".to_owned(), check::hex(&Sha256::digest(&raw.bytes))));
    }
    let text = fill(template, &values)?;
    let stem = file_stem(kind, request, &values)?;
    let folder = store_dir.join(&kind.folder);
    let made = make_folder(&folder)?;
    let result = create_checked(store_dir, &kind.folder, &stem, &text, raw.as_ref());
    if made && result.is_err() {
        // This removes only an empty folder, so a file that another program put there stays.
        let _ = fs::remove_dir(&folder);
    }
    result
}

/// Creates the files and checks them, and keeps none when the check refuses one or cannot run.
fn create_checked(
    store_dir: &Path,
    folder: &str,
    stem: &str,
    text: &str,
    raw: Option<&Raw>,
) -> Result<Created, NewError> {
    let mut created = create_new(store_dir, folder, stem, text, raw)?;
    let paths: Vec<PathBuf> = std::iter::once(&created.item)
        .chain(&created.raw)
        .cloned()
        .collect();
    let error = match check::run(store_dir, Some(&paths)) {
        Ok(report) => {
            let (refused, warnings): (Vec<Finding>, Vec<Finding>) = report
                .findings
                .into_iter()
                .filter(|finding| paths.contains(&finding.path))
                .partition(|finding| finding.severity == Severity::Error);
            if refused.is_empty() {
                match allow_in_git(store_dir, &paths) {
                    Ok(()) => {
                        created.warnings = warnings;
                        return Ok(created);
                    }
                    Err(error) => error,
                }
            } else {
                NewError::Refused(refused)
            }
        }
        Err(error) => NewError::Check(error),
    };
    for path in &paths {
        remove(&store_dir.join(path))?;
    }
    Err(error)
}

/// Lets git take the files where a setting for every repository ignores their type, such as
/// `*.zip`. A line in `info/exclude` wins over that setting, and git needs it only until the first
/// save. A `.gitignore` of the store wins over that line, and its owner wrote it for this store.
fn allow_in_git(store_dir: &Path, paths: &[PathBuf]) -> Result<(), NewError> {
    let failed = |error: save::Error| NewError::File(error.to_string());
    let is_ignored = |path: &PathBuf| {
        let ignored = save::ignored(store_dir, [path]).map_err(failed)?;
        Ok(!ignored.is_empty())
    };
    let mut ignored = Vec::new();
    for path in paths {
        if is_ignored(path)? {
            ignored.push(path);
        }
    }
    if ignored.is_empty() {
        return Ok(());
    }
    let name =
        save::git_ok(store_dir, ["rev-parse", "--git-path", "info/exclude"]).map_err(failed)?;
    let exclude = store_dir.join(name.trim_end());
    let io_error = |error| NewError::Io(exclude.clone(), error);
    if let Some(folder) = exclude.parent() {
        fs::create_dir_all(folder).map_err(io_error)?;
    }
    let before = match fs::read(&exclude) {
        Ok(before) => before,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(io_error(error)),
    };
    let mut text = before.clone();
    for path in &ignored {
        // Git takes no file below a folder that it ignores, so the folder comes first.
        let folder = path.parent().unwrap_or(path);
        let (folder, path) = (store::portable(folder), store::portable(path));
        text.extend(format!("\n!/{}/\n!/{}\n", folder.display(), path.display()).bytes());
    }
    fs::write(&exclude, text).map_err(io_error)?;
    for path in ignored {
        if is_ignored(path)? {
            fs::write(&exclude, before).map_err(io_error)?;
            return Err(NewError::File(format!(
                "a `.gitignore` in the store makes git ignore {}, so no save could take it",
                path.display()
            )));
        }
    }
    Ok(())
}

/// Makes the folder of a kind, and returns false when it is there.
fn make_folder(folder: &Path) -> Result<bool, NewError> {
    let failed = |error| NewError::Io(folder.to_path_buf(), error);
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => Ok(false),
        Ok(_) => Err(NewError::NotAFolder(folder.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(folder).map_err(failed)?;
            Ok(true)
        }
        Err(error) => Err(failed(error)),
    }
}

/// A file that the owner handed over, read once, so that the copy and its SHA-256 agree.
struct Raw {
    bytes: Vec<u8>,
    extension: String,
    /// The number of characters that a web page hides.
    hidden: usize,
}

/// Reads the file at `path`, and refuses one that the store cannot keep or holds already.
fn read_raw(store_dir: &Path, path: &Path) -> Result<Raw, NewError> {
    let bytes = read_bytes(path)?;
    if bytes.is_empty() {
        return Err(NewError::File(format!(
            "{} is empty; look whether its download or its copy ended",
            path.display()
        )));
    }
    let extension = path
        .extension()
        .map_or_default(|extension| extension.to_string_lossy().to_lowercase());
    // In the store, a file that ends in `.md` is an item, so a raw markdown file is kept as text.
    let extension = match extension.as_str() {
        "md" | "markdown" => "txt".to_owned(),
        "htm" => "html".to_owned(),
        _ => extension,
    };
    let extension = if rules::is_raw_extension(&extension) {
        extension
    } else if RawFile::is_readable("", &bytes) {
        "txt".to_owned()
    } else {
        "bin".to_owned()
    };
    refuse_held(store_dir, &bytes)?;
    Ok(Raw {
        bytes,
        extension,
        hidden: 0,
    })
}

/// How long the reading of a web page can take; a common one takes far less than a second.
const PAGE_TIME: Duration = Duration::from_secs(20);

/// Reads the text of the web page in the file at `path`, and refuses one without text.
fn read_web_page(store_dir: &Path, path: &Path) -> Result<Raw, NewError> {
    // ISO-2022-JP is valid UTF-8 too, and its escape character stands in no other page.
    let html = String::from_utf8(read_bytes(path)?)
        .ok()
        .filter(|html| !html.contains('\u{1B}'))
        .ok_or_else(|| {
            NewError::File(format!(
                "{} is not UTF-8 text; keep the page as a PDF or as pasted text instead",
                path.display()
            ))
        })?;
    let page = web_page::read_within(html, PAGE_TIME).ok_or_else(|| {
        NewError::File(format!(
            "{} cannot be read, is too large or takes too long; keep the page as a PDF or as pasted text instead",
            path.display()
        ))
    })?;
    if !page.text.contains(char::is_alphanumeric) {
        return Err(NewError::File(format!(
            "{} holds no text that a person sees; keep the page as a PDF or as pasted text instead",
            path.display()
        )));
    }
    let bytes = page.text.into_bytes();
    refuse_held(store_dir, &bytes)?;
    Ok(Raw {
        bytes,
        extension: "txt".to_owned(),
        hidden: page.hidden,
    })
}

/// The content of a file that the store can keep.
fn read_bytes(path: &Path) -> Result<Vec<u8>, NewError> {
    let shown = path.display();
    let unread = |error: io::Error| NewError::File(format!("cannot read {shown}: {error}"));
    // The type comes first, because reading a pipe waits for its other end.
    if !fs::metadata(path).map_err(unread)?.is_file() {
        return Err(NewError::File(format!("{shown} is not a file")));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(RAW_BYTES + 1).read_to_end(&mut bytes))
        .map_err(unread)?;
    if bytes.len() as u64 > RAW_BYTES {
        return Err(NewError::File(format!(
            "{shown} is over the limit of {RAW_BYTES} bytes; keep its text instead, such as a transcript, and put into `location` where the file is"
        )));
    }
    Ok(bytes)
}

fn refuse_held(store_dir: &Path, bytes: &[u8]) -> Result<(), NewError> {
    match find_held(store_dir, bytes)? {
        Some(held) => Err(NewError::File(format!(
            "the store already holds this file as {held}; use the source item that names it"
        ))),
        None => Ok(()),
    }
}

/// The raw file with exactly these bytes that a source item names. One that no item names is no
/// part of the memory yet, so it does not count.
fn find_held(store_dir: &Path, bytes: &[u8]) -> Result<Option<String>, NewError> {
    let kinds = check::load_kinds(store_dir).map_err(NewError::Check)?;
    for item in items_of(store_dir, &kinds, Some("source"), None).map_err(NewError::Check)? {
        let full = store_dir.join(&item.path);
        let text = fs::read(&full).map_err(|error| NewError::Io(full, error))?;
        let Ok(fields) = front_matter::parse(&String::from_utf8_lossy(&text)) else {
            continue;
        };
        let Some(raw) = fields.text("file") else {
            continue;
        };
        if !store::is_raw_place(Path::new(raw)) {
            continue;
        }
        let full = store_dir.join(raw);
        let held = match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_file() && meta.len() == bytes.len() as u64 => fs::read(&full),
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => continue,
        };
        if held.map_err(|error| NewError::Io(full, error))? == bytes {
            return Ok(Some(raw.to_owned()));
        }
    }
    Ok(None)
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

/// The other pages of the same kind that share a title or an alias with the page at `path`, whatever
/// their case. Two people can share a name, so this refuses nothing. An item that is no page has none.
pub fn namesakes(store_dir: &Path, path: &Path) -> Result<Vec<PathBuf>, check::Error> {
    let kinds = check::load_kinds(store_dir)?;
    let Some(kind) = kind_of(path, &kinds).filter(|kind| kind.page) else {
        return Ok(Vec::new());
    };
    let names_at = |path: &Path| -> Result<BTreeSet<String>, check::Error> {
        let full = store_dir.join(path);
        let bytes = fs::read(&full).map_err(|error| check::Error::Io(full, error))?;
        let Ok(fields) = front_matter::parse(&String::from_utf8_lossy(&bytes)) else {
            return Ok(BTreeSet::new());
        };
        Ok(names(&fields))
    };
    let own = names_at(path)?;
    let mut found = Vec::new();
    for item in items_of(store_dir, &kinds, Some(&kind.name), None)? {
        if item.path != path && !own.is_disjoint(&names_at(&item.path)?) {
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

/// The plain letters for a lowercase letter that is more than a plain one with accents, or that
/// people write in another way than without its accent.
fn plain_letters(c: char) -> Option<&'static str> {
    Some(match c {
        'æ' | 'ä' => "ae",
        'ø' | 'ö' | 'œ' => "oe",
        'å' => "aa",
        'ü' => "ue",
        'ß' => "ss",
        'þ' => "th",
        'đ' | 'ð' => "d",
        'ħ' => "h",
        'ı' => "i",
        'ł' => "l",
        'ŧ' => "t",
        _ => return None,
    })
}

/// Lowercase letters, digits and single hyphens, made from free text. Danish and other Latin
/// letters become their plain spelling.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().nfc() {
        match plain_letters(c) {
            Some(letters) => out.push_str(letters),
            // A letter with accents is its plain letter, and the accents as characters after it.
            None => {
                for part in std::iter::once(c)
                    .nfd()
                    .filter(|&part| !is_combining_mark(part))
                {
                    match plain_letters(part) {
                        Some(letters) => out.push_str(letters),
                        None if part.is_ascii_alphanumeric() => out.push(part),
                        None => out.push('-'),
                    }
                }
            }
        }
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
/// replaces a file. A raw file gets the same name with its own extension.
fn create_new(
    store_dir: &Path,
    folder: &str,
    stem: &str,
    text: &str,
    raw: Option<&Raw>,
) -> Result<Created, NewError> {
    for number in 1..=1000 {
        let name = if number == 1 {
            stem.to_owned()
        } else {
            format!("{stem}-{number}")
        };
        let item = PathBuf::from(format!("{folder}/{name}.md"));
        let Some(raw) = raw else {
            if write_new(&store_dir.join(&item), text.as_bytes())? {
                return Ok(Created {
                    item,
                    raw: None,
                    unread: false,
                    hidden: 0,
                    warnings: Vec::new(),
                });
            }
            continue;
        };
        let copy = format!("{folder}/{name}.{}", raw.extension);
        let text = fill(text, &[("file".to_owned(), copy.clone())])?;
        let copy = PathBuf::from(copy);
        if !write_new(&store_dir.join(&item), text.as_bytes())? {
            continue;
        }
        match write_new(&store_dir.join(&copy), &raw.bytes) {
            Ok(true) => {
                return Ok(Created {
                    item,
                    raw: Some(copy),
                    unread: !RawFile::is_readable(&raw.extension, &raw.bytes),
                    hidden: raw.hidden,
                    warnings: Vec::new(),
                });
            }
            Ok(false) => remove(&store_dir.join(&item))?,
            Err(error) => {
                remove(&store_dir.join(&item))?;
                return Err(error);
            }
        }
    }
    Err(NewError::Name(format!(
        "the names `{stem}` to `{stem}-1000` are all taken; give another with `--name`"
    )))
}

/// Writes a new file whole or not at all, and returns false when the name is taken.
fn write_new(full: &Path, bytes: &[u8]) -> Result<bool, NewError> {
    let mut file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(full)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(NewError::Io(full.to_path_buf(), error)),
    };
    if let Err(error) = file.write_all(bytes) {
        drop(file);
        remove(full)?;
        return Err(NewError::Io(full.to_path_buf(), error));
    }
    Ok(true)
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
    /// The one-line summary.
    pub summary: String,
}

/// The path, kind, status and title; `kuma list` puts the summary after them.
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

/// Why `kuma list` printed nothing.
#[derive(Debug)]
pub enum ListError {
    /// The store could not be read.
    Check(check::Error),
    /// The store has no readable kind of the given name.
    Kind(NewError),
    /// The given status does not exist, and no item has it.
    Status(String),
}

impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ListError::Check(error) => write!(f, "{error}"),
            ListError::Kind(error) => write!(f, "{error}"),
            ListError::Status(status) => write!(
                f,
                "no item has the status `{status}`; the statuses are proposed, current, replaced, rejected and set-aside"
            ),
        }
    }
}

impl From<check::Error> for ListError {
    fn from(error: check::Error) -> Self {
        ListError::Check(error)
    }
}

/// Every item of the store, sorted by path, limited to a kind and a status when given.
pub fn list(
    store_dir: &Path,
    kind: Option<&str>,
    status: Option<&str>,
) -> Result<Vec<Listed>, ListError> {
    let kinds = check::load_kinds(store_dir)?;
    if let Some(kind) = kind {
        find_kind(&kinds, kind).map_err(ListError::Kind)?;
    }
    let items = items_of(store_dir, &kinds, kind, status)?;
    // The column prints the field as it stands, so an item can have a status that does not exist.
    match status {
        Some(status)
            if items.is_empty()
                && Status::parse(status).is_none()
                && items_of(store_dir, &kinds, None, Some(status))?.is_empty() =>
        {
            Err(ListError::Status(status.to_owned()))
        }
        _ => Ok(items),
    }
}

/// The items of `list`; an unknown kind or status has none.
fn items_of(
    store_dir: &Path,
    kinds: &Kinds,
    kind: Option<&str>,
    status: Option<&str>,
) -> Result<Vec<Listed>, check::Error> {
    let all = store::files(store_dir)
        .map_err(|error| check::Error::Io(store_dir.to_path_buf(), error))?;
    let mut items = Vec::new();
    for path in all {
        // An item in a folder that no readable kind declares is listed, so the list stays whole.
        let found = match store::place(&path, kinds) {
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
    let fields = front_matter::parse(text).ok();
    let field = |key: &str| {
        let value = fields.as_ref().and_then(|fields| fields.text(key));
        value.unwrap_or("").to_owned()
    };
    let status = match kind {
        _ if fields.is_none() => "unreadable".to_owned(),
        None => "no kind".to_owned(),
        Some(kind) if kind.status => field("status"),
        Some(_) => "-".to_owned(),
    };
    Listed {
        path,
        kind: kind.map_or_else(|| "-".to_owned(), |kind| kind.name.clone()),
        status,
        title: field("title"),
        summary: field("summary"),
    }
}

/// The columns of a file that is no item, such as a raw file or the core.
pub(crate) fn no_item(path: PathBuf) -> Listed {
    Listed {
        path,
        kind: "-".to_owned(),
        status: "-".to_owned(),
        title: String::new(),
        summary: String::new(),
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
            Lines::Linked => " (linked text)".to_owned(),
            Lines::Dated if section.due => {
                " (dated lines; the date is the day of the next look)".to_owned()
            }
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
