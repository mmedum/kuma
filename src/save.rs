//! `kuma save` and the pre-commit hook of a store: format, check, commit, then pull and push
//! (D-15), with the guard on the never rules (D-32).

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::rc::Rc;
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tempfile::TempDir;

use crate::answers::{self, Edit, Notes, Version};
use crate::check;
use crate::compare;
use crate::finding::{Finding, Rule, Severity};
use crate::kinds::{self, Kind, Kinds};
use crate::linked;
use crate::location::{STORE_FILE, normalize};
use crate::never;
use crate::pull::{self, Pull, Sync};
use crate::secrets;
use crate::store::{self, Place};

/// The variable with which the hook lets a plain `git commit` loosen the never rules (D-32). Anyone can set it, so the guard stops mistakes, not a determined agent.
pub const LOOSEN: &str = "KUMA_SAVE_LOOSEN";

/// The folder in the git folder of a store that holds the hook.
const HOOKS: &str = "kuma/hooks";

/// The file in the git folder of a store that lets one save run at a time.
const LOCK: &str = "kuma-save.lock";

/// How long to wait for another command of `kuma` that holds the lock.
const LOCK_WAIT: Duration = Duration::from_secs(5);

/// The file in the git folder with the problem that the last look at the remote met, if any.
pub(crate) const LAST_LOOK: &str = "kuma/last-look";

/// Why a save or the hook could not run.
#[derive(Debug)]
pub enum Error {
    /// A git command failed or could not start.
    Git(String),
    /// A file could not be read or written.
    Io(PathBuf, io::Error),
    /// A path given to the save names no file of the store.
    BadPath(PathBuf, &'static str),
    /// Another command of kuma holds the lock.
    Locked,
    /// HEAD names no branch, so a commit would belong to none.
    Detached,
    /// Another git command made a commit in the meantime.
    Moved,
    /// `kuma check` could not run.
    Check(String),
    /// The `[never]` table that the change would commit cannot be read.
    Never(String),
    /// rumdl failed on the files or the settings of the store.
    Rumdl(String),
    /// A command that a check needs is missing or cannot scan, or the copy that it reads is out of
    /// reach.
    Tool(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Git(message)
            | Error::Rumdl(message)
            | Error::Check(message)
            | Error::Tool(message) => write!(f, "{message}"),
            Error::Io(path, error) => write!(f, "{}: {error}", path.display()),
            Error::BadPath(path, why) => write!(f, "{} {why}", path.display()),
            Error::Locked => write!(
                f,
                "another kuma command is saving or pulling in this store; run this again when it is done"
            ),
            Error::Detached => write!(
                f,
                "the store is on no branch; switch to its branch, such as main, and save again"
            ),
            Error::Moved => write!(
                f,
                "another git command made a commit during the save, so nothing was committed; run the save again"
            ),
            Error::Never(message) => write!(
                f,
                "cannot read the [never] table that the change would commit: {message}"
            ),
        }
    }
}

impl std::error::Error for Error {}

/// What the checks of a change found.
#[derive(Debug, Default)]
pub struct Checked {
    /// The findings of `kuma check`, warnings included.
    pub findings: Vec<Finding>,
    /// The findings of `rumdl check`, one line each.
    pub markdown: Vec<String>,
    /// How the change loosens the never rules without `--loosen`.
    pub loosened: Vec<String>,
    /// Where the answers that Claude named disagree with the change, or a change answers a
    /// proposal that no answer names.
    pub answers: Vec<String>,
    /// What Claude looks at again, such as where a text says something else than its sources; this
    /// refuses nothing.
    pub compared: Vec<String>,
    /// The pages that were joined line by line, for Claude to read; this refuses nothing.
    pub joined: BTreeSet<PathBuf>,
}

impl Checked {
    /// Whether the change may not be committed.
    pub fn refuses(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.severity == Severity::Error)
            || !self.markdown.is_empty()
            || !self.loosened.is_empty()
            || !self.answers.is_empty()
    }
}

/// What a save did.
#[derive(Debug)]
pub enum Outcome {
    /// None of the files changed.
    Nothing(Pull),
    /// The files and the notes were committed.
    Saved {
        /// The short hash of the commit.
        commit: String,
        /// The files that changed, as paths from the store root; none when the commit holds
        /// only notes.
        files: Vec<PathBuf>,
        /// The checks, with any warnings.
        checked: Checked,
        /// The pull and the push.
        pull: Pull,
    },
    /// A check refused the change, and nothing was committed.
    Refused(Checked),
    /// The save names files that the undo of a stopped pull put back, and nothing was committed.
    PutBack {
        /// The ones whose other text was set aside.
        aside: Vec<PathBuf>,
        /// The ones that were missing.
        missing: Vec<PathBuf>,
    },
}

/// Formats, checks and commits the named files with the notes as trailers, then pulls and pushes.
///
/// `paths` are read from the store root, as in fields; an absolute path inside the store works
/// too. A deleted file is named like any other. Only these files go into the commit, so another
/// session's unsaved edits stay out of it. The answers in `notes` must agree with the change of
/// their items, and a change that answers a proposal must be named (D-24).
pub fn save(
    store: &Path,
    paths: &[PathBuf],
    loosen: bool,
    notes: &Notes,
) -> Result<Outcome, Error> {
    let begun = begin(store)?;
    let root = normalize(store);
    let named: BTreeSet<PathBuf> = paths
        .iter()
        .filter_map(|path| relative(&root, path).ok())
        .collect();
    let of = |files: &BTreeSet<PathBuf>| -> Vec<PathBuf> {
        named.intersection(files).cloned().collect()
    };
    let (aside, mut missing) = (of(&begun.aside), of(&begun.missing));
    if !missing.is_empty() {
        // The list can come from a killed command, and somebody can have changed the file since.
        let changed = pull::unlike(store, &begun.missing, "HEAD")?;
        missing.retain(|file| !changed.contains(file));
    }
    if !aside.is_empty() || !missing.is_empty() {
        return Ok(Outcome::PutBack { aside, missing });
    }
    let files = resolve(store, paths)?;
    // The commit takes a whole index, which would end the merge without the files that wait in it.
    if ["MERGE_HEAD", "CHERRY_PICK_HEAD"]
        .iter()
        .any(|open| begun.git_dir.join(open).exists())
    {
        return Err(Error::Git(
            "a merge or a cherry-pick of a plain git command is open in the store; finish or abort it, and save again".to_owned(),
        ));
    }
    let status = if files.is_empty() {
        String::new()
    } else {
        git_ok(
            store,
            args(
                &["status", "--porcelain", "-z", "--untracked-files=all", "--"],
                &files,
            ),
        )?
    };
    if status.is_empty() && notes.is_empty() {
        return Ok(Outcome::Nothing(pull::catch_up(store, &begun)));
    }
    pull::free_index(&begun.git_dir).map_err(Error::Git)?;
    // Git can skip the changes of a file, and the commit then stores the text of the last one.
    let files = if status.is_empty() { Vec::new() } else { files };
    let markdown = linted(store, &files);
    if !markdown.is_empty() {
        let output = rumdl(store, "fmt", &markdown)?;
        if !output.status.success() {
            return Err(rumdl_failed(store, "fmt", &text(&output.stderr)));
        }
    }
    let head = git_ok(store, ["rev-parse", "HEAD"])?.trim().to_owned();
    let snapshot = Snapshot::of_save(store, &head, &files)?;
    let differing = snapshot.named(store, &head, &files)?;
    if let Some(other) = snapshot
        .differing(store, &head, &[])?
        .difference(&differing)
        .next()
    {
        return Err(Error::BadPath(
            other.clone(),
            "would go too, because a named file takes its place; move that one out of the store, save the deletion alone, and move it back",
        ));
    }
    // The formatting can undo the only change, and git refuses a commit that changes nothing.
    let changed = !differing.is_empty();
    // Another staged version would stop the pull, or go into a later commit.
    let restage = !status.is_empty() && !changed;
    if !changed && notes.is_empty() {
        snapshot.stage(store, &files, &begun.lock, None)?;
        return Ok(Outcome::Nothing(pull::catch_up(store, &begun)));
    }
    let mut checked = check_tree(store, snapshot.tree(), &files, loosen)?;
    check_notes(snapshot.tree(), notes)?;
    let edits = edits(store, snapshot.tree(), &files)?;
    checked.answers =
        answers::disagreements(notes, &answers::changes(&edits), answers::forgets(&edits));
    hide_sections(&mut checked);
    if checked.refuses() {
        return refused(store, snapshot.tree(), checked);
    }
    checked.compared = compared(store, &snapshot, &files, &edits);
    let named = files;
    let files: Vec<PathBuf> = differing.into_iter().collect();
    let tree = snapshot.written(store)?;
    let input = || begun.lock.share();
    let message = message(&files, notes);
    let commit = make_commit(store, &tree, Some(&head), &message, &input)?;
    let staged: &[PathBuf] = if restage || changed { &named } else { &[] };
    move_with_index(store, &begun, &snapshot, staged, (&commit, &head), &message)?;
    tidy(store)?;
    let commit = git_ok(store, ["rev-parse", "--short", "HEAD"])?
        .trim()
        .to_owned();
    Ok(Outcome::Saved {
        commit,
        files,
        checked,
        pull: pull::sync(store, &begun),
    })
}

/// The file in the git folder that tells whose `index.lock` is: the commit that the save makes, and
/// the SHA-256 of the index that waits in the lock.
const NOTE: &str = "kuma/index-note";

/// The lock that git takes for the index of the store. While it holds, no other git command can
/// commit or stage. As in git, the next index waits in the lock file and takes its place after the
/// branch moved.
struct IndexLock {
    index: PathBuf,
    lock: PathBuf,
    note: PathBuf,
}

impl IndexLock {
    fn in_folder(git_dir: &Path) -> IndexLock {
        IndexLock {
            index: git_dir.join("index"),
            lock: git_dir.join("index.lock"),
            note: git_dir.join(NOTE),
        }
    }

    /// Prepares the index that holds `files` as the snapshot has them, and takes the lock with it.
    fn take(
        store: &Path,
        begun: &Begun,
        snapshot: &Snapshot,
        files: &[PathBuf],
        commit: &str,
    ) -> Result<IndexLock, Error> {
        let held = IndexLock::in_folder(&begun.git_dir);
        // Git finds the shared part of a split index in the git folder, so the copy is there too.
        let copy = begun.git_dir.join("kuma-index");
        let end = Instant::now() + LOCK_WAIT;
        loop {
            let before = held.prepare(store, begun, snapshot, files, commit, &copy)?;
            // The lock appears with its content, so the next save knows the one that a kill leaves.
            let taken = fs::hard_link(&copy, &held.lock).or_else(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
                // Not every file system knows links.
                fs::File::create_new(&held.lock)?;
                fs::copy(&copy, &held.lock).map(|_| ()).inspect_err(|_| {
                    let _ = fs::remove_file(&held.lock);
                })
            });
            match taken {
                Ok(()) if fs::read(&held.index).ok() == before => {
                    let _ = fs::remove_file(&copy);
                    return Ok(held);
                }
                // Another git command changed the index since the copy.
                Ok(()) => {
                    let _ = fs::remove_file(&held.lock);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    if Instant::now() > end {
                        pull::free_index(&begun.git_dir).map_err(Error::Git)?;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(error) => return Err(Error::Io(held.lock.clone(), error)),
            }
        }
    }

    /// Writes the index into `copy` and the note beside it, and returns the index that it started
    /// from.
    fn prepare(
        &self,
        store: &Path,
        begun: &Begun,
        snapshot: &Snapshot,
        files: &[PathBuf],
        commit: &str,
        copy: &Path,
    ) -> Result<Option<Vec<u8>>, Error> {
        let io_error = |error| Error::Io(copy.to_path_buf(), error);
        for left in [copy, &copy.with_extension("lock")] {
            match fs::remove_file(left) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(io_error(error));
                }
                _ => {}
            }
        }
        // Git looks again at a file that is as new as the index, so the copy is as old. The time
        // comes first: when the index changes in between, the copy only looks older.
        let time = fs::metadata(&self.index).and_then(|meta| meta.modified());
        let before = match fs::read(&self.index) {
            Ok(before) => {
                fs::write(copy, &before).map_err(io_error)?;
                let file = fs::OpenOptions::new().write(true).open(copy);
                time.and_then(|time| file?.set_modified(time))
                    .map_err(io_error)?;
                Some(before)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(Error::Io(self.index.clone(), error)),
        };
        snapshot.stage(store, files, &begun.lock, Some(copy))?;
        let sum = checksum(&fs::read(copy).map_err(io_error)?);
        let note = |error| Error::Io(self.note.clone(), error);
        if let Some(folder) = self.note.parent() {
            fs::create_dir_all(folder).map_err(note)?;
        }
        fs::write(&self.note, format!("{commit}\n{sum}\n")).map_err(note)?;
        Ok(before)
    }

    /// Puts the index that waits in its place, which frees the lock.
    fn put(self) -> Result<(), Error> {
        fs::rename(&self.lock, &self.index).map_err(|error| Error::Io(self.lock.clone(), error))?;
        let _ = fs::remove_file(&self.note);
        Ok(())
    }

    /// Frees the lock and leaves the index as it is.
    fn free(self) {
        let _ = fs::remove_file(&self.lock);
        let _ = fs::remove_file(&self.note);
    }

    /// Ends what a killed save left: its index takes its place when the commit was made, and goes
    /// otherwise. A lock of another program stays.
    fn end_left(store: &Path, git_dir: &Path) -> Result<(), Error> {
        let left = IndexLock::in_folder(git_dir);
        let Ok(note) = fs::read_to_string(&left.note) else {
            return Ok(());
        };
        let Ok(waiting) = fs::read(&left.lock) else {
            let _ = fs::remove_file(&left.note);
            return Ok(());
        };
        match note.lines().collect::<Vec<_>>()[..] {
            [commit, sum] if sum == checksum(&waiting) => {
                let made = git(store, ["merge-base", "--is-ancestor", commit, "HEAD"])?;
                match made.status.code() {
                    Some(0) => left.put()?,
                    Some(1) => left.free(),
                    // Git removed the unused commit meanwhile.
                    _ if git(store, ["cat-file", "-e", commit])?.status.code() == Some(1) => {
                        left.free();
                    }
                    _ => {
                        return Err(Error::Git(format!(
                            "git merge-base failed: {}",
                            one_line(&made.stderr)
                        )));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn checksum(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |sum, byte| format!("{sum}{byte:02x}"))
}

/// Makes a commit of `tree` on top of `head`, the commit that the checks compared it with (D-57),
/// and returns its id. Without `head`, it is the first commit of the store. `input` gives the stdin
/// of the git command.
fn make_commit(
    store: &Path,
    tree: &str,
    head: Option<&str>,
    message: &str,
    input: &dyn Fn() -> Result<Stdio, Error>,
) -> Result<String, Error> {
    let failed =
        |output: &Output| Error::Git(format!("the commit failed: {}", one_line(&output.stderr)));
    let mut arguments = vec!["commit-tree", tree, "-m", message];
    if let Some(head) = head {
        arguments.extend(["-p", head]);
    }
    // Only `git commit` reads this setting by itself.
    let signs = git(store, ["config", "--type=bool", "commit.gpgSign"])?;
    match (signs.status.code(), text(&signs.stdout).trim()) {
        (Some(0), "true") => arguments.push("-S"),
        // Git exits 1 when nobody set it.
        (Some(0 | 1), _) => {}
        _ => return Err(failed(&signs)),
    }
    let commit = git_with_lock(store)
        .args(arguments)
        .stdin(input()?)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if commit.status.success() {
        Ok(text(&commit.stdout).trim().to_owned())
    } else {
        Err(failed(&commit))
    }
}

/// Moves the branch from `head` to `commit`, together with the index when the save names files. A save
/// of notes alone leaves the index as it is.
fn move_with_index(
    store: &Path,
    begun: &Begun,
    snapshot: &Snapshot,
    files: &[PathBuf],
    (commit, head): (&str, &str),
    message: &str,
) -> Result<(), Error> {
    let index = if files.is_empty() {
        None
    } else {
        Some(IndexLock::take(store, begun, snapshot, files, commit)?)
    };
    let input = || begun.lock.share();
    let moved = move_branch(store, commit, Some(head), message, &input);
    match index {
        Some(index) if moved.is_ok() => index.put()?,
        // When git does not say where the branch stands, the next save finds out from the note.
        Some(index) if last_commit(store).is_ok_and(|at| at.as_deref() != Some(commit)) => {
            index.free();
        }
        _ => {}
    }
    moved
}

/// Moves the branch to `commit`, but only when it still stands at `head`.
fn move_branch(
    store: &Path,
    commit: &str,
    head: Option<&str>,
    message: &str,
    input: &dyn Fn() -> Result<Stdio, Error>,
) -> Result<(), Error> {
    let subject = message.lines().next().unwrap_or_default();
    let kind = if head.is_some() {
        "commit"
    } else {
        "commit (initial)"
    };
    let log = format!("{kind}: {subject}");
    // For git, an empty old value says that the branch has no commit.
    let old = head.unwrap_or_default();
    let moved = git_with_lock(store)
        .args(["update-ref", "-m", &log, "HEAD", commit, old])
        .stdin(input()?)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    // The caller changes the index next, and a git command that starts before then reads the old one.
    if moved.status.success() {
        return Ok(());
    }
    let stands = last_commit(store)?;
    // Git can be killed after it moved the branch.
    if stands.as_deref() == Some(commit) {
        Ok(())
    } else if stands.as_deref() == head {
        Err(Error::Git(format!(
            "the commit failed: {}",
            one_line(&moved.stderr)
        )))
    } else {
        Err(Error::Moved)
    }
}

/// Lets git tidy up as `git commit` does. A failure says nothing about the commit.
fn tidy(store: &Path) -> Result<(), Error> {
    let tidies = git(store, ["config", "--type=bool", "maintenance.auto"])?;
    if text(&tidies.stdout).trim() != "false" {
        let _ = git(store, ["gc", "--auto", "--quiet"]);
    }
    Ok(())
}

/// The id of the last commit, or none in a store without a commit.
pub(crate) fn last_commit(store: &Path) -> Result<Option<String>, Error> {
    let head = git(store, ["rev-parse", "--quiet", "--verify", "HEAD"])?;
    match head.status.code() {
        Some(0) => Ok(Some(text(&head.stdout).trim().to_owned())),
        Some(1) => Ok(None),
        _ => Err(Error::Git(format!(
            "git rev-parse failed: {}",
            one_line(&head.stderr)
        ))),
    }
}

/// What a line of rumdl holds that reports a relative link to no file.
const DEAD_LINK: &str = ": [MD057] ";

/// A refused save. When a finding misses a file, the new files that the save does not name are listed,
/// because one of them can be the missing one.
fn refused(store: &Path, tree: &Path, mut checked: Checked) -> Result<Outcome, Error> {
    let misses_file = |finding: &Finding| {
        matches!(
            finding.rule,
            Rule::MissingPath
                | Rule::MissingSource
                | Rule::MissingNoteLink
                | Rule::UnlinkedText
                | Rule::MissingLink
        )
    };
    let is_dead_link = |line: &String| line.contains(DEAD_LINK);
    if !checked.findings.iter().any(misses_file) && !checked.markdown.iter().any(is_dead_link) {
        return Ok(Outcome::Refused(checked));
    }
    let files: Vec<String> = unsaved(store)?
        .iter()
        .filter(|file| !store::is_hidden(file))
        .filter(|file| store.join(file).exists() && !tree.join(file).exists())
        .map(|file| file.display().to_string().replace(char::is_control, " "))
        .collect();
    if !files.is_empty() {
        checked.compared.push(format!(
            "new files that this save does not name: {}; when a line above needs one of them, save it in the same command",
            files.join(", ")
        ));
    }
    Ok(Outcome::Refused(checked))
}

/// What every command that commits or pulls holds while it works.
pub(crate) struct Begun {
    pub(crate) git_dir: PathBuf,
    /// The files that the undo of a stopped pull set aside, as paths from the store root.
    aside: BTreeSet<PathBuf>,
    /// The files that were missing before that undo.
    missing: BTreeSet<PathBuf>,
    pub(crate) lock: Lock,
}

/// Takes the lock of the store and undoes a pull that stopped halfway.
pub(crate) fn begin(store: &Path) -> Result<Begun, Error> {
    let begun = begin_waiting(store)?;
    // This command changes what the last look at the remote found, and the file may not exist.
    let _ = fs::remove_file(begun.git_dir.join(LAST_LOOK));
    Ok(begun)
}

/// The same for the look itself. Both wait for a command that holds the lock, because the start of
/// a session holds it during its fetch.
pub(crate) fn begin_waiting(store: &Path) -> Result<Begun, Error> {
    let git_dir = git_dir(store)?;
    if !git(store, ["symbolic-ref", "--quiet", "HEAD"])?
        .status
        .success()
    {
        return Err(Error::Detached);
    }
    let end = Instant::now() + LOCK_WAIT;
    let lock = loop {
        match Lock::take(&git_dir) {
            Err(Error::Locked) if Instant::now() < end => {
                thread::sleep(Duration::from_millis(20));
            }
            taken => break taken?,
        }
    };
    // The lock of the store was free, so the save that left this one is gone.
    IndexLock::end_left(store, &git_dir)?;
    let aside = pull::undo(store, &git_dir, &lock)?.into_iter().collect();
    let missing = pull::missing(&git_dir)?;
    Ok(Begun {
        git_dir,
        aside,
        missing,
        lock,
    })
}

/// Refuses `--used` and `--missed` for a path that is no item in `tree`, the copy of what the
/// commit stores.
fn check_notes(tree: &Path, notes: &Notes) -> Result<(), Error> {
    let kinds = check::load_kinds(tree).map_err(|error| Error::Check(error.to_string()))?;
    for path in notes.used.iter().chain(&notes.missed) {
        let item = matches!(store::place(path, &kinds), Place::Item(_)) && !store::is_hidden(path);
        if !(item && tree.join(path).is_file()) {
            return Err(Error::BadPath(
                path.clone(),
                "names no item that the store holds after the save",
            ));
        }
    }
    Ok(())
}

/// The checks of the pre-commit hook: what the commit stores, as the index holds it, against
/// Kuma's rules, rumdl and the guard on the never rules.
pub fn pre_commit(store: &Path, loosen: bool) -> Result<Checked, Error> {
    // For a commit of named files, git writes an index of its own and names it here.
    let index = std::env::var_os("GIT_INDEX_FILE").map(PathBuf::from);
    let mut diff = git_command(store);
    if let Some(index) = &index {
        diff.env("GIT_INDEX_FILE", index);
    }
    let staged = diff
        .args(["diff", "--cached", "--name-only", "-z", "--no-renames"])
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if !staged.status.success() {
        return Err(Error::Git(format!(
            "git diff failed: {}",
            one_line(&staged.stderr)
        )));
    }
    let changed: Vec<PathBuf> = staged
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(path_of)
        .collect();
    let snapshot = Snapshot::of_index(store, index.as_deref())?;
    check_tree(store, snapshot.tree(), &changed, loosen)
}

/// Runs `kuma check` and `rumdl check` on the changed files in `tree`, a copy of what the
/// commit would store, and compares its never rules with those of HEAD.
fn check_tree(
    store: &Path,
    tree: &Path,
    changed: &[PathBuf],
    loosen: bool,
) -> Result<Checked, Error> {
    let store_file = tree.join(STORE_FILE);
    let new_never = fs::read_to_string(&store_file).ok();
    let old = git(store, ["show", "HEAD:.kuma.toml"])?;
    let old_never = old
        .status
        .success()
        .then(|| String::from_utf8(old.stdout).ok())
        .flatten();
    let whole = new_never != old_never;
    let mut checked = check_files(store, tree, changed, whole)?;
    checked.loosened = match &new_never {
        Some(new) if !loosen && whole => {
            let new = never::parse(new).map_err(Error::Never)?;
            match old_never.map(|old| never::parse(&old)) {
                Some(Ok(old)) => never::loosened(&old, &new),
                // The rules of the last commit are unknown, so the strictest ones stand in for them.
                _ => never::loosened(&never::Settings::strictest(), &new)
                    .into_iter()
                    .map(|change| {
                        format!("kuma cannot read the rules of the last commit; against the strictest rules, {change}")
                    })
                    .collect(),
            }
        }
        _ => Vec::new(),
    };
    Ok(checked)
}

/// Runs `kuma check` and `rumdl check` on the changed files in `tree`, a copy of what a commit
/// stores. `whole` says that the never rules changed: the change can make them stricter, so
/// `kuma check` reads the whole store.
pub(crate) fn check_files(
    store: &Path,
    tree: &Path,
    changed: &[PathBuf],
    whole: bool,
) -> Result<Checked, Error> {
    // A deleted file stays in the list, because the items of a deleted kind need a check.
    let mut report = check::run_change(tree, changed, whole)
        .map_err(|error| check_failed(store, tree, &error))?;
    let markdown = linted(tree, changed);
    let markdown = if markdown.is_empty() {
        Vec::new()
    } else {
        rumdl_findings(tree, &markdown, &report)?
    };
    // rumdl names the target of the same dead link, so its line stays and ours goes.
    report.findings.retain(|finding| {
        let place = format!("{}:{}:", finding.path.display(), finding.line);
        finding.rule != Rule::MissingLink
            || !markdown
                .iter()
                .any(|line| line.starts_with(&place) && line.contains(DEAD_LINK))
    });
    Ok(Checked {
        findings: report.findings,
        markdown,
        ..Checked::default()
    })
}

/// Leaves the names of the sections out of an answer about a page with a secret, because a heading
/// can hold it.
fn hide_sections(checked: &mut Checked) {
    let holders: Vec<String> = checked
        .findings
        .iter()
        .filter(|finding| finding.rule == Rule::Secret)
        .map(|finding| format!("{}: ", finding.path.display()))
        .collect();
    for line in &mut checked.answers {
        let holds = holders.iter().any(|holder| line.starts_with(holder))
            || !secrets::passwords(line).is_empty();
        if let Some(at) = line.find(answers::LEFT_SECTIONS).filter(|_| holds) {
            line.truncate(at);
        }
    }
}

/// Why `kuma check` could not run on `tree`, a copy of the files of the store.
pub(crate) fn check_failed(store: &Path, tree: &Path, error: &check::Error) -> Error {
    let message = error
        .to_string()
        .replace(&tree.display().to_string(), &store.display().to_string());
    match error {
        check::Error::Never(..) => Error::Check(message),
        _ => Error::Tool(message),
    }
}

/// The change of each markdown file in `tree`, the copy of what the commit stores, as the answers
/// read it. Kind files and hidden files propose nothing.
fn edits(store: &Path, tree: &Path, files: &[PathBuf]) -> Result<Vec<Edit>, Error> {
    let mut kinds = check::load_kinds(tree).map_err(|error| Error::Check(error.to_string()))?;
    // The old version of a file has the kind that the last commit held, and so have the items of a
    // kind that this commit deletes.
    let mut earlier = kinds.clone();
    if files.iter().any(|file| store::is_kind_file(file)) {
        earlier = kinds::load(&files_at(store, "HEAD", store::is_kind_file)?);
        let gone = |kind: &&Rc<Kind>| kinds.by_folder(&kind.folder).is_none();
        let gone: Vec<Rc<Kind>> = earlier.kinds.iter().filter(gone).cloned().collect();
        kinds.kinds.extend(gone);
    }
    let mut edits = Vec::new();
    for file in files.iter().filter(|file| {
        store::is_markdown(file) && !store::is_kind_file(file) && !store::is_hidden(file)
    }) {
        let version =
            |bytes: &[u8], kinds: &Kinds| Version::of_file(file, &text(bytes), Some(kinds));
        let mut spec = OsString::from("HEAD:");
        spec.push(file);
        let old = git(store, [OsStr::new("show"), spec.as_os_str()])?;
        let new = match fs::read(tree.join(file)) {
            Ok(bytes) => Some(version(&bytes, &kinds)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(Error::Io(tree.join(file), error)),
        };
        edits.push(Edit {
            path: file.clone(),
            old: old.status.success().then(|| version(&old.stdout, &earlier)),
            new,
            earlier: Vec::new(),
        });
    }
    let changes = answers::changes(&edits);
    if changes.iter().any(|(_, change)| change.altered > 0) {
        for (edit, (_, change)) in edits.iter_mut().zip(&changes) {
            if change.altered > 0 {
                edit.earlier = earlier_versions(store, &edit.path)?;
            }
        }
    }
    Ok(edits)
}

/// What Claude looks at again after the save: where the changed texts say something else than
/// their sources, the sources that a topic page no longer links to, and the lines beside a new one.
fn compared(store: &Path, snapshot: &Snapshot, files: &[PathBuf], edits: &[Edit]) -> Vec<String> {
    // A secret refuses the save only under these settings, so with others the text can hold one.
    let strictest = never::read(snapshot.tree()).is_ok_and(|settings| {
        settings.secrets == never::Level::Block && settings.allowed.is_empty()
    });
    let before = |file: &Path| last_version(store, file);
    let mut notes = compare::compare(snapshot.tree(), files, before, !strictest);
    if let Ok(kinds) = check::load_kinds(snapshot.tree()) {
        for file in files {
            let is_topic = matches!(store::place(file, &kinds), Place::Item(index)
                if kinds.kinds[index].has_linked_text());
            let texts = (before(file), fs::read(snapshot.tree().join(file)));
            if let (true, (Some(old), Ok(new))) = (is_topic, texts) {
                let left = linked::sources_left(file, &old, &text(&new));
                notes.extend(
                    left.iter()
                        .filter(|source| snapshot.tree().join(source).exists())
                        .map(|source| {
                            format!(
                                "{}: no longer links to {}",
                                file.display(),
                                source.display()
                            )
                        }),
                );
            }
        }
    }
    notes.extend(answers::beside(edits, !strictest));
    notes
}

/// The text of a file in the last commit, if it holds one.
fn last_version(store: &Path, file: &Path) -> Option<String> {
    let mut spec = OsString::from("HEAD:");
    spec.push(file);
    let output = git(store, [OsStr::new("show"), spec.as_os_str()]).ok()?;
    output.status.success().then(|| text(&output.stdout))
}

/// The versions of a file in the history of HEAD, newest first.
fn earlier_versions(store: &Path, file: &Path) -> Result<Vec<Version>, Error> {
    let arguments = ["rev-list", "HEAD", "--"].map(OsStr::new);
    let commits = git_ok(store, arguments.into_iter().chain([file.as_os_str()]))?;
    let objects: Vec<String> = commits
        .lines()
        .map(|commit| format!("{commit}:{}", file.display()))
        .collect();
    let versions = blobs(store, &objects)?.into_iter().flatten();
    Ok(versions.map(|bytes| Version::read(&text(&bytes))).collect())
}

/// A copy of the files that a commit would store, in a temporary folder that is removed when
/// the snapshot is dropped. Checks read it rather than the store, so that edits that the commit
/// leaves out, such as another session's unsaved work, change no result.
pub(crate) struct Snapshot {
    // Held so that the folder lives as long as the snapshot.
    dir: TempDir,
    tree: PathBuf,
}

impl Snapshot {
    /// The files of the commit `head` with the named files as they are on disk.
    fn of_save(store: &Path, head: &str, files: &[PathBuf]) -> Result<Snapshot, Error> {
        let dir = TempDir::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
        let index = dir.path().join("index");
        git_ok_with_index(store, &index, ["read-tree", head])?;
        // Without a path, git add would take every unsaved edit in the store.
        if !files.is_empty() {
            // `resolve` refused what git ignores, and a rule for a whole folder stops a known file
            // too.
            let add = args(&["add", "--all", "--force", "--"], files);
            git_ok_with_index(store, &index, add)?;
        }
        Snapshot::fill(store, dir, Some(&index))
    }

    /// The files of a commit or a tree.
    pub(crate) fn of_tree(store: &Path, tree: &str) -> Result<Snapshot, Error> {
        let dir = TempDir::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
        let index = dir.path().join("index");
        git_ok_with_index(store, &index, ["read-tree", tree])?;
        Snapshot::fill(store, dir, Some(&index))
    }

    /// The files of the index that git uses, which in a hook is the index of the commit.
    fn of_index(store: &Path, index: Option<&Path>) -> Result<Snapshot, Error> {
        let dir = TempDir::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
        Snapshot::fill(store, dir, index)
    }

    fn fill(store: &Path, dir: TempDir, index: Option<&Path>) -> Result<Snapshot, Error> {
        let tree = dir.path().join("tree");
        let mut prefix = tree.into_os_string();
        prefix.push("/");
        let mut prefix_arg = OsString::from("--prefix=");
        prefix_arg.push(&prefix);
        let checkout = [
            OsStr::new("checkout-index"),
            OsStr::new("--all"),
            OsStr::new("--ignore-skip-worktree-bits"),
            prefix_arg.as_os_str(),
        ];
        match index {
            Some(index) => git_ok_with_index(store, index, checkout)?,
            None => git_ok(store, checkout)?,
        };
        let tree = dir.path().join("tree");
        // An index with no files writes no folder, and the checks need one.
        fs::create_dir_all(&tree).map_err(|error| Error::Io(tree.clone(), error))?;
        Snapshot::hidden_as_stored(store, &tree, index)?;
        Ok(Snapshot { dir, tree })
    }

    /// Writes each hidden file with the bytes that git stores, because a git attribute can make
    /// git check out other bytes, in which the never rules find nothing.
    fn hidden_as_stored(store: &Path, tree: &Path, index: Option<&Path>) -> Result<(), Error> {
        let run = |arguments: &[&str]| {
            let mut command = git_command(store);
            if let Some(index) = index {
                command.env("GIT_INDEX_FILE", index);
            }
            let output = command
                .args(arguments)
                .output()
                .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
            if output.status.success() {
                Ok(output.stdout)
            } else {
                Err(Error::Git(format!(
                    "git {} failed: {}",
                    arguments[0],
                    one_line(&output.stderr)
                )))
            }
        };
        // Each entry is `<mode> <object> <stage>`, a tab and the name.
        for entry in run(&["ls-files", "--stage", "-z"])?.split(|byte| *byte == 0) {
            let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else {
                continue;
            };
            let name = path_of(&entry[tab + 1..]);
            let about = text(&entry[..tab]);
            let mut about = about.split(' ');
            // A mode that starts with 100 is a file, not a symlink or a submodule.
            let is_file = about.next().is_some_and(|mode| mode.starts_with("100"));
            if let Some(object) = about.next()
                && is_file
                && store::is_hidden(&name)
            {
                let full = tree.join(&name);
                fs::write(&full, run(&["cat-file", "blob", object])?)
                    .map_err(|error| Error::Io(full, error))?;
            }
        }
        Ok(())
    }

    /// The index of a snapshot of a save.
    fn index(&self) -> PathBuf {
        self.dir.path().join("index")
    }

    /// The id of the tree that a snapshot of a save holds.
    fn written(&self, store: &Path) -> Result<String, Error> {
        let tree = git_ok_with_index(store, &self.index(), ["write-tree"])?;
        Ok(tree.trim().to_owned())
    }

    /// The ones of `files` that a snapshot of a save holds in another version than `commit`, under
    /// the names that git gives them: on macOS, it can write an accent in another form.
    fn named(
        &self,
        store: &Path,
        commit: &str,
        files: &[PathBuf],
    ) -> Result<BTreeSet<PathBuf>, Error> {
        if files.is_empty() {
            return Ok(BTreeSet::new());
        }
        let mut differing = self.differing(store, commit, files)?;
        // Git also gives the files of a folder that a named file replaces.
        differing.retain(|name| {
            !files
                .iter()
                .any(|file| name != file && name.starts_with(file))
        });
        Ok(differing)
    }

    /// The files that a snapshot of a save holds in another version than `commit`: the ones that
    /// `files` names, or all of them without a name.
    fn differing(
        &self,
        store: &Path,
        commit: &str,
        files: &[PathBuf],
    ) -> Result<BTreeSet<PathBuf>, Error> {
        let output = git_command(store)
            .env("GIT_INDEX_FILE", self.index())
            .args(["diff-index", "--cached", "--name-only", "--no-renames"])
            .args(["-z", commit, "--"])
            .args(files)
            .output()
            .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
        pull::succeed("git diff-index", &output)?;
        Ok(pull::paths_of(&output.stdout).collect())
    }

    /// Stages the files as the snapshot holds them, so an edit that came later stays out: in
    /// `index`, or in the index of the store.
    fn stage(
        &self,
        store: &Path,
        files: &[PathBuf],
        lock: &Lock,
        index: Option<&Path>,
    ) -> Result<(), Error> {
        let listed = args(&["ls-files", "--stage", "-z", "--"], files);
        let output = git_command(store)
            .env("GIT_INDEX_FILE", self.index())
            .args(listed)
            .output()
            .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
        pull::succeed("git ls-files", &output)?;
        let held: BTreeSet<PathBuf> = output
            .stdout
            .split(|byte| *byte == 0)
            .filter_map(|entry| entry.splitn(2, |byte| *byte == b'\t').nth(1))
            .map(path_of)
            .collect();
        let gone = files.iter().filter(|file| !held.contains(*file));
        let run = |arguments: &[&str], input: &[u8]| {
            let mut command = git_with_lock(store);
            if let Some(index) = index {
                command.env("GIT_INDEX_FILE", index);
            }
            feed(command.args(arguments).stdout(lock.share()?), input)
        };
        for (arguments, input) in [
            (
                ["update-index", "--force-remove", "-z", "--stdin"].as_slice(),
                &pull::listed(gone),
            ),
            (
                &["update-index", "--add", "--replace", "-z", "--index-info"],
                &output.stdout,
            ),
        ] {
            pull::succeed("git update-index", &run(arguments, input)?)?;
        }
        // Git exits 1 when a file differs from the index, as another unsaved edit does.
        run(&["update-index", "-q", "--refresh"], &[])?;
        Ok(())
    }

    pub(crate) fn tree(&self) -> &Path {
        &self.tree
    }
}

/// The files whose content the last commit lacks, deleted ones included.
pub fn unsaved(store: &Path) -> Result<Vec<PathBuf>, Error> {
    let output = git_command(store)
        // Without these two, `git status` can write to `.git`, also while a save runs.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.fsmonitor=false"])
        .args(["status", "--porcelain", "--untracked-files=all"])
        .args(["--no-renames", "-z", "--", "."])
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if !output.status.success() {
        return Err(Error::Git(format!(
            "git status failed: {}",
            one_line(&output.stderr)
        )));
    }
    // Each entry is two letters, a space and the name.
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter_map(|entry| entry.get(3..))
        .map(path_of)
        .collect())
}

/// Why commits of the store are not on its remote, as far as the last fetch tells, if any are not.
pub fn unpushed(store: &Path) -> Result<Option<String>, Error> {
    if !git(store, ["symbolic-ref", "--quiet", "HEAD"])?
        .status
        .success()
    {
        return Ok(Some(
            "The store is on no branch, so nothing can be saved. Tell the owner; it must switch to its branch, such as main.".to_owned(),
        ));
    }
    if !pull::has_upstream(store) {
        return Ok(match pull::no_upstream(store) {
            Sync::Failed(message) => Some(format!("No save is pushed, because {message}.")),
            _ => None,
        });
    }
    if pull::is_held(store)? {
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

/// The markdown files, the kind files and the store file as the last commit holds them, with
/// their paths from the store root. A symlink and any other hidden file are left out.
pub fn committed(store: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    files_at(store, "HEAD", |path| {
        path == Path::new(STORE_FILE)
            || (!store::is_hidden(path) && (store::is_markdown(path) || store::is_kind_file(path)))
    })
}

/// The files of a commit or a tree that `wanted` takes, with their paths from the store root. A
/// symlink is left out.
pub(crate) fn files_at(
    store: &Path,
    tree: &str,
    wanted: impl Fn(&Path) -> bool,
) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    let mut paths = Vec::new();
    let mut objects = Vec::new();
    // Each entry is `<mode> <type> <object>`, a tab and the name.
    for entry in git_bytes(store, ["ls-tree", "-r", "-z", tree])?.split(|byte| *byte == 0) {
        let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let path = path_of(&entry[tab + 1..]);
        let about = text(&entry[..tab]);
        // A mode that starts with 100 is a file, not a symlink or a submodule.
        if about.starts_with("100")
            && wanted(&path)
            && let Some(object) = about.split(' ').nth(2)
        {
            paths.push(path);
            objects.push(object.to_owned());
        }
    }

    let mut files = Vec::new();
    for (path, bytes) in paths.into_iter().zip(blobs(store, &objects)?) {
        let Some(bytes) = bytes else {
            return Err(Error::Git(format!(
                "git cat-file gave no content for {}",
                path.display()
            )));
        };
        files.push((path, bytes));
    }
    Ok(files)
}

/// The content of each object, named by its id or as `<commit>:<path>`, in the same order; `None`
/// for one that git does not hold.
pub(crate) fn blobs(store: &Path, objects: &[String]) -> Result<Vec<Option<Vec<u8>>>, Error> {
    if objects.is_empty() {
        return Ok(Vec::new());
    }
    let mut names = objects.join("\n");
    names.push('\n');
    let output = with_input(
        git_command(store).args(["cat-file", "--batch"]),
        names.as_bytes(),
    )?;
    if !output.status.success() {
        return Err(Error::Git(format!(
            "git cat-file failed: {}",
            one_line(&output.stderr)
        )));
    }

    // Each object is a line that ends with its size, then its bytes and a line break. For a missing
    // one, the line ends with a word.
    let mut rest = output.stdout.as_slice();
    let mut found = Vec::new();
    for _ in objects {
        let Some(end) = rest.iter().position(|byte| *byte == b'\n') else {
            return Err(Error::Git("git cat-file stopped early".to_owned()));
        };
        let size: Option<usize> = text(&rest[..end])
            .rsplit(' ')
            .next()
            .and_then(|size| size.parse().ok());
        rest = &rest[end + 1..];
        found.push(size.and_then(|size| {
            let bytes = rest.get(..size)?.to_vec();
            rest = rest.get(size + 1..)?;
            Some(bytes)
        }));
    }
    Ok(found)
}

/// Runs a git command with `input` on its stdin.
pub(crate) fn with_input(command: &mut Command, input: &[u8]) -> Result<Output, Error> {
    feed(command.stdout(Stdio::piped()), input)
}

/// Runs a git command with `input` on its stdin, and leaves its stdout as the caller set it.
pub(crate) fn feed(command: &mut Command, input: &[u8]) -> Result<Output, Error> {
    let failed = |error: io::Error| Error::Git(format!("cannot run git: {error}"));
    let mut child = command
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let stdin = child.stdin.take();
    // A thread of its own writes the input, because git stops reading it while its output waits.
    thread::scope(|scope| {
        scope.spawn(move || {
            // When git stops early, its exit code or its output tells it.
            if let Some(mut stdin) = stdin {
                let _ = stdin.write_all(input);
            }
        });
        child.wait_with_output()
    })
    .map_err(failed)
}

/// Writes the hook that runs this kuma on a plain `git commit`, and points the store's git
/// settings at it. The setting lives in the store, so a global `core.hooksPath` does not hide
/// the hook.
pub fn install_hook(store: &Path) -> Result<(), Error> {
    let git_dir = git_dir(store)?;
    let hooks = git_dir.join(HOOKS);
    fs::create_dir_all(&hooks).map_err(|error| Error::Io(hooks.clone(), error))?;
    let exe = std::env::current_exe().map_err(|error| Error::Io(PathBuf::from("kuma"), error))?;
    let exe = exe
        .to_str()
        .ok_or_else(|| Error::BadPath(exe.clone(), "is not UTF-8, so no hook can name it"))?;
    let hook = hooks.join("pre-commit");
    let script = format!(
        "#!/bin/sh\n# Runs the checks of kuma save on a plain git commit; kuma init and kuma use write it.\nexec '{}' hook pre-commit\n",
        exe.replace('\'', r"'\''")
    );
    fs::write(&hook, script).map_err(|error| Error::Io(hook.clone(), error))?;
    make_executable(&hook)?;
    // A relative path keeps working when the store moves; git reads it from the store root.
    let value = match (fs::canonicalize(&git_dir), fs::canonicalize(store)) {
        (Ok(git_dir), Ok(root)) if git_dir == root.join(".git") => {
            PathBuf::from(".git").join(HOOKS)
        }
        _ => hooks,
    };
    git_ok(
        store,
        [
            OsStr::new("config"),
            OsStr::new("core.hooksPath"),
            value.as_os_str(),
        ],
    )?;
    Ok(())
}

/// Whether the store is another working folder of a repository, as `git worktree add` makes one.
pub(crate) fn is_linked_worktree(store: &Path) -> Result<bool, Error> {
    let dirs = git_ok(
        store,
        ["rev-parse", "--absolute-git-dir", "--git-common-dir"],
    )?;
    let mut dirs = dirs
        .lines()
        .map(|dir| fs::canonicalize(store.join(dir)).ok());
    Ok(dirs.next() != dirs.next())
}

/// The file in the git folder of a new store that names the tree of its first commit until that
/// commit exists.
const FIRST: &str = "kuma/first-commit";

/// Installs the hook in a new store and prepares its first commit.
pub fn prepare(store: &Path) -> Result<(), Error> {
    install_hook(store)?;
    // A monitor of the file system would watch a folder that `kuma init` still moves.
    git_ok(store, ["-c", "core.fsmonitor=false", "add", "--all"])?;
    let tree = git_ok(store, ["write-tree"])?;
    let first = git_dir(store)?.join(FIRST);
    fs::write(&first, tree).map_err(|error| Error::Io(first, error))
}

/// Makes the first commit of a prepared store.
pub fn first_commit(store: &Path) -> Result<(), Error> {
    let first = git_dir(store)?.join(FIRST);
    let tree = match fs::read_to_string(&first) {
        Ok(tree) => tree,
        // Another `kuma init` finished the same store.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(Error::Io(first, error)),
    };
    let message = "Create the Kuma store";
    let input = || Ok(Stdio::null());
    if last_commit(store)?.is_none() {
        let commit = make_commit(store, tree.trim(), None, message, &input)?;
        match move_branch(store, &commit, None, message, &input) {
            Err(Error::Moved) => {}
            moved => moved?,
        }
    }
    match fs::remove_file(&first) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::Io(first, error)),
        _ => Ok(()),
    }
}

/// Whether a finished store holds nothing but its first commit.
pub fn is_new(store: &Path) -> bool {
    git_ok(store, ["rev-list", "--count", "HEAD"]).is_ok_and(|count| count.trim() == "1")
        && unsaved(store).is_ok_and(|files| files.is_empty())
}

/// Whether the store waits for its first commit, because a `kuma init` stopped before it.
pub fn is_prepared(store: &Path) -> bool {
    git_dir(store).is_ok_and(|git_dir| git_dir.join(FIRST).exists())
        && matches!(last_commit(store), Ok(None))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|error| Error::Io(path.to_path_buf(), error))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), Error> {
    Ok(())
}

/// The path of a folder without symlinks, in the form that a person types and git reads.
fn real_path(folder: &Path) -> PathBuf {
    let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    // On Windows, `canonicalize` writes `\\?\` before the drive.
    match real.to_str().and_then(|real| real.strip_prefix(r"\\?\")) {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => PathBuf::from(plain),
        _ => real,
    }
}

/// The path given to a save as a path from `root`, the store root.
fn relative(root: &Path, path: &Path) -> Result<PathBuf, Error> {
    let full = normalize(&root.join(path));
    // The store can be named by a symlink, and the file by its real path.
    let real = real_path(root);
    let Ok(relative) = full
        .strip_prefix(root)
        .or_else(|_| full.strip_prefix(&real))
    else {
        return Err(Error::BadPath(path.to_path_buf(), "is outside the store"));
    };
    let relative = store::portable(relative);
    // A line break in a name would write a line of its own into the commit message.
    if relative.to_string_lossy().contains(char::is_control) {
        let shown = relative.to_string_lossy().replace(char::is_control, " ");
        return Err(Error::BadPath(
            PathBuf::from(shown),
            "has a line break or another control character in its name",
        ));
    }
    if relative.as_os_str().is_empty() || relative.iter().any(|name| name == ".git") {
        return Err(Error::BadPath(
            path.to_path_buf(),
            "is not a file of the store",
        ));
    }
    Ok(relative)
}

/// The ones of `files` that git ignores.
pub(crate) fn ignored<'a>(
    store: &Path,
    files: impl IntoIterator<Item = &'a PathBuf>,
) -> Result<BTreeSet<PathBuf>, Error> {
    let mut names = Vec::new();
    for file in files {
        names.extend_from_slice(b"./");
        names.extend_from_slice(&pull::listed([&store::portable(file)]));
    }
    if names.is_empty() {
        return Ok(BTreeSet::new());
    }
    let output = with_input(
        git_command(store)
            // This command refuses the variable. It matches a whole name, and no pattern starts
            // with `./`.
            .env_remove("GIT_LITERAL_PATHSPECS")
            .args(["check-ignore", "-z", "--stdin"]),
        &names,
    )?;
    // Git exits 1 when it ignores none of the files.
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(Error::Git(format!(
            "git check-ignore failed: {}",
            one_line(&output.stderr)
        )));
    }
    let names = output.stdout.split(|byte| *byte == 0);
    Ok(names
        .filter(|name| !name.is_empty())
        .map(|name| path_of(name.strip_prefix(b"./").unwrap_or(name)))
        .collect())
}

/// Turns the paths given to a save into paths from the store root.
fn resolve(store: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, Error> {
    let root = normalize(store);
    let mut files = Vec::new();
    for path in paths {
        let relative = &relative(&root, path)?;
        match fs::symlink_metadata(root.join(relative)) {
            Ok(meta) if meta.is_dir() => {
                return Err(Error::BadPath(path.clone(), "is a folder; name its files"));
            }
            Ok(_) => {
                if !ignored(store, [relative])?.is_empty() {
                    return Err(Error::BadPath(
                        path.clone(),
                        "is ignored by git, so no save can take it",
                    ));
                }
            }
            Err(_) => {
                // A deletion is saved only for a file of the last commit, which the snapshot starts from.
                let known = git_ok(
                    store,
                    args(
                        &["ls-tree", "-z", "HEAD", "--"],
                        std::slice::from_ref(relative),
                    ),
                )?;
                // The entry is `<mode> <type> <object>`, a tab and the name.
                match known.split(' ').nth(1) {
                    None => {
                        return Err(Error::BadPath(
                            path.clone(),
                            "names no file, and the last commit has none",
                        ));
                    }
                    Some("tree") => {
                        return Err(Error::BadPath(
                            path.clone(),
                            "was a folder in the last commit; name its files",
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
        if !files.contains(relative) {
            files.push(relative.clone());
        }
    }
    Ok(files)
}

/// The files that rumdl reads: markdown files that exist, outside `sources/`, which holds raw
/// material byte for byte, and outside hidden folders. A symlink, or a file in a folder that is
/// one, is left out, because `rumdl fmt` would rewrite a file outside the store.
fn linted(store: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|file| {
            file.extension().is_some_and(|ext| ext == "md")
                && !file.starts_with("sources")
                && !store::is_hidden(file)
                && store.join(file).is_file()
                && !file
                    .ancestors()
                    .filter(|part| !part.as_os_str().is_empty())
                    .any(|part| store.join(part).is_symlink())
        })
        .cloned()
        .collect()
}

fn rumdl(store: &Path, command: &str, files: &[PathBuf]) -> Result<Output, Error> {
    Command::new("rumdl")
        .args([
            command,
            "--no-cache",
            "--deny-config-warnings",
            // The store's `.rumdl.toml` can name commands for rumdl to run on code blocks.
            "--no-code-block-tools",
            // `.rumdl.toml` can set another format, in which Kuma reads no finding.
            "--output-format",
            "text",
            "--",
        ])
        .env("NO_COLOR", "1")
        .env_remove("FORCE_COLOR")
        .env_remove("CLICOLOR_FORCE")
        .args(files)
        .current_dir(store)
        .output()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::Tool(
                    "the rumdl command is missing; install rumdl and run the save again".to_owned(),
                )
            } else {
                Error::Tool(format!("cannot run rumdl: {error}"))
            }
        })
}

/// The findings of `rumdl check`; it exits 1 when it finds any. Rumdl quotes the text of a file, so
/// a finding shows only its place and rule when its file holds a secret, or when the finding
/// repeats one of another file.
fn rumdl_findings(
    store: &Path,
    files: &[PathBuf],
    report: &check::Report,
) -> Result<Vec<String>, Error> {
    let output = rumdl(store, "check", files)?;
    let holders: Vec<&Path> = report
        .findings
        .iter()
        .filter(|finding| finding.rule == Rule::Secret)
        .map(|finding| finding.path.as_path())
        .collect();
    let shown = |line: &str| {
        let Some((place, message)) = line.split_once(": [MD") else {
            return line.to_owned();
        };
        let mut parts = place.rsplitn(3, ':');
        let file = Path::new(parts.nth(2).unwrap_or(place));
        // With a `.rumdl.toml` in a folder, rumdl names a file from that folder.
        let holds = |holder: &&Path| {
            *holder == file || (holder.ends_with(file) && !files.iter().any(|named| named == file))
        };
        if holders.iter().any(holds) || report.values.are_in(message) {
            let rule = message.split(']').next().unwrap_or_default();
            format!("{place}: [MD{rule}] {}", never::LEFT_OUT)
        } else {
            line.to_owned()
        }
    };
    let hinted = |line: String| {
        if line.contains(": [MD034] ") {
            format!("{line}; write an address as `<https://…>`, also as the source of a dated line")
        } else {
            line
        }
    };
    match output.status.code() {
        Some(0) => Ok(Vec::new()),
        Some(1) => Ok(text(&output.stdout)
            .lines()
            .filter(|line| line.contains(": [MD"))
            .map(shown)
            .map(hinted)
            .collect()),
        _ => Err(rumdl_failed(
            store,
            "check",
            &format!("{}\n{}", text(&output.stdout), text(&output.stderr)),
        )),
    }
}

/// The failure of a rumdl command, without its message when that repeats a secret.
/// The message can quote any settings file of the store, so the whole store is read.
fn rumdl_failed(store: &Path, command: &str, message: &str) -> Error {
    let message = match check::run(store, None) {
        Ok(report) if report.values.are_in(message) => never::LEFT_OUT.to_owned(),
        Ok(_) => message.trim().to_owned(),
        Err(error) => format!(
            "its message is left out, because the never rules cannot check it for secrets: {error}"
        ),
    };
    Error::Rumdl(format!("rumdl {command} failed: {message}"))
}

/// `Save <path>`, or `Save N files` with the list, then the trailers of the notes; a commit of
/// notes alone is `Save the record`.
fn message(files: &[PathBuf], notes: &Notes) -> String {
    let mut message = match files {
        [] => "Save the record".to_owned(),
        [file] => format!("Save {}", file.display()),
        _ => {
            let mut message = format!("Save {} files\n", files.len());
            for file in files {
                message.push_str("\n- ");
                message.push_str(&file.to_string_lossy());
            }
            message
        }
    };
    let trailers = notes.trailers();
    if !trailers.is_empty() {
        message.push_str("\n\n");
        message.push_str(&trailers.join("\n"));
    }
    message
}

fn args(first: &[&str], files: &[PathBuf]) -> Vec<OsString> {
    first
        .iter()
        .map(OsString::from)
        .chain(files.iter().map(|file| file.as_os_str().to_owned()))
        .collect()
}

/// A git command without any `GIT_` variable.
pub(crate) fn bare_git() -> Command {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_uppercase().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command
}

/// A git command that finds its repository by the folder alone. In a hook of another repository,
/// variables such as `GIT_DIR` name that one.
pub(crate) fn plain_git() -> Command {
    static LOCAL: LazyLock<Vec<String>> = LazyLock::new(|| {
        let output = bare_git().args(["rev-parse", "--local-env-vars"]).output();
        // When this one cannot run, no other git command can.
        output.map_or_else(
            |_| Vec::new(),
            |output| text(&output.stdout).lines().map(str::to_owned).collect(),
        )
    });
    let mut command = Command::new("git");
    for name in LOCAL.iter() {
        // A person sets this one for every repository, such as an identity in a container. The
        // settings of one `git -c` come in GIT_CONFIG_PARAMETERS instead.
        if name != "GIT_CONFIG_COUNT" {
            command.env_remove(name);
        }
    }
    command
}

pub(crate) fn git_command(store: &Path) -> Command {
    let mut command = plain_git();
    // Without a repository of its own, the store would get the one of a folder above.
    if let Some(above) = real_path(store).parent() {
        command.env("GIT_CEILING_DIRECTORIES", above);
    }
    // A save runs without a person at the terminal, so git must fail rather than ask.
    command.arg("-C").arg(store).env("GIT_TERMINAL_PROMPT", "0");
    // Git would read a name such as `:(top)` or `.n*` as a pattern for other files.
    command.env("GIT_LITERAL_PATHSPECS", "1");
    command
}

/// A git command for the caller to share the lock with. A monitor of the file system that the
/// owner set up can live on, and git would hand it the lock.
pub(crate) fn git_with_lock(store: &Path) -> Command {
    let mut command = git_command(store);
    command.args(["-c", "core.fsmonitor=false"]);
    command
}

pub(crate) fn git<I, S>(store: &Path, arguments: I) -> Result<Output, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git_command(store)
        .args(arguments)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))
}

/// Runs git in the store and returns its output; a failure is an error that names the command.
pub(crate) fn git_ok<I, S>(store: &Path, arguments: I) -> Result<String, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git_bytes(store, arguments).map(|output| text(&output))
}

/// The output of `git_ok` as bytes, because a file name may not be UTF-8.
pub(crate) fn git_bytes<I, S>(store: &Path, arguments: I) -> Result<Vec<u8>, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let arguments: Vec<S> = arguments.into_iter().collect();
    let output = git(store, &arguments)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        // Settings such as `-c log.showRoot=true` can stand before the name of the command.
        let mut names = arguments.iter().map(|name| name.as_ref().to_string_lossy());
        let name = names.find(|name| !name.starts_with('-') && !name.contains('='));
        let name = name.unwrap_or_default();
        Err(Error::Git(format!(
            "git {name} failed: {}",
            one_line(&output.stderr)
        )))
    }
}

/// Runs git with `GIT_INDEX_FILE` set, so that it reads and writes that index, not the store's.
pub(crate) fn git_ok_with_index<I, S>(
    store: &Path,
    index: &Path,
    arguments: I,
) -> Result<String, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = git_command(store)
        .env("GIT_INDEX_FILE", index)
        .args(arguments)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if output.status.success() {
        Ok(text(&output.stdout))
    } else {
        Err(Error::Git(format!(
            "git failed: {}",
            one_line(&output.stderr)
        )))
    }
}

pub(crate) fn git_dir(store: &Path) -> Result<PathBuf, Error> {
    // The second line is the way up to the top of the repository, and empty at the top.
    let found = git_ok(store, ["rev-parse", "--absolute-git-dir", "--show-cdup"])?;
    let mut lines = found.lines();
    let git_dir = lines.next().unwrap_or_default();
    if lines.next().is_some_and(|up| !up.is_empty()) {
        return Err(Error::Git(format!(
            "{} has no git repository of its own",
            store.display()
        )));
    }
    Ok(PathBuf::from(git_dir))
}

#[cfg(unix)]
pub(crate) fn path_of(name: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(name))
}

#[cfg(not(unix))]
pub(crate) fn path_of(name: &[u8]) -> PathBuf {
    PathBuf::from(text(name))
}

pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Git's message on one line, for a report of one line.
pub(crate) fn one_line(bytes: &[u8]) -> String {
    text(bytes)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lock that lets one save run at a time. The system releases it when the file closes, also
/// when the process is killed. The file itself stays, because a command that waits to open it would
/// otherwise lock a file that is gone.
pub(crate) struct Lock(fs::File);

impl Lock {
    fn take(git_dir: &Path) -> Result<Lock, Error> {
        let path = git_dir.join(LOCK);
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|error| Error::Io(path.clone(), error))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock(file)),
            Err(fs::TryLockError::WouldBlock) => Err(Error::Locked),
            Err(fs::TryLockError::Error(error)) => Err(Error::Io(path, error)),
        }
    }

    /// The lock as an input or output for a git command that changes the store. A git command
    /// lives on when kuma is killed, and on Unix the lock then lasts until it ends too.
    pub(crate) fn share(&self) -> Result<Stdio, Error> {
        let file = self.0.try_clone();
        file.map(Stdio::from)
            .map_err(|error| Error::Io(PathBuf::from(LOCK), error))
    }
}
