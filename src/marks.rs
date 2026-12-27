//! The rules for the proposals, the answers and the forgotten lines when the saves of two machines
//! are joined (D-36).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::answers::{Answer, Fact, STATUS, Version, words_of};
use crate::body;
use crate::front_matter;
use crate::pull::{self, Sides};
use crate::record::{self, Commit, answer_of};
use crate::rename;
use crate::save::{self, Error};
use crate::store;

/// The markdown files of one version of the store, as far as the merge concerns them.
type Files = BTreeMap<PathBuf, Version>;

/// A line or an item that waits for an answer: its file, and what [`Version::waiting`] names.
type Mark = (PathBuf, Vec<String>);

/// What a "forget this" took away.
#[derive(Default)]
pub(crate) struct Gone {
    /// The dated lines, as [`Version::dated`] gives them.
    dated: BTreeSet<Vec<String>>,
    /// The other text, as [`Version::plain`] gives it.
    plain: BTreeSet<String>,
}

/// The files whose merge needs the owner, also when git joins them.
#[derive(Default)]
pub(crate) struct Contested {
    /// The items with a proposal to which one machine saved the owner's yes and the other the no.
    pub(crate) answers: BTreeMap<PathBuf, Opposed>,
    /// The files in which one machine forgot something and that the other one changed.
    pub(crate) forgotten: BTreeSet<PathBuf>,
    /// The files that a save with a "forget this" changed, each with whether this machine made such
    /// a save and whether the other one did.
    pub(crate) forgetting: BTreeMap<PathBuf, [bool; 2]>,
    /// The files that a machine deleted and made again and that the other one changed, each with
    /// whether this machine did so and whether the other one did.
    pub(crate) remade: BTreeMap<PathBuf, [bool; 2]>,
    /// What this machine and the other one forgot, for each file in which both forgot something.
    pub(crate) gone: BTreeMap<PathBuf, [Gone; 2]>,
    /// The files in which the join without a question undid what a machine did.
    pub(crate) doubtful: BTreeSet<PathBuf>,
    /// The files in which the questions about the parts did not help either.
    pub(crate) whole: BTreeSet<PathBuf>,
}

impl Contested {
    /// Every file with a question of its own, also when git joined it.
    pub(crate) fn files(&self) -> impl Iterator<Item = &PathBuf> {
        let sets = [&self.forgotten, &self.doubtful, &self.whole];
        let files = sets.into_iter().flatten();
        files.chain(self.answers.keys()).chain(self.remade.keys())
    }

    /// The versions of both machines without the text that the other one forgot, when both
    /// forgot something in the file. Else no answer could settle it, because each version holds a
    /// line that must not come back.
    pub(crate) fn without_forgotten(&self, path: &Path, sides: [&str; 2]) -> Option<[String; 2]> {
        let gone = self.gone.get(path)?;
        let [this, other] = sides;
        Some([
            without(this, &gone[1], other),
            without(other, &gone[0], this),
        ])
    }
}

/// `text` without the lines in `gone`, unless the machine that forgot them holds a dated one in the
/// file, in its version `forgetting`. A title or a summary comes from there. The same words on
/// another date are another line.
fn without(text: &str, gone: &Gone, forgetting: &str) -> String {
    let kept = Version::read(forgetting).undated();
    let read = |line: &str| Version::read(&format!("---\n---\n\n{line}\n"));
    let first = front_matter::parse(text).map_or(1, |front| front.body_line);
    let start = text.split_inclusive('\n').take(first - 1);
    let start = start.map(str::len).sum();
    let mut dated = BTreeSet::new();
    let mut cut = BTreeSet::new();
    for item in body::read(text, start).items {
        let line = read(&item.text);
        let lines = item.line..=item.last_line;
        if line.undated().is_empty() {
            continue;
        }
        dated.extend(lines.clone());
        if !line.dated().is_disjoint(&gone.dated) && line.undated().is_disjoint(&kept) {
            cut.extend(lines);
        }
    }
    // The line of the other version for a title or a summary that is gone.
    let field = |line: &str| {
        let is_gone = |line: &str| {
            let field = Version::read(&format!("---\n{}\n---\n", line.trim_end()));
            !field.plain().is_disjoint(&gone.plain)
        };
        let (key, _) = line.split_once(':').filter(|_| is_gone(line))?;
        let mut lines = forgetting.split_inclusive('\n');
        lines.find(|other| other.split_once(':').is_some_and(|(other, _)| other == key))
    };
    let mut left = String::new();
    for (number, line) in (1..).zip(text.split_inclusive('\n')) {
        let is_plain = number >= first && !dated.contains(&number);
        if is_plain && !read(line.trim()).plain().is_disjoint(&gone.plain) {
            cut.insert(number);
        }
        // A section that lost its only line keeps one blank line.
        let doubles = line.trim().is_empty()
            && cut.contains(&(number - 1))
            && left
                .lines()
                .last()
                .is_some_and(|line| line.trim().is_empty());
        if doubles {
            cut.insert(number);
        }
        if !cut.contains(&number) {
            let line = field(line).filter(|_| number < first).unwrap_or(line);
            left.push_str(line);
        }
    }
    if cut.is_empty() {
        return left;
    }
    let end = if left.ends_with("\r\n") { "\r\n" } else { "\n" };
    format!("{}{end}", left.trim_end())
}

/// The proposals of an item to which one machine saved the owner's yes and the other the no, each
/// with the answer of this machine and that of the other one.
pub(crate) struct Opposed(BTreeMap<Vec<String>, (Answer, Answer)>);

impl Opposed {
    /// Both answers to each proposal that an old text holds, or to each one without a text.
    pub(crate) fn answers(
        &self,
        old: Option<&Version>,
    ) -> BTreeMap<&Vec<String>, (Answer, Answer)> {
        let waiting = old.map(Version::waiting);
        let is_in = |words: &Vec<String>| waiting.as_ref().is_none_or(|old| old.contains(words));
        let found = self.0.iter().filter(|(words, _)| is_in(words));
        found.map(|(words, answers)| (words, *answers)).collect()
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
    let listing = |side: &str| pull::listing(store, side);
    let by = [changed(&sides.this)?, changed(&sides.other)?];
    for (side, tip) in [&sides.this, &sides.other].into_iter().enumerate() {
        // A line of the old file must not land in the one that has only its name.
        let mut again = remade(store, &sides.ancestor, tip)?;
        // The new file is the shared one, and this side went back to the old one.
        again.extend(brought_back(store, &sides.ancestor, tip)?);
        for file in again {
            if by.iter().all(|files| files.contains(&file)) && listing(tip)?.contains(&file) {
                contested.remade.entry(file).or_default()[side] = true;
            }
        }
    }
    let [by_this, by_other] = by;
    for (side, commits, others, against) in [
        (0, &this, by_other, &sides.other),
        (1, &other, by_this, &sides.this),
    ] {
        let tip = [&sides.this, &sides.other][side];
        let renamings = rename::renamings(store, &format!("{}..{tip}", sides.ancestor))?;
        for commit in commits.iter().filter(|commit| commit.forgets) {
            let mut files = pull::changed(store, &format!("{}^", commit.id), &commit.id)?;
            // A file that the machines did not share then is another one than theirs of that name.
            let shared = pull::shared_files(store, &commit.id, against)?;
            files.retain(|file| shared.contains(file));
            for renaming in &renamings {
                let parent = &renaming.parents[0];
                if save::git_ok(store, ["merge-base", &commit.id, parent])?.trim() == commit.id {
                    // A file made after a deletion is another one of that name.
                    let old = deleted(store, &commit.id, parent)?;
                    let new = |file| match renaming.names.get(&file) {
                        Some(new) if !old.contains(&file) => new.clone(),
                        _ => file,
                    };
                    files = files.into_iter().map(new).collect();
                }
            }
            let both = files.intersection(&others);
            contested.forgotten.extend(both.cloned());
            let gone = gone(store, commit, tip)?;
            for file in files {
                contested.forgetting.entry(file.clone()).or_default()[side] = true;
                let known = &mut contested.gone.entry(file).or_default()[side];
                known.dated.extend(gone.dated.iter().cloned());
                known.plain.extend(gone.plain.iter().cloned());
            }
        }
    }
    contested.forgotten.remove(Path::new("erased.md"));
    let forgetting = &contested.forgetting;
    let is_by_both = |file: &PathBuf| forgetting.get(file) == Some(&[true, true]);
    let in_question = &contested.forgotten;
    contested
        .gone
        .retain(|file, _| is_by_both(file) && in_question.contains(file));
    Ok(contested)
}

/// The files that the commits between `ancestor` and `side` deleted and made again.
fn remade(store: &Path, ancestor: &str, side: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let mut files = deleted(store, ancestor, side)?;
    if !files.is_empty() {
        // Also a file that got its name because another machine took the first one.
        let added = named_by_log(store, &["--diff-filter=A"], ancestor, side)?;
        files.retain(|file| added.contains(file));
    }
    Ok(files)
}

/// The files that a commit between `ancestor` and `side` deleted. A new name is no deletion.
fn deleted(store: &Path, ancestor: &str, side: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let options = [
        "--diff-filter=D",
        "--invert-grep",
        "--fixed-strings",
        "--grep",
        rename::MESSAGE,
    ];
    named_by_log(store, &options, ancestor, side)
}

fn named_by_log(
    store: &Path,
    options: &[&str],
    ancestor: &str,
    side: &str,
) -> Result<BTreeSet<PathBuf>, Error> {
    let range = format!("{ancestor}..{side}");
    let log = [
        "log",
        "-z",
        "--no-color",
        "--no-show-signature",
        "--diff-merges=off",
        "--format=",
        "--name-only",
        "--no-renames",
    ];
    let names = save::git_bytes(store, log.iter().chain(options).chain([&range.as_str()]))?;
    Ok(pull::paths_of(&names).collect())
}

/// The files that a merge between `ancestor` and `side` took from the parent that kept the old one,
/// although the other parent has a new one under its name.
fn brought_back(store: &Path, ancestor: &str, side: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let range = format!("{ancestor}..{side}");
    let merges = save::git_ok(store, ["rev-list", "--merges", "--parents", &range])?;
    let mut files = BTreeSet::new();
    for merge in merges.lines() {
        let ids: Vec<&str> = merge.split(' ').collect();
        let &[merge, first, second] = ids.as_slice() else {
            continue;
        };
        let base = save::git_ok(store, ["merge-base", first, second])?;
        for parent in [first, second] {
            let mut gone = remade(store, base.trim(), parent)?;
            if !gone.is_empty() {
                let changed = pull::changed(store, parent, merge)?;
                gone.retain(|file| changed.contains(file));
                files.append(&mut gone);
            }
        }
    }
    Ok(files)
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
    let [this, other] = commits.map(|commits| {
        let events = commits.iter().flat_map(|commit| &commit.events);
        let answers = events.filter(|event| answer_of(event).is_some());
        answers
            .map(|event| event.path.clone())
            .collect::<BTreeSet<_>>()
    });
    let mut opposed = BTreeMap::new();
    for file in this.intersection(&other) {
        let old = blobs(store, &[format!("{}:{file}", sides.ancestor)])?;
        let answers = [
            last_answers(store, commits[0], file)?,
            last_answers(store, commits[1], file)?,
        ];
        let found: BTreeMap<Vec<String>, (Answer, Answer)> = old[0]
            .waiting()
            .into_iter()
            .filter_map(|words| {
                let (this, other) = (*answers[0].get(&words)?, *answers[1].get(&words)?);
                let is_opposed = matches!(
                    (this, other),
                    (Answer::Yes, Answer::No) | (Answer::No, Answer::Yes)
                );
                is_opposed.then_some((words, (this, other)))
            })
            .collect();
        if !found.is_empty() {
            opposed.insert(PathBuf::from(file), Opposed(found));
        }
    }
    Ok(opposed)
}

fn blobs(store: &Path, objects: &[String]) -> Result<Vec<Version>, Error> {
    let blobs = save::blobs(store, objects)?.into_iter();
    Ok(blobs
        .map(|bytes| bytes.map_or_default(|bytes| Version::read(&save::text(&bytes))))
        .collect())
}

/// An answer to each proposal of an item that does not wait anymore.
type Given = BTreeMap<Vec<String>, Answer>;

/// The last answer to each proposal of an item after `commits`, which come newest first.
fn last_answers(store: &Path, commits: &[Commit], file: &str) -> Result<Given, Error> {
    let ids: BTreeSet<&String> = commits.iter().map(|commit| &commit.id).collect();
    let mut known: BTreeMap<&String, Given> = BTreeMap::new();
    let mut open: Vec<&Commit> = commits.iter().rev().collect();
    // The clocks of two machines differ, so a commit can come before its parent.
    while !open.is_empty() {
        let mut later = Vec::new();
        for commit in open {
            let mut parents = commit.parents.iter();
            if parents.any(|id| ids.contains(id) && !known.contains_key(id)) {
                later.push(commit);
                continue;
            }
            let given = answers_after(store, commit, file, &known)?;
            known.insert(&commit.id, given);
        }
        open = later;
    }
    let last = commits.first().and_then(|commit| known.remove(&commit.id));
    Ok(last.unwrap_or_default())
}

/// The answers after one commit. A trailer names the item and not the proposal, so the answer of a
/// save belongs to what the save took away.
fn answers_after(
    store: &Path,
    commit: &Commit,
    file: &str,
    known: &BTreeMap<&String, Given>,
) -> Result<Given, Error> {
    let before: Vec<Given> = commit
        .parents
        .iter()
        .map(|id| known.get(id).cloned().unwrap_or_default())
        .collect();
    let answer = commit
        .events
        .iter()
        .filter(|event| event.path == file)
        .find_map(answer_of);
    let ids = std::iter::once(&commit.id).chain(&commit.parents);
    let objects: Vec<String> = ids.map(|id| format!("{id}:{file}")).collect();
    if let [before] = &before[..] {
        let mut given = before.clone();
        if commit.changed.iter().any(|changed| changed == file) {
            let versions = blobs(store, &objects)?;
            let waiting = versions[0].waiting();
            for words in versions[1].waiting().difference(&waiting) {
                given.extend(answer.map(|answer| (words.clone(), answer)));
            }
            given.retain(|words, _| !waiting.contains(words));
        }
        return Ok(given);
    }
    let mut all: BTreeSet<&Vec<String>> = before.iter().flat_map(BTreeMap::keys).collect();
    if all.is_empty() {
        return Ok(Given::new());
    }
    let versions = blobs(store, &objects)?;
    let waiting = versions[0].waiting();
    all.retain(|words| !waiting.contains(*words));
    let last = all.into_iter().filter_map(|words| {
        let sides: Vec<Answer> = before
            .iter()
            .filter_map(|side| side.get(words).copied())
            .collect();
        let first = *sides.first()?;
        let kept = if sides.iter().all(|side| *side == first) {
            first
        } else if let Some(answer) = answer.filter(|answer| sides.contains(answer)) {
            answer
        } else if !sides.contains(&Answer::Yes) {
            Answer::No
        } else if versions[0].states(words) {
            Answer::Yes
        } else {
            // A yes that corrected the words, or that was about the status, leaves nothing to compare.
            versions[1..].iter().find(|side| side.states(words))?;
            *sides.iter().find(|side| **side != Answer::Yes)?
        };
        Some((words.clone(), kept))
    });
    Ok(last.collect())
}

/// What `commit`, a "forget this", took away from its files. `tip` is the last commit of the machine
/// that forgot.
fn gone(store: &Path, commit: &Commit, tip: &str) -> Result<Gone, Error> {
    let erased = Path::new("erased.md");
    let before = format!("{}^", commit.id);
    let mut files = pull::changed(store, &before, &commit.id)?;
    files.remove(erased);
    let mut after = versions(store, &commit.id, &files)?;
    let mut gone = Gone::default();
    for (path, version) in versions(store, &before, &files)? {
        let after = after.remove(&path).unwrap_or_default();
        // A line whose date was renewed or whose proposal was answered is not gone.
        let kept = after.undated();
        let dated = version.dated().into_iter();
        gone.dated
            .extend(dated.filter(|line| !kept.contains(&line[1..])));
        gone.plain
            .extend(version.plain().difference(after.plain()).cloned());
    }
    // Two items can hold the same plain line, so one that the machine kept anywhere is not gone.
    if !gone.plain.is_empty() {
        for version in read(store, tip, |path| path != erased)?.values() {
            gone.plain.retain(|line| !version.plain().contains(line));
        }
    }
    Ok(gone)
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
    let gone = gone(store, commit, id)?;
    // The words count here, because the other machine can have renewed the date.
    let words: BTreeSet<&[String]> = gone.dated.iter().map(|line| &line[1..]).collect();
    let mut found = BTreeSet::new();
    // The other machine can have moved such a line to another file.
    for (path, version) in merged.iter().filter(|(path, _)| *path != erased) {
        let kept = side.get(path).map_or_default(Version::undated);
        if version
            .undated()
            .iter()
            .any(|line| words.contains(line.as_slice()) && !kept.contains(line))
            || !version.plain().is_disjoint(&gone.plain)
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
