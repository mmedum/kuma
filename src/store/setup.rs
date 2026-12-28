//! Prepares the git repository of a store: the hook, the settings and the first commit.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::store::commit::{make_commit, move_branch};
use crate::store::git::{Error, git_dir, git_ok, last_commit, unsaved};

/// The folder in the git folder of a store that holds the hook.
pub(crate) const HOOKS: &str = "kuma/hooks";

/// Writes the hook that runs this kuma on a plain `git commit`, and points the store's git
/// settings at it. The setting lives in the store, so a global `core.hooksPath` does not hide
/// the hook.
pub(crate) fn install_hook(store: &Path) -> Result<(), Error> {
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
pub(crate) const FIRST: &str = "kuma/first-commit";

/// Installs the hook in a new store and prepares its first commit.
pub(crate) fn prepare(store: &Path) -> Result<(), Error> {
    install_hook(store)?;
    // A monitor of the file system would watch a folder that `kuma init` still moves.
    git_ok(store, ["-c", "core.fsmonitor=false", "add", "--all"])?;
    let tree = git_ok(store, ["write-tree"])?;
    let first = git_dir(store)?.join(FIRST);
    fs::write(&first, tree).map_err(|error| Error::Io(first, error))
}

/// Makes the first commit of a prepared store.
pub(crate) fn first_commit(store: &Path) -> Result<(), Error> {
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
pub(crate) fn is_new(store: &Path) -> bool {
    git_ok(store, ["rev-list", "--count", "HEAD"]).is_ok_and(|count| count.trim() == "1")
        && unsaved(store).is_ok_and(|files| files.is_empty())
}

/// Whether the store waits for its first commit, because a `kuma init` stopped before it.
pub(crate) fn is_prepared(store: &Path) -> bool {
    git_dir(store).is_ok_and(|git_dir| git_dir.join(FIRST).exists())
        && matches!(last_commit(store), Ok(None))
}

#[cfg(unix)]
pub(crate) fn make_executable(path: &Path) -> Result<(), Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|error| Error::Io(path.to_path_buf(), error))
}

#[cfg(not(unix))]
pub(crate) fn make_executable(_path: &Path) -> Result<(), Error> {
    Ok(())
}
