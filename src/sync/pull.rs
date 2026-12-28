//! The pull and the push of a store: a merge in memory, the push of its result, and the move of the
//! store folder to it (D-36).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::check;
use crate::check::answers::Notes;
use crate::check::change::{self, Checked};
use crate::page::files::{self, STORE_FILE};
use crate::page::finding::{Rule, Severity};
use crate::store::folder::{self, Begun, Stop, ancestor, move_to, refuse_clashes};
use crate::store::git::{
    self, Error, Sides, branch, changed, commit_id, git, git_ok, has_upstream, one_line, paths_of,
    upstream,
};
use crate::store::snapshot::Snapshot;
use crate::store::unattended::over_network;
use crate::sync::join::Side;
use crate::sync::marks;
use crate::sync::rename;
use crate::sync::settle::{self, Question, Settled};

/// The message of the commit that joins two machines.
const MESSAGE: &str = "Merge the saves of another machine";

/// What happened between the store and its remote.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Sync {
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
pub(crate) struct Pull {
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

/// Pulls and pushes with `answers` to the questions of an earlier pull, each with its key. With
/// `hold`, joined files that break a rule go into the store folder and are not pushed.
pub(crate) fn settle(store: &Path, answers: &[(Side, String)], hold: bool) -> Result<Pull, Error> {
    let begun = folder::begin(store)?;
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
    over_network(store, "fetch", &["--quiet"])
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
    let mut sides = Sides {
        ancestor,
        this: this.clone(),
        other,
    };
    refuse_other_format(store, &sides)?;
    if sides.ancestor == this {
        move_to(store, begun, &branch, &this, &sides.other)?;
        let remark = look_at_pulled(store, &this, &sides.other, found);
        return Ok(Sync::Pulled(remark));
    }
    refuse_clashes(store, &changed(store, &sides.ancestor, &sides.other)?)?;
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
pub(crate) fn held(store: &Path, other: &str, this: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let mut files = BTreeSet::new();
    // A later merge can bring back a version that a side of an earlier one had.
    for merge in unpushed_merges(store, other, this)? {
        for side in git_ok(store, ["rev-parse", &format!("{merge}^@")])?.lines() {
            files.extend(changed(store, side, this)?);
        }
    }
    Ok(files)
}

/// Pushes `commit` to the branch that the store pulls from. Git refuses when the remote holds a
/// commit that this one does not.
fn push(store: &Path, branch: &str, commit: &str) -> Result<(), Stop> {
    let (remote, name) = upstream(store, branch)?;
    let target = format!("{commit}:{name}");
    over_network(store, "push", &["--quiet", &remote, &target])
        .map_err(|error| Stop::Retry(format!("the push failed: {error}")))
}

/// Stops when another version of the store format is on one side, because one program cannot read
/// both.
pub(crate) fn refuse_other_format(store: &Path, sides: &Sides) -> Result<(), Stop> {
    let format = |commit: &str| -> Result<Option<i64>, Error> {
        let files = git::files_at(store, commit, |path| path == Path::new(STORE_FILE))?;
        let text = files.first().map(|(_, bytes)| git::text(bytes));
        Ok(text.and_then(|text| files::format_of(&text)))
    };
    let (this, other) = (format(&sides.this)?, format(&sides.other)?);
    if this == other {
        return Ok(());
    }
    let newer = if other > this {
        ", which needs a newer kuma here"
    } else {
        ""
    };
    Err(Stop::Retry(format!(
        "`store_format` in {STORE_FILE} differs between this machine and the remote{newer}"
    )))
}

/// Joins the two sides in memory and returns the id of the tree, and the files that git
/// could not join. It writes objects and changes neither a branch nor the store
/// folder.
pub(crate) fn merge(store: &Path, sides: &Sides) -> Result<(String, BTreeSet<PathBuf>), Stop> {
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
        let mut command = git::bare_git();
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
    let tree = git::text(parts.next().unwrap_or_default());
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
    match change::check_files(store, snapshot.tree(), &files, whole) {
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
            .map_err(|error| change::check_failed(store, snapshot.tree(), &error))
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

/// Why commits of the store are not on its remote, as far as the last fetch tells, if any are not.
pub(crate) fn unpushed(store: &Path) -> Result<Option<String>, Error> {
    if !git(store, ["symbolic-ref", "--quiet", "HEAD"])?
        .status
        .success()
    {
        return Ok(Some(
            "The store is on no branch, so nothing can be saved. Tell the owner; it must switch to its branch, such as main.".to_owned(),
        ));
    }
    if !has_upstream(store) {
        return Ok(match no_upstream(store) {
            Sync::Failed(message) => Some(format!("No save is pushed, because {message}.")),
            _ => None,
        });
    }
    if is_held(store)? {
        return Ok(Some(
            "The saves of two machines are joined here and not pushed. Run `kuma sync`, and correct what it names.".to_owned(),
        ));
    }
    let count = git_ok(store, ["rev-list", "--count", "@{upstream}..HEAD"])?;
    Ok(match count.trim() {
        "0" => None,
        "1" => Some("1 save is not pushed. The next save tries again.".to_owned()),
        count => Some(format!(
            "{count} saves are not pushed. The next save tries again."
        )),
    })
}
