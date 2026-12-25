//! Joins the files that git cannot join, and settles the questions in them with the answers that
//! Claude gave (D-49).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::answers::Answer;
use crate::check;
use crate::finding::Rule;
use crate::join::{self, Rules, Side};
use crate::kinds::{Kinds, Lines};
use crate::location::STORE_FILE;
use crate::marks::Contested;
use crate::pull::{self, Sides, Stop};
use crate::save::{self, Error, Snapshot, git_command, git_ok_with_index, one_line, with_input};
use crate::store::{self, Place};

/// The file in the git folder that keeps the answers until the last question has one.
const ANSWERS: &str = "kuma/answers";

/// The name of a question about a file that is not joined part by part.
const WHOLE: &str = "the whole file";
const FORGOTTEN: &str = "the whole file, and one of them forgot something in it";
const DOUBTFUL: &str =
    "the file, and the join of both would undo what one of them did to a proposal or a fact";
const ANSWERED: &str = "the file, and one of them saved the owner's yes for it and the other a no";

/// A part of a file that both machines changed differently.
#[derive(Debug)]
pub struct Question {
    /// What an answer names. It changes with the two versions.
    pub key: String,
    /// The file, from the store root.
    pub path: PathBuf,
    /// The part, such as `the section "Role"`.
    pub part: String,
    /// The version of this machine, for the reader.
    pub this: String,
    /// The version of the other machine, for the reader.
    pub other: String,
    /// The version that Claude chose, if it did.
    pub answer: Option<Side>,
}

/// The files of a merge that git could not join, or whose join needs the owner.
#[derive(Debug, Default)]
pub(crate) struct Settled {
    /// The tree with every file joined.
    pub(crate) tree: String,
    /// The pages that were joined line by line.
    pub(crate) joined: BTreeSet<PathBuf>,
    /// The files in which an answer settled a question.
    pub(crate) answered: BTreeSet<PathBuf>,
    /// The final answers to proposals that one machine confirmed and the other rejected.
    pub(crate) finals: Vec<(Answer, PathBuf)>,
}

/// What a version of a file holds.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Content<'a>(Option<&'a [u8]>);

impl<'a> Content<'a> {
    fn text(self) -> Option<&'a str> {
        std::str::from_utf8(self.0?).ok()
    }

    /// The version for a reader.
    fn shown(self, path: &Path) -> String {
        let is_text =
            store::is_markdown(path) || store::is_kind_file(path) || path == Path::new(STORE_FILE);
        match (self.0, self.text()) {
            (None, _) => "(deleted)".to_owned(),
            (_, Some(text)) if is_text => text.to_owned(),
            (Some(bytes), _) => format!("(a file of {} bytes)", bytes.len()),
        }
    }
}

/// Joins `files`, in which git found a conflict, and the `contested` ones, and returns the tree with
/// the results. It stops when a question has no answer, and puts every question into `questions`.
pub(crate) fn settle(
    store: &Path,
    sides: &Sides,
    (tree, files): (&str, &BTreeSet<PathBuf>),
    contested: &Contested,
    given: &[(Side, String)],
    questions: &mut Vec<Question>,
) -> Result<Settled, Stop> {
    let mut all = files.clone();
    all.extend(contested.answers.keys().cloned());
    all.extend(
        contested
            .forgotten
            .iter()
            .chain(&contested.doubtful)
            .cloned(),
    );
    if all.is_empty() {
        return Ok(Settled {
            tree: tree.to_owned(),
            ..Settled::default()
        });
    }
    let read = |commit: &str| -> Result<BTreeMap<PathBuf, Vec<u8>>, Error> {
        let read = save::files_at(store, commit, |path| all.contains(path))?;
        Ok(read.into_iter().collect())
    };
    let versions = [
        read(&sides.ancestor)?,
        read(&sides.this)?,
        read(&sides.other)?,
    ];
    let snapshot = Snapshot::of_tree(store, &sides.this)?;
    let kinds = check::load_kinds(snapshot.tree())
        .map_err(|error| Stop::Unsettled(format!("the joined files cannot be checked: {error}")))?;
    let mut answers = stored(store)?;
    answers.extend(given.iter().map(|(side, key)| (key.clone(), *side)));

    let mut settled = Settled::default();
    let mut results: Vec<(&PathBuf, Option<Vec<u8>>)> = Vec::new();
    let mut unfit = BTreeSet::new();
    for path in &all {
        let [ancestor, this, other] =
            [0, 1, 2].map(|index| Content(versions[index].get(path).map(Vec::as_slice)));
        if this == other {
            continue;
        }
        // Git names a file that takes the place of a folder in its own way, and two raw files with
        // one name have to stay both.
        let is_raw =
            !store::is_markdown(path) && matches!(store::place(path, &kinds), Place::Misplaced);
        if (this.0.is_none() && other.0.is_none())
            || (is_raw && path != Path::new(STORE_FILE) && ancestor.0.is_none())
        {
            unfit.insert(path.clone());
            continue;
        }
        let first = questions.len();
        let mut ask = |part: &str, one: &str, two: &str| {
            let question = question(path, part, [one, two], &answers);
            let side = question.answer.unwrap_or(Side::This);
            questions.push(question);
            side
        };
        let mut joined = if contested.forgotten.contains(path) {
            None
        } else {
            join_page(&kinds, path, [ancestor, this, other], &mut ask)
        };
        // Without a question, nobody would choose between the two.
        if joined.is_some() && questions.len() == first && whole(contested, path) != WHOLE {
            joined = None;
        }
        if let Some(text) = joined {
            settled.joined.insert(path.clone());
            results.push((path, Some(text.into_bytes())));
        } else {
            questions.truncate(first);
            let part = whole(contested, path);
            let question = question(
                path,
                part,
                [&this.shown(path), &other.shown(path)],
                &answers,
            );
            let version = match question.answer {
                Some(Side::Other) => other,
                _ => this,
            };
            results.push((path, version.0.map(<[u8]>::to_vec)));
            questions.push(question);
        }
        let asked = &questions[first..];
        if !asked.is_empty() {
            settled.answered.insert(path.clone());
        }
        let answer = final_answer(contested, path, asked);
        settled
            .finals
            .extend(answer.map(|answer| (answer, path.clone())));
    }
    if !unfit.is_empty() {
        return Err(Stop::Unsettled(format!(
            "both machines have another file under the name {}, and kuma cannot keep both",
            pull::names(&unfit)
        )));
    }
    refuse_open(store, sides, given, questions)?;
    settled.tree = write_tree(store, tree, &results)?;
    Ok(settled)
}

/// The name of the question about a whole file, which says why the file needs an answer.
fn whole(contested: &Contested, path: &Path) -> &'static str {
    if contested.forgotten.contains(path) {
        FORGOTTEN
    } else if contested.answers.contains_key(path) {
        ANSWERED
    } else if contested.doubtful.contains(path) {
        DOUBTFUL
    } else {
        WHOLE
    }
}

/// The owner's yes or no that stays for the proposals of a file. Answers that take parts of both
/// sides are no single yes or no.
fn final_answer(contested: &Contested, path: &Path, asked: &[Question]) -> Option<Answer> {
    let (this, other) = contested.answers.get(path)?;
    let side = asked.first()?.answer?;
    let is_same = asked.iter().all(|question| question.answer == Some(side));
    is_same.then_some(if side == Side::This { *this } else { *other })
}

fn do_not_fit(files: &BTreeSet<PathBuf>) -> Stop {
    let files = pull::names(files);
    Stop::Unsettled(format!(
        "the changes of both machines to {files} do not fit together"
    ))
}

/// Stops when a question has no answer, and keeps the answers of the others.
fn refuse_open(
    store: &Path,
    sides: &Sides,
    given: &[(Side, String)],
    questions: &mut [Question],
) -> Result<(), Stop> {
    let open: BTreeSet<PathBuf> = questions
        .iter()
        .filter(|question| question.answer.is_none())
        .map(|question| question.path.clone())
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    refuse_unknown(given, questions)?;
    keep(store, questions)?;
    hide_secrets(store, sides, questions)?;
    Err(do_not_fit(&open))
}

/// A question, with its answer if Claude gave one.
fn question(
    path: &Path,
    part: &str,
    [this, other]: [&str; 2],
    answers: &BTreeMap<String, Side>,
) -> Question {
    let mut hash = Sha256::new();
    for text in [&path.display().to_string(), part, this, other] {
        hash.update(text.len().to_le_bytes());
        hash.update(text);
    }
    let key = check::hex(&hash.finalize())[..10].to_owned();
    Question {
        answer: answers.get(&key).copied(),
        key,
        path: path.to_owned(),
        part: part.to_owned(),
        this: this.to_owned(),
        other: other.to_owned(),
    }
}

/// Stops when Claude answered a question that nobody asked, such as one whose versions changed.
pub(crate) fn refuse_unknown(given: &[(Side, String)], questions: &[Question]) -> Result<(), Stop> {
    let known = |key: &str| questions.iter().any(|question| question.key == key);
    match given.iter().find(|(_, key)| !known(key)) {
        None => Ok(()),
        Some((_, key)) => Err(Stop::Unsettled(format!(
            "no question has the key {}, so no answer was taken",
            key.escape_debug()
        ))),
    }
}

/// The joined text of a page, unless the file has another form.
fn join_page(
    kinds: &Kinds,
    path: &Path,
    versions: [Content; 3],
    ask: &mut dyn FnMut(&str, &str, &str) -> Side,
) -> Option<String> {
    let kind = match store::place(path, kinds) {
        Place::Item(index) => Some(&kinds.kinds[index]),
        Place::Core | Place::Erased => None,
        _ => return None,
    };
    let [Some(ancestor), Some(this), Some(other)] = versions.map(Content::text) else {
        return None;
    };
    let order = |name: &str| {
        let section = kind?.section(name)?;
        (section.lines != Lines::Free).then_some(section.order)
    };
    let mut rules = Rules { order: &order, ask };
    join::join(ancestor, this, other, &mut rules)
}

/// The tree with the given files in place of its own; `None` deletes one.
fn write_tree(
    store: &Path,
    tree: &str,
    files: &[(&PathBuf, Option<Vec<u8>>)],
) -> Result<String, Stop> {
    let mut entries = Vec::new();
    for (path, content) in files {
        let (mode, object) = if let Some(content) = content {
            let object = with_input(
                git_command(store).args(["hash-object", "-w", "--stdin"]),
                content,
            )?;
            pull::succeed("git hash-object", &object)?;
            ("100644", one_line(&object.stdout))
        } else {
            ("0", "0".repeat(tree.len()))
        };
        entries.extend_from_slice(format!("{mode} {object}\t").as_bytes());
        entries.extend(pull::listed([*path]));
    }
    let dir = tempfile::TempDir::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
    let index = dir.path().join("index");
    git_ok_with_index(store, &index, ["read-tree", tree])?;
    let added = with_input(
        git_command(store).env("GIT_INDEX_FILE", &index).args([
            "update-index",
            "-z",
            "--index-info",
        ]),
        &entries,
    )?;
    pull::succeed("git update-index", &added)?;
    Ok(git_ok_with_index(store, &index, ["write-tree"])?
        .trim()
        .to_owned())
}

/// Takes the text out of each version whose file holds a secret or hidden characters, because Claude
/// reads the questions.
fn hide_secrets(store: &Path, sides: &Sides, questions: &mut [Question]) -> Result<(), Stop> {
    for (commit, side) in [(&sides.this, Side::This), (&sides.other, Side::Other)] {
        let snapshot = Snapshot::of_tree(store, commit)?;
        let files: Vec<PathBuf> = questions
            .iter()
            .map(|question| question.path.clone())
            .collect();
        let report = check::run(snapshot.tree(), Some(&files)).map_err(|error| {
            Stop::Unsettled(format!(
                "the versions cannot be checked for secrets: {error}"
            ))
        })?;
        for question in &mut *questions {
            let is_hidden = report.findings.iter().any(|finding| {
                finding.path == question.path
                    && matches!(finding.rule, Rule::Secret | Rule::HiddenCharacters)
            });
            if is_hidden {
                let text = match side {
                    Side::This => &mut question.this,
                    Side::Other => &mut question.other,
                };
                "(not printed, because this version of the file holds a secret or hidden characters)"
                    .clone_into(text);
            }
        }
    }
    Ok(())
}

/// The answers of earlier commands.
fn stored(store: &Path) -> Result<BTreeMap<String, Side>, Error> {
    let path = save::git_dir(store)?.join(ANSWERS);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(path, error)),
    };
    let sides = [Side::This, Side::Other];
    Ok(text
        .lines()
        .filter_map(|line| {
            let (option, key) = line.split_once(' ')?;
            let side = sides.into_iter().find(|side| side.option() == option)?;
            Some((key.to_owned(), side))
        })
        .collect())
}

/// Keeps the answers of the questions until each has one.
fn keep(store: &Path, questions: &[Question]) -> Result<(), Error> {
    let git_dir = save::git_dir(store)?;
    let mut text = String::new();
    for question in questions {
        if let Some(side) = question.answer {
            let _ = writeln!(text, "{} {}", side.option(), question.key);
        }
    }
    let path = git_dir.join(ANSWERS);
    fs::create_dir_all(git_dir.join("kuma"))
        .and_then(|()| fs::write(&path, text))
        .map_err(|error| Error::Io(path, error))
}

/// Drops the answers, after they settled the merge or when its result breaks a rule.
pub(crate) fn forget_answers(store: &Path) -> Result<(), Error> {
    let path = save::git_dir(store)?.join(ANSWERS);
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::Io(path, error)),
        _ => Ok(()),
    }
}
