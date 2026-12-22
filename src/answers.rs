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

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static LINKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]\([^)]*\)").expect("a valid pattern"));

/// The markers of a quote, a list item and a task in front of a line.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static MARKERS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:> ?|[-*+] |[0-9]{1,9}[.)] |\[[ xX]\] )+").expect("a valid pattern")
});

/// The marks that may end a dated line.
const MARKS: [&str; 2] = ["proposed", "set-aside"];

/// The values of `status` that wait for an answer.
const WAITING: [&str; 2] = ["proposed", "set-aside"];

/// What stands for the `status` of an item in [`Version::waiting`]. A line has more parts.
pub(crate) const STATUS: &str = "status";

/// The values of `status` that the owner's answer gives.
const ANSWERS: [&str; 2] = ["current", "rejected"];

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
    plain: BTreeSet<String>,
}

impl Version {
    /// Reads the dated lines, the plain lines and the `status` of a markdown file.
    pub fn read(text: &str) -> Version {
        let Ok(front_matter) = front_matter::parse(text) else {
            return Version::default();
        };
        let start = text
            .split_inclusive('\n')
            .take(front_matter.body_line - 1)
            .map(str::len)
            .sum();
        let body = body::read(text, start);
        let mut lines = Vec::new();
        let mut read: BTreeSet<usize> = body.headings.iter().map(|found| found.line).collect();
        for item in &body.items {
            if let Some(line) = Line::read(&item.section, &item.text) {
                lines.push(line);
                read.extend(item.line..=item.last_line);
            }
        }
        let fields = ["title", "summary"].into_iter();
        let plain = (1..)
            .zip(text.lines())
            .skip(front_matter.body_line - 1)
            .filter(|(number, _)| !read.contains(number))
            .map(|(_, line)| line)
            .chain(fields.filter_map(|key| front_matter.text(key)))
            .map(|line| {
                let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
                MARKERS.replace(&words, "").into_owned()
            })
            // A table border says nothing, and many items hold the same link.
            .filter(|line| LINKS.replace_all(line, "").contains(char::is_alphanumeric))
            .collect();
        Version {
            lines,
            status: front_matter.text("status").map(str::to_owned),
            plain,
        }
    }

    /// The other text that a "forget this" can take away: each line of the body that is neither
    /// dated, a heading nor only links, without the markers in front of it, and the values of `title` and `summary`.
    pub(crate) fn plain(&self) -> &BTreeSet<String> {
        &self.plain
    }

    /// How many proposals wait for the owner: a `status` of `proposed`, and each line with that mark.
    pub fn proposals(&self) -> usize {
        let lines = self
            .lines
            .iter()
            .filter(|line| line.mark && line.parts.last().is_some_and(|mark| mark == "proposed"));
        lines.count() + usize::from(self.status.as_deref() == Some("proposed"))
    }

    /// What waits for the owner's answer: each line with a mark, as its parts without the mark, and
    /// [`STATUS`] when the `status` waits.
    pub(crate) fn waiting(&self) -> BTreeSet<Vec<String>> {
        let lines = self.lines.iter().filter(|line| line.mark);
        let status = self.status.as_deref();
        let status = status.is_some_and(|status| WAITING.contains(&status));
        lines
            .map(|line| line.unmarked().to_vec())
            .chain(status.then(|| vec![STATUS.to_owned()]))
            .collect()
    }

    /// Each line as its parts without the date and the mark, so that a line whose date was renewed
    /// or whose proposal was answered is known again.
    pub(crate) fn undated(&self) -> BTreeSet<Vec<String>> {
        self.lines
            .iter()
            .map(|line| line.unmarked()[1..].to_vec())
            .collect()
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
    /// The new `status` when it went from `proposed` or `set-aside` to `current` or `rejected`.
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
    let mut plain = Vec::new();
    let removed = minus(&old.lines, &new.lines);
    for line in removed
        .iter()
        .filter(|line| line.mark && !moved.contains(&line.parts))
    {
        // The same line with a mark, in any section, is no answer: it was set aside, or a fix
        // to fit a kind moved it.
        if let Some(index) = added
            .iter()
            .position(|other| other.mark && other.unmarked() == line.unmarked())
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
        plain.push(line);
    }
    // A confirmed line keeps its date and text when the owner restated it, or keeps its source
    // when it was edited. All restated lines pair first, so an edit cannot take a restated line.
    let without_source = |line: &Line| {
        let parts = line.unmarked();
        parts[..parts.len() - 1].to_vec()
    };
    let mut unpaired = Vec::new();
    for restated in [true, false] {
        for line in plain {
            let found = added.iter().position(|other| {
                !other.mark
                    && other.section == line.section
                    && other.commitment().is_none()
                    && if restated {
                        without_source(other) == without_source(line)
                    } else {
                        other.source() == line.source()
                    }
            });
            if let Some(index) = found {
                added.remove(index);
                result.confirmed += 1;
            } else {
                unpaired.push(line);
            }
        }
        plain = std::mem::take(&mut unpaired);
    }
    result.dropped += plain.len();
    // Only `current` and `rejected` answer; `replaced` is a merge of duplicates (D-30).
    if let (Some(before), Some(after)) = (&old.status, &new.status)
        && WAITING.contains(&before.as_str())
        && ANSWERS.contains(&after.as_str())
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use super::{Answer, Change, Notes, Version, change, disagreements};

    const P: &str = "- 2026-12-20 | Builds the shed. | claude | proposed";
    const T: &str = "- 2026-12-01 | Tea. | claude | proposed";
    const C: &str = "- 2026-12-01 | done 2026-12-20 | Order boards | claude | proposed";

    fn version(body: &str, status: &str) -> Version {
        Version::read(&format!("---\nstatus: {status}\n---\n\n{body}"))
    }

    #[test]
    fn a_change_counts_the_answers_to_its_proposals() {
        let in_a = |line: &str| format!("## A\n\n{line}\n");
        let cases: [(String, String, (usize, usize)); 20] = [
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the shed. | claude"),
                (1, 0),
            ),
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the barn. | claude"),
                (1, 0),
            ),
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the shed. | owner"),
                (1, 0),
            ),
            (in_a(P), "## A\n".to_owned(), (0, 1)),
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the shed. | claude | set-aside"),
                (0, 0),
            ),
            (in_a(P), format!("## A\n\n## B\n\n{P}\n"), (0, 0)),
            (
                in_a(P),
                in_a("- 2026-12-21 | Pays in March. | claude | proposed"),
                (0, 1),
            ),
            (
                in_a("- 2026-12-20 | Builds the shed. | claude"),
                "## A\n".to_owned(),
                (0, 0),
            ),
            (
                in_a(P),
                "## A\n\n## B\n\n- 2026-12-20 | Builds the shed. | claude\n".to_owned(),
                (0, 1),
            ),
            (
                in_a("- 2026-12-20 | Builds <!-- c --> the shed. | claude | proposed"),
                in_a(P),
                (0, 0),
            ),
            (in_a("- 2026-12-20 | proposed"), "## A\n".to_owned(), (0, 0)),
            (
                in_a("- 2026-12-20 | x | proposed"),
                "## A\n".to_owned(),
                (0, 0),
            ),
            (in_a(P), in_a("- 2026-12-20 | claude"), (0, 1)),
            (
                in_a(&format!("{T}\n{P}")),
                in_a("- 2026-12-20 | Builds the barn. | claude\n- 2026-12-01 | Tea. | owner"),
                (2, 0),
            ),
            (
                in_a(P),
                in_a("- 2026-12-20 | open | Builds the shed. | claude"),
                (0, 1),
            ),
            (
                in_a(C),
                in_a("- 2026-12-01 | done 2026-12-20 | Order boards | claude"),
                (1, 0),
            ),
            (
                in_a(C),
                in_a("- 2026-12-01 | open | Order boards | owner"),
                (0, 1),
            ),
            (in_a(C), "## A\n".to_owned(), (0, 1)),
            (
                in_a(C),
                in_a("- 2026-12-02 | done 2026-12-20 | Order boards | claude"),
                (0, 1),
            ),
            (
                in_a(C),
                in_a("- 2026-12-01 | done 2026-12-20 | Order planks | claude"),
                (0, 1),
            ),
        ];
        for (old, new, (confirmed, dropped)) in cases {
            let result = change(
                &version(&old, "current"),
                &version(&new, "current"),
                &BTreeSet::new(),
            );
            let expected = Change {
                confirmed,
                dropped,
                status: None,
            };
            assert_eq!(result, expected, "{old:?} -> {new:?}");
        }
    }

    #[test]
    fn a_line_that_another_file_adds_moved() {
        let moved: BTreeSet<Vec<String>> = [P
            .split('|')
            .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()]
        .into();
        let result = change(
            &version(&format!("## A\n\n{P}\n"), "current"),
            &version("## A\n", "current"),
            &moved,
        );
        assert_eq!(result, Change::default());
    }

    #[test]
    fn only_current_and_rejected_answer_a_status() {
        let cases = [
            ("proposed", "current", Some("current")),
            ("set-aside", "rejected", Some("rejected")),
            ("proposed", "replaced", None),
            ("proposed", "set-aside", None),
            ("current", "rejected", None),
        ];
        for (before, after, expected) in cases {
            let result = change(&version("", before), &version("", after), &BTreeSet::new());
            assert_eq!(result.status.as_deref(), expected, "{before} -> {after}");
        }
    }

    #[test]
    fn an_answer_must_agree_with_the_change() {
        let item = PathBuf::from("people/jane-doe.md");
        let of = |confirmed: usize, dropped: usize, status: Option<&str>| Change {
            confirmed,
            dropped,
            status: status.map(str::to_owned),
        };
        let cases = [
            (Answer::Yes, of(1, 0, None), true),
            (Answer::Yes, of(0, 0, Some("current")), true),
            (Answer::Yes, of(1, 0, Some("rejected")), false),
            (Answer::Yes, of(1, 1, None), false),
            (Answer::Yes, of(0, 0, None), false),
            (Answer::No, of(0, 1, None), true),
            (Answer::No, of(0, 0, Some("rejected")), true),
            (Answer::No, of(1, 1, None), false),
            (Answer::No, of(0, 1, Some("current")), false),
            (Answer::No, of(0, 0, None), false),
            (Answer::Withdraw, of(0, 1, None), true),
            (Answer::Withdraw, of(1, 1, None), false),
            (Answer::Withdraw, of(0, 1, Some("rejected")), false),
            (Answer::Withdraw, of(0, 0, None), false),
        ];
        for (answer, found, agrees) in cases {
            let notes = Notes {
                answers: vec![(answer, item.clone())],
                ..Notes::default()
            };
            let messages = disagreements(&notes, &[(item.clone(), found)], false);
            assert_eq!(messages.is_empty(), agrees, "{answer:?}: {messages:?}");
        }
    }

    #[test]
    fn a_change_that_answers_needs_an_answer_unless_it_forgets() {
        let item = PathBuf::from("people/jane-doe.md");
        let answered = Change {
            confirmed: 1,
            ..Change::default()
        };
        let changes = [(item.clone(), answered)];
        assert_eq!(disagreements(&Notes::default(), &changes, false).len(), 1);
        assert_eq!(
            disagreements(&Notes::default(), &changes, true),
            Vec::<String>::new()
        );
        let quiet = [(item, Change::default())];
        assert_eq!(
            disagreements(&Notes::default(), &quiet, false),
            Vec::<String>::new()
        );
    }
}
