//! `kuma new`: creates an item from the template of its kind.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

use crate::check;
use crate::commands::items::items_of;
use crate::commands::kinds::describe;
use crate::commands::output::fail;
use crate::commands::{now, today};
use crate::page::document::{self, RAW_BYTES, RawFile, names};
use crate::page::files;
use crate::page::finding::{Finding, Severity};
use crate::page::front_matter::{self, FrontMatter, GENERATED, SOURCES, VERIFIED, Value};
use crate::page::kind::{Origin, is_date};
use crate::page::kinds::{self, FileName, Kind, Kinds, RESOURCE, SET_BY_NEW};
use crate::page::link;
use crate::page::web_page;
use crate::store::files::{Files, Unreadable};
use crate::store::git;
use crate::store::location::{self, Env};
use crate::text;

/// What `kuma new` creates.
#[derive(Debug, Clone)]
pub(crate) struct NewItem<'a> {
    /// The name of the kind.
    pub kind: &'a str,
    /// The title.
    pub title: &'a str,
    /// One line that names what is inside.
    pub description: &'a str,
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
    /// The time, for the fields that say when the item was written and confirmed.
    pub now: &'a str,
}

/// A file that a source keeps, and how.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Handed<'a> {
    /// The file byte for byte.
    File(&'a Path),
    /// The text that a person sees on the web page in this file.
    WebPage(&'a Path),
}

/// What `kuma new` created, as paths from the store root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Created {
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
pub(crate) enum NewError {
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

impl From<Unreadable> for NewError {
    fn from(error: Unreadable) -> NewError {
        NewError::Check(error.into())
    }
}

/// Creates an item of a kind from its template, with a copy of the file that the request names.
///
/// The item starts `stable`, with `verified` at this time, when the owner supplied it, and `draft`
/// otherwise; a topic page of Claude starts `stable` too. A path given for a section of relations
/// becomes a link there. The file name never replaces a file: a taken name gets `-2`, `-3` and so on.
/// The new item and the copy are checked, and removed again when one breaks a rule.
pub(crate) fn new_item(store_dir: &Path, request: &NewItem<'_>) -> Result<Created, NewError> {
    let files = Files::pages(store_dir)?;
    let kinds = files.kinds();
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
        ("type".to_owned(), kind.name.clone()),
        ("title".to_owned(), request.title.to_owned()),
        ("description".to_owned(), request.description.to_owned()),
        ("created".to_owned(), request.today.to_owned()),
        (GENERATED.to_owned(), request.now.to_owned()),
        ("origin".to_owned(), request.origin.to_owned()),
    ];
    if kind.status {
        // A topic page states no fact, so it can be in use without the owner's answer.
        let states_nothing = kind.is_topic() && origin == Origin::Claude;
        let status = if origin == Origin::Owner || states_nothing {
            "stable"
        } else {
            "draft"
        };
        values.push(("status".to_owned(), status.to_owned()));
    }
    if kind.verified && origin == Origin::Owner {
        values.push((VERIFIED.to_owned(), request.now.to_owned()));
    }
    let mut relations = Vec::new();
    let mut given = BTreeSet::new();
    for (key, value) in request.fields {
        let key = &front_matter::short(key).to_owned();
        if !given.insert(key.clone()) {
            return Err(NewError::Field(format!(
                "`{key}` is given twice; write a list as one value, such as `--field '{key}=[a, b]'`"
            )));
        }
        if SET_BY_NEW.contains(&key.as_str()) {
            return Err(NewError::Field(format!(
                "`kuma new` sets `{key}` itself; give the title, description and origin as options"
            )));
        }
        if request.file.is_some() && [RESOURCE, "sha256"].contains(&key.as_str()) {
            return Err(NewError::Field(format!(
                "`--file` sets `{key}` itself; leave out the field"
            )));
        }
        let mut sections = kind.sections.iter();
        let section = sections.find(|section| section.relations.is_some() && section.key() == *key);
        if let Some(section) = section.filter(|_| kind.field(key).is_none()) {
            let links = links_to(&files, kind, value).ok_or_else(|| {
                NewError::Field(format!(
                    "`{key}` takes paths from the store root, such as `people/jane-doe.md`"
                ))
            })?;
            relations.push((section.name.as_str(), links));
            continue;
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
    let raw = handed_over(store_dir, kind, request.file, &values)?;
    if let Some(raw) = &raw {
        values.push(("sha256".to_owned(), text::hex(&Sha256::digest(&raw.bytes))));
    }
    let mut text = fill(template, &values)?;
    for (section, links) in relations {
        text = with_links(&text, section, &links);
    }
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

/// Reads the file or the web page that the request names, for a source that keeps it.
fn handed_over(
    store_dir: &Path,
    kind: &Kind,
    file: Option<Handed<'_>>,
    values: &[(String, String)],
) -> Result<Option<Raw>, NewError> {
    let Some(file) = file else {
        return Ok(None);
    };
    if !kind.is_source() {
        return Err(NewError::File(format!(
            "a {} keeps no file; make a source with `--file`, and name it in the item that uses it",
            kind.name
        )));
    }
    let is_given = |(key, value): &(String, String)| key == SOURCES && !value.trim().is_empty();
    let raw = match file {
        Handed::File(file) => read_raw(store_dir, file)?,
        Handed::WebPage(_) if !values.iter().any(is_given) => {
            return Err(NewError::Field(
                "give the address of the page with `--field 'sources=https://…'`".to_owned(),
            ));
        }
        Handed::WebPage(file) => read_web_page(store_dir, file)?,
    };
    Ok(Some(raw))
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
    let failed = |error: git::Error| NewError::File(error.to_string());
    let is_ignored = |path: &PathBuf| {
        let ignored = git::ignored(store_dir, [path]).map_err(failed)?;
        Ok::<bool, NewError>(!ignored.is_empty())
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
        git::git_ok(store_dir, ["rev-parse", "--git-path", "info/exclude"]).map_err(failed)?;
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
        let (folder, path) = (files::portable(folder), files::portable(path));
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
    let extension = path
        .extension()
        .map_or_default(|extension| extension.to_string_lossy().to_lowercase());
    // In the store, a file that ends in `.md` is an item, so a raw markdown file is kept as text.
    let extension = match extension.as_str() {
        "md" | "markdown" => "txt".to_owned(),
        "htm" => "html".to_owned(),
        _ => extension,
    };
    let extension = if document::is_raw_extension(&extension) {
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
    let html = String::from_utf8(read_bytes(path)?).map_err(|_| {
        NewError::File(format!(
            "{} is not UTF-8 text; keep the page as a PDF or as pasted text instead",
            path.display()
        ))
    })?;
    let page = web_page::read_within(html, PAGE_TIME).ok_or_else(|| {
        NewError::File(format!(
            "{} cannot be read, or takes too long; keep the page as a PDF or as pasted text instead",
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
            "{shown} is over the limit of {RAW_BYTES} bytes; keep its text instead, such as a transcript, and put into `sources` where the file is"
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
    let files = Files::pages(store_dir)?;
    for item in items_of(&files, &files.kinds(), Some("source"), None) {
        let Some(fields) = fields_of(&files, &item.path) else {
            continue;
        };
        let Some(raw) = fields.text(RESOURCE).and_then(link::in_field) else {
            continue;
        };
        if !files::is_raw_place(&raw) {
            continue;
        }
        let held = files.file(&raw);
        if held.is_none_or(|held| held.bytes != bytes.len() as u64) {
            continue;
        }
        let full = store_dir.join(&raw);
        if fs::read(&full).map_err(|error| NewError::Io(full, error))? == bytes {
            return Ok(Some(raw.display().to_string()));
        }
    }
    Ok(None)
}

/// The other pages of the same kind that share a title or an alias with the page at `path`, whatever
/// their case. Two people can share a name, so this refuses nothing. An item that is no page has none.
pub(crate) fn namesakes(store_dir: &Path, path: &Path) -> Result<Vec<PathBuf>, Unreadable> {
    let files = Files::pages(store_dir)?;
    let kinds = files.kinds();
    let Some(kind) = files::kind_of(path, &kinds).filter(|kind| kind.page) else {
        return Ok(Vec::new());
    };
    let names_at = |path: &Path| {
        let fields = fields_of(&files, path);
        fields.map_or_else(BTreeSet::new, |fields| names(&fields))
    };
    let own = names_at(path);
    let items = items_of(&files, &kinds, Some(&kind.name), None).into_iter();
    let others = items.map(|item| item.path).filter(|other| other != path);
    Ok(others
        .filter(|other| !own.is_disjoint(&names_at(other)))
        .collect())
}

/// The fields of the item at `path`, when they can be read.
fn fields_of(files: &Files, path: &Path) -> Option<FrontMatter> {
    front_matter::parse(files.file(path)?.text.as_deref()?).ok()
}

fn remove(full: &Path) -> Result<(), NewError> {
    fs::remove_file(full).map_err(|error| NewError::Io(full.to_path_buf(), error))
}

pub(crate) fn find_kind<'a>(kinds: &'a Kinds, name: &str) -> Result<&'a Kind, NewError> {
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
                .is_some_and(|(name, _)| name == front_matter::written(key))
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

/// A link for each path in the value of `--field`, with the title of its item. A path that names no
/// item is its own title, and the check then refuses the new item. `None` when the value holds
/// something else than paths.
fn links_to(files: &Files, kind: &Kind, value: &str) -> Option<Vec<String>> {
    // The name of a section can hold any letter, and that of a field cannot, so the value is read
    // under a name of its own.
    const PATHS: &str = "paths";
    let field = render(PATHS, value).ok()?;
    let fields = front_matter::parse(&format!("---\n{field}\n---\n")).ok()?;
    let from = Path::new(&kind.folder).join("new.md");
    let line_of = |path: &String| {
        let to = link::in_field(path)?;
        let title = fields_of(files, &to).and_then(|fields| Some(fields.text("title")?.to_owned()));
        let title = title.unwrap_or_else(|| to.display().to_string());
        Some(format!("- {}", link::to_file(&from, &to, &title)))
    };
    fields
        .get(PATHS)?
        .value
        .texts()
        .iter()
        .map(line_of)
        .collect()
}

/// The text with `relations` as lines at the end of the section, which it gets when it lacks it.
fn with_links(text: &str, section: &str, relations: &[String]) -> String {
    if relations.is_empty() {
        return text.to_owned();
    }
    let mut lines: Vec<&str> = text.lines().collect();
    let heading = format!("## {section}");
    let start = lines.iter().position(|line| *line == heading);
    let start = start.unwrap_or_else(|| {
        lines.extend(["", heading.as_str()]);
        lines.len() - 1
    });
    let below = lines[start + 1..].iter();
    let next = below.clone().position(|line| line.starts_with("## "));
    let end = next.map_or(lines.len(), |index| start + 1 + index);
    let last = lines[..end].iter().rposition(|line| !line.is_empty());
    let last = last.unwrap_or(start);
    let has_list = last > start && lines[last].starts_with("- ");
    let mut added: Vec<&str> = Vec::new();
    added.extend((!has_list).then_some(""));
    added.extend(relations.iter().map(String::as_str));
    added.extend(next.map(|_| ""));
    lines.splice(last + 1..end, added);
    lines.join("\n") + "\n"
}

/// The field line `key: value`, in double quotes when a YAML reader would read the plain value
/// as something else.
fn render(key: &str, value: &str) -> Result<String, NewError> {
    if value.contains(['\n', '\r']) {
        return Err(NewError::Field(format!("the value of `{key}` is one line")));
    }
    match key {
        VERIFIED => return Ok(format!("{key}: {}", front_matter::confirmed_at(value))),
        GENERATED => return Ok(format!("{key}: {}", front_matter::written_at(value))),
        // An address alone is one source.
        SOURCES if !value.is_empty() && !value.starts_with('[') => {
            return render(key, &format!("[{{ resource: \"{value}\" }}]"));
        }
        _ => {}
    }
    let name = front_matter::written(key);
    let reads_back = |line: &str| {
        front_matter::parse(&format!("---\n{line}\n---\n")).is_ok_and(|fm| {
            fm.get(key).is_some_and(|field| match &field.value {
                Value::Text(text) => text == value,
                Value::List(_) | Value::Maps(_) => value.starts_with('['),
                Value::Empty => value.is_empty(),
                Value::Map(_) => false,
            })
        })
    };
    let plain = format!("{name}: {value}");
    if reads_back(&plain) {
        return Ok(plain);
    }
    let quoted = format!("{name}: \"{value}\"");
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
    // The date in front of a dated name keeps it apart from the reserved ones.
    if files::RESERVED_NAMES.contains(&short.as_str()) && kind.file_name == FileName::ShortName {
        return Err(NewError::Name(format!(
            "the store keeps the name `{short}.md` for a file that is no item; give another with `--name`"
        )));
    }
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
pub(crate) fn slug(text: &str) -> String {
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
        let text = fill(text, &[(RESOURCE.to_owned(), format!("/{copy}"))])?;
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

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one option of the command"
)]
pub(crate) fn run(
    flag: Option<&Path>,
    env: &Env,
    kind: &str,
    title: &str,
    description: &str,
    origin: &str,
    fields: &[String],
    name: Option<&str>,
    file: Option<Handed<'_>>,
) -> ExitCode {
    let mut pairs = Vec::new();
    for field in fields {
        let Some((key, value)) = field.split_once('=') else {
            return fail(
                "kuma new",
                &format!("give a field as key=value, not {field:?}"),
            );
        };
        pairs.push((key.to_owned(), value.to_owned()));
    }
    let today = match today() {
        Ok(today) => today,
        Err(message) => return fail("kuma new", &message),
    };
    let now = match now() {
        Ok(now) => now,
        Err(message) => return fail("kuma new", &message),
    };
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma new", &error.to_string()),
    };
    let request = NewItem {
        kind,
        title,
        description,
        origin,
        fields: &pairs,
        name,
        file,
        today: &today,
        now: &now,
    };
    match new_item(&store, &request) {
        Ok(created) => {
            let path = created.item;
            println!("{}", path.display());
            if let Some(raw) = created.raw {
                println!("{}", raw.display());
                if created.unread {
                    eprintln!(
                        "kuma new: the check cannot read all that {} holds, so it can miss a secret or a hidden text in it",
                        raw.display()
                    );
                }
            }
            if created.hidden > 0 {
                eprintln!(
                    "kuma new: the page hides {} characters from a person, and the copy leaves them out; when text is missing, ask the owner for a PDF",
                    created.hidden
                );
            }
            for warning in created.warnings {
                eprintln!("kuma new: {warning}");
            }
            if let Ok(files) = Files::pages(&store)
                && let Some(found) = files.kinds().by_name(kind)
            {
                println!();
                print!("{}", describe(found));
            }
            match namesakes(&store, &path) {
                Ok(others) => {
                    for other in others {
                        eprintln!(
                            "kuma new: {} has the same title or alias; if it is about the same, write there and delete {}",
                            other.display(),
                            path.display()
                        );
                    }
                }
                Err(error) => {
                    eprintln!("kuma new: cannot look for pages of the same name: {error}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(NewError::Refused(findings)) => {
            for finding in &findings {
                println!("{finding}");
            }
            eprintln!(
                "kuma new: the new item breaks {} rules, so it was not kept",
                findings.len()
            );
            ExitCode::from(1)
        }
        Err(error) => fail("kuma new", &error.to_string()),
    }
}
