//! A copy of the files that a commit holds or will hold, for the checks to read (D-57).

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::page::files;
use crate::store::git::{
    self, Error, args, feed, git_command, git_ok, git_ok_with_index, git_with_lock, one_line,
    path_of, text,
};
use crate::store::lock::Lock;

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
    pub(crate) fn of_save(store: &Path, head: &str, files: &[PathBuf]) -> Result<Snapshot, Error> {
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
    pub(crate) fn of_index(store: &Path, index: Option<&Path>) -> Result<Snapshot, Error> {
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
                && files::is_hidden(&name)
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
    pub(crate) fn written(&self, store: &Path) -> Result<String, Error> {
        let tree = git_ok_with_index(store, &self.index(), ["write-tree"])?;
        Ok(tree.trim().to_owned())
    }

    /// The ones of `files` that a snapshot of a save holds in another version than `commit`, under
    /// the names that git gives them: on macOS, it can write an accent in another form.
    pub(crate) fn named(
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
    pub(crate) fn differing(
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
        git::succeed("git diff-index", &output)?;
        Ok(git::paths_of(&output.stdout).collect())
    }

    /// Stages the files as the snapshot holds them, so an edit that came later stays out: in
    /// `index`, or in the index of the store.
    pub(crate) fn stage(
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
        git::succeed("git ls-files", &output)?;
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
                &git::listed(gone),
            ),
            (
                &["update-index", "--add", "--replace", "-z", "--index-info"],
                &output.stdout,
            ),
        ] {
            git::succeed("git update-index", &run(arguments, input)?)?;
        }
        // Git exits 1 when a file differs from the index, as another unsaved edit does.
        run(&["update-index", "-q", "--refresh"], &[])?;
        Ok(())
    }

    pub(crate) fn tree(&self) -> &Path {
        &self.tree
    }
}
