//! `kuma health`: what a program can find in the whole store for Claude to look at, and what
//! changed since the last health check (D-45).
//!
//! It reads the last commit, as `kuma start` does, because an edit that nobody saved can belong to
//! another session. What it prints is a hint and refuses nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

use crate::check;
use crate::check::answers;
use crate::check::linked;
use crate::check::words;
use crate::commands::output::fail;
use crate::commands::today;
use crate::page::document::{self, Document};
use crate::page::files::{self, Place, normalize};
use crate::page::front_matter::FrontMatter;
use crate::page::kinds::{Kind, Kinds};
use crate::store::git::{self, Error};
use crate::store::location::{self, Env};
use crate::store::snapshot::Snapshot;

/// How long a proposal waits before the check names it, in days.
const WAIT_DAYS: i64 = 30;

/// A check is due after this many new items.
const DUE_ITEMS: usize = 10;

/// A check is also due after this many days, when an item changed in them.
const DUE_DAYS: i32 = 30;

/// No check is due before this many days have passed since the last one.
const REST_DAYS: i32 = 7;

/// What a health check starts from.
#[derive(Debug)]
pub(crate) struct Health {
    /// What the program found, one line each.
    pub found: Vec<String>,
    /// The items that changed since the last check, or every item when there was none.
    pub changed: Vec<PathBuf>,
    /// The day of the last check.
    pub last: Option<String>,
    /// How many sources no other item than a source uses.
    pub unused_sources: usize,
    /// The commit that the check read, for `kuma save --health-done`.
    pub commit: String,
}

/// Reads the last commit of the store. `today` is a date as YYYY-MM-DD.
pub(crate) fn health(store: &Path, today: &str) -> Result<Health, Error> {
    // Another session can save while this reads, so everything reads one commit.
    let commit = commit(store, "HEAD")?;
    let snapshot = Snapshot::of_tree(store, &commit)?;
    let kinds = check::load_kinds(snapshot.tree()).map_err(|e| Error::Check(e.to_string()))?;
    let docs = documents(snapshot.tree(), &kinds)?;
    let unreadable = kinds.unreadable.iter();
    let mut found: Vec<String> = unreadable
        .map(|path| {
            let path = shown(path);
            format!(
                "{path}: cannot be read, and neither can the items of the kind; repair it and start again"
            )
        })
        .collect();
    for doc in &docs {
        if doc.front_matter.is_err() {
            found.push(format!(
                "{}: cannot be read; run `kuma check`",
                shown(&doc.path)
            ));
        }
    }
    found.extend(outdated_links(&docs));
    found.extend(old_proposals(store, &commit, &docs, today)?);
    found.extend(shared_names(&docs));
    let core = PathBuf::from("hot.md");
    let core = snapshot.tree().join(&core).is_file().then_some(core);
    let items = docs.iter().map(|doc| doc.path.clone());
    let files: Vec<PathBuf> = core.into_iter().chain(items).collect();
    let since = Since::read(store, &commit, today)?;
    Ok(Health {
        found,
        commit,
        changed: files
            .into_iter()
            .filter(|path| since.changed.contains(path))
            .collect(),
        last: since.last,
        unused_sources: unused_sources(&docs),
    })
}

/// The full id of the commit that a finished check read, as `kuma health` printed it.
pub(crate) fn checked_commit(store: &Path, name: &str) -> Result<String, Error> {
    let unknown = || {
        Error::Git(format!(
            "{name:?} is no commit of this store; name the one that `kuma health` printed"
        ))
    };
    let id = commit(store, name).map_err(|_| unknown())?;
    let known = git::git(store, ["merge-base", "--is-ancestor", &id, "HEAD"])?;
    known.status.success().then_some(id).ok_or_else(unknown)
}

fn commit(store: &Path, name: &str) -> Result<String, Error> {
    let name = format!("{name}^{{commit}}");
    let id = ["rev-parse", "--verify", "--end-of-options", &name];
    Ok(git::git_ok(store, id)?.trim().to_owned())
}

/// Why a health check is due, for the start of a session; `None` when it is not. `is_item` says
/// whether the last commit holds an item at a path.
pub(crate) fn due(
    store: &Path,
    today: &str,
    is_item: impl Fn(&Path) -> bool,
) -> Result<Option<String>, Error> {
    let since = Since::read(store, "HEAD", today)?;
    let today = date(today)?;
    let days = |from: &str| -> Result<i32, Error> { Ok((today - date(from)?).get_days()) };
    if let Some(last) = &since.last
        && days(last)? < REST_DAYS
    {
        return Ok(None);
    }
    let count = |paths: &BTreeSet<PathBuf>| paths.iter().filter(|path| is_item(path)).count();
    let (new, changed) = (count(&since.added), count(&since.changed));
    let from = since.last.as_ref().unwrap_or(&since.first);
    if new < DUE_ITEMS && (changed == 0 || days(from)? < DUE_DAYS) {
        return Ok(None);
    }
    let why = since.last.map_or_else(
        || format!("there was none yet, and the store holds {changed} items"),
        |last| format!("since the last one on {last}, {changed} items changed, {new} of them new"),
    );
    Ok(Some(format!(
        "A health check of the store is due: {why}. Offer it once at a pause; see the skill."
    )))
}

fn date(text: &str) -> Result<Date, Error> {
    text.parse()
        .map_err(|error| Error::Git(format!("cannot read the date {text:?}: {error}")))
}

/// What changed since the last health check.
struct Since {
    /// The day of the last check.
    last: Option<String>,
    /// The day of the first commit of the store.
    first: String,
    /// The files that a commit since then added.
    added: BTreeSet<PathBuf>,
    /// The files that a commit since then added or changed.
    changed: BTreeSet<PathBuf>,
}

impl Since {
    /// Reads the commits up to `head` that no recorded check read, so that a save of another machine
    /// or session counts also when it is older than the end of the check.
    fn read(store: &Path, head: &str, today: &str) -> Result<Since, Error> {
        let format = "--format=%ad%x09%(trailers:key=Checked,valueonly,unfold,separator=%x2C)";
        let log = [
            "-c",
            "trailer.separators=:",
            "log",
            "--no-color",
            "--no-show-signature",
            "--date=short-local",
            format,
            head,
            "--",
        ];
        let log = git::git_ok(store, log)?;
        let mut last: Option<String> = None;
        let mut first = String::new();
        let mut range = vec![head.to_owned()];
        for line in log.lines() {
            let mut parts = line.split('\t');
            let (Some(day), Some(ids)) = (parts.next(), parts.next()) else {
                continue;
            };
            day.clone_into(&mut first);
            // A trailer can also be written by hand.
            let ids = ids.split(',').map(str::trim);
            let ids: Vec<&str> = ids.filter(|id| is_full_id(id)).collect();
            range.extend(ids.iter().map(|id| format!("^{id}")));
            // The clock of a machine can be ahead, and that day says nothing.
            if !ids.is_empty() && day <= today && last.as_deref().is_none_or(|last| last < day) {
                last = Some(day.to_owned());
            }
        }
        let options = [
            "-c",
            "log.showRoot=true",
            "log",
            "--no-color",
            "--no-show-signature",
            // A commit in a trailer can be gone, such as after a change of the history.
            "--ignore-missing",
            // Of a merge, only the files that differ from both sides are new.
            "--diff-merges=combined",
            "--no-renames",
            "--name-status",
            "-z",
            "--format=",
        ];
        let arguments = options
            .into_iter()
            .chain(range.iter().map(String::as_str))
            .chain(["--"]);
        let names = git::git_bytes(store, arguments)?;
        let mut names = names.split(|byte| *byte == 0);
        let (mut added, mut changed) = (BTreeSet::new(), BTreeSet::new());
        while let Some(status) = names.next() {
            // Git can put an empty name or a line break between two commits.
            let status = status.trim_ascii();
            if status.is_empty() {
                continue;
            }
            let Some(path) = names.next() else { break };
            let path = git::path_of(path);
            // A merge has one letter for each side.
            if status.iter().all(|letter| *letter == b'A') {
                added.insert(path.clone());
            }
            changed.insert(path);
        }
        Ok(Since {
            last,
            first,
            added,
            changed,
        })
    }
}

fn is_full_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Every item in `tree`, a copy of a commit, sorted by path.
fn documents(tree: &Path, kinds: &Kinds) -> Result<Vec<Document>, Error> {
    let names = Rc::new(kinds.kinds.iter().map(|kind| kind.name.clone()).collect());
    let mut docs = Vec::new();
    for path in files::files(tree).map_err(|error| Error::Io(tree.to_path_buf(), error))? {
        let place = files::place(&path, kinds);
        let (Place::Item(position), true) = (place, files::is_markdown(&path)) else {
            continue;
        };
        let full = tree.join(&path);
        if !std::fs::symlink_metadata(&full).is_ok_and(|meta| meta.is_file()) {
            continue;
        }
        let bytes = std::fs::read(&full).map_err(|error| Error::Io(path.clone(), error))?;
        let kind = kinds.kinds.get(position).cloned();
        let text = git::text(&bytes);
        docs.push(Document::new(
            path,
            place,
            text,
            true,
            kind,
            Rc::clone(&names),
        ));
    }
    Ok(docs)
}

/// The kind and the fields of an item that is in use.
fn in_use(doc: &Document) -> Option<(&Kind, &FrontMatter)> {
    let (kind, fields) = (doc.kind()?, doc.front_matter.as_ref().ok()?);
    // A source has no status, and only this field says that another one replaced it.
    let replaced = fields.text("replaced_by").is_some_and(|by| !by.is_empty());
    let out = replaced || matches!(fields.text("status"), Some("replaced" | "rejected"));
    (!out).then_some((kind, fields))
}

/// The linked text that rests on an item which another one replaced. A text that also links to the
/// other one tells the story of both.
fn outdated_links(docs: &[Document]) -> Vec<String> {
    let replaced: BTreeMap<&Path, Option<PathBuf>> = docs
        .iter()
        .filter_map(|doc| {
            let fields = doc.front_matter.as_ref().ok()?;
            let raw = fields.text("file");
            let by = fields
                .text("replaced_by")
                .filter(|by| !by.is_empty())
                .map(|by| files::portable(&normalize(Path::new(by))));
            (by.is_some() || fields.text("status") == Some("replaced")).then_some((
                doc.path.as_path(),
                raw,
                by,
            ))
        })
        .flat_map(|(path, raw, by)| {
            let raw = raw.filter(|raw| !raw.is_empty()).map(Path::new);
            [Some(path), raw]
                .into_iter()
                .flatten()
                .map(move |path| (path, by.clone()))
        })
        .collect();
    let mut found = Vec::new();
    for doc in docs {
        let Some((kind, fields)) = in_use(doc) else {
            continue;
        };
        for (section, block) in words::sections(&doc.text, fields.body_line) {
            if !document::is_linked(kind, &section) {
                continue;
            }
            let targets = linked::targets(&doc.path, &block);
            for target in &targets {
                let Some(by) = replaced.get(target.as_path()) else {
                    continue;
                };
                if by.as_ref().is_some_and(|by| targets.contains(by)) {
                    continue;
                }
                // The field can hold any text, and only the path of an item may show.
                let by = by
                    .as_ref()
                    .filter(|by| docs.iter().any(|doc| doc.path == **by));
                let by = by.map_or_else(
                    || "which is replaced".to_owned(),
                    |by| format!("which {} replaces", shown(by)),
                );
                found.push(format!(
                    "{}:{}: links to {}, {by}; look whether the text still holds",
                    shown(&doc.path),
                    block.line,
                    shown(target)
                ));
            }
        }
    }
    found
}

/// The proposals that have waited for the owner's answer for [`WAIT_DAYS`] or longer.
fn old_proposals(
    store: &Path,
    commit: &str,
    docs: &[Document],
    today: &str,
) -> Result<Vec<String>, Error> {
    let limit = date(today)?
        .checked_sub(Span::new().days(WAIT_DAYS))
        .map_err(|error| Error::Git(format!("cannot count back from {today}: {error}")))?
        .to_string();
    let mut found = Vec::new();
    for doc in docs {
        // The text of a source is raw material or notes, so a line in it proposes nothing.
        if in_use(doc).is_none_or(|(kind, _)| kind.is_source()) {
            continue;
        }
        let lines = answers::waiting_lines(&doc.text);
        if lines.is_empty() {
            continue;
        }
        let days = days_of_lines(store, commit, &doc.path)?;
        for line in lines {
            if let Some(day) = days.get(line - 1).filter(|day| **day <= limit) {
                found.push(format!(
                    "{}:{line}: a proposal waits for the owner since {day}",
                    shown(&doc.path)
                ));
            }
        }
    }
    Ok(found)
}

/// The day on which each line of a file got its words, from the first line on.
fn days_of_lines(store: &Path, commit: &str, path: &Path) -> Result<Vec<String>, Error> {
    // No git option clears `blame.ignoreRevsFile` in every version, so git reads no settings of the
    // owner here. Every command before this one asked git whether it trusts the folder.
    let output = git::git_command(store)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "safe.directory=*", "blame", "--line-porcelain"])
        .args([commit, "--"])
        .arg(path)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if !output.status.success() {
        return Err(Error::Git(format!(
            "git blame failed: {}",
            git::one_line(&output.stderr)
        )));
    }
    let blame = String::from_utf8_lossy(&output.stdout);
    let mut days = Vec::new();
    let mut day = String::new();
    for line in blame.split('\n') {
        if let Some(seconds) = line.strip_prefix("author-time ") {
            let time = seconds.parse().ok();
            let time = time.and_then(|seconds| Timestamp::from_second(seconds).ok());
            day = time.map_or_else(String::new, |time| {
                time.to_zoned_datetime(TimeZone::system())
                    .date()
                    .to_string()
            });
        } else if line.starts_with('\t') {
            // Each line of the file comes after a tab, below the lines about its commit.
            days.push(std::mem::take(&mut day));
        }
    }
    Ok(days)
}

/// The pages of one kind that share a title or an alias.
fn shared_names(docs: &[Document]) -> Vec<String> {
    let mut pages: BTreeMap<(&str, String), BTreeSet<&Path>> = BTreeMap::new();
    for doc in docs {
        let Some((kind, fields)) = in_use(doc).filter(|(kind, _)| kind.page) else {
            continue;
        };
        for name in document::names(fields) {
            let same = pages.entry((&kind.name, name)).or_default();
            same.insert(&doc.path);
        }
    }
    let groups: BTreeSet<BTreeSet<&Path>> =
        pages.into_values().filter(|same| same.len() > 1).collect();
    groups
        .iter()
        .map(|same| {
            let names: Vec<String> = same.iter().map(|path| shown(path)).collect();
            format!(
                "{}: the same title or alias; join them when they are about the same",
                names.join(" and ")
            )
        })
        .collect()
}

/// How many sources in use no item of another kind points to.
fn unused_sources(docs: &[Document]) -> usize {
    let is_source = |doc: &&Document| doc.kind().is_some_and(Kind::is_source);
    let used: BTreeSet<PathBuf> = docs
        .iter()
        .filter(|doc| !is_source(doc))
        .flat_map(document::targets)
        .map(|(_, target)| target)
        .collect();
    docs.iter()
        .filter(is_source)
        .filter_map(|doc| Some((doc, in_use(doc)?.1)))
        .filter(|(doc, fields)| {
            let raw = fields.text("file").map(Path::new);
            !used.contains(&doc.path) && raw.is_none_or(|raw| !used.contains(raw))
        })
        .count()
}

/// A path on one line, because a file name can hold a line break.
fn shown(path: &Path) -> String {
    path.display().to_string().replace(char::is_control, " ")
}

/// Prints what to look at.
pub(crate) fn run(flag: Option<&Path>, env: &Env) -> ExitCode {
    let health = today()
        .and_then(|today| Ok((today, location::open(flag, env).map_err(|e| e.to_string())?)))
        .and_then(|(today, store)| health(&store, &today).map_err(|e| e.to_string()));
    let health = match health {
        Ok(health) => health,
        Err(message) => return fail("kuma health", &message),
    };
    for line in &health.found {
        println!("{line}");
    }
    for path in &health.changed {
        let path = path.display().to_string().replace(char::is_control, " ");
        match &health.last {
            Some(last) => println!("{path}: changed since the check of {last}"),
            None => println!("{path}: not checked yet"),
        }
    }
    eprintln!(
        "kuma health: {} to look at, {} to read; sources that no other item uses: {}",
        health.found.len(),
        health.changed.len(),
        health.unused_sources
    );
    eprintln!(
        "kuma health: record the finished check with `kuma save --health-done {}`",
        health.commit
    );
    ExitCode::SUCCESS
}
