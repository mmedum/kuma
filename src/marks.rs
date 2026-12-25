//! The rules for the proposals, the answers and the forgotten lines when the saves of two machines
//! are joined (D-36).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::answers::{Answer, Fact, STATUS, Version, words_of};
use crate::pull::{self, Sides};
use crate::record::{self, Commit};
use crate::save::{self, Error};
use crate::store;

/// The markdown files of one version of the store, as far as the merge concerns them.
type Files = BTreeMap<PathBuf, Version>;

/// A line or an item that waits for an answer: its file, and what [`Version::waiting`] names.
type Mark = (PathBuf, Vec<String>);

/// The files whose merge needs the owner, also when git joins them.
#[derive(Default)]
pub(crate) struct Contested {
    /// The items with a proposal to which one machine saved the owner's yes and the other the no.
    pub(crate) answers: BTreeMap<PathBuf, Opposed>,
    /// The files in which one machine forgot something and that the other one changed.
    pub(crate) forgotten: BTreeSet<PathBuf>,
    /// The files in which the join without a question undid what a machine did.
    pub(crate) doubtful: BTreeSet<PathBuf>,
    /// The files in which the questions about the parts did not help either.
    pub(crate) whole: BTreeSet<PathBuf>,
}

/// A yes against a no.
pub(crate) struct Opposed {
    /// The answer that this machine saved.
    pub(crate) this: Answer,
    /// The answer that the other machine saved.
    pub(crate) other: Answer,
    /// The proposals that no longer wait on either side.
    proposals: BTreeSet<Vec<String>>,
}

impl Opposed {
    /// Whether an old text holds one of the proposals.
    pub(crate) fn is_in(&self, old: &Version) -> bool {
        !old.waiting().is_disjoint(&self.proposals)
    }
}

/// What the answers to the questions chose, so that no check asks about it again.
#[derive(Debug, Default)]
pub(crate) struct Answered {
    /// The files of which an answer chose a whole version.
    pub(crate) whole: BTreeSet<PathBuf>,
    /// Both versions of each part that an answer chose, by file.
    pub(crate) parts: BTreeMap<PathBuf, Vec<Version>>,
}

impl Answered {
    fn covers(&self, path: &Path, holds: impl Fn(&Version) -> bool) -> bool {
        self.whole.contains(path)
            || self
                .parts
                .get(path)
                .is_some_and(|parts| parts.iter().any(holds))
    }
}

/// Whether a message of [`unsettled`] is about this file.
pub(crate) fn is_about(message: &str, file: &Path) -> bool {
    message.starts_with(&format!("{}: ", file.display()))
}

/// Finds the files whose merge needs the owner.
pub(crate) fn contested(store: &Path, sides: &Sides) -> Result<Contested, Error> {
    let commits = |side: &str| record::commits(store, &format!("{}..{side}", sides.ancestor));
    let changed = |side: &str| pull::changed(store, &sides.ancestor, side);
    let (this, other) = (commits(&sides.this)?, commits(&sides.other)?);
    let mut contested = Contested {
        answers: opposite_answers(store, sides, [&this, &other])?,
        ..Contested::default()
    };
    for (commits, others) in [
        (&this, changed(&sides.other)?),
        (&other, changed(&sides.this)?),
    ] {
        for commit in commits.iter().filter(|commit| commit.forgets) {
            let files = pull::changed(store, &format!("{}^", commit.id), &commit.id)?;
            let both = files.intersection(&others);
            contested.forgotten.extend(both.cloned());
        }
    }
    contested.forgotten.remove(Path::new("erased.md"));
    Ok(contested)
}

/// Where the joined `tree` treats a proposal, an answer or a forgotten line otherwise than both
/// machines did. What `answered` covers, the answers to the questions decided, but nothing that a
/// machine forgot may come back. Each message starts with its file and quotes nothing.
pub(crate) fn unsettled(
    store: &Path,
    sides: &Sides,
    tree: &str,
    answered: &Answered,
) -> Result<Vec<String>, Error> {
    let changed = |to: &str| pull::changed(store, &sides.ancestor, to);
    let (by_this, by_other) = (changed(&sides.this)?, changed(&sides.other)?);
    let mut files = changed(tree)?;
    // The result can hold a file as the ancestor does, although a side changed it.
    files.extend(by_this.iter().chain(&by_other).cloned());
    let ancestor = versions(store, &sides.ancestor, &files)?;
    let this = versions(store, &sides.this, &files)?;
    let other = versions(store, &sides.other, &files)?;
    let merged = versions(store, tree, &files)?;
    let commits = |side: &str| record::commits(store, &format!("{}..{side}", sides.ancestor));
    let (this_commits, other_commits) = (commits(&sides.this)?, commits(&sides.other)?);

    let mut found = wrong_marks(&ancestor, &this, &other, &merged, answered);
    found.extend(changed_facts(&ancestor, [&this, &other], &merged, answered));
    for (commits, id, side) in [
        (&this_commits, &sides.this, &this),
        (&other_commits, &sides.other, &other),
    ] {
        for commit in commits.iter().filter(|commit| commit.forgets) {
            found.extend(forgotten(store, commit, (id, side), &merged)?);
        }
    }
    Ok(found.into_iter().collect())
}

fn versions(store: &Path, tree: &str, files: &BTreeSet<PathBuf>) -> Result<Files, Error> {
    read(store, tree, |path| files.contains(path))
}

fn read(store: &Path, tree: &str, wanted: impl Fn(&Path) -> bool) -> Result<Files, Error> {
    let read = save::files_at(store, tree, |path| store::is_markdown(path) && wanted(path))?;
    Ok(read
        .into_iter()
        .map(|(path, bytes)| (path, Version::read(&save::text(&bytes))))
        .collect())
}

fn marks(files: &Files) -> BTreeSet<Mark> {
    files
        .iter()
        .flat_map(|(path, version)| {
            let waiting = version.waiting().into_iter();
            waiting.map(move |what| (path.clone(), what))
        })
        .collect()
}

/// One side of the merge, for the comparison of the marks.
struct Side<'a> {
    files: &'a Files,
    marks: BTreeSet<Mark>,
}

impl Side<'_> {
    /// Whether this side took away a mark that the ancestor holds. An item that the side deleted
    /// answers nothing.
    fn removed(&self, mark: &Mark) -> bool {
        self.files.contains_key(&mark.0) && !self.marks.contains(mark)
    }

    /// Whether this side moved the line of `mark` to a file where the ancestor does not hold it.
    fn moved(&self, mark: &Mark, old: &BTreeSet<Mark>) -> bool {
        self.marks
            .iter()
            .any(|new| new.1 == mark.1 && !old.contains(new))
    }
}

/// The files in which the merge drops a proposal, or brings back one that a side answered.
///
/// A mark is expected when both sides hold it or one side added it, and not when one side took it
/// away. A line that one side moved to another file is the same line there, so the answer of the
/// other side counts for it.
fn wrong_marks(
    ancestor: &Files,
    this: &Files,
    other: &Files,
    merged: &Files,
    answered: &Answered,
) -> BTreeSet<String> {
    let old = marks(ancestor);
    let result = marks(merged);
    let side = |files| Side {
        files,
        marks: marks(files),
    };
    let (this, other) = (side(this), side(other));
    let answered_elsewhere = |adder: &Side, answerer: &Side, mark: &Mark| {
        mark.1 != [STATUS]
            && old.iter().any(|from| {
                from.1 == mark.1
                    && !adder.marks.contains(from)
                    && answerer.removed(from)
                    && !answerer.moved(from, &old)
            })
    };
    let expected = |mark: &Mark| {
        if old.contains(mark) {
            !this.removed(mark) && !other.removed(mark)
        } else {
            (this.marks.contains(mark) && !answered_elsewhere(&this, &other, mark))
                || (other.marks.contains(mark) && !answered_elsewhere(&other, &this, mark))
        }
    };
    let all: BTreeSet<&Mark> = [&old, &this.marks, &other.marks, &result]
        .into_iter()
        .flatten()
        .collect();
    all.into_iter()
        // An item that the merge deletes needs no mark.
        .filter(|mark| merged.contains_key(&mark.0))
        .filter(|(path, words)| !answered.covers(path, |part| part.waiting().contains(words)))
        .filter_map(|mark| {
            let what = match (expected(mark), result.contains(mark)) {
                (true, false) => "drop a proposal that waits for the owner",
                (false, true) => "bring back a proposal that one machine answered or withdrew",
                _ => return None,
            };
            Some(format!("{}: the merge would {what}", mark.0.display()))
        })
        .collect()
}

/// The files in which the merge brings back a fact that one side took away, because the other side
/// moved it or gave it a new date, and the files from which it drops a fact that both sides keep,
/// each on another page. The same words that a side adds on another date are another fact.
fn changed_facts(
    ancestor: &Files,
    sides: [&Files; 2],
    merged: &Files,
    answered: &Answered,
) -> BTreeSet<String> {
    let facts =
        |files: &Files| -> BTreeSet<Fact> { files.values().flat_map(Version::facts).collect() };
    let old = facts(ancestor);
    let result = words_of(&facts(merged));
    let held = sides.map(|side| words_of(&facts(side)));
    let moved = |words: &Vec<String>| {
        sides.iter().zip(&held).any(|(side, held)| {
            held.contains(words)
                && ancestor.iter().any(|(path, version)| {
                    let here = side.get(path).map_or_default(Version::facts);
                    let mut lost = version.facts().into_iter();
                    lost.any(|fact| fact.0 == *words && !here.contains(&fact))
                })
        })
    };
    let returns = |fact: &Fact| {
        (old.contains(fact) || moved(&fact.0)) && held.iter().any(|side| !side.contains(&fact.0))
    };
    let vanishes =
        |fact: &Fact| !result.contains(&fact.0) && held.iter().all(|side| side.contains(&fact.0));
    let named = |files: &Files, wrong: &dyn Fn(&Fact) -> bool, what: &str| -> Vec<String> {
        files
            .iter()
            .filter(|(path, version)| {
                let is_chosen = |fact: &Fact| {
                    answered.covers(path, |part| part.facts().iter().any(|own| own.0 == fact.0))
                };
                let facts = version.facts();
                facts.iter().any(|fact| wrong(fact) && !is_chosen(fact))
            })
            .map(|(path, _)| format!("{}: the merge would {what}", path.display()))
            .collect()
    };
    let back = "bring back a fact that one machine took away or changed";
    let mut found = named(merged, &returns, back);
    found.extend(named(
        ancestor,
        &vanishes,
        "drop a fact that both machines keep",
    ));
    found.into_iter().collect()
}

/// The items with a proposal to which one machine saved the owner's yes and the other the no. Git can
/// join the two without a conflict, because a yes that renews the date moves the line.
fn opposite_answers(
    store: &Path,
    sides: &Sides,
    commits: [&[Commit]; 2],
) -> Result<BTreeMap<PathBuf, Opposed>, Error> {
    // The commits come newest first, and the last answer of a side counts.
    let [this, other] = commits.map(|commits| {
        let mut last = BTreeMap::new();
        for event in commits.iter().flat_map(|commit| &commit.events) {
            let answer = match event.event {
                "confirmed" => Answer::Yes,
                "rejected" => Answer::No,
                _ => continue,
            };
            last.entry(PathBuf::from(&event.path)).or_insert(answer);
        }
        last
    });
    let files: BTreeSet<PathBuf> = this
        .iter()
        .filter(|(path, answer)| other.get(*path).is_some_and(|other| other != *answer))
        .map(|(path, _)| path.clone())
        .collect();
    if files.is_empty() {
        return Ok(BTreeMap::new());
    }
    let [old, one, two] =
        [&sides.ancestor, &sides.this, &sides.other].map(|commit| versions(store, commit, &files));
    let (old, one, two) = (old?, one?, two?);
    let none = Version::default();
    let opposed = files.into_iter().filter_map(|path| {
        let [one, two] = [&one, &two].map(|files| files.get(&path).unwrap_or(&none));
        let proposals: BTreeSet<Vec<String>> = old
            .get(&path)?
            .waiting()
            .into_iter()
            // Another proposal of the same item can have got the answer.
            .filter(|words| {
                [one, two]
                    .iter()
                    .all(|side| !side.waiting().contains(words))
            })
            .collect();
        let opposed = Opposed {
            this: *this.get(&path)?,
            other: *other.get(&path)?,
            proposals,
        };
        (!opposed.proposals.is_empty()).then_some((path, opposed))
    });
    Ok(opposed.collect())
}

/// The files in which something that `commit`, a "forget this", took away can come back. `side` is
/// the last commit of the machine that forgot, with its files that the merge concerns.
fn forgotten(
    store: &Path,
    commit: &Commit,
    (id, side): (&str, &Files),
    merged: &Files,
) -> Result<BTreeSet<String>, Error> {
    let erased = Path::new("erased.md");
    let before = format!("{}^", commit.id);
    let mut files = pull::changed(store, &before, &commit.id)?;
    files.remove(erased);
    let mut found = BTreeSet::new();
    let after = versions(store, &commit.id, &files)?;
    let lines =
        |files: &Files, path: &Path| files.get(path).map_or_else(BTreeSet::new, Version::undated);
    let none = Version::default();
    let mut gone = BTreeSet::new();
    let mut plain = BTreeSet::new();
    for (path, version) in versions(store, &before, &files)? {
        gone.extend(version.undated().difference(&lines(&after, &path)).cloned());
        let kept = after.get(&path).unwrap_or(&none).plain();
        plain.extend(version.plain().difference(kept).cloned());
    }
    // Two items can hold the same plain line, so one that the machine kept anywhere is not gone.
    if !plain.is_empty() {
        for version in read(store, id, |path| path != erased)?.values() {
            plain.retain(|line| !version.plain().contains(line));
        }
    }
    // The other machine can have moved such a line to another file.
    for (path, version) in merged.iter().filter(|(path, _)| *path != erased) {
        let kept = lines(side, path);
        if version
            .undated()
            .iter()
            .any(|line| gone.contains(line) && !kept.contains(line))
            || !version.plain().is_disjoint(&plain)
        {
            found.insert(format!(
                "{}: the merge would bring back a line that one machine forgot",
                path.display()
            ));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Answered, Files, wrong_marks};
    use crate::answers::Version;

    /// Files such as `a:?x y, b:`, each with its lines: `?x` is proposed, `~x` set aside and `x`
    /// neither. `?` and `~` alone set the status.
    fn files(text: &str) -> Files {
        let read = |lines: &str| {
            let mut status = "current";
            let mut body = String::new();
            for line in lines.split_whitespace() {
                let mark = match &line[..1] {
                    "?" => "proposed",
                    "~" => "set-aside",
                    _ => "",
                };
                let name = line.trim_start_matches(['?', '~']);
                if name.is_empty() {
                    status = mark;
                } else {
                    let line = format!("- 2030-01-01 | {name} | claude | {mark}");
                    body.push_str(line.trim_end_matches(" | "));
                    body.push('\n');
                }
            }
            Version::read(&format!("---\nstatus: {status}\n---\n\n## A\n\n{body}"))
        };
        text.split(',')
            .filter_map(|file| file.trim().split_once(':'))
            .map(|(name, lines)| (PathBuf::from(name), read(lines)))
            .collect()
    }

    #[test]
    fn a_merge_neither_drops_a_proposal_nor_brings_back_an_answered_one() {
        let drop = "a: the merge would drop a proposal that waits for the owner";
        let back_a =
            "a: the merge would bring back a proposal that one machine answered or withdrew";
        let back_b =
            "b: the merge would bring back a proposal that one machine answered or withdrew";
        let back_c =
            "c: the merge would bring back a proposal that one machine answered or withdrew";
        // The ancestor, one side, the other side and the result, then the message.
        let cases = [
            // Both sides hold the mark.
            (["a:?x", "a:?x", "a:?x y", "a:?x y"], ""),
            (["a:?x", "a:?x", "a:?x", "a:x"], drop),
            (["a:?x", "a:?x", "a:?x", "a:"], drop),
            // One side added it.
            (["a:", "a:?x", "a:", "a:?x"], ""),
            (["a:", "a:?x", "a:", "a:"], drop),
            // One side said yes or no.
            (["a:?x", "a:x", "a:?x", "a:x"], ""),
            (["a:?x", "a:x", "a:?x", "a:x ?x"], back_a),
            (["a:?x", "a:?x", "a:", "a:?x"], back_a),
            // A proposal that was set aside still waits.
            (["a:?x", "a:~x", "a:?x", "a:~x"], ""),
            (["a:?x", "a:~x", "a:?x", "a:x"], drop),
            // Neither side held it.
            (["a:", "a:", "a:", "a:?x"], back_a),
            // The status of an item.
            (["a:?", "a:", "a:?", "a:"], ""),
            (["a:?", "a:", "a:?", "a:?"], back_a),
            (["a:?", "a:?", "a:~", "a:"], drop),
            // An answer for one item does not count for a new item that waits.
            (["a:?", "a:", "a:?, b:?", "a:, b:?"], ""),
            (["a:?, c:?", "a:, c:?", "a:?, b:?", "a:, b:?"], ""),
            (["a:?", "a:", "a:, b:?", "a:, b:?"], ""),
            // The result deletes the item, or keeps one that a side deleted.
            (["a:?x", "", "a:?x", ""], ""),
            (["a:?x", "", "a:?x y", "a:?x y"], ""),
            (["a:?x", "", "a:?x y", "a:y"], drop),
            // The same sentence in two files is two lines.
            (["a:?x, b:?x", "a:x, b:?x", "a:?x, b:?x", "a:x, b:?x"], ""),
            (
                ["a:?x, b:?x", "a:x, b:?x", "a:?x, b:?x", "a:?x, b:?x"],
                back_a,
            ),
            // One side copied the line to another file, and the other side answered the first one.
            (["a:?x, b:", "a:?x, b:?x", "a:x, b:", "a:x, b:?x"], ""),
            // The same, moved from one of two files that held it.
            (
                [
                    "a:?x, b:?x, c:",
                    "a:, b:?x, c:?x",
                    "a:, b:?x, c:",
                    "a:, b:?x, c:?x",
                ],
                back_c,
            ),
            // One side moved the line to another file, and the other side left or answered it.
            (["a:?x, b:", "a:, b:?x", "a:?x, b:", "a:, b:?x"], ""),
            (["a:?x, b:", "a:, b:?x", "a:, b:", "a:, b:?x"], back_b),
            (["a:?x, b:", "a:, b:?x", "a:x, b:", "a:, b:"], ""),
            // Both sides moved it, to different files.
            (
                [
                    "a:?x, b:, c:",
                    "a:, b:?x, c:",
                    "a:, b:, c:?x",
                    "a:, b:?x, c:?x",
                ],
                "",
            ),
        ];
        for (versions, message) in cases {
            let [ancestor, one, two, merged] = versions.map(files);
            // The two sides are equal in rank.
            for (this, other) in [(&one, &two), (&two, &one)] {
                let found = wrong_marks(&ancestor, this, other, &merged, &Answered::default());
                let found: Vec<String> = found.into_iter().collect();
                assert_eq!(found.join("\n"), message, "{versions:?}");
            }
        }
    }
}
