//! `kuma hook pre-commit`: the pre-commit hook of a store, which runs the checks of a save on a plain `git commit`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::check::change::{Checked, check_change};
use crate::commands::output::{fail, print_checked};
use crate::store::files::Files;
use crate::store::git::{Error, git, git_command, one_line, path_of};
use crate::store::location::Env;

/// The variable with which the hook lets a plain `git commit` loosen the never rules (D-32). Anyone can set it, so the guard stops mistakes, not a determined agent.
const LOOSEN: &str = "KUMA_SAVE_LOOSEN";

/// Prints what stops the commit.
pub(crate) fn run(env: &Env) -> ExitCode {
    let loosen = std::env::var_os(LOOSEN).is_some_and(|value| value == "1");
    match pre_commit(&env.cwd, loosen) {
        Ok(checked) => {
            print_checked(&checked);
            if checked.refuses() {
                eprintln!("kuma hook: the commit breaks Kuma's rules, so git stops it");
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => fail("kuma hook", &error.to_string()),
    }
}

/// The checks of the pre-commit hook: what the commit stores, as the index holds it, against
/// Kuma's rules, rumdl and the guard on the never rules.
fn pre_commit(store: &Path, loosen: bool) -> Result<Checked, Error> {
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
    let new = Files::of_index(store, index.as_deref())?;
    // The first commit of a store has none before it.
    let has_commit = git(store, ["rev-parse", "--verify", "--quiet", "HEAD"])?
        .status
        .success();
    let last = if has_commit {
        Files::of_tree(store, "HEAD", Some(&new))?
    } else {
        Files::default()
    };
    check_change(&new, &last, &changed, loosen)
}
