//! The pull and the push of a store: a join in memory, the push of its result, and the move of the
//! store folder to it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::check;
use crate::check::change::{self, Checked};
use crate::page::files::{self, STORE_FILE};
use crate::page::finding::{Finding, Rule, Severity};
use crate::store::commit;
use crate::store::folder::{Begun, Stop, ancestor, move_to, refuse_clashes};
use crate::store::git::{
    self, Error, Sides, branch, changed, commit_id, git, git_ok, has_upstream, upstream,
};
use crate::store::snapshot::Snapshot;
use crate::store::unattended::over_network;
use crate::sync::join::{self, File, Files, Joined};
use crate::sync::lines::Notes;

/// The message of the commit that joins two sides.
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
}

/// A pull with its push.
#[derive(Debug)]
pub(crate) struct Pull {
    /// How it ended.
    pub sync: Sync,
    /// What the checks found in the files of another machine or in the joined files.
    pub found: Checked,
    /// What Claude has to settle after a join.
    pub notes: Notes,
    /// The other pages that both sides changed.
    pub both: BTreeSet<PathBuf>,
}

impl From<Sync> for Pull {
    fn from(sync: Sync) -> Pull {
        Pull {
            sync,
            found: Checked::default(),
            notes: Notes::new(),
            both: BTreeSet::new(),
        }
    }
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
    if !has_upstream(store) {
        return no_upstream(store).into();
    }
    let mut pull = Pull::from(Sync::UpToDate);
    pull.sync = match publish(store, begun, &mut pull) {
        Ok(sync) => sync,
        Err(Stop(message)) => {
            let waiting = git_ok(store, ["rev-list", "--count", "@{upstream}..HEAD"]);
            if waiting.is_ok_and(|count| count.trim() == "0") {
                Sync::Behind(message)
            } else {
                Sync::Failed(message)
            }
        }
    };
    pull
}

/// Fetches, joins both sides when each has new commits, pushes, and moves the store folder.
fn publish(store: &Path, begun: &Begun, pull: &mut Pull) -> Result<Sync, Stop> {
    over_network(store, "fetch", &["--quiet"])
        .map_err(|error| Stop(format!("the pull failed: {error}")))?;
    let branch = branch(store)?;
    let this = commit_id(store, "HEAD")?;
    let other = commit_id(store, "@{upstream}")?;
    if this == other {
        return Ok(Sync::UpToDate);
    }
    let ancestor = ancestor(store, &this, &other)?;
    if ancestor == other {
        push(store, &branch, &this)?;
        return Ok(Sync::Pushed);
    }
    let sides = Sides {
        ancestor,
        this,
        other,
    };
    refuse_other_format(store, &sides)?;
    if sides.ancestor == sides.this {
        move_to(store, begun, &branch, &sides.this, &sides.other)?;
        let remark = look_at_pulled(store, &sides.this, &sides.other, &mut pull.found);
        return Ok(Sync::Pulled(remark));
    }
    refuse_clashes(store, &changed(store, &sides.ancestor, &sides.other)?)?;
    let old = files_of(store, &sides.ancestor)?;
    let (mine, theirs) = (
        files_of(store, &sides.this)?,
        files_of(store, &sides.other)?,
    );
    let joined = join::join(&old, &mine, &theirs);
    let tree = write(store, &sides.other, &theirs, &joined)?;
    pull.found = checked(store, &sides, &tree)?;
    if pull.found.findings.iter().any(is_never) {
        return Err(Stop(
            "the joined files hold a secret or hidden characters, as the lines above say; take them out where they were saved, and save there".to_owned(),
        ));
    }
    let parents = ["-p", &sides.this, "-p", &sides.other];
    let commit = git_ok(
        store,
        ["commit-tree", &tree, "-m", MESSAGE]
            .into_iter()
            .chain(parents),
    )?;
    // The push comes first, so that a crash leaves this machine behind its remote and no more.
    push(store, &branch, commit.trim())?;
    pull.notes = joined.notes;
    pull.both = joined.both;
    move_to(store, begun, &branch, &sides.this, commit.trim())?;
    Ok(Sync::Pushed)
}

/// Whether a finding keeps the joined files off the remote.
fn is_never(finding: &Finding) -> bool {
    finding.severity == Severity::Error
        && matches!(finding.rule, Rule::Secret | Rule::HiddenCharacters)
}

/// The files of a commit, as the join reads them.
fn files_of(store: &Path, commit: &str) -> Result<Files, Error> {
    let texts = git::files_at(store, commit, join::is_read)?;
    let mut texts: BTreeMap<PathBuf, Vec<u8>> = texts.into_iter().collect();
    let entries = git::entries(store, commit)?.into_iter();
    let files = entries.map(|(path, entry)| {
        let text = texts.remove(&path);
        let file = File {
            entry: Some(entry),
            text: text.and_then(|bytes| String::from_utf8(bytes).ok()),
        };
        (path, file)
    });
    Ok(files.collect())
}

/// Writes the joined files as a tree and returns its id. It changes neither a branch nor the store
/// folder.
fn write(store: &Path, other: &str, theirs: &Files, joined: &Joined) -> Result<String, Error> {
    let mut entries: Vec<(&PathBuf, Option<String>)> = Vec::new();
    for (path, file) in &joined.files {
        let known = theirs.get(path);
        if known == Some(file)
            || known.is_some_and(|known| known.text.is_some() && known.text == file.text)
        {
            continue;
        }
        let entry = match (&file.entry, &file.text) {
            (Some(entry), _) => entry.clone(),
            (None, text) => {
                let text = text.as_deref().unwrap_or_default();
                commit::add_file(store, text.as_bytes())?
            }
        };
        entries.push((path, Some(entry)));
    }
    let gone = theirs
        .keys()
        .filter(|path| !joined.files.contains_key(*path));
    entries.extend(gone.map(|path| (path, None)));
    commit::write_tree(store, other, &entries)
}

/// Checks each joined file that differs from a side, as a save checks its files.
fn checked(store: &Path, sides: &Sides, tree: &str) -> Result<Checked, Error> {
    let mut files = changed(store, &sides.this, tree)?;
    files.extend(changed(store, &sides.other, tree)?);
    let whole = files.contains(Path::new(STORE_FILE));
    let files: Vec<PathBuf> = files.into_iter().collect();
    let snapshot = Snapshot::of_tree(store, tree)?;
    change::check_files(store, snapshot.tree(), &files, whole)
}

/// Pushes `commit` to the branch that the store pulls from. Git refuses when the remote holds a
/// commit that this one does not.
fn push(store: &Path, branch: &str, commit: &str) -> Result<(), Stop> {
    let (remote, name) = upstream(store, branch)?;
    let target = format!("{commit}:{name}");
    over_network(store, "push", &["--quiet", &remote, &target])
        .map_err(|error| Stop(format!("the push failed: {error}")))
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
    Err(Stop(format!(
        "`store_format` in {STORE_FILE} differs between this machine and the remote{newer}"
    )))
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
    let count = git_ok(store, ["rev-list", "--count", "@{upstream}..HEAD"])?;
    Ok(match count.trim() {
        "0" => None,
        "1" => Some("1 save is not pushed. The next save tries again.".to_owned()),
        count => Some(format!(
            "{count} saves are not pushed. The next save tries again."
        )),
    })
}
