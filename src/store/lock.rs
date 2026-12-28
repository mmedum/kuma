//! The locks of a store: the one of kuma, and the one that git takes for its index.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::store::git::{Error, git, one_line};

/// The file in the git folder of a store that lets one save run at a time.
pub(crate) const LOCK: &str = "kuma-save.lock";

/// How long to wait for another command of `kuma` that holds the lock.
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(5);

/// The lock that lets one save run at a time. The system releases it when the file closes, also
/// when the process is killed. The file itself stays, because a command that waits to open it would
/// otherwise lock a file that is gone.
pub(crate) struct Lock(fs::File);

impl Lock {
    pub(crate) fn take(git_dir: &Path) -> Result<Lock, Error> {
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

/// The file in the git folder that tells whose `index.lock` is: the commit that the save makes, and
/// the SHA-256 of the index that waits in the lock.
pub(crate) const NOTE: &str = "kuma/index-note";

/// The lock that git takes for the index of the store. While it holds, no other git command can
/// commit or stage. As in git, the next index waits in the lock file and takes its place after the
/// branch moved.
pub(crate) struct IndexLock {
    pub(crate) index: PathBuf,
    pub(crate) lock: PathBuf,
    pub(crate) note: PathBuf,
}

impl IndexLock {
    pub(crate) fn in_folder(git_dir: &Path) -> IndexLock {
        IndexLock {
            index: git_dir.join("index"),
            lock: git_dir.join("index.lock"),
            note: git_dir.join(NOTE),
        }
    }

    /// Puts the index that waits in its place, which frees the lock.
    pub(crate) fn put(self) -> Result<(), Error> {
        fs::rename(&self.lock, &self.index).map_err(|error| Error::Io(self.lock.clone(), error))?;
        let _ = fs::remove_file(&self.note);
        Ok(())
    }

    /// Frees the lock and leaves the index as it is.
    pub(crate) fn free(self) {
        let _ = fs::remove_file(&self.lock);
        let _ = fs::remove_file(&self.note);
    }

    /// Ends what a killed save left: its index takes its place when the commit was made, and goes
    /// otherwise. A lock of another program stays.
    pub(crate) fn end_left(store: &Path, git_dir: &Path) -> Result<(), Error> {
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

pub(crate) fn checksum(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |sum, byte| format!("{sum}{byte:02x}"))
}
