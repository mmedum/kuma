//! The running record, derived from the git history of the store (D-24).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::answers::{self, Answer, Edit, Version};
use crate::rules;
use crate::save::{self, Error};
use crate::store;

/// One line of the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// The author date of the commit, as YYYY-MM-DD.
    pub date: String,
    /// The event, such as `added` or `used`.
    pub event: &'static str,
    /// The path from the store root.
    pub path: String,
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "- {} | {} | {}", self.date, self.event, self.path)
    }
}

/// One commit of the history, as the record reads it.
pub(crate) struct Commit {
    pub(crate) id: String,
    pub(crate) parents: Vec<String>,
    /// The markdown files that the commit changes; none for a merge commit.
    pub(crate) changed: Vec<String>,
    date: String,
    pub(crate) events: Vec<Event>,
    /// Whether the owner said "forget this": the commit adds a line to `erased.md`.
    pub(crate) forgets: bool,
    /// The paths that a "forget this" deleted.
    erased: Vec<String>,
    /// The paths where the patch shows the end of a proposed line that starts on an earlier line.
    long: BTreeSet<String>,
}

/// The events of the record, newest first. With `since`, a date as YYYY-MM-DD, only the
/// commits of that day and later count.
///
/// A path that a "forget this" commit deleted is left out of every commit that does not descend
/// from it, also when another machine made that commit later. An event comes at most once per
/// item and commit, and a `used` line at most once per item and day.
pub fn events(store: &Path, since: Option<&str>) -> Result<Vec<Event>, Error> {
    let commits = commits(store, "HEAD")?;
    let mut hidden: Vec<(&[String], BTreeSet<String>)> = Vec::new();
    for commit in commits.iter().filter(|commit| !commit.erased.is_empty()) {
        let range = format!("{}..HEAD", commit.id);
        let later = save::git_ok(store, ["rev-list", "--ancestry-path", &range])?;
        hidden.push((&commit.erased, later.lines().map(str::to_owned).collect()));
    }
    let is_hidden = |commit: &Commit, path: &String| {
        hidden
            .iter()
            .any(|(paths, later)| paths.contains(path) && !later.contains(&commit.id))
    };
    let mut used: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut events = Vec::new();
    for commit in &commits {
        if since.is_some_and(|since| commit.date.as_str() < since) {
            continue;
        }
        // A save can name one item twice in the same option.
        let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
        for event in &commit.events {
            if is_hidden(commit, &event.path)
                || !seen.insert((event.event, &event.path))
                || (event.event == "used" && !used.insert((&event.date, &event.path)))
            {
                continue;
            }
            events.push(event.clone());
        }
    }
    Ok(events)
}

/// The commits of `range`, newest first. A merge commit shows only its trailers, because the
/// commits that it joins hold every other event. An answer shows only when the diff agrees.
pub(crate) fn commits(store: &Path, range: &str) -> Result<Vec<Commit>, Error> {
    let log = save::git_ok(
        store,
        // The options fix what the owner's git settings could change: color, prefixes, the
        // diff of the first commit, diff attributes and the time zone of the dates.
        [
            "-c",
            "core.quotePath=false",
            "-c",
            "log.showRoot=true",
            "-c",
            "trailer.separators=:",
            "log",
            "--diff-merges=off",
            "--no-renames",
            "--no-color",
            "--no-textconv",
            "--text",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--date=short-local",
            "--patch-with-raw",
            // The lines around a change show the end of a dated line that goes over several lines.
            "--unified=5",
            "--format=%x01%H%x00%P%x00%ad%x00%(trailers:only,unfold)%x00",
            range,
            "--",
        ],
    )?;
    // A line of a patch starts with a sign, so only the format puts this byte at the start of one.
    // The bytes of a raw file hold it anywhere else.
    let log = log.strip_prefix('\u{1}').unwrap_or(&log);
    let mut commits: Vec<Commit> = log.split("\n\u{1}").filter_map(read_commit).collect();
    drop_unproven_answers(store, &mut commits)?;
    // Both versions of every file of a long history would take much memory at once.
    for commits in commits.chunks_mut(100) {
        add_long_proposals(store, commits)?;
    }
    Ok(commits)
}

/// Adds the event `proposed` for the dated lines that go over several lines. A patch does not show
/// where such a line starts and ends, so the files before and after the commit tell.
fn add_long_proposals(store: &Path, commits: &mut [Commit]) -> Result<(), Error> {
    // The text of a source item is raw material, so no proposal moves away from there.
    let files_of = |commit: &Commit| -> Vec<String> {
        let changed = commit.changed.iter().cloned();
        let files = changed.filter(|path| !path.starts_with("sources/"));
        files.filter(|_| !commit.long.is_empty()).collect()
    };
    let mut objects = Vec::new();
    for commit in commits.iter() {
        for path in files_of(commit) {
            let parent = commit.parents.first();
            objects.extend(parent.map(|parent| format!("{parent}:{path}")));
            objects.push(format!("{}:{path}", commit.id));
        }
    }
    let mut blobs = save::blobs(store, &objects)?.into_iter();
    let mut proposed = || {
        let bytes = blobs.next().flatten().unwrap_or_default();
        Version::read(&save::text(&bytes)).proposed()
    };
    for commit in commits {
        let mut added = Vec::new();
        // A line that another file of the commit loses moved, as to a history item.
        let mut gone = BTreeSet::new();
        for path in files_of(commit) {
            let is_first = commit.parents.is_empty();
            let old = if is_first {
                BTreeSet::new()
            } else {
                proposed()
            };
            let new = proposed();
            gone.extend(old.difference(&new).cloned());
            if commit.long.contains(&path) {
                added.push((path, &new - &old));
            }
        }
        for (path, lines) in added {
            let is_known = |event: &Event| event.event == "proposed" && event.path == path;
            if !lines.is_subset(&gone) && !commit.events.iter().any(is_known) {
                commit.events.push(Event {
                    date: commit.date.clone(),
                    event: "proposed",
                    path,
                });
            }
        }
    }
    Ok(())
}

/// The answer that an event stands for, if it is one.
pub(crate) fn answer_of(event: &Event) -> Option<Answer> {
    match event.event {
        "confirmed" => Some(Answer::Yes),
        "rejected" => Some(Answer::No),
        "withdrawn" => Some(Answer::Withdraw),
        _ => None,
    }
}

/// Removes the answers that the diff of their commit does not show, because a trailer can also be
/// written by hand. For a merge commit, the diff against any of its parents counts, and the one against
/// the last commit that they share: a merge that keeps a no holds the same as the side of the no, and
/// the side of the yes has no proposal left.
fn drop_unproven_answers(store: &Path, commits: &mut [Commit]) -> Result<(), Error> {
    let files_of = |commit: &Commit| -> BTreeSet<String> {
        let named = commit.events.iter().filter(|e| answer_of(e).is_some());
        // Git stops at a path such as `../a.md`, which a trailer written by hand can hold.
        let named: BTreeSet<String> = named
            .map(|event| event.path.clone())
            .filter(|path| rules::is_plain_path(path))
            .collect();
        if named.is_empty() {
            return named;
        }
        named.into_iter().chain(commit.changed.clone()).collect()
    };
    let mut objects = Vec::new();
    let mut bases = Vec::new();
    for commit in commits.iter() {
        let files = files_of(commit);
        let mut against = commit.parents.clone();
        if let ([this, other], false) = (&commit.parents[..], files.is_empty()) {
            // Two histories without a shared commit have no base.
            let base = save::git_ok(store, ["merge-base", this, other]);
            against.extend(base.ok().map(|base| base.trim().to_owned()));
        }
        for file in files {
            for side in std::iter::once(&commit.id).chain(&against) {
                objects.push(format!("{side}:{file}"));
            }
        }
        bases.push(against);
    }
    let mut blobs = save::blobs(store, &objects)?.into_iter();
    // The kinds can have changed since the commit, so every word of an item counts.
    let mut version = |file: &str| {
        let bytes = blobs.next()??;
        let text = save::text(&bytes);
        Some(Version::of_file(Path::new(file), &text, None))
    };
    for (commit, bases) in commits.iter_mut().zip(bases) {
        let mut edits: Vec<Vec<Edit>> = Vec::new();
        edits.resize_with(bases.len().max(1), Vec::new);
        for file in files_of(commit) {
            let new = version(&file);
            for (index, against) in edits.iter_mut().enumerate() {
                let old = bases.get(index).and_then(|_| version(&file));
                against.push(Edit {
                    path: PathBuf::from(&file),
                    old,
                    new: new.clone(),
                    earlier: Vec::new(),
                });
            }
        }
        let changes: Vec<_> = edits
            .iter()
            .flat_map(|edits| answers::changes(edits))
            .collect();
        commit.events.retain(|event| {
            answer_of(event).is_none_or(|answer| {
                changes
                    .iter()
                    .any(|(path, change)| path == Path::new(&event.path) && change.shows(answer))
            })
        });
    }
    Ok(())
}

fn markdown_files(raws: Vec<(char, String)>) -> Vec<String> {
    raws.into_iter()
        .map(|(_, path)| path)
        .filter(|path| store::is_markdown(Path::new(path)))
        .collect()
}

/// The event and the path that a trailer of a save names.
fn trailer_event(line: &str) -> Option<(&'static str, &str)> {
    let (key, value) = line.split_once(": ")?;
    let event = match key {
        "Yes" => "confirmed",
        "No" => "rejected",
        "Withdraw" => "withdrawn",
        "Used" => "used",
        "Missed" => "missed",
        "Checked" => "checked",
        _ => return None,
    };
    Some((event, value.trim()))
}

/// What a commit does to the files, as the log shows it.
struct Patch {
    /// The files, each with the letter of git for its change.
    raws: Vec<(char, String)>,
    /// The lines that each file gets.
    added: BTreeMap<String, Vec<String>>,
    /// The lines that go away in any file.
    removed: BTreeSet<String>,
    /// The files of [`Commit::long`].
    long: BTreeSet<String>,
    /// Whether `erased.md` gets more topics than it loses.
    forgets: bool,
}

/// Reads the raw lines and the patch of one commit.
fn read_patch(rest: &str) -> Patch {
    let mut raws: Vec<(char, String)> = Vec::new();
    let mut added: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut removed: BTreeSet<String> = BTreeSet::new();
    let mut long: BTreeSet<String> = BTreeSet::new();
    let (mut earlier, mut current) = ("", "");
    let (mut topics, mut old_topics) = (0, 0);
    // Between `diff --git` and the first hunk, lines are headers and not added text.
    let mut header = false;
    for line in rest.lines() {
        if line.starts_with("diff --git ") {
            header = true;
        } else if line.starts_with("@@") {
            header = false;
        } else if header {
            if let Some(path) = line.strip_prefix("--- ") {
                earlier = path.strip_prefix("a/").unwrap_or(path);
            } else if let Some(path) = line.strip_prefix("+++ ") {
                current = path.strip_prefix("b/").unwrap_or(path);
            }
        } else if let Some(raw) = line.strip_prefix(':') {
            if let Some((info, path)) = raw.split_once('\t') {
                let status = info
                    .split_whitespace()
                    .last()
                    .and_then(|s| s.chars().next());
                if let Some(status) = status {
                    raws.push((status, path.to_owned()));
                }
            }
        } else if let Some(text) = line.strip_prefix('+') {
            if ends_proposal(text) {
                long.insert(current.to_owned());
            }
            topics += usize::from(current == "erased.md" && text.starts_with("- "));
            added
                .entry(current.to_owned())
                .or_default()
                .push(normal(text));
        } else if let Some(text) = line.strip_prefix('-')
            // The text of a source item is raw material, so no proposal moves away from there.
            && !earlier.starts_with("sources/")
        {
            old_topics += usize::from(earlier == "erased.md" && text.starts_with("- "));
            removed.insert(normal(text));
        } else if line.strip_prefix(' ').is_some_and(ends_proposal) {
            long.insert(current.to_owned());
        }
    }
    long.retain(|path| !path.starts_with("sources/") && store::is_markdown(Path::new(path)));
    Patch {
        raws,
        added,
        removed,
        long,
        // A corrected topic is a removed line and an added one, as `answers::forgets` counts it too.
        forgets: topics > old_topics,
    }
}

/// Reads one commit of the log: the id, the parents, the date, the trailers, then the raw lines and
/// the patch.
fn read_commit(chunk: &str) -> Option<Commit> {
    let mut fields = chunk.splitn(5, '\0');
    let id = fields.next()?.trim().to_owned();
    let parents = fields.next()?.split_whitespace();
    let parents: Vec<String> = parents.map(str::to_owned).collect();
    let date = fields.next()?.trim().to_owned();
    if date.is_empty() {
        return None;
    }
    let trailers = fields.next().unwrap_or("");
    let rest = fields.next().unwrap_or("");
    let Patch {
        raws,
        added,
        removed,
        long,
        forgets,
    } = read_patch(rest);
    let mut events = Vec::new();
    let mut erased = Vec::new();
    let mut push = |event: &'static str, path: &str| {
        events.push(Event {
            date: date.clone(),
            event,
            path: path.to_owned(),
        });
    };
    for (status, path) in &raws {
        let event = match status {
            'A' => "added",
            'D' => "removed",
            _ => "changed",
        };
        if path == "erased.md" && forgets {
            push("erased", path);
        } else {
            push(event, path);
        }
        if *status == 'D' && forgets {
            erased.push(path.clone());
        }
        // A proposed line that the commit removes elsewhere moved, as to a history item.
        let proposes = !path.starts_with("sources/")
            && added
                .get(path)
                .is_some_and(|lines| lines.iter().any(|line| proposes(line, &removed)));
        if proposes {
            push("proposed", path);
        }
    }
    for line in trailers.lines() {
        if let Some((event, path)) = trailer_event(line) {
            push(event, path);
        }
    }
    Some(Commit {
        id,
        parents,
        changed: markdown_files(raws),
        date,
        events,
        forgets,
        erased,
        long,
    })
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static COMMENTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<!--.*?-->").expect("a valid pattern"));

/// Whether a line can be the end of a proposed dated line that starts on an earlier line.
fn ends_proposal(line: &str) -> bool {
    let text = line.trim_start();
    line.contains("proposed") && !text.starts_with("- ") && !text.starts_with("status:")
}

/// Whether an added line proposes: a `status: proposed` field, or a dated line marked
/// `proposed` that the commit does not remove elsewhere.
fn proposes(line: &str, removed: &BTreeSet<String>) -> bool {
    let value = line.strip_prefix("status:").map(|value| {
        let value = value.split(" #").next().unwrap_or(value);
        value.trim().trim_matches(['"', '\''])
    });
    let marked = line.starts_with("- ")
        && normal(line)
            .rsplit_once('|')
            .is_some_and(|(_, mark)| mark.trim() == "proposed");
    value == Some("proposed") || (marked && !removed.contains(line))
}

/// A line without comments, with runs of whitespace read as one.
fn normal(text: &str) -> String {
    COMMENTS
        .replace_all(text, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
