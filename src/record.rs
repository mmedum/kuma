//! The running record, derived from the git history of the store (D-24).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use crate::save::{self, Error};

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

/// The events of one commit, and the paths that it erased.
struct Commit {
    date: String,
    events: Vec<Event>,
    erased: Vec<String>,
}

/// The events of the record, newest first. With `since`, a date as YYYY-MM-DD, only the
/// commits of that day and later count.
///
/// A path that a "forget this" commit deleted is left out of that commit and of every older one,
/// and a `used` line comes at most once per item and day.
pub fn events(store: &Path, since: Option<&str>) -> Result<Vec<Event>, Error> {
    let log = save::git_ok(
        store,
        [
            "-c",
            "core.quotePath=false",
            "log",
            "--no-merges",
            "--no-renames",
            "--date=short",
            "--patch-with-raw",
            "--unified=0",
            "--format=%x01%ad%x00%(trailers:only,unfold)%x00",
        ],
    )?;
    let commits: Vec<Commit> = log.split('\u{1}').filter_map(read_commit).collect();
    let mut hidden: BTreeSet<&str> = BTreeSet::new();
    let mut used: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut events = Vec::new();
    for commit in &commits {
        hidden.extend(commit.erased.iter().map(String::as_str));
        if since.is_some_and(|since| commit.date.as_str() < since) {
            continue;
        }
        for event in &commit.events {
            if hidden.contains(event.path.as_str())
                || (event.event == "used" && !used.insert((&event.date, &event.path)))
            {
                continue;
            }
            events.push(event.clone());
        }
    }
    Ok(events)
}

/// Reads one commit of the log: the date, the trailers, then the raw lines and the patch.
fn read_commit(chunk: &str) -> Option<Commit> {
    let mut fields = chunk.splitn(3, '\0');
    let date = fields.next()?.trim().to_owned();
    if date.is_empty() {
        return None;
    }
    let trailers = fields.next().unwrap_or("");
    let rest = fields.next().unwrap_or("");
    let mut raws: Vec<(char, String)> = Vec::new();
    let mut added: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut removed: BTreeSet<String> = BTreeSet::new();
    let mut current = String::new();
    for line in rest.lines() {
        if let Some(raw) = line.strip_prefix(':') {
            if let Some((info, path)) = raw.split_once('\t') {
                let status = info
                    .split_whitespace()
                    .last()
                    .and_then(|s| s.chars().next());
                if let Some(status) = status {
                    raws.push((status, path.to_owned()));
                }
            }
        } else if let Some(path) = line.strip_prefix("+++ ") {
            path.strip_prefix("b/")
                .unwrap_or(path)
                .clone_into(&mut current);
        } else if line.starts_with("--- ") || line.starts_with("diff --git ") {
        } else if let Some(text) = line.strip_prefix('+') {
            added.entry(current.clone()).or_default().push(normal(text));
        } else if let Some(text) = line.strip_prefix('-') {
            removed.insert(normal(text));
        }
    }
    let erase = added
        .get("erased.md")
        .is_some_and(|lines| lines.iter().any(|line| line.starts_with("- ")));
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
        if path == "erased.md" && erase {
            push("erased", path);
        } else {
            push(event, path);
        }
        if *status == 'D' && erase {
            erased.push(path.clone());
        }
        // A proposed line that the commit removes elsewhere moved, as to a history item.
        let proposes = added.get(path).is_some_and(|lines| {
            lines.iter().any(|line| {
                line == "status: proposed"
                    || (line.ends_with("| proposed") && !removed.contains(line))
            })
        });
        if proposes {
            push("proposed", path);
        }
    }
    for line in trailers.lines() {
        let Some((key, value)) = line.split_once(": ") else {
            continue;
        };
        let event = match key {
            "Yes" => "confirmed",
            "No" => "rejected",
            "Withdraw" => "withdrawn",
            "Used" => "used",
            "Missed" => "missed",
            _ => continue,
        };
        push(event, value.trim());
    }
    Some(Commit {
        date,
        events,
        erased,
    })
}

/// A line with runs of whitespace read as one and the comments of a dated line kept.
fn normal(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
