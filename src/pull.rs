//! The pull and the push of a store: a merge in memory, the push of its result, and the move of the
//! store folder to it (D-36).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::answers::Notes;
use crate::check;
use crate::finding::{Rule, Severity};
use crate::join::Side;
use crate::location::{self, STORE_FILE};
use crate::marks;
use crate::rename;
use crate::save::{
    self, Begun, Checked, Error, Lock, Snapshot, feed, git, git_bytes, git_command, git_ok,
    git_ok_with_index, git_with_lock, one_line, path_of, with_input,
};
use crate::settle::{self, Question, Settled};
use crate::store;

/// The file in the git folder that names the move of the store folder that runs: the commit
/// before it and the commit after it.
const MOVE: &str = "kuma-move";

/// The folder in the git folder for the files that an undone move found with unknown text.
const ASIDE: &str = "kuma/aside";

/// The file in the git folder that lists what [`take_missing`] returns, each path with a zero byte
/// behind it.
const MISSING: &str = "kuma/missing";

/// The message of the commit that joins two machines.
const MESSAGE: &str = "Merge the saves of another machine";

/// What happened between the store and its remote.
#[derive(Debug, PartialEq, Eq)]
pub enum Sync {
    /// Every commit of this machine is on the remote, joined with those of other machines.
    Pushed,
    /// This machine moved to the commits of another one. The text tells what the check says
    /// about them, or is empty.
    Pulled(String),
    /// Neither side had a new commit.
    UpToDate,
    /// The store has no remote, so nothing was pulled or pushed.
    NoRemote,
    /// The pull or the push failed; the commits stay local, and the next command tries again.
    Failed(String),
    /// The commits are on the remote, but this machine did not move to the newest ones.
    Behind(String),
    /// The changes of two machines need a decision. Nothing was pushed, and the store folder did
    /// not change.
    Unsettled(String),
    /// The store folder holds the joined files of two machines, and they break a rule. Nothing was
    /// pushed, and the save that corrects them pushes.
    Held,
}

/// A pull with its push.
#[derive(Debug)]
pub struct Pull {
    /// How it ended.
    pub sync: Sync,
    /// What the checks found in the files of another machine or in the joined files.
    pub found: Checked,
    /// The questions of the merge, answered or not, for `kuma sync`.
    pub questions: Vec<Question>,
    /// The new files of this machine whose name another machine took first, each with the name that
    /// the join gives it.
    pub renamed: BTreeMap<PathBuf, PathBuf>,
    /// Whether [`settle()`] can bring the joined files into the store folder, where Claude corrects
    /// what `found` names.
    pub can_hold: bool,
}

impl From<Sync> for Pull {
    fn from(sync: Sync) -> Pull {
        Pull {
            sync,
            found: Checked::default(),
            questions: Vec::new(),
            renamed: BTreeMap::new(),
            can_hold: false,
        }
    }
}

/// Why a pull stopped.
pub(crate) enum Stop {
    /// Something that a later try can get past.
    Retry(String),
    /// A conflict, or an error in the joined files.
    Unsettled(String),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Stop {
        Stop::Retry(error.to_string())
    }
}

/// The commits that a merge joins, as full ids.
pub(crate) struct Sides {
    /// The last commit that both sides share.
    pub(crate) ancestor: String,
    /// The last commit of this machine.
    pub(crate) this: String,
    /// The last commit of the remote.
    pub(crate) other: String,
    /// The files of this machine whose new names the remote holds already, with those names. The
    /// commits of this machine have them under the old ones.
    pub(crate) followed: rename::Names,
}

/// Pulls and pushes, for a command that commits nothing itself.
pub fn pull(store: &Path) -> Result<Pull, Error> {
    let begun = save::begin(store)?;
    Ok(sync(store, &begun))
}

/// Pulls and pushes with `answers` to the questions of an earlier pull, each with its key. With
/// `hold`, joined files that break a rule go into the store folder and are not pushed.
pub fn settle(store: &Path, answers: &[(Side, String)], hold: bool) -> Result<Pull, Error> {
    let begun = save::begin(store)?;
    Ok(sync_with(store, &begun, answers, hold))
}

/// Pulls and pushes when the last fetch or push left the two sides apart, so that a save with
/// nothing to do needs no network.
pub(crate) fn catch_up(store: &Path, begun: &Begun) -> Pull {
    match (commit_id(store, "HEAD"), commit_id(store, "@{upstream}")) {
        (Ok(this), Ok(other)) if this == other => Sync::UpToDate.into(),
        _ => sync(store, begun),
    }
}

/// Pulls and pushes.
pub(crate) fn sync(store: &Path, begun: &Begun) -> Pull {
    sync_with(store, begun, &[], false)
}

fn sync_with(store: &Path, begun: &Begun, answers: &[(Side, String)], hold: bool) -> Pull {
    if !has_upstream(store) {
        return no_upstream(store).into();
    }
    let mut pull = Pull::from(Sync::UpToDate);
    pull.sync = match join(store, begun, (answers, hold), &mut pull) {
        Ok(sync) => sync,
        Err(Stop::Unsettled(message)) => Sync::Unsettled(message),
        Err(Stop::Retry(message)) => {
            let waiting = git_ok(store, ["rev-list", "--count", "@{upstream}..HEAD"]);
            if waiting.is_ok_and(|count| count.trim() == "0") {
                Sync::Behind(message)
            } else {
                Sync::Failed(message)
            }
        }
    };
    let is_open = pull.questions.iter().any(|one| one.answer.is_none());
    pull.can_hold =
        matches!(pull.sync, Sync::Unsettled(_)) && !is_open && can_be_corrected(&pull.found);
    pull
}

fn join(
    store: &Path,
    begun: &Begun,
    (answers, hold): (&[(Side, String)], bool),
    pull: &mut Pull,
) -> Result<Sync, Stop> {
    let (found, questions) = (&mut pull.found, &mut pull.questions);
    git_ok(store, ["fetch", "--quiet"])
        .map_err(|error| Stop::Retry(format!("the pull failed: {error}")))?;
    let branch = branch(store)?;
    let this = commit_id(store, "HEAD")?;
    let other = commit_id(store, "@{upstream}")?;
    if this == other {
        settle::refuse_unknown(answers, &BTreeSet::new())?;
        return Ok(Sync::UpToDate);
    }
    let ancestor = ancestor(store, &this, &other)?;
    if ancestor == this || ancestor == other {
        settle::refuse_unknown(answers, &BTreeSet::new())?;
    }
    if ancestor == other {
        let files = held(store, &other, &this)?;
        if !files.is_empty() {
            *found = checked(store, &this, files)?;
            if found.refuses() {
                return Ok(Sync::Held);
            }
        }
        push(store, &branch, &this)?;
        return Ok(Sync::Pushed);
    }
    if ancestor == this {
        move_to(store, begun, &branch, &this, &other)?;
        return Ok(Sync::Pulled(look_at_pulled(store, &this, &other, found)));
    }
    let mut sides = Sides {
        ancestor,
        this: this.clone(),
        other,
        followed: rename::Names::new(),
    };
    refuse_clashes(store, &changed(store, &sides.ancestor, &sides.other)?)?;
    refuse_other_format(store, &sides)?;
    pull.renamed = rename::free(store, &mut sides)?;
    let (tree, files) = merge(store, &sides)?;
    let merged = (tree.as_str(), &files);
    let settled = match settled(store, &sides, merged, (answers, hold), found, questions) {
        Ok(settled) => settled,
        Err(stop) => {
            settle::hide_secrets(store, &sides, questions);
            return Err(stop);
        }
    };
    found.joined = settled.joined;
    let notes = Notes {
        answers: settled.finals,
        ..Notes::default()
    };
    let mut message = MESSAGE.to_owned();
    if !notes.is_empty() {
        message.push_str("\n\n");
        message.push_str(&notes.trailers().join("\n"));
    }
    let commit = git_ok(
        store,
        [
            "commit-tree",
            &settled.tree,
            "-p",
            &sides.this,
            "-p",
            &sides.other,
            "-m",
            &message,
        ],
    )?;
    let commit = commit.trim();
    if found.refuses() {
        move_to(store, begun, &branch, &this, commit)?;
        settle::forget_answers(store)?;
        return Ok(Sync::Held);
    }
    // The push comes first, so that a crash leaves this machine behind its remote and no more.
    push(store, &branch, commit)?;
    settle::forget_answers(store)?;
    move_to(store, begun, &branch, &this, commit)?;
    Ok(Sync::Pushed)
}

/// The joined files after the answers and every check. When the join undid what a machine did, it
/// asks first about the parts of the file and then about the whole file. With `hold`, it also returns
/// files that break a rule which Claude can correct, and `found` names it.
fn settled(
    store: &Path,
    sides: &Sides,
    merged: (&str, &BTreeSet<PathBuf>),
    (answers, hold): (&[(Side, String)], bool),
    found: &mut Checked,
    questions: &mut Vec<Question>,
) -> Result<Settled, Stop> {
    let mut contested = marks::contested(store, sides)?;
    let mut both = changed(store, &sides.ancestor, &sides.this)?;
    let by_other = changed(store, &sides.ancestor, &sides.other)?;
    both.retain(|file| by_other.contains(file));
    // An answer that led to a later question counts as known, although that question replaced its own.
    let mut known = BTreeSet::new();
    // A command with an answer to no question stores none of its answers.
    let keep = |known: &BTreeSet<String>| -> Result<(), Stop> {
        settle::refuse_unknown(answers, known)?;
        Ok(settle::keep(store, sides, answers)?)
    };
    let mut replaced: Vec<Question> = Vec::new();
    loop {
        replaced.append(questions);
        let settled = settle::settle(
            store,
            sides,
            merged,
            &both,
            &contested,
            answers,
            (&mut *questions, &mut known),
        );
        let settled = match settled {
            Err(stop @ Stop::Unsettled(_)) => {
                keep(&known)?;
                return Err(stop);
            }
            settled => settled?,
        };
        let Err(stop) = check_merged(store, sides, &settled, found) else {
            keep(&known)?;
            return Ok(settled);
        };
        if matches!(stop, Stop::Retry(_)) {
            return Err(stop);
        }
        // A file that is the same on both sides can never get a question.
        let mut has_question = false;
        for file in doubtful(store, sides, &settled, found)? {
            has_question |= contested.doubtful.insert(file.clone()) || contested.whole.insert(file);
        }
        if !has_question && hold && can_be_corrected(found) {
            keep(&known)?;
            return Ok(settled);
        }
        if !has_question {
            // The next command needs every answer, also one that led to a later question.
            questions.append(&mut replaced);
            questions.sort_by(|one, two| one.key.cmp(&two.key));
            questions.dedup_by(|one, two| one.key == two.key);
            // Claude can then see the questions again and answer otherwise.
            settle::forget_answers(store)?;
            return Err(stop);
        }
    }
}

/// Whether a save can correct every error in joined files. An answer that is lost cannot come back
/// that way, and a secret must not go into the store folder.
fn can_be_corrected(found: &Checked) -> bool {
    let is_never = |rule: Rule| matches!(rule, Rule::Secret | Rule::HiddenCharacters);
    let mut errors = found.findings.iter();
    found.refuses()
        && found.answers.is_empty()
        && !errors.any(|error| error.severity == Severity::Error && is_never(error.rule))
}

/// The merges of this machine that the last fetch or push did not find on the remote. `kuma` pushes a merge before it moves the store folder, unless the joined files break a
/// rule.
fn unpushed_merges(store: &Path, other: &str, this: &str) -> Result<Vec<String>, Error> {
    let range = format!("{other}..{this}");
    let merges = git_ok(store, ["rev-list", "--merges", &range])?;
    Ok(merges.lines().map(str::to_owned).collect())
}

/// Whether the store folder holds joined files that are not pushed.
pub(crate) fn is_held(store: &Path) -> Result<bool, Error> {
    Ok(!unpushed_merges(store, "@{upstream}", "HEAD")?.is_empty())
}

/// The files to check before the push of joined files that broke a rule: each one that differs from
/// a side of a merge that waits. None when this machine joined nothing that waits.
fn held(store: &Path, other: &str, this: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let mut files = BTreeSet::new();
    // A later merge can bring back a version that a side of an earlier one had.
    for merge in unpushed_merges(store, other, this)? {
        for side in git_ok(store, ["rev-parse", &format!("{merge}^@")])?.lines() {
            files.extend(changed(store, side, this)?);
        }
    }
    Ok(files)
}

pub(crate) fn commit_id(store: &Path, name: &str) -> Result<String, Error> {
    let name = format!("{name}^{{commit}}");
    Ok(git_ok(store, ["rev-parse", "--verify", &name])?
        .trim()
        .to_owned())
}

/// The full name of the branch that the store is on.
pub(crate) fn branch(store: &Path) -> Result<String, Error> {
    Ok(git_ok(store, ["symbolic-ref", "HEAD"])?.trim().to_owned())
}

/// The last commit that both sides share.
pub(crate) fn ancestor(store: &Path, this: &str, other: &str) -> Result<String, Stop> {
    let output = git(store, ["merge-base", "--all", this, other])?;
    // Exit 1 means that the two share none.
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(Stop::Retry(format!(
            "git merge-base failed: {}",
            one_line(&output.stderr)
        )));
    }
    let shared = save::text(&output.stdout);
    match shared.lines().collect::<Vec<_>>()[..] {
        [ancestor] => Ok(ancestor.to_owned()),
        // The checks of a merge compare both sides with one ancestor.
        _ => Err(Stop::Retry(
            "the store and its remote do not share exactly one last commit, so they must be joined by hand with git".to_owned(),
        )),
    }
}

/// The files that differ between two commits or trees. A renamed file counts under both names.
pub(crate) fn changed(store: &Path, from: &str, to: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let names = git_bytes(
        store,
        [
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            from,
            to,
        ],
    )?;
    Ok(paths_of(&names).collect())
}

/// The files of the last commit that both commits share; none without one.
pub(crate) fn shared_files(store: &Path, one: &str, two: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let output = git(store, ["merge-base", one, two])?;
    match output.status.code() {
        Some(0) => listing(store, save::text(&output.stdout).trim()),
        _ => Ok(BTreeSet::new()),
    }
}

/// Every file of a commit.
pub(crate) fn listing(store: &Path, commit: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let names = git_bytes(store, ["ls-tree", "-r", "-z", "--name-only", commit])?;
    Ok(paths_of(&names).collect())
}

/// The paths in an output of git that ends each one with a zero byte.
pub(crate) fn paths_of(names: &[u8]) -> impl Iterator<Item = PathBuf> {
    names
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(path_of)
}

/// The paths as git reads them on stdin with `-z`.
pub(crate) fn listed<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> Vec<u8> {
    let mut list = Vec::new();
    for path in paths {
        list.extend_from_slice(path.as_os_str().as_encoded_bytes());
        list.push(0);
    }
    list
}

pub(crate) fn names<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> String {
    let names: Vec<String> = paths
        .into_iter()
        .map(|path| path.display().to_string())
        .collect();
    names.join(", ")
}

/// The remote and the branch there that `branch` pulls from.
pub(crate) fn upstream(store: &Path, branch: &str) -> Result<(String, String), Error> {
    let upstream = git_ok(
        store,
        [
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)",
            branch,
        ],
    )?;
    let (remote, name) = upstream.trim_end().split_once('\0').unwrap_or_default();
    Ok((remote.to_owned(), name.to_owned()))
}

/// Pushes `commit` to the branch that the store pulls from. Git refuses when the remote holds a
/// commit that this one does not.
fn push(store: &Path, branch: &str, commit: &str) -> Result<(), Stop> {
    let (remote, name) = upstream(store, branch)?;
    git_ok(
        store,
        ["push", "--quiet", &remote, &format!("{commit}:{name}")],
    )
    .map(|_| ())
    .map_err(|error| Stop::Retry(format!("the push failed: {error}")))
}

/// Stops when another version of the store format is on one side, because one program cannot check
/// the joined files of both.
pub(crate) fn refuse_other_format(store: &Path, sides: &Sides) -> Result<(), Stop> {
    let format = |commit: &str| -> Result<Option<i64>, Error> {
        let files = save::files_at(store, commit, |path| path == Path::new(STORE_FILE))?;
        let text = files.first().map(|(_, bytes)| save::text(bytes));
        Ok(text.and_then(|text| location::format_of(&text)))
    };
    if format(&sides.this)? == format(&sides.other)? {
        Ok(())
    } else {
        Err(Stop::Retry(format!(
            "`store_format` in {STORE_FILE} differs between this machine and the remote"
        )))
    }
}

/// Joins the two sides in memory and returns the id of the tree, and the files that git
/// could not join. It writes objects and changes neither a branch nor the store
/// folder.
fn merge(store: &Path, sides: &Sides) -> Result<(String, BTreeSet<PathBuf>), Stop> {
    // The settings and attributes of the owner or the store, such as `merge=union`, could join a
    // yes and a no, so git runs in an empty git folder and reads none of them.
    let dir = TempDir::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
    let format = git_ok(store, ["rev-parse", "--show-object-format"])?;
    let objects = git_ok(
        store,
        [
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ],
    )?;
    let isolated = || {
        let mut command = save::bare_git();
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ATTR_NOSYSTEM", "1");
        command
    };
    let run = |command: &mut std::process::Command| {
        command
            .output()
            .map_err(|error| Error::Git(format!("cannot run git: {error}")))
    };
    let created = run(isolated()
        .args(["init", "--quiet", "--bare", "--template="])
        .arg(format!("--object-format={}", format.trim()))
        .arg(dir.path()))?;
    if !created.status.success() {
        return Err(Stop::Retry(format!(
            "git init failed: {}",
            one_line(&created.stderr)
        )));
    }
    let mut git_dir = OsString::from("--git-dir=");
    git_dir.push(dir.path());
    let output = run(isolated()
        .env("GIT_OBJECT_DIRECTORY", objects.trim_end())
        .arg(git_dir)
        .args(["-c", "core.attributesFile=/dev/null"])
        .args(["merge-tree", "--write-tree", "-z"])
        .args(["--name-only", "--no-messages"])
        // With rename detection, an edit of a forgotten item can land in another item.
        .arg("-Xno-renames")
        .args([&sides.this, &sides.other]))?;
    let mut parts = output.stdout.splitn(2, |byte| *byte == 0);
    let tree = save::text(parts.next().unwrap_or_default());
    // Git also exits 1 when it cannot read a commit, and then prints no tree.
    let is_tree =
        tree.len() == sides.this.len() && tree.bytes().all(|byte| byte.is_ascii_hexdigit());
    match output.status.code() {
        Some(0) if is_tree => Ok((tree, BTreeSet::new())),
        Some(1) if is_tree => {
            let files: BTreeSet<PathBuf> = paths_of(parts.next().unwrap_or_default()).collect();
            Ok((tree, files))
        }
        _ => Err(Stop::Retry(format!(
            "the merge failed: {}",
            one_line(&output.stderr)
        ))),
    }
}

/// Checks `files` of a commit or a tree as a save checks its files.
fn checked(store: &Path, tree: &str, files: BTreeSet<PathBuf>) -> Result<Checked, Stop> {
    let whole = files.contains(Path::new(STORE_FILE));
    let files: Vec<PathBuf> = files.into_iter().collect();
    let snapshot = Snapshot::of_tree(store, tree)?;
    match save::check_files(store, snapshot.tree(), &files, whole) {
        Ok(checked) => Ok(checked),
        // These come from the joined files, and the others from the machine.
        Err(error @ (Error::Check(_) | Error::Rumdl(_))) => Err(Stop::Unsettled(format!(
            "the joined files cannot be checked: {error}"
        ))),
        Err(error) => Err(error.into()),
    }
}

/// Checks the joined files as a save checks its files, and the proposals and answers in them.
fn check_merged(
    store: &Path,
    sides: &Sides,
    settled: &Settled,
    found: &mut Checked,
) -> Result<(), Stop> {
    let tree = settled.tree.as_str();
    let mut files = changed(store, &sides.this, tree)?;
    files.extend(changed(store, &sides.other, tree)?);
    files.extend(held(store, &sides.other, &sides.this)?);
    *found = checked(store, tree, files)?;
    found.answers = marks::unsettled(store, sides, tree, &settled.answered)?;
    if found.refuses() {
        return Err(Stop::Unsettled(
            "the joined files need the changes that the lines above name".to_owned(),
        ));
    }
    Ok(())
}

/// The files in which the join undid what a machine did, and in which nobody chose a version.
fn doubtful(
    store: &Path,
    sides: &Sides,
    settled: &Settled,
    found: &Checked,
) -> Result<BTreeSet<PathBuf>, Error> {
    let mut files = changed(store, &sides.ancestor, &sides.this)?;
    files.extend(changed(store, &sides.ancestor, &sides.other)?);
    files.retain(|file| {
        !settled.answered.whole.contains(file)
            && found
                .answers
                .iter()
                .any(|message| marks::is_about(message, file))
    });
    Ok(files)
}

/// Looks for secrets and hidden characters in the files that another machine changed, puts what
/// it finds into `found`, and says so. The store already holds the files.
pub(crate) fn look_at_pulled(store: &Path, from: &str, to: &str, found: &mut Checked) -> String {
    let report = changed(store, from, to).and_then(|files| {
        let files: Vec<PathBuf> = files.into_iter().collect();
        let snapshot = Snapshot::of_tree(store, to)?;
        check::run(snapshot.tree(), Some(&files))
            .map_err(|error| save::check_failed(store, snapshot.tree(), &error))
    });
    match report {
        Ok(report) => {
            found.findings = report.findings;
            found
                .findings
                .retain(|finding| matches!(finding.rule, Rule::Secret | Rule::HiddenCharacters));
            if found.findings.is_empty() {
                String::new()
            } else {
                "the check finds what the lines above name in the pulled files".to_owned()
            }
        }
        Err(error) => format!("the check did not run on the pulled files: {error}"),
    }
}

/// The files that the store folder holds in another version than `commit`. An ignored file counts,
/// and so does an edit that a flag in the index hides from `git status`.
pub(crate) fn unlike(
    store: &Path,
    files: &BTreeSet<PathBuf>,
    commit: &str,
) -> Result<BTreeSet<PathBuf>, Error> {
    let dir = TempDir::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
    let index = dir.path().join("index");
    git_ok_with_index(store, &index, ["read-tree", commit])?;
    // Git refuses to read a folder as a file, so a folder counts as a missing file.
    let (folders, others): (Vec<&PathBuf>, Vec<&PathBuf>) =
        files.iter().partition(|file| store.join(file).is_dir());
    for (option, files) in [("--force-remove", folders), ("--remove", others)] {
        let output = with_input(
            git_command(store)
                .env("GIT_INDEX_FILE", &index)
                // Without --info-only, git would store the text of every unsaved edit.
                .args(["update-index", "--info-only", "--add", option])
                .args(["-z", "--stdin"]),
            &listed(files),
        )?;
        succeed("git update-index", &output)?;
    }
    staged(store, files, commit, Some(&index))
}

/// The files that an index holds in another version than `commit`: `index`, or the one of the store.
fn staged(
    store: &Path,
    files: &BTreeSet<PathBuf>,
    commit: &str,
    index: Option<&Path>,
) -> Result<BTreeSet<PathBuf>, Error> {
    let mut command = git_command(store);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    let output = command
        .args(["diff-index", "--cached", "--name-only", "--no-renames"])
        .args(["-z", commit, "--"])
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    succeed("git diff-index", &output)?;
    Ok(paths_of(&output.stdout)
        .filter(|path| files.contains(path))
        .collect())
}

pub(crate) fn succeed(command: &str, output: &std::process::Output) -> Result<(), Error> {
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Git(format!(
            "{command} failed: {}",
            one_line(&output.stderr)
        )))
    }
}

/// The files that hold something which the last commit does not, in the folder or in the index.
fn edited(store: &Path, files: &BTreeSet<PathBuf>) -> Result<BTreeSet<PathBuf>, Error> {
    let mut edited = unlike(store, files, "HEAD")?;
    edited.extend(staged(store, files, "HEAD", None)?);
    Ok(edited)
}

/// Stops when one of `incoming`, the files that the remote changed, holds an edit that no save took.
fn refuse_clashes(store: &Path, incoming: &BTreeSet<PathBuf>) -> Result<(), Stop> {
    let mut edits = edited(store, incoming)?;
    let ignored = save::ignored(store, &edits)?;
    edits.retain(|file| !ignored.contains(file));
    let mut reasons = Vec::new();
    if !edits.is_empty() {
        let (holds, them) = if edits.len() == 1 {
            ("holds", "it")
        } else {
            ("hold", "them")
        };
        reasons.push(format!(
            "the remote changed {}, which {holds} edits that no save took; save {them} first",
            names(&edits)
        ));
    }
    if !ignored.is_empty() {
        reasons.push(format!(
            "the remote added {}, where this machine holds a file that git ignores; move it out of the store first",
            names(&ignored)
        ));
    }
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(Stop::Retry(reasons.join("; ")))
    }
}

/// Brings the store folder and its branch from `this` to `target`, which descends from it.
pub(crate) fn move_to(
    store: &Path,
    begun: &Begun,
    on: &str,
    this: &str,
    target: &str,
) -> Result<(), Stop> {
    let git_dir = &begun.git_dir;
    refuse_clashes(store, &changed(store, this, target)?)?;
    if branch(store)? != on || commit_id(store, "HEAD")? != this {
        return Err(Stop::Retry(
            "another git command changed the branch meanwhile".to_owned(),
        ));
    }
    // The undo deletes this file, so one of another command must stop the move before it starts.
    free_index(git_dir).map_err(Stop::Retry)?;
    let note = git_dir.join(MOVE);
    let draft = git_dir.join(format!("{MOVE}.tmp"));
    // The rename makes sure that a crash leaves no half-written note.
    fs::write(&draft, format!("{this}\n{target}\n"))
        .and_then(|()| fs::rename(&draft, &note))
        .map_err(|error| Error::Io(note.clone(), error))?;
    let name = on.strip_prefix("refs/heads/").unwrap_or(on);
    let output = git_with_lock(store)
        // The strategies `ours` and `subtree` make git ignore --ff-only, and `ours` drops the changes
        // of the other machine. Two settings can choose one: this one, which adds to `-s`, and
        // `pull.twohead`, which `-s` replaces. With `-c`, git would split the name of a branch at an
        // `=`.
        .arg(format!(
            "--config-env=branch.{name}.mergeOptions=KUMA_NO_OPTIONS"
        ))
        .env("KUMA_NO_OPTIONS", "")
        .args(["merge", "--quiet", "--ff-only", "-s", "ort"])
        // Without this one, git overwrites an ignored file without a word. The others undo
        // settings of the owner that stop the move or leave the branch behind.
        .arg("--no-overwrite-ignore")
        .args(["--no-verify-signatures", "--no-squash", "--no-autostash"])
        .arg(target)
        .stdin(begun.lock.share()?)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if commit_id(store, "HEAD")? == target {
        fs::remove_file(&note).map_err(|error| Error::Io(note, error))?;
        return Ok(());
    }
    let mut message = format!("the move failed: {}", one_line(&output.stderr));
    if let Err(error) = undo(store, git_dir, &begun.lock) {
        message = format!("{message}; {error}");
    }
    Err(Stop::Retry(message))
}

/// Refuses while a lock of git itself exists, which a killed git command leaves too.
pub(crate) fn free_index(git_dir: &Path) -> Result<(), String> {
    for name in ["index.lock", "HEAD.lock", "ORIG_HEAD.lock"] {
        let lock = git_dir.join(name);
        if lock.exists() {
            return Err(format!(
                "another git command is running in the store; when none is, delete {}",
                lock.display()
            ));
        }
    }
    Ok(())
}

/// Undoes a move that stopped halfway, and returns the files that it set aside, as paths from the
/// store root. Without such a move it does nothing.
pub(crate) fn undo(store: &Path, git_dir: &Path, lock: &Lock) -> Result<Vec<PathBuf>, Error> {
    let note = git_dir.join(MOVE);
    let text = match fs::read_to_string(&note) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::Io(note, error)),
    };
    let aside = put_back(store, git_dir, lock, &text).map_err(|error| {
        Error::Git(format!(
            "cannot undo the pull that stopped halfway, which {} names: {error}",
            note.display()
        ))
    })?;
    fs::remove_file(&note).map_err(|error| Error::Io(note, error))?;
    Ok(aside)
}

/// Puts every file that the move named in `note` touched back to the version of the branch.
fn put_back(store: &Path, git_dir: &Path, lock: &Lock, note: &str) -> Result<Vec<PathBuf>, Error> {
    let [this, target] = note.lines().collect::<Vec<_>>()[..] else {
        return Err(Error::Git("the file does not hold two commits".to_owned()));
    };
    // A move that reached its end leaves the target on the branch itself, also below later commits.
    let own = git_ok(
        store,
        ["rev-list", "--first-parent", &format!("{this}..HEAD")],
    )?;
    let done = own.lines().any(|commit| commit == target);
    if !done {
        let held = git(store, ["merge-base", "--is-ancestor", target, "HEAD"])?;
        if held.status.success() {
            return Err(Error::Git(format!(
                "a merge that is not kuma's joined {target} to the branch and can lack changes of the other machine; compare the two, then delete the file"
            )));
        }
        if held.status.code() != Some(1) {
            succeed("git merge-base", &held)?;
        }
    }
    // The move can have left it. Kuma and its git commands that move the store hold the lock.
    remove(&git_dir.join("index.lock"))?;
    if done {
        return Ok(Vec::new());
    }
    let touched = changed(store, this, target)?;
    // The move deletes files too, and git deletes a file before it writes the other version, so
    // nothing on disk tells such a file from one that somebody deleted.
    let missing = touched
        .iter()
        .filter(|file| fs::symlink_metadata(store.join(file)).is_err());
    note_missing(git_dir, missing.cloned().collect())?;
    let files = edited(store, &touched)?;
    if files.is_empty() {
        return Ok(Vec::new());
    }
    // A file with neither version is half-written, or somebody edited it after the crash. The copy
    // comes first, so that a crash in the undo loses nothing.
    let neither: Vec<PathBuf> = unlike(store, &files, target)?
        .intersection(&unlike(store, &files, "HEAD")?)
        .filter(|file| fs::symlink_metadata(store.join(file)).is_ok_and(|meta| !meta.is_dir()))
        .cloned()
        .collect();
    for file in &neither {
        set_aside(store, git_dir, file)?;
    }

    // Each entry is `<mode> <type> <object>`, a tab and the name, which git also reads.
    let tree = git_bytes(store, ["ls-tree", "-r", "-z", "HEAD"])?;
    let mut entries = Vec::new();
    let mut kept = BTreeSet::new();
    for entry in tree.split(|byte| *byte == 0) {
        let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let path = path_of(&entry[tab + 1..]);
        if files.contains(&path) {
            entries.extend_from_slice(entry);
            entries.push(0);
            kept.insert(path);
        }
    }
    let gone: BTreeSet<PathBuf> = files.difference(&kept).cloned().collect();
    for file in &gone {
        let full = store.join(file);
        if !full.is_dir() {
            remove(&full)?;
        }
        // A folder that holds something else stays.
        for folder in file.ancestors().skip(1) {
            if folder.as_os_str().is_empty() || fs::remove_dir(store.join(folder)).is_err() {
                break;
            }
        }
    }
    // Git would delete a folder in the place of a file with all that it holds.
    if let Some(folder) = kept.iter().find(|file| store.join(file).is_dir()) {
        return Err(Error::Git(format!(
            "{} is a folder where the last commit holds a file; move it out of the store",
            folder.display()
        )));
    }
    let run = |arguments: &[&str], input: &[u8]| {
        // These commands print nothing, and their stdin is taken.
        let output = feed(
            git_with_lock(store).args(arguments).stdout(lock.share()?),
            input,
        )?;
        succeed(&format!("git {}", arguments[0]), &output)
    };
    run(
        &["update-index", "--force-remove", "-z", "--stdin"],
        &listed(&gone),
    )?;
    run(
        &["update-index", "--add", "--replace", "-z", "--index-info"],
        &entries,
    )?;
    run(
        &["checkout-index", "--force", "--index", "-z", "--stdin"],
        &listed(&kept),
    )?;
    Ok(neither)
}

/// Copies a file of the store to the folder for files set aside, under a name that is free there,
/// unless an equal copy is there.
fn set_aside(store: &Path, git_dir: &Path, file: &Path) -> Result<(), Error> {
    let from = store.join(file);
    let wanted = git_dir.join(ASIDE).join(file);
    let io_error = |error| Error::Io(from.clone(), error);
    if let Some(folder) = wanted.parent() {
        fs::create_dir_all(folder).map_err(io_error)?;
    }
    let is_file = |path: &Path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file());
    let text = if is_file(&from) {
        Some(fs::read(&from).map_err(io_error)?)
    } else {
        None
    };
    let mut to = wanted.clone();
    let mut number = 2;
    while fs::symlink_metadata(&to).is_ok() {
        // An undo that cannot finish runs again in the next command.
        if text.is_some() && is_file(&to) && fs::read(&to).ok() == text {
            return Ok(());
        }
        let mut name = wanted.file_stem().unwrap_or_default().to_owned();
        name.push(format!("-{number}"));
        if let Some(extension) = wanted.extension() {
            name.push(".");
            name.push(extension);
        }
        to.set_file_name(name);
        number += 1;
    }
    if text.is_none() {
        // A copy of a symlink would hold the file that it points to.
        return fs::rename(&from, &to).map_err(io_error);
    }
    // The rename makes sure that a full disk leaves no half-written copy under the name.
    let draft = git_dir.join(format!("{ASIDE}.tmp"));
    remove(&draft)?;
    let copied = fs::copy(&from, &draft).and_then(|_| fs::rename(&draft, &to));
    if copied.is_err() {
        remove(&draft)?;
    }
    copied.map_err(io_error)
}

/// Adds files to the list of [`take_missing`]. The undo does so before it changes a file, because
/// afterward nothing shows that the file was missing.
fn note_missing(git_dir: &Path, mut files: BTreeSet<PathBuf>) -> Result<(), Error> {
    if files.is_empty() {
        return Ok(());
    }
    files.extend(missing(git_dir)?);
    let list = git_dir.join(MISSING);
    let draft = git_dir.join(format!("{MISSING}.tmp"));
    fs::create_dir_all(git_dir.join("kuma"))
        .and_then(|()| fs::write(&draft, listed(&files)))
        .and_then(|()| fs::rename(&draft, &list))
        .map_err(|error| Error::Io(list, error))
}

/// The files that an undo found missing and that [`take_missing`] did not return yet.
pub(crate) fn missing(git_dir: &Path) -> Result<BTreeSet<PathBuf>, Error> {
    let list = git_dir.join(MISSING);
    match fs::read(&list) {
        Ok(names) => Ok(paths_of(&names).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(Error::Io(list, error)),
    }
}

/// The files of a stopped move that were missing when it was undone, as paths from the store root.
/// Somebody deleted them, or the move did. Each is returned once, for the caller to name.
pub fn take_missing(store: &Path) -> Result<BTreeSet<PathBuf>, Error> {
    let git_dir = save::git_dir(store)?;
    // An undo that did not finish runs again, and still needs the list.
    if git_dir.join(MOVE).exists() {
        return Ok(BTreeSet::new());
    }
    let files = missing(&git_dir)?;
    remove(&git_dir.join(MISSING))?;
    Ok(files)
}

/// Deletes a file, if it exists.
fn remove(file: &Path) -> Result<(), Error> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(Error::Io(file.to_path_buf(), error))
        }
        _ => Ok(()),
    }
}

/// The files that undone moves set aside and nobody removed, as full paths.
pub fn aside(store: &Path) -> Result<Vec<PathBuf>, Error> {
    let folder = save::git_dir(store)?.join(ASIDE);
    let files = store::walk(&folder, true).map_err(|error| Error::Io(folder.clone(), error))?;
    Ok(files.iter().map(|file| folder.join(file)).collect())
}

/// What a pull without an upstream reports: nothing to push when the store has no remote, else a
/// failure, because the commits would never reach the remote.
pub(crate) fn no_upstream(store: &Path) -> Sync {
    let remotes = git_ok(store, ["remote"]).unwrap_or_default();
    let Some(remote) = remotes.lines().next() else {
        return Sync::NoRemote;
    };
    let branch = git_ok(store, ["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map_or_else(|_| String::new(), |name| name.trim().to_owned());
    Sync::Failed(format!(
        "the branch {branch} has no upstream; run git -C \"{}\" push --set-upstream {remote} {branch} once",
        store.display()
    ))
}

pub(crate) fn has_upstream(store: &Path) -> bool {
    git(
        store,
        [
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .is_ok_and(|output| output.status.success())
}
