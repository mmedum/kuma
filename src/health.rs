//! `kuma health`: what a program can find in the whole store for Claude to look at, and what
//! changed since the last health check (D-45).
//!
//! It reads the last commit, as `kuma start` does, because an edit that nobody saved can belong to
//! another session. What it prints is a hint and refuses nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

use crate::answers;
use crate::check;
use crate::compare;
use crate::front_matter::FrontMatter;
use crate::items;
use crate::kinds::Kind;
use crate::linked;
use crate::links;
use crate::location::normalize;
use crate::rules::Document;
use crate::save::{self, Error, Snapshot};
use crate::store::{self, Place};
use crate::words;

/// How long a proposal waits before the check names it, in days.
const WAIT_DAYS: i64 = 30;

/// How long the comparison of the whole store with its sources may take.
const COMPARE_TIME: Duration = Duration::from_secs(120);

/// A check is due after this many new items.
const DUE_ITEMS: usize = 10;

/// A check is also due after this many days, when an item changed in them.
const DUE_DAYS: i32 = 30;

/// No check is due before this many days have passed since the last one.
const REST_DAYS: i32 = 7;

/// What a health check starts from.
#[derive(Debug)]
pub struct Health {
    /// What the program found, one line each.
    pub found: Vec<String>,
    /// The items that changed since the last check, or every item when there was none.
    pub changed: Vec<PathBuf>,
    /// The day of the last check.
    pub last: Option<String>,
    /// How many sources no other item than a source uses.
    pub unused_sources: usize,
    /// How many texts have a quote or a number whose source kuma cannot read.
    pub not_compared: usize,
}

/// Reads the last commit of the store. `today` is a date as YYYY-MM-DD.
pub fn health(store: &Path, today: &str) -> Result<Health, Error> {
    let snapshot = Snapshot::of_tree(store, "HEAD")?;
    let docs = documents(snapshot.tree())?;
    let mut found = Vec::new();
    for doc in &docs {
        if doc.front_matter.is_err() {
            found.push(format!(
                "{}: cannot be read; run `kuma check`",
                shown(&doc.path)
            ));
        }
    }
    found.extend(outdated_links(&docs));
    found.extend(old_proposals(store, &docs, today)?);
    found.extend(shared_names(&docs));
    let files: Vec<PathBuf> = docs.iter().map(|doc| doc.path.clone()).collect();
    let quiet = !save::is_strictest(snapshot.tree());
    let compared = compare::lines(snapshot.tree(), &files, |_| None, quiet, COMPARE_TIME);
    let not_compared = compared.iter().filter(|line| line.unread).count();
    found.extend(
        compared
            .into_iter()
            .filter(|line| !line.unread)
            .map(|line| line.text),
    );
    let since = Since::read(store)?;
    Ok(Health {
        found,
        changed: files
            .into_iter()
            .filter(|path| since.changed.contains(path))
            .collect(),
        last: since.last,
        unused_sources: unused_sources(&docs),
        not_compared,
    })
}

/// Why a health check is due, for the start of a session; `None` when it is not. `is_item` says
/// whether the last commit holds an item at a path.
pub(crate) fn due(
    store: &Path,
    today: &str,
    is_item: impl Fn(&Path) -> bool,
) -> Result<Option<String>, Error> {
    let since = Since::read(store)?;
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
    /// Reads the commits that no recorded check descends from, so that a save of another machine
    /// counts also when it is older than the check.
    fn read(store: &Path) -> Result<Since, Error> {
        let format = "--format=%H%x09%ad%x09%(trailers:key=Checked,valueonly,separator=%x2C)";
        let log = [
            "log",
            "--no-color",
            "--date=short-local",
            format,
            "HEAD",
            "--",
        ];
        let log = save::git_ok(store, log)?;
        let mut last = None;
        let mut first = String::new();
        let mut range = vec!["HEAD".to_owned()];
        for line in log.lines() {
            let mut parts = line.split('\t');
            let (Some(id), Some(day)) = (parts.next(), parts.next()) else {
                continue;
            };
            day.clone_into(&mut first);
            if parts.next().is_some_and(|value| !value.trim().is_empty()) {
                last.get_or_insert_with(|| day.to_owned());
                range.push(format!("^{id}"));
            }
        }
        let options = [
            "log",
            "--no-color",
            "--diff-merges=off",
            "--no-renames",
            "--name-status",
            "-z",
            "--format=",
        ];
        let arguments = options
            .into_iter()
            .chain(range.iter().map(String::as_str))
            .chain(["--"]);
        let names = save::git_bytes(store, arguments)?;
        let mut names = names.split(|byte| *byte == 0).filter(|name| {
            // Git can put an empty name or a line break between two commits.
            !name.iter().all(u8::is_ascii_whitespace)
        });
        let (mut added, mut changed) = (BTreeSet::new(), BTreeSet::new());
        while let (Some(status), Some(path)) = (names.next(), names.next()) {
            let path = save::path_of(path);
            if status.trim_ascii() == b"A" {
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

/// Every item in `tree`, a copy of the last commit, sorted by path.
fn documents(tree: &Path) -> Result<Vec<Document>, Error> {
    let kinds = check::load_kinds(tree).map_err(|error| Error::Check(error.to_string()))?;
    let names = Rc::new(kinds.kinds.iter().map(|kind| kind.name.clone()).collect());
    let mut docs = Vec::new();
    for path in store::files(tree).map_err(|error| Error::Io(tree.to_path_buf(), error))? {
        let place = store::place(&path, &kinds);
        let (Place::Item(position), true) = (place, store::is_markdown(&path)) else {
            continue;
        };
        let full = tree.join(&path);
        if !std::fs::symlink_metadata(&full).is_ok_and(|meta| meta.is_file()) {
            continue;
        }
        let bytes = std::fs::read(&full).map_err(|error| Error::Io(path.clone(), error))?;
        let kind = kinds.kinds.get(position).cloned();
        let text = save::text(&bytes);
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
    let out = matches!(fields.text("status"), Some("replaced" | "rejected"));
    (!out).then_some((kind, fields))
}

/// The linked text that rests on an item which another one replaced. A text that also links to the
/// other one tells the story of both.
fn outdated_links(docs: &[Document]) -> Vec<String> {
    let replaced: BTreeMap<&Path, Option<PathBuf>> = docs
        .iter()
        .filter_map(|doc| {
            let fields = doc.front_matter.as_ref().ok()?;
            let by = fields
                .text("replaced_by")
                .filter(|by| !by.is_empty())
                .map(|by| store::portable(&normalize(Path::new(by))));
            (by.is_some() || fields.text("status") == Some("replaced"))
                .then_some((doc.path.as_path(), by))
        })
        .collect();
    let mut found = Vec::new();
    for doc in docs {
        let Some((kind, fields)) = in_use(doc) else {
            continue;
        };
        for (section, block) in words::sections(&doc.text, fields.body_line) {
            if !linked::is_linked(kind, &section) {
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
                let by = by.as_ref().map_or_else(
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
fn old_proposals(store: &Path, docs: &[Document], today: &str) -> Result<Vec<String>, Error> {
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
        let days = days_of_lines(store, &doc.path)?;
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
fn days_of_lines(store: &Path, path: &Path) -> Result<Vec<String>, Error> {
    let arguments = ["blame", "--line-porcelain", "HEAD", "--"].map(OsStr::new);
    let blame = save::git_ok(store, arguments.into_iter().chain([path.as_os_str()]))?;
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
        for name in items::names(fields) {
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
        .flat_map(links::targets)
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
