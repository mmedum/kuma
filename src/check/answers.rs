//! The owner's answers to proposals, which Claude names to `kuma save`, and the record of use;
//! the save checks each answer against the diff of its item (D-24).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::check::compare::Change;
use crate::page::body;
use crate::page::front_matter;
use crate::page::kind::Status;
use crate::page::line::Line;
use crate::page::link;
use crate::text::count;

/// An answer that Claude names for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    /// The owner said yes.
    Yes,
    /// The owner said no.
    No,
    /// Claude took back its own proposal.
    Withdraw,
}

impl Answer {
    /// The option of `kuma save` that names it.
    pub(crate) fn option(self) -> &'static str {
        match self {
            Answer::Yes => "--yes",
            Answer::No => "--no",
            Answer::Withdraw => "--withdraw",
        }
    }

    /// The key of its trailer in the commit message.
    pub(crate) fn trailer(self) -> &'static str {
        match self {
            Answer::Yes => "Yes",
            Answer::No => "No",
            Answer::Withdraw => "Withdraw",
        }
    }
}

/// What Claude names to a save beside the files: the answers, and a finished health check. Paths are
/// from the store root.
#[derive(Debug, Default, Clone)]
pub(crate) struct Notes {
    /// The answers, each with its item.
    pub answers: Vec<(Answer, PathBuf)>,
    /// The full id of the commit that a finished health check read.
    pub checked: Option<String>,
}

impl Notes {
    /// Whether the save carries nothing but files.
    pub(crate) fn is_empty(&self) -> bool {
        self.answers.is_empty() && self.checked.is_none()
    }

    /// The trailers of the commit message, such as `Yes: people/jane-doe.md`.
    pub(crate) fn trailers(&self) -> Vec<String> {
        let answers = self
            .answers
            .iter()
            .map(|(answer, path)| (answer.trailer(), path));
        answers
            .map(|(key, path)| format!("{key}: {}", path.display()))
            .chain(
                self.checked
                    .iter()
                    .map(|commit| format!("Checked: {commit}")),
            )
            .collect()
    }
}

/// The lines of the file at `path`, counted from 1, that wait for the owner's answer: its `status`, and each
/// dated line with a mark.
pub(crate) fn waiting_lines(path: &Path, text: &str) -> Vec<usize> {
    let Ok(fields) = front_matter::parse(text) else {
        return Vec::new();
    };
    let status = fields.status().is_some_and(Status::waits);
    let status = fields.get("status").filter(|_| status);
    let body = body::below(text, &fields);
    let folder = link::folder_of(path);
    let marked = body
        .items
        .iter()
        .filter(|item| Line::read(folder, &item.section, &item.text).is_some_and(|line| line.mark));
    status
        .map(|field| field.line)
        .into_iter()
        .chain(marked.map(|item| item.line))
        .collect()
}

/// One thing that a change of a file does to its proposals and its facts.
struct Part {
    /// The answers that cover it; none when no answer can, and the change needs two saves.
    answers: &'static [Answer],
    /// Whether it only takes something away, which a "forget this" does without an answer.
    takes_away: bool,
}

impl Change {
    /// Everything that the change does. An answer must cover each part, and a part that no answer
    /// covers stops the save.
    fn parts(&self) -> Vec<Part> {
        let by_status: &[Answer] = match self.status {
            Some(Status::Stable) => &[Answer::Yes],
            Some(Status::Rejected) => &[Answer::No],
            Some(Status::Deprecated) => &[Answer::Withdraw],
            _ => &[],
        };
        let parts: [(bool, &[Answer], bool); 9] = [
            (self.confirmed > 0, &[Answer::Yes], false),
            (self.stated > 0, &[Answer::Yes], false),
            (self.changed > 0, &[Answer::Yes], false),
            (!self.over.is_empty(), &[Answer::Yes], false),
            (self.gone > 0, &[Answer::Yes], true),
            (self.dropped > 0, &[Answer::No, Answer::Withdraw], true),
            (self.status.is_some(), by_status, false),
            (self.altered > 0, &[], false),
            (self.kept > 0, &[], false),
        ];
        let there = parts.into_iter().filter(|(is_there, ..)| *is_there);
        there
            .map(|(_, answers, takes_away)| Part {
                answers,
                takes_away,
            })
            .collect()
    }

    /// Whether the change needs an answer. `forgets` stands for a "forget this".
    fn needs_answer(&self, forgets: bool) -> bool {
        let mut parts = self.parts().into_iter();
        parts.any(|part| !(forgets && part.takes_away))
    }

    /// Whether `answer` is about a part of the change and covers all of them.
    fn agrees(&self, answer: Answer, forgets: bool) -> bool {
        let parts = self.parts();
        let covers = |part: &Part| part.answers.contains(&answer);
        parts.iter().any(covers)
            && parts
                .iter()
                .all(|part| covers(part) || (forgets && part.takes_away))
    }

    /// Whether a fact lost or changed its words, or is said to be over.
    fn rewords(&self) -> bool {
        self.gone > 0 || self.changed > 0 || !self.over.is_empty()
    }

    /// Whether `CHANGED` says what to do about a refused change.
    fn changes_commitment(&self) -> bool {
        self.altered > 0 || (self.reworded && self.stated > 0)
    }

    /// What the change took away, for the message after the save. An answer and a "forget this" cover
    /// the whole file, so a line that left by mistake shows only here. The words stay out, because
    /// they can be what the owner wants forgotten.
    pub(crate) fn taken(&self, forgets: bool) -> Option<String> {
        let taken = self.gone + if forgets { self.dropped } else { 0 };
        let them = if taken == 1 { "it" } else { "each of them" };
        let must = if forgets {
            format!("the owner must have wanted {them} forgotten")
        } else {
            format!("the owner's yes must be about {them}")
        };
        (taken > 0).then(|| {
            format!(
                "{} went away or got other words; {must}",
                count(taken, "statement", "statements")
            )
        })
    }
}

/// Why the answers disagree with the changes, one message per item. `forgets` says that the commit
/// is a "forget this", which takes lines and files away without an option.
pub(crate) fn disagreements(
    notes: &Notes,
    changes: &[(PathBuf, Change)],
    forgets: bool,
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
        if change.agrees(*answer, forgets) {
            continue;
        }
        if change.kept == 0 && change.dropped > 0 && change.rewords() {
            messages.push(format!("{}: {BOTH}", path.display()));
        } else if change.changes_commitment() || (change.reworded && *answer == Answer::Yes) {
            messages.push(format!("{}: {CHANGED}", path.display()));
        } else if change.kept > 0 {
            messages.push(format!("{}: {KEPT}", path.display()));
        } else {
            let needs = match answer {
                Answer::Yes => {
                    "a proposed or set-aside line that lost its mark, `status` going to `stable`, a fact that the owner did not state, or changed words of a fact, and no proposed line that went away"
                }
                Answer::No => {
                    "a proposed or set-aside line or item that went away, or `status` going to `rejected`, and nothing in the same file that needs --yes"
                }
                Answer::Withdraw => {
                    "a proposed or set-aside line or item that went away, or `status` going to `deprecated`, and no other answer in the same file"
                }
            };
            let free = if change.needs_answer(forgets) {
                ""
            } else {
                ". It needs no answer, so save it without the option"
            };
            messages.push(format!(
                "{}: {} needs {needs}; the change of the file does not show that{free}",
                path.display(),
                answer.option()
            ));
        }
    }
    for (path, change) in changes {
        if change.needs_answer(forgets) && !named.contains(&path.as_path()) {
            messages.push(format!("{}: {}", path.display(), missing(change, forgets)));
        }
    }
    messages
}

/// The message for a line that loses its mark on the way to another place.
const KEPT: &str = "a proposal goes away here, and the same save states it as a fact elsewhere or with another date; save the owner's yes in its own place first with --yes, and move or change it in a later save";

/// The message for a commitment that loses its mark and changes in the same save.
const CHANGED: &str = "a proposed commitment loses its mark and changes its state or text in one save; for the owner's yes, remove only the mark and save with --yes, then change the state or the text in a later save; for a no, delete the line or put back the exact line from before the proposal, and save with --no";

/// The message for a file that loses a proposal and the words of a fact in one save.
const BOTH: &str = "a proposal and the words of a fact go away in one save, and one save takes one kind of answer for a file. When they moved, name the other file in the save too. Otherwise first take away only the proposal and save with --no or --withdraw, then change or delete the fact and save with --yes. When the item itself waits, start with the fact";

/// The message for a fact that loses or changes its words.
const REWORDED: &str = "the change takes away or changes the words of a fact, or adds words to one; name the owner's yes with --yes, or put the words back and add what is new as a line of its own. The words include the reason of a link, which is about the file that the link names, so they also change when the link leads to another file. When the words moved, name the other file in the save too";

/// The message for a fact that is said to be over while nothing takes its place.
const OVER: &str = "a line moves to the section for what is no longer true, and no new line takes its place; add that line, or name the owner's yes with --yes. The line left";

/// What to do about a change that needs an answer and has none.
fn missing(change: &Change, forgets: bool) -> String {
    if change.changes_commitment() {
        return CHANGED.to_owned();
    }
    if change.kept > 0 {
        return KEPT.to_owned();
    }
    let answers = change.confirmed > 0 || change.dropped > 0 || change.status.is_some();
    if change.dropped > 0 && change.rewords() && !forgets {
        return BOTH.to_owned();
    }
    // A "forget this" frees the proposal that went away, and not the changed words.
    let freed = forgets && change.confirmed == 0 && change.status.is_none();
    if change.rewords() && (!answers || freed) {
        let only_over = change.changed == 0 && (change.gone == 0 || forgets);
        if only_over && !change.over.is_empty() {
            let sections: Vec<String> = change.over.iter().map(|s| format!("`{s}`")).collect();
            return format!("{OVER} {}", sections.join(" and "));
        }
        return REWORDED.to_owned();
    }
    if !answers {
        return "the change states something as a fact that the owner did not; name the owner's yes with --yes, or mark it `proposed`, or `claimed` when a source says it, as in `- 2026-12-20 | Builds the shed. | claude | proposed`; an item takes `status: draft`".to_owned();
    }
    let forgets = if forgets {
        "; a new line in `erased.md` frees only what goes away"
    } else {
        ""
    };
    format!(
        "the change answers a proposal; only the owner answers, so name a yes with --yes, a no with --no, or what you take back yourself with --withdraw{forgets}"
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::check::compare::Change;
    use crate::page::kind::Status;

    use super::{Answer, Notes, disagreements};

    #[test]
    fn an_answer_must_agree_with_the_change() {
        let item = PathBuf::from("people/jane-doe.md");
        let of = |confirmed: usize, dropped: usize, status: Option<&str>| Change {
            confirmed,
            dropped,
            status: status.and_then(Status::parse),
            ..Change::default()
        };
        let stated = |change: Change| Change {
            stated: 1,
            ..change
        };
        // Beside a proposal that went away or that the owner confirmed.
        let reworded = |gone: usize, changed: usize| Change {
            gone,
            changed,
            ..Change::default()
        };
        let beside = |gone: usize, changed: usize| Change {
            dropped: 1,
            ..reworded(gone, changed)
        };
        let kept = |change: Change| Change { kept: 1, ..change };
        let altered = |change: Change| Change {
            altered: 1,
            ..change
        };
        let cases = [
            (Answer::Yes, of(1, 0, None), true),
            (Answer::Yes, of(0, 0, Some("stable")), true),
            (Answer::Yes, of(1, 0, Some("rejected")), false),
            (Answer::Yes, of(1, 1, None), false),
            (Answer::Yes, of(0, 0, None), false),
            (Answer::No, of(0, 1, None), true),
            (Answer::No, of(0, 0, Some("rejected")), true),
            (Answer::No, of(1, 1, None), false),
            (Answer::No, of(0, 1, Some("stable")), false),
            (Answer::No, of(0, 0, None), false),
            (Answer::Withdraw, of(0, 1, None), true),
            (Answer::Withdraw, of(1, 1, None), false),
            (Answer::Withdraw, of(0, 1, Some("rejected")), false),
            (Answer::Withdraw, of(0, 0, None), false),
            (Answer::Withdraw, of(0, 0, Some("deprecated")), true),
            (Answer::Withdraw, of(0, 0, Some("stable")), false),
            (Answer::Yes, of(0, 0, Some("deprecated")), false),
            (Answer::No, of(0, 0, Some("deprecated")), false),
            (Answer::Yes, stated(of(0, 0, None)), true),
            (Answer::Yes, stated(of(1, 0, None)), true),
            (Answer::No, stated(of(0, 1, None)), false),
            (Answer::Withdraw, stated(of(0, 1, None)), false),
            (Answer::Yes, reworded(1, 0), true),
            (Answer::Yes, reworded(0, 1), true),
            (Answer::No, reworded(1, 0), false),
            (Answer::Withdraw, reworded(0, 1), false),
            (Answer::No, beside(1, 0), false),
            (Answer::No, beside(0, 1), false),
            (Answer::Withdraw, beside(1, 0), false),
            (Answer::Withdraw, beside(0, 1), false),
            (Answer::Yes, beside(1, 0), false),
            (Answer::Yes, kept(of(0, 1, None)), false),
            (Answer::No, kept(of(0, 1, None)), false),
            (Answer::Withdraw, kept(of(0, 1, None)), false),
            (Answer::Yes, altered(of(1, 0, None)), false),
            (Answer::No, altered(of(0, 1, None)), false),
            (Answer::Withdraw, altered(of(0, 1, None)), false),
        ];
        for (answer, found, agrees) in cases {
            let notes = Notes {
                answers: vec![(answer, item.clone())],
                ..Notes::default()
            };
            let messages = disagreements(&notes, &[(item.clone(), found)], false);
            assert_eq!(messages.is_empty(), agrees, "{answer:?}: {messages:?}");
        }
        // A "forget this" frees what goes away, so a no covers the proposal beside it.
        for (found, agrees) in [(beside(1, 0), true), (beside(0, 1), false)] {
            let notes = Notes {
                answers: vec![(Answer::No, item.clone())],
                ..Notes::default()
            };
            let messages = disagreements(&notes, &[(item.clone(), found)], true);
            assert_eq!(messages.is_empty(), agrees, "{messages:?}");
        }
        // The message for changed words in a "forget this" names the one answer that works.
        let messages = disagreements(&Notes::default(), &[(item, beside(0, 1))], true);
        assert!(
            messages[0].contains("changes the words of a fact"),
            "{messages:?}"
        );
    }

    #[test]
    fn a_forgetting_frees_only_what_goes_away() {
        let none = Change::default;

        // The change, and whether it needs an answer in an ordinary commit and in a "forget this".
        for (found, ordinary, forgetting) in [
            (none(), false, false),
            (
                Change {
                    dropped: 1,
                    ..none()
                },
                true,
                false,
            ),
            (
                Change {
                    dropped: 1,
                    kept: 1,
                    ..none()
                },
                true,
                true,
            ),
            (
                Change {
                    confirmed: 1,
                    ..none()
                },
                true,
                true,
            ),
            (Change { gone: 1, ..none() }, true, false),
            (
                Change {
                    changed: 1,
                    ..none()
                },
                true,
                true,
            ),
            (
                Change {
                    stated: 1,
                    ..none()
                },
                true,
                true,
            ),
            (
                Change {
                    status: Some(Status::Stable),
                    ..none()
                },
                true,
                true,
            ),
        ] {
            let changes = [(PathBuf::from("people/jane-doe.md"), found)];
            for (forgets, expected) in [(false, ordinary), (true, forgetting)] {
                let messages = disagreements(&Notes::default(), &changes, forgets);
                assert_eq!(
                    messages.len(),
                    usize::from(expected),
                    "{changes:?} {forgets}"
                );
            }
        }
    }
}
