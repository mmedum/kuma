//! The setup that the tests of the commands share.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// A folder under its real path. The temporary folder of macOS is behind a symlink, and kuma and
/// git print the real path.
pub(crate) fn temp_folder() -> tempfile::TempDir {
    tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap()
}

/// A program that runs in `home` and sees only PATH, this home and a git identity, so that the
/// settings of a developer never take part.
pub(crate) fn command(program: &str, home: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(home)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // No test asks GitHub for a release.
        .env("GIT_ALLOW_PROTOCOL", "file:ssh")
        .env("GIT_AUTHOR_NAME", "Kuma Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Kuma Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid");
    command
}

/// The exit code, stdout and stderr of a run.
pub(crate) fn said(output: Output) -> (Option<i32>, String, String) {
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}
