//! The named files of a save as git stores them, for the checks and the commit to read (D-57).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::store::git::{
    self, Error, args, feed, git_command, git_ok_with_index, git_with_lock, path_of,
};
use crate::store::lock::Lock;

/// What a save commits: an index of its own, in a temporary folder that is removed when the snapshot
/// is dropped. The checks read it rather than the store, so that edits that the commit leaves out,
/// such as another session's unsaved work, change no result.
pub(crate) struct Snapshot(TempDir);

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
        Ok(Snapshot(dir))
    }

    /// The path of the index.
    pub(crate) fn index(&self) -> PathBuf {
        self.0.path().join("index")
    }

    /// The id of the tree that a snapshot holds.
    pub(crate) fn written(&self, store: &Path) -> Result<String, Error> {
        let tree = git_ok_with_index(store, &self.index(), ["write-tree"])?;
        Ok(tree.trim().to_owned())
    }

    /// The ones of `files` that a snapshot holds in another version than `commit`, under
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

    /// The files that a snapshot holds in another version than `commit`: the ones that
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
}
