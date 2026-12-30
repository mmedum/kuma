//! The folder of a store: the lock that one command holds, the move to other commits, and the undo of a
//! move that stopped.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use crate::store::copy;
use crate::store::files::walk;
use crate::store::git::{
    self, Error, branch, changed, commit_id, feed, git, git_bytes, git_command, git_dir, git_ok,
    git_ok_with_index, git_with_lock, listed, names, one_line, path_of, paths_of, succeed,
    with_input,
};
use crate::store::lock::{IndexLock, LOCK_WAIT, Lock};

/// The file in the git folder with the problem that the last look at the remote met, if any.
pub(crate) const LAST_LOOK: &str = "kuma/last-look";

/// What every command that commits or pulls holds while it works.
pub(crate) struct Begun {
    pub(crate) git_dir: PathBuf,
    /// The files that the undo of a stopped pull set aside, as paths from the store root.
    pub(crate) aside: BTreeSet<PathBuf>,
    /// The files that were missing before that undo.
    pub(crate) missing: BTreeSet<PathBuf>,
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
    let aside = undo(store, &git_dir, &lock)?.into_iter().collect();
    let missing = missing(&git_dir)?;
    Ok(Begun {
        git_dir,
        aside,
        missing,
        lock,
    })
}

/// The file in the git folder that names the move of the store folder that runs: the commit
/// before it and the commit after it.
pub(crate) const MOVE: &str = "kuma-move";

/// The folder in the git folder for the files that an undone move found with unknown text.
pub(crate) const ASIDE: &str = "kuma/aside";

/// The file in the git folder that lists what [`take_missing`] returns, each path with a zero byte
/// behind it.
pub(crate) const MISSING: &str = "kuma/missing";

/// Why a pull stopped.
pub(crate) struct Stop(pub(crate) String);

impl From<Error> for Stop {
    fn from(error: Error) -> Stop {
        Stop(error.to_string())
    }
}

/// The last commit that both sides share.
pub(crate) fn ancestor(store: &Path, this: &str, other: &str) -> Result<String, Stop> {
    let output = git(store, ["merge-base", "--all", this, other])?;
    // Exit 1 means that the two share none.
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(Stop(format!(
            "git merge-base failed: {}",
            one_line(&output.stderr)
        )));
    }
    let shared = git::text(&output.stdout);
    match shared.lines().collect::<Vec<_>>()[..] {
        [ancestor] => Ok(ancestor.to_owned()),
        // The checks of a merge compare both sides with one ancestor.
        _ => Err(Stop(
            "the store and its remote do not share exactly one last commit, so they must be joined by hand with git".to_owned(),
        )),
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
pub(crate) fn staged(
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

/// The files that hold something which the last commit does not, in the folder or in the index.
pub(crate) fn edited(store: &Path, files: &BTreeSet<PathBuf>) -> Result<BTreeSet<PathBuf>, Error> {
    let mut edited = unlike(store, files, "HEAD")?;
    edited.extend(staged(store, files, "HEAD", None)?);
    Ok(edited)
}

/// Stops when one of `incoming`, the files that the remote changed, holds an edit that no save took.
pub(crate) fn refuse_clashes(store: &Path, incoming: &BTreeSet<PathBuf>) -> Result<(), Stop> {
    let mut edits = edited(store, incoming)?;
    let ignored = git::ignored(store, &edits)?;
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
        Err(Stop(reasons.join("; ")))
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
    let incoming = changed(store, this, target)?;
    refuse_clashes(store, &incoming)?;
    if branch(store)? != on || commit_id(store, "HEAD")? != this {
        return Err(Stop(
            "another git command changed the branch meanwhile".to_owned(),
        ));
    }
    // The undo deletes this file, so one of another command must stop the move before it starts.
    free_index(git_dir).map_err(Stop)?;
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
        if incoming.contains(Path::new("erased.md")) {
            // The move is done, and the next page of `kuma view` tries again.
            let _ = copy::delete(git_dir);
        }
        return Ok(());
    }
    let mut message = format!("the move failed: {}", one_line(&output.stderr));
    if let Err(error) = undo(store, git_dir, &begun.lock) {
        message = format!("{message}; {error}");
    }
    Err(Stop(message))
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
pub(crate) fn put_back(
    store: &Path,
    git_dir: &Path,
    lock: &Lock,
    note: &str,
) -> Result<Vec<PathBuf>, Error> {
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
pub(crate) fn set_aside(store: &Path, git_dir: &Path, file: &Path) -> Result<(), Error> {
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
pub(crate) fn note_missing(git_dir: &Path, mut files: BTreeSet<PathBuf>) -> Result<(), Error> {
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
pub(crate) fn take_missing(store: &Path) -> Result<BTreeSet<PathBuf>, Error> {
    let git_dir = git_dir(store)?;
    // An undo that did not finish runs again, and still needs the list.
    if git_dir.join(MOVE).exists() {
        return Ok(BTreeSet::new());
    }
    let files = missing(&git_dir)?;
    remove(&git_dir.join(MISSING))?;
    Ok(files)
}

/// Deletes a file, if it exists.
pub(crate) fn remove(file: &Path) -> Result<(), Error> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(Error::Io(file.to_path_buf(), error))
        }
        _ => Ok(()),
    }
}

/// The files that undone moves set aside and nobody removed, as full paths.
pub(crate) fn aside(store: &Path) -> Result<Vec<PathBuf>, Error> {
    let folder = git_dir(store)?.join(ASIDE);
    let files = match walk(&folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        files => files.map_err(|error| Error::Io(folder.clone(), error))?,
    };
    Ok(files.iter().map(|file| folder.join(file)).collect())
}
