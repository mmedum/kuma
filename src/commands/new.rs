//! `kuma new`: creates an item from the template of its kind.

mod handed;
mod name;
mod template;

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sha2::{Digest, Sha256};

use crate::check;
use crate::commands::items::items_of;
use crate::commands::kinds::describe;
use crate::commands::new::handed::{Raw, handed_over};
use crate::commands::new::name::file_stem;
use crate::commands::new::template::{fill, links_to, with_links};
use crate::commands::output::fail;
use crate::commands::{now, today};
use crate::page::document::{RawFile, names};
use crate::page::files;
use crate::page::finding::{Finding, Severity};
use crate::page::front_matter::{self, FrontMatter, GENERATED, VERIFIED};
use crate::page::kind::Origin;
use crate::page::kinds::{self, Kind, Kinds, RESOURCE, SET_BY_NEW};
use crate::store::files::{Files, Unreadable};
use crate::store::git;
use crate::store::location::{self, Env};
use crate::text;

/// What `kuma new` creates.
#[derive(Debug, Clone)]
struct NewItem<'a> {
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
struct Created {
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
fn new_item(store_dir: &Path, request: &NewItem<'_>) -> Result<Created, NewError> {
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
    let mut values = first_values(kind, origin, request);
    let relations = take_fields(&files, kind, request, &mut values)?;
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

/// The values that `kuma new` sets itself.
fn first_values(kind: &Kind, origin: Origin, request: &NewItem<'_>) -> Vec<(String, String)> {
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
    values
}

/// Adds the fields of the request to `values`, and returns the links of those that name a section of
/// relations, each with the name of its section.
fn take_fields<'a>(
    files: &Files,
    kind: &'a Kind,
    request: &NewItem<'_>,
    values: &mut Vec<(String, String)>,
) -> Result<Vec<(&'a str, Vec<String>)>, NewError> {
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
            let links = links_to(files, kind, value).ok_or_else(|| {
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
    Ok(relations)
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

/// The other pages of the same kind that share a title or an alias with the page at `path`, whatever
/// their case. Two people can share a name, so this refuses nothing. An item that is no page has none.
fn namesakes(store_dir: &Path, path: &Path) -> Result<Vec<PathBuf>, Unreadable> {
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
            print_created(&store, kind, created);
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

/// Prints the paths of the item, what its sections hold, and what the owner or Claude should look at.
fn print_created(store: &Path, kind: &str, created: Created) {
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
    if let Ok(files) = Files::pages(store)
        && let Some(found) = files.kinds().by_name(kind)
    {
        println!();
        print!("{}", describe(found));
    }
    match namesakes(store, &path) {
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
}
