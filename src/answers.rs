//! The owner's answers to proposals, which Claude names to `kuma save`, and the record of use;
//! the save checks each answer against the diff of its item (D-24).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::body;
use crate::front_matter;
use crate::kind::CommitmentState;

/// An answer that Claude names for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The owner said yes.
    Yes,
    /// The owner said no.
    No,
    /// Claude took back its own proposal that repeats another one.
    Withdraw,
}

impl Answer {
    /// The option of `kuma save` that names it.
    pub fn option(self) -> &'static str {
        match self {
            Answer::Yes => "--yes",
            Answer::No => "--no",
            Answer::Withdraw => "--withdraw",
        }
    }

    /// The key of its trailer in the commit message.
    pub fn trailer(self) -> &'static str {
        match self {
            Answer::Yes => "Yes",
            Answer::No => "No",
            Answer::Withdraw => "Withdraw",
        }
    }
}

/// What Claude names to a save beside the files: the answers, and what the session used and
/// missed. Paths are from the store root.
#[derive(Debug, Default, Clone)]
pub struct Notes {
    /// The answers, each with its item.
    pub answers: Vec<(Answer, PathBuf)>,
    /// The items that an answer relied on.
    pub used: Vec<PathBuf>,
    /// The items that Claude created after the owner pointed out a miss.
    pub missed: Vec<PathBuf>,
}

impl Notes {
    /// Whether the save carries nothing but files.
    pub fn is_empty(&self) -> bool {
        self.answers.is_empty() && self.used.is_empty() && self.missed.is_empty()
    }

    /// The trailers of the commit message, such as `Used: people/jane-doe.md`.
    pub fn trailers(&self) -> Vec<String> {
        let answers = self
            .answers
            .iter()
            .map(|(answer, path)| (answer.trailer(), path));
        let used = self.used.iter().map(|path| ("Used", path));
        let missed = self.missed.iter().map(|path| ("Missed", path));
        answers
            .chain(used)
            .chain(missed)
            .map(|(key, path)| format!("{key}: {}", path.display()))
            .collect()
    }
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static COMMENTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").expect("a valid pattern"));

/// The marks that may end a dated line.
const MARKS: [&str; 2] = ["proposed", "set-aside"];

/// The values of `status` that wait for an answer.
const WAITING: [&str; 2] = ["proposed", "set-aside"];

/// A list item that reads as a dated line, as the answers compare it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    section: String,
    /// The parts between the `|` separators with comments removed and runs of whitespace read
    /// as one, the mark included.
    parts: Vec<String>,
    mark: bool,
}

impl Line {
    fn read(section: &str, text: &str) -> Option<Line> {
        let parts: Vec<String> = COMMENTS
            .replace_all(text, "")
            .split('|')
            .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        if parts.len() < 3 {
            return None;
        }
        let mark = parts
            .last()
            .is_some_and(|last| MARKS.contains(&last.as_str()));
        if mark && parts.len() < 4 {
            return None;
        }
        Some(Line {
            section: section.to_owned(),
            parts,
            mark,
        })
    }

    /// The parts without the mark.
    fn unmarked(&self) -> &[String] {
        let end = self.parts.len() - usize::from(self.mark);
        &self.parts[..end]
    }

    fn source(&self) -> &str {
        self.unmarked().last().map_or("", String::as_str)
    }

    /// The opening date, the state and the text of a commitment.
    fn commitment(&self) -> Option<(&str, &str, &[String])> {
        let parts = self.unmarked();
        if parts.len() < 4 {
            return None;
        }
        let state = parts[1].as_str();
        let word = state.split(' ').next().unwrap_or("");
        CommitmentState::parse(word)?;
        Some((parts[0].as_str(), state, &parts[2..parts.len() - 1]))
    }
}

/// One version of a file, as the answers read it.
#[derive(Debug, Default)]
pub struct Version {
    lines: Vec<Line>,
    status: Option<String>,
}

impl Version {
    /// Reads the dated lines and the `status` of a markdown file.
    pub fn read(text: &str) -> Version {
        let Ok(front_matter) = front_matter::parse(text) else {
            return Version::default();
        };
        let start = text
            .split_inclusive('\n')
            .take(front_matter.body_line - 1)
            .map(str::len)
            .sum();
        let lines = body::read(text, start)
            .items
            .iter()
            .filter_map(|item| Line::read(&item.section, &item.text))
            .collect();
        Version {
            lines,
            status: front_matter.text("status").map(str::to_owned),
        }
    }

    /// The lines of this version that `before` lacks, as their parts, mark included.
    pub fn added_since(&self, before: &Version) -> Vec<Vec<String>> {
        minus(&self.lines, &before.lines)
            .into_iter()
            .map(|line| line.parts)
            .collect()
    }
}

/// The lines of `a` that `b` lacks, each counted as often as it appears.
fn minus(a: &[Line], b: &[Line]) -> Vec<Line> {
    let mut rest: Vec<&Line> = b.iter().collect();
    a.iter()
        .filter(|line| match rest.iter().position(|other| other == line) {
            Some(index) => {
                rest.remove(index);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

/// What the change of one file does to its proposals.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Proposed or set-aside lines that lost their mark.
    pub confirmed: usize,
    /// Proposed or set-aside lines that went away, and commitments put back to their earlier
    /// state.
    pub dropped: usize,
    /// The new `status` when it went from `proposed` or `set-aside` to another value.
    pub status: Option<String>,
}

impl Change {
    /// Whether the change answers a proposal.
    pub fn answers(&self) -> bool {
        self.confirmed > 0 || self.dropped > 0 || self.status.is_some()
    }
}

/// The change from `old` to `new` of one file. `moved` holds the lines, mark included, that
/// other files of the same commit add, as a move to a history item or a merge does.
pub fn change(old: &Version, new: &Version, moved: &BTreeSet<Vec<String>>) -> Change {
    let mut added = minus(&new.lines, &old.lines);
    let mut result = Change::default();
    for line in minus(&old.lines, &new.lines)
        .iter()
        .filter(|line| line.mark && !moved.contains(&line.parts))
    {
        // A line that keeps a mark, as in a fix to fit a kind or when it is set aside, is no
        // answer.
        let kept = |other: &Line| other.mark && other.source() == line.source();
        if let Some(index) = added
            .iter()
            .position(|other| kept(other) && other.section == line.section)
            .or_else(|| added.iter().position(kept))
        {
            added.remove(index);
            continue;
        }
        let unmarked = |other: &&Line| !other.mark && other.section == line.section;
        if let Some((date, state, what)) = line.commitment() {
            let found = added.iter().position(|other| {
                unmarked(&other)
                    && other
                        .commitment()
                        .is_some_and(|(d, _, w)| d == date && w == what)
            });
            match found {
                // The yes keeps the state; the no puts back the earlier one.
                Some(index) => {
                    let kept_state = added
                        .remove(index)
                        .commitment()
                        .is_some_and(|(_, s, _)| s == state);
                    if kept_state {
                        result.confirmed += 1;
                    } else {
                        result.dropped += 1;
                    }
                }
                None => result.dropped += 1,
            }
            continue;
        }
        match added.iter().position(|other| {
            unmarked(&other) && other.commitment().is_none() && other.source() == line.source()
        }) {
            Some(index) => {
                added.remove(index);
                result.confirmed += 1;
            }
            None => result.dropped += 1,
        }
    }
    if let (Some(before), Some(after)) = (&old.status, &new.status)
        && WAITING.contains(&before.as_str())
        && !WAITING.contains(&after.as_str())
    {
        result.status = Some(after.clone());
    }
    result
}

/// Why the answers disagree with the changes, one message per item. `changes` holds the
/// changed files that the rule covers; `unnamed_free` lets a change answer without an option,
/// as "forget this" does.
pub fn disagreements(
    notes: &Notes,
    changes: &[(PathBuf, Change)],
    unnamed_free: bool,
) -> Vec<String> {
    let none = Change::default();
    let change_of = |path: &Path| {
        changes
            .iter()
            .find(|(file, _)| file == path)
            .map_or(&none, |(_, change)| change)
    };
    let mut messages = Vec::new();
    let mut named: Vec<&Path> = Vec::new();
    for (answer, path) in &notes.answers {
        let options: BTreeSet<&str> = notes
            .answers
            .iter()
            .filter(|(_, other)| other == path)
            .map(|(other, _)| other.option())
            .collect();
        if named.contains(&path.as_path()) {
            continue;
        }
        named.push(path);
        if options.len() > 1 {
            messages.push(format!(
                "{}: named with {}; a confirmed line that was edited looks like a rejected line that was replaced, so save the answers apart",
                path.display(),
                options.into_iter().collect::<Vec<_>>().join(" and ")
            ));
            continue;
        }
        let change = change_of(path);
        let status = change.status.as_deref();
        let agrees = match answer {
            Answer::Yes => {
                (change.confirmed > 0 || status == Some("current"))
                    && change.dropped == 0
                    && matches!(status, None | Some("current"))
            }
            Answer::No => {
                (change.dropped > 0 || status == Some("rejected"))
                    && change.confirmed == 0
                    && matches!(status, None | Some("rejected"))
            }
            Answer::Withdraw => change.dropped > 0 && change.confirmed == 0 && status.is_none(),
        };
        if !agrees {
            let needs = match answer {
                Answer::Yes => {
                    "a proposed or set-aside line that lost its mark, or `status` going to `current`, and no proposed line that went away"
                }
                Answer::No => {
                    "a proposed or set-aside line that went away, or `status` going to `rejected`, and no line that lost its mark"
                }
                Answer::Withdraw => {
                    "a proposed line that went away, and no other answer in the same item"
                }
            };
            messages.push(format!(
                "{}: {} needs {needs}; the change of the file shows none",
                path.display(),
                answer.option()
            ));
        }
    }
    if !unnamed_free {
        for (path, change) in changes {
            if change.answers() && !named.contains(&path.as_path()) {
                messages.push(format!(
                    "{}: the change answers a proposal; only the owner answers, so name the answer with --yes or --no, or a withdrawal of a repeat with --withdraw",
                    path.display()
                ));
            }
        }
    }
    messages
}
