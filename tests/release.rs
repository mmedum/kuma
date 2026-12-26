//! The scripts that check and publish a release, on a made-up repository and with a program in the
//! place of `gh`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

/// A changelog that is ready for the release 0.2.0.
const READY: &str = "# Changelog

## [Unreleased]

## [0.2.0] - 2030-01-10

### Added

- Two.

## [0.1.0] - 2030-01-01

- One.

[Unreleased]: https://example.com/compare
[0.2.0]: https://example.com/two
";

/// The part of `READY` for 0.2.0.
const TWO: &str = "### Added\n\n- Two.\n";

/// A program that keeps one release in files, as `gh` keeps it on GitHub: `state`, `files` and
/// `deleted`. An old draft has the ID 7.
const GH: &str = r#"#!/bin/sh
set -eu
case "$*" in
*releases/tags/v0.2.0*) cat locked ;;
*"DELETE repos/o/r/releases/7") echo 7 >> deleted ;;
"api --paginate repos/o/r/releases "*) echo 7 ;;
"release create v0.2.0 --draft --target abc --title kuma 0.2.0 --notes-file notes "*)
    echo draft > state
    [ ! -e broken ] || exit 1
    shift 10
    echo "$*" > files
    ;;
"release edit v0.2.0 --draft=false")
    grep -qx draft state
    echo published > state
    ;;
*) echo "unexpected: gh $*" >&2; exit 9 ;;
esac
"#;

fn command(program: &str, folder: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(folder)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", folder)
        .env("GIT_CONFIG_GLOBAL", folder.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_AUTHOR_NAME", "Kuma Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Kuma Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid");
    command
}

fn script(name: &str, folder: &Path) -> Command {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    command(
        root.join(".github/scripts").join(name).to_str().unwrap(),
        folder,
    )
}

/// A repository with `changelog` whose remote has `tags`.
fn repository(changelog: &str, tags: &[&str]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let status = command("git", folder.path()).args(args).status().unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["commit", "-q", "--allow-empty", "-m", "One"]);
    git(&["remote", "add", "origin", "."]);
    for tag in tags {
        git(&["tag", tag]);
    }
    fs::write(folder.path().join("CHANGELOG.md"), changelog).unwrap();
    folder
}

/// What a run printed, or `None` when it failed.
fn printed(output: &Output) -> Option<String> {
    let text = String::from_utf8(output.stdout.clone()).unwrap();
    output.status.success().then_some(text)
}

#[test]
fn only_a_commit_that_is_ready_gets_released() {
    let main = "refs/heads/main";
    let open = READY.replace("[Unreleased]\n", "[Unreleased]\n\n- Three.\n");
    let undated = READY.replace("[0.2.0] - 2030-01-10", "[0.2.0]");
    let empty = READY.replace("### Added\n\n- Two.\n", "");
    let test = READY.replace("[0.2.0] -", "[0.2.0-rc.1] -");
    for (case, changelog, version, git_ref, tags, ready) in [
        (
            "ready",
            READY,
            "0.2.0",
            main,
            &["v0.1.0", "v0.2.0-rc.1"][..],
            true,
        ),
        ("another branch", READY, "0.2.0", "refs/heads/x", &[], false),
        (
            "a tag that exists",
            READY,
            "0.2.0",
            main,
            &["v0.2.0"],
            false,
        ),
        ("entries that wait", &open, "0.2.0", main, &[], false),
        ("no date", &undated, "0.2.0", main, &[], false),
        ("no entries", &empty, "0.2.0", main, &[], false),
        ("no part", READY, "0.3.0", main, &[], false),
        ("a test version", &test, "0.2.0-rc.1", main, &[], false),
    ] {
        let folder = repository(changelog, tags);
        let output = script("release-notes.sh", folder.path())
            .args([version, "--publish"])
            .env("GITHUB_REF", git_ref)
            .output()
            .unwrap();
        let expected = ready.then(|| TWO.to_owned());
        assert_eq!(printed(&output), expected, "{case}: {output:?}");
    }
}

#[test]
fn a_run_that_publishes_nothing_takes_the_entries_that_exist() {
    let open = READY.replace("[Unreleased]\n", "[Unreleased]\n\n- Three.\n");
    for (changelog, version, expected) in [
        (open.as_str(), "0.2.0", Some(TWO)),
        (&open, "0.3.0", Some("- Three.\n")),
        // The links at the end belong to no part.
        (READY, "0.1.0", Some("- One.\n")),
        (READY, "0.3.0", None),
    ] {
        let folder = repository(changelog, &[]);
        let output = script("release-notes.sh", folder.path())
            .arg(version)
            .output()
            .unwrap();
        let expected = expected.map(str::to_owned);
        assert_eq!(printed(&output), expected, "{version}: {output:?}");
    }
}

#[test]
fn a_release_is_published_with_its_files_or_not_at_all() {
    for (case, tags, locked, broken, passes, state) in [
        ("ready", &[][..], "true", false, true, "published\n"),
        ("a tag that exists", &["v0.2.0"], "true", false, false, ""),
        ("an upload that fails", &[], "true", true, false, "draft\n"),
        ("no lock", &[], "false", false, false, "published\n"),
    ] {
        let folder = repository("", tags);
        let path = folder.path();
        fs::create_dir(path.join("bin")).unwrap();
        fs::write(path.join("bin/gh"), GH).unwrap();
        fs::set_permissions(path.join("bin/gh"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(path.join("locked"), locked).unwrap();
        if broken {
            fs::write(path.join("broken"), "").unwrap();
        }
        let search = std::env::var("PATH").unwrap();
        let output = script("publish-release.sh", path)
            .args(["0.2.0", "notes", "a.tar.gz", "b.zip"])
            .env("PATH", format!("{}:{search}", path.join("bin").display()))
            .env("GH_REPO", "o/r")
            .env("GITHUB_SHA", "abc")
            .output()
            .unwrap();
        let read = |name: &str| fs::read_to_string(path.join(name)).unwrap_or_default();
        assert_eq!(output.status.success(), passes, "{case}: {output:?}");
        assert_eq!(read("state"), state, "{case}: {output:?}");
        if passes {
            assert_eq!(read("files"), "a.tar.gz b.zip\n");
            assert_eq!(read("deleted"), "7\n");
        }
    }
}
