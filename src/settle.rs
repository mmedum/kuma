//! Joins the files that git cannot join, and settles the questions in them with the answers that
//! Claude gave (D-49).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::answers::{Answer, Version};
use crate::check;
use crate::finding::Rule;
use crate::hidden::{controls, hidden};
use crate::join::{self, Rules, Side};
use crate::kinds::{Kinds, Lines};
use crate::location::STORE_FILE;
use crate::marks::{Answered, Contested, Opposed};
use crate::pull::{self, Sides, Stop};
use crate::save::{self, Error, Snapshot, git_command, git_ok_with_index, one_line, with_input};
use crate::store::{self, Place};

/// The file in the git folder that keeps the answers until the last question has one.
const ANSWERS: &str = "kuma/answers";

/// The name of a question about a file that is not joined part by part.
const WHOLE: &str = "the whole file";
const FORGOTTEN: &str = "the whole file, and one of them forgot something in it";
const REMADE: &str =
    "the whole file, and one of them deleted it and made another one under its name";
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
    /// What each machine did, as sentences without any text of the file.
    pub notes: Vec<String>,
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
    /// What the answers chose.
    pub(crate) answered: Answered,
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
/// the results. Of the other files that `both` sides changed, it keeps what git made unless a part is
/// a question, because git joins an edit and a deletion that stand apart. It stops when a question
/// has no answer, puts every question into `questions`, and adds its key to `known`.
pub(crate) fn settle(
    store: &Path,
    sides: &Sides,
    (tree, files): (&str, &BTreeSet<PathBuf>),
    both: &BTreeSet<PathBuf>,
    contested: &Contested,
    given: &[(Side, String)],
    (questions, known): (&mut Vec<Question>, &mut BTreeSet<String>),
) -> Result<Settled, Stop> {
    let mut all = files.clone();
    all.extend(contested.files().cloned());
    let clean: BTreeSet<PathBuf> = both.difference(&all).cloned().collect();
    all.extend(clean.iter().cloned());
    let mut settled = Settled::default();
    if all.is_empty() {
        tree.clone_into(&mut settled.tree);
        return Ok(settled);
    }
    let versions = versions(store, sides, &all)?;
    let snapshot = Snapshot::of_tree(store, &sides.this)?;
    let kinds = check::load_kinds(snapshot.tree())
        .map_err(|error| Stop::Unsettled(format!("the joined files cannot be checked: {error}")))?;
    let mut answers = stored(store, sides)?;
    answers.extend(given.iter().map(|(side, key)| (key.clone(), *side)));

    let mut results: Vec<(&PathBuf, Option<Vec<u8>>)> = Vec::new();
    let mut unfit = BTreeSet::new();
    for path in &all {
        let versions = [0, 1, 2].map(|index| Content(versions[index].get(path).map(Vec::as_slice)));
        let [ancestor, this, other] = versions;
        if this == other {
            continue;
        }
        let texts = this.text().zip(other.text());
        let left = texts.and_then(|(this, other)| contested.without_forgotten(path, [this, other]));
        let [this, other] = left.as_ref().map_or([this, other], |left| {
            left.each_ref().map(|text| Content(Some(text.as_bytes())))
        });
        let versions = [ancestor, this, other];
        if this == other {
            results.push((path, this.0.map(<[u8]>::to_vec)));
            continue;
        }
        if clean.contains(path) {
            let mut asked = Vec::new();
            join_parts(&kinds, path, versions, contested, &answers, &mut asked);
            if asked.is_empty() {
                continue;
            }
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
        let mut asked = Vec::new();
        let result = if let Some(text) =
            join_parts(&kinds, path, versions, contested, &answers, &mut asked)
        {
            settled.joined.insert(path.clone());
            Some(text.into_bytes())
        } else {
            let part = whole(contested, path);
            let shown = [&*this.shown(path), &*other.shown(path)];
            let question = question(path, part, shown, versions, &answers);
            let version = match question.answer {
                Some(Side::Other) => other,
                _ => this,
            };
            settled.answered.whole.insert(path.clone());
            asked = vec![(question, Version::default())];
            version.0.map(<[u8]>::to_vec)
        };
        explain(contested, path, versions, &mut asked);
        let joined = Content(result.as_deref());
        let texts = [ancestor, this, other, joined].map(Content::text);
        let answer = final_answer(contested, path, texts, &asked);
        results.push((path, result));
        settled
            .finals
            .extend(answer.map(|answer| (answer, path.clone())));
        for (question, _) in &asked {
            let parts =
                [&question.this, &question.other].map(|text| read_part(&question.part, text));
            let known = settled.answered.parts.entry(path.clone()).or_default();
            known.extend(parts);
        }
        questions.extend(asked.into_iter().map(|(question, _)| question));
    }
    known.extend(questions.iter().map(|question| question.key.clone()));
    if !unfit.is_empty() {
        return Err(Stop::Unsettled(format!(
            "both machines have another file under the name {}, and kuma cannot keep both",
            pull::names(&unfit)
        )));
    }
    refuse_open(questions)?;
    settled.tree = write_tree(store, tree, &results)?;
    Ok(settled)
}

/// Stops while a question has no answer.
fn refuse_open(questions: &[Question]) -> Result<(), Stop> {
    let open: BTreeSet<PathBuf> = questions
        .iter()
        .filter(|question| question.answer.is_none())
        .map(|question| question.path.clone())
        .collect();
    if !open.is_empty() {
        return Err(Stop::Unsettled(format!(
            "the changes of both machines to {} do not fit together",
            pull::names(&open)
        )));
    }
    Ok(())
}

/// The files of the ancestor, of this side and of the other one.
fn versions(
    store: &Path,
    sides: &Sides,
    files: &BTreeSet<PathBuf>,
) -> Result<[BTreeMap<PathBuf, Vec<u8>>; 3], Error> {
    let read = |commit: &str| -> Result<BTreeMap<PathBuf, Vec<u8>>, Error> {
        let read = save::files_at(store, commit, |path| files.contains(path))?;
        Ok(read.into_iter().collect())
    };
    Ok([
        read(&sides.ancestor)?,
        read(&sides.this)?,
        read(&sides.other)?,
    ])
}

/// The page joined part by part, and in `asked` each question with the old version of its part.
/// `None` when the file has another form or needs one answer as a whole.
fn join_parts(
    kinds: &Kinds,
    path: &Path,
    versions: [Content; 3],
    contested: &Contested,
    answers: &BTreeMap<String, Side>,
    asked: &mut Vec<(Question, Version)>,
) -> Option<String> {
    if contested.forgotten.contains(path)
        || contested.whole.contains(path)
        || contested.remade.contains_key(path)
    {
        return None;
    }
    let mut ask = |part: &str, [old, one, two]: [&str; 3]| {
        let question = question(path, part, [one, two], [Content(None); 3], answers);
        let side = question.answer.unwrap_or(Side::This);
        asked.push((question, read_part(part, old)));
        side
    };
    let text = join_page(kinds, path, versions, &mut ask)?;
    // Without a question about it, nobody would choose between the yes and the no.
    if let Some(opposed) = contested.answers.get(path) {
        // A question about another proposal of the page is not enough.
        let covered: BTreeSet<_> = asked
            .iter()
            .flat_map(|(_, old)| opposed.answers(Some(old)).into_keys())
            .collect();
        return (covered.len() == opposed.answers(None).len()).then_some(text);
    }
    (!asked.is_empty() || !contested.doubtful.contains(path)).then_some(text)
}

/// The part of a page that a question names, as the checks of the proposals read it.
fn read_part(part: &str, text: &str) -> Version {
    Version::read(&if part.starts_with(join::FIELD) {
        format!("---\n{text}\n---\n")
    } else {
        format!("---\n---\n\n{text}\n")
    })
}

/// The name of the question about a whole file, which says why the file needs an answer.
fn whole(contested: &Contested, path: &Path) -> &'static str {
    if contested.forgotten.contains(path) {
        FORGOTTEN
    } else if contested.remade.contains_key(path) {
        REMADE
    } else if contested.answers.contains_key(path) {
        ANSWERED
    } else if contested.doubtful.contains(path) || contested.whole.contains(path) {
        DOUBTFUL
    } else {
        WHOLE
    }
}

/// Whether the words of a proposal tell the version with the yes from the one with the no. They do
/// not after a yes in other words, or when one version holds the same words on two dates.
fn tells(
    ancestor: &Version,
    [this, other]: &[Version; 2],
    words: &[String],
    answer_of_this: Answer,
) -> bool {
    let (yes, no) = if answer_of_this == Answer::Yes {
        (this, other)
    } else {
        (other, this)
    };
    let counts = [ancestor, yes, no].map(|version| version.count(words));
    counts == [1, 1, 0] && yes.states(words)
}

/// The opposite answers to the proposals that the old lines of a question hold, or to all of them
/// for a question about the whole file.
fn replaced<'a>(
    contested: &Contested,
    opposed: &'a Opposed,
    (question, old): &(Question, Version),
) -> BTreeMap<&'a Vec<String>, (Answer, Answer)> {
    let is_whole = question.part == whole(contested, &question.path);
    opposed.answers((!is_whole).then_some(old))
}

/// The owner's yes or no that stays for the proposals of a file: a yes when the joined file states
/// the proposal, and else a no. Where its words do not tell, the questions about it decide.
/// When a yes stays for one and a no for another, the merge names neither.
fn final_answer(
    contested: &Contested,
    path: &Path,
    [ancestor, this, other, joined]: [Option<&str>; 4],
    asked: &[(Question, Version)],
) -> Option<Answer> {
    let opposed = contested.answers.get(path)?;
    let read = |text: Option<&str>| text.map_or_else(Version::default, Version::read);
    let (ancestor, joined) = (read(ancestor), read(joined));
    let sides = [read(this), read(other)];
    let mut finals = Vec::new();
    for (words, answers) in opposed.answers(None) {
        if tells(&ancestor, &sides, words, answers.0) {
            let stays = joined.states(words);
            finals.push(if stays { Answer::Yes } else { Answer::No });
            continue;
        }
        for one in asked {
            if replaced(contested, opposed, one).contains_key(words) {
                let is_this = one.0.answer? == Side::This;
                finals.push(if is_this { answers.0 } else { answers.1 });
            }
        }
    }
    let first = *finals.first()?;
    finals
        .iter()
        .all(|answer| *answer == first)
        .then_some(first)
}

/// Whether the yes of each opposite pair that a question is about is that of this machine. A
/// question that shows the proposal comes before one that only replaces it.
fn opposites(
    contested: &Contested,
    path: &Path,
    versions: [Content; 3],
    asked: &[(Question, Version)],
) -> Vec<BTreeSet<bool>> {
    let Some(opposed) = contested.answers.get(path) else {
        return vec![BTreeSet::new(); asked.len()];
    };
    let [ancestor, this, other] =
        versions.map(|version| version.text().map_or_else(Version::default, Version::read));
    let sides = [this, other];
    let shown: Vec<[Version; 2]> = asked
        .iter()
        .map(|(question, _)| {
            [&question.this, &question.other].map(|text| read_part(&question.part, text))
        })
        .collect();
    let mut found = vec![BTreeSet::new(); asked.len()];
    for (words, (this, _)) in opposed.answers(None) {
        let is_shown = tells(&ancestor, &sides, words, this)
            && shown
                .iter()
                .any(|sides| tells(&ancestor, sides, words, this));
        for ((one, sides), found) in asked.iter().zip(&shown).zip(&mut found) {
            let is_about = if is_shown {
                tells(&ancestor, sides, words, this)
            } else {
                replaced(contested, opposed, one).contains_key(words)
            };
            if is_about {
                found.insert(this == Answer::Yes);
            }
        }
    }
    found
}

/// Notes on each question what the machines did, because the two versions do not show why they differ.
fn explain(
    contested: &Contested,
    path: &Path,
    [ancestor, this, other]: [Content; 3],
    asked: &mut [(Question, Version)],
) {
    const MACHINES: [&str; 2] = ["This machine", "The other machine"];
    let forgot = contested.forgetting.get(path).copied().unwrap_or_default();
    let remade = contested.remade.get(path).copied().unwrap_or_default();
    let opposites = opposites(contested, path, [ancestor, this, other], asked);
    for ((question, _), opposites) in asked.iter_mut().zip(opposites) {
        for (machine, _) in MACHINES.iter().zip(remade).filter(|(_, remade)| *remade) {
            question.notes.push(format!(
                "{machine} deleted the file and made another one under its name."
            ));
        }
        for ((machine, side), forgot) in MACHINES.iter().zip([this, other]).zip(forgot) {
            let is_deleted = ancestor.0.is_some() && side.0.is_none();
            // The save can hold several files, and the record does not say which one it was about.
            let what = if forgot {
                "forgot something in a save that changed this file"
            } else if is_deleted {
                "deleted the file in a save without a \"forget this\""
            } else {
                continue;
            };
            question.notes.push(format!("{machine} {what}."));
        }
        for is_yes in opposites {
            let [this, other] = if is_yes { ["yes", "no"] } else { ["no", "yes"] };
            question.notes.push(format!(
                "This machine saved the owner's {this} to a proposal, and the other machine the owner's {other}."
            ));
        }
    }
}

/// A question, with its answer if Claude gave one.
fn question(
    path: &Path,
    part: &str,
    [this, other]: [&str; 2],
    // A file that is no text shows only its size.
    contents: [Content; 3],
    answers: &BTreeMap<String, Side>,
) -> Question {
    let name = path.display().to_string();
    let mut hash = Sha256::new();
    for bytes in [
        name.as_bytes(),
        part.as_bytes(),
        this.as_bytes(),
        other.as_bytes(),
    ]
    .into_iter()
    .chain(contents.iter().map(|content| content.0.unwrap_or_default()))
    {
        hash.update(bytes.len().to_le_bytes());
        hash.update(bytes);
    }
    let key = check::hex(&hash.finalize())[..10].to_owned();
    Question {
        answer: answers.get(&key).copied(),
        key,
        path: path.to_owned(),
        part: part.to_owned(),
        notes: Vec::new(),
        this: this.to_owned(),
        other: other.to_owned(),
    }
}

/// Stops when Claude answered a question that nobody asked, such as one whose versions changed.
pub(crate) fn refuse_unknown(
    given: &[(Side, String)],
    known: &BTreeSet<String>,
) -> Result<(), Stop> {
    match given.iter().find(|(_, key)| !known.contains(key)) {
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
    ask: &mut dyn FnMut(&str, [&str; 3]) -> Side,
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
pub(crate) fn write_tree(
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
/// reads the questions. Without the check, it takes out every text.
pub(crate) fn hide_secrets(store: &Path, sides: &Sides, questions: &mut [Question]) {
    let files: Vec<PathBuf> = questions
        .iter()
        .map(|question| question.path.clone())
        .collect();
    for (commit, side) in [(&sides.this, Side::This), (&sides.other, Side::Other)] {
        let refused = unprintable(store, commit, &files);
        for question in &mut *questions {
            let reason = match &refused {
                Err(_) => "the check for secrets did not run",
                Ok(refused) => match refused.get(&question.path) {
                    Some(reason) => *reason,
                    None => continue,
                },
            };
            let text = match side {
                Side::This => &mut question.this,
                Side::Other => &mut question.other,
            };
            *text = format!("(not printed, because {reason})");
            // The heading of a section is a text of the file too.
            if question.part.starts_with(join::SECTION) {
                "a section".clone_into(&mut question.part);
            }
        }
    }
}

/// The files of a commit whose text must not be printed, each with the reason.
fn unprintable(
    store: &Path,
    commit: &str,
    files: &[PathBuf],
) -> Result<BTreeMap<PathBuf, &'static str>, Error> {
    let snapshot = Snapshot::of_tree(store, commit)?;
    let report = check::run(snapshot.tree(), Some(files))
        .map_err(|error| save::check_failed(store, snapshot.tree(), &error))?;
    let mut refused = BTreeMap::new();
    for (path, stored) in save::files_at(store, commit, |path| files.contains(&path.to_owned()))? {
        // An attribute of git can give the check other bytes than the ones that a question shows,
        // and the check skips a hidden file with a zero byte. Only the line ends may differ.
        let without_cr = |bytes: &[u8]| -> Vec<u8> {
            bytes
                .iter()
                .copied()
                .filter(|byte| *byte != b'\r')
                .collect()
        };
        let read = fs::read(snapshot.tree().join(&path)).unwrap_or_default();
        let is_refused = |rule: Rule| {
            let mut findings = report.findings.iter();
            findings.any(|finding| finding.path == path && finding.rule == rule)
        };
        let is_hiding = std::str::from_utf8(&stored).is_ok_and(|text| {
            !hidden(text).is_empty() || text.lines().any(|line| controls(line).next().is_some())
        });
        if is_refused(Rule::Secret) || is_refused(Rule::HiddenCharacters) || is_hiding {
            refused.insert(
                path,
                "this version of the file holds a secret or hidden characters",
            );
        } else if stored.contains(&0) || without_cr(&read) != without_cr(&stored) {
            refused.insert(
                path,
                "the check for secrets cannot read this version of the file",
            );
        }
    }
    Ok(refused)
}

/// The answers of earlier commands, unless the two machines have joined since.
fn stored(store: &Path, sides: &Sides) -> Result<BTreeMap<String, Side>, Error> {
    let path = save::git_dir(store)?.join(ANSWERS);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(path, error)),
    };
    let mut lines = text.lines();
    if lines.next() != Some(&sides.ancestor) {
        return Ok(BTreeMap::new());
    }
    let read = |line: &str| {
        let (option, key) = line.split_once(' ')?;
        let sides = [Side::This, Side::Other].into_iter();
        let side = sides.into_iter().find(|side| side.option() == option)?;
        Some((key.to_owned(), side))
    };
    Ok(lines.filter_map(read).collect())
}

/// Keeps the answers until the machines are joined, under the last commit that both share.
pub(crate) fn keep(store: &Path, sides: &Sides, given: &[(Side, String)]) -> Result<(), Error> {
    if given.is_empty() {
        return Ok(());
    }
    let mut answers = stored(store, sides)?;
    answers.extend(given.iter().map(|(side, key)| (key.clone(), *side)));
    let mut text = format!("{}\n", sides.ancestor);
    for (key, side) in &answers {
        let _ = writeln!(text, "{} {key}", side.option());
    }
    let git_dir = save::git_dir(store)?;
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
