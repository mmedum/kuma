//! Gives the program its version with the commit that it is built from.

use std::path::Path;
use std::process::Command;

fn main() {
    let number = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let version = match commit() {
        Some(commit) => format!("{number} ({commit})"),
        None => number,
    };
    println!("cargo:rustc-env=KUMA_VERSION={version}");
    println!("cargo:rerun-if-changed=build.rs");
}

/// The commit and its date, unless this folder is no git repository of its own.
fn commit() -> Option<String> {
    // Inside another repository, git would name a commit of that one.
    if !Path::new(".git").exists() {
        return None;
    }
    // The second file changes with each commit. Cargo runs this again each time when one is missing.
    for name in ["HEAD", "logs/HEAD"] {
        let path = git(&["rev-parse", "--git-path", name])?;
        if Path::new(&path).exists() {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    git(&["log", "-1", "--format=%h, %cs"])
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(arguments)
        // A hook sets these for the repository that it runs in.
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.is_empty()).then(|| text.to_owned())
}
