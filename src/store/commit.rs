//! Makes a commit and moves the branch and the index of the store to it (D-57).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::store::folder::{self, Begun};
use crate::store::git::{
    Error, git, git_command, git_ok_with_index, git_with_lock, last_commit, listed, one_line,
    succeed, text, with_input,
};
use crate::store::lock::{IndexLock, LOCK_WAIT, checksum};
use crate::store::snapshot::Snapshot;

impl IndexLock {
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
                        folder::free_index(&begun.git_dir).map_err(Error::Git)?;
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
}

/// Makes a commit of `tree` on top of `head`, the commit that the checks compared it with (D-57),
/// and returns its id. Without `head`, it is the first commit of the store. `input` gives the stdin
/// of the git command.
pub(crate) fn make_commit(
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
pub(crate) fn move_with_index(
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
pub(crate) fn move_branch(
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
pub(crate) fn tidy(store: &Path) -> Result<(), Error> {
    let tidies = git(store, ["config", "--type=bool", "maintenance.auto"])?;
    if text(&tidies.stdout).trim() != "false" {
        let _ = git(store, ["gc", "--auto", "--quiet"]);
    }
    Ok(())
}

/// Adds a file to the objects of the store, and returns its mode and its object.
pub(crate) fn add_file(store: &Path, content: &[u8]) -> Result<String, Error> {
    let object = with_input(
        git_command(store).args(["hash-object", "-w", "--stdin"]),
        content,
    )?;
    succeed("git hash-object", &object)?;
    Ok(format!("100644 {}", one_line(&object.stdout)))
}

/// The tree of a commit with the given files in place of its own, each as its mode and its object;
/// `None` deletes one.
pub(crate) fn write_tree(
    store: &Path,
    commit: &str,
    files: &[(&PathBuf, Option<String>)],
) -> Result<String, Error> {
    let mut entries = Vec::new();
    for (path, entry) in files {
        let none = || format!("0 {}", "0".repeat(commit.len()));
        let entry = entry.clone().unwrap_or_else(none);
        entries.extend_from_slice(format!("{entry}\t").as_bytes());
        entries.extend(listed([*path]));
    }
    let dir = tempfile::TempDir::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
    let index = dir.path().join("index");
    git_ok_with_index(store, &index, ["read-tree", commit])?;
    let added = with_input(
        git_command(store).env("GIT_INDEX_FILE", &index).args([
            "update-index",
            "-z",
            "--index-info",
        ]),
        &entries,
    )?;
    succeed("git update-index", &added)?;
    Ok(git_ok_with_index(store, &index, ["write-tree"])?
        .trim()
        .to_owned())
}
