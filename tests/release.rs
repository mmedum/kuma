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
/// `deleted`. The draft 7 is left from an earlier run.
const GH: &str = r#"#!/bin/sh
set -eu
case "$*" in
*releases/tags/v0.2.0*) cat locked ;;
"api --method DELETE repos/o/r/releases/"*) echo "${4##*/}" >> deleted ;;
"api --paginate repos/o/r/releases "*)
    [ ! -e unlisted ] || exit 1
    printf '%s\n' "5 false v0.1.0" "6 true v0.3.0" "7 true v0.2.0"
    ;;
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

/// Puts `GH` into the folder, and returns the `PATH` that finds it first.
fn stand_in(folder: &Path, locked: &str) -> String {
    let bin = folder.join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("gh"), GH).unwrap();
    fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(folder.join("locked"), locked).unwrap();
    format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())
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
    let unfilled = READY.replace("2030-01-10", "YYYY-MM-DD");
    let longer = READY.replace("2030-01-10", "2030-01-10 (soon)");
    let third = READY.replace("0.2.0", "0.3.0");
    let test = READY.replace("[0.2.0] -", "[0.2.0-rc.1] -");
    for (case, changelog, version, git_ref, tags, ready) in [
        (
            "ready",
            READY,
            "0.2.0",
            main,
            &["v0.1.0", "v0.1.9", "v0.2.0-rc.1", "v0.3.0-rc.1"][..],
            true,
        ),
        (
            "another branch",
            READY,
            "0.2.0",
            "refs/heads/main-2",
            &[],
            false,
        ),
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
        ("no real date", &unfilled, "0.2.0", main, &[], false),
        ("text after the date", &longer, "0.2.0", main, &[], false),
        (
            "a higher release",
            READY,
            "0.2.0",
            main,
            &["v0.10.0"],
            false,
        ),
        // By text, the second tag would be the higher one.
        (
            "two releases",
            &third,
            "0.3.0",
            main,
            &["v0.10.0", "v0.2.0"],
            false,
        ),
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
    let linked = READY.replace(TWO, "- See [a].\n[a]: https://example.com/a\n- Four.\n");
    for (changelog, version, expected) in [
        (open.as_str(), "0.2.0", Some(TWO)),
        (&open, "0.3.0", Some("- Three.\n")),
        (&linked, "0.2.0", Some("- See [a].\n- Four.\n")),
        // The addresses at the end belong to no part.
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
    let other = &["v0.2.0-rc.1"][..];
    for (case, tags, locked, fails, passes, state) in [
        ("ready", other, "true", "", true, "published\n"),
        ("a tag that exists", &["v0.2.0"], "true", "", false, ""),
        ("no list of drafts", other, "true", "unlisted", false, ""),
        (
            "an upload that fails",
            other,
            "true",
            "broken",
            false,
            "draft\n",
        ),
        ("no lock", other, "false", "", false, "published\n"),
    ] {
        let folder = repository("", tags);
        let path = folder.path();
        let search = stand_in(path, locked);
        if !fails.is_empty() {
            fs::write(path.join(fails), "").unwrap();
        }
        let output = script("publish-release.sh", path)
            .args(["0.2.0", "notes", "a.tar.gz", "b.zip"])
            .env("PATH", search)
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

#[test]
fn nothing_is_released_when_the_remote_does_not_answer() {
    for (name, args) in [
        ("release-notes.sh", &["0.2.0", "--publish"][..]),
        ("publish-release.sh", &["0.2.0", "notes", "a.zip"]),
    ] {
        let folder = repository(READY, &[]);
        let path = folder.path();
        let away = ["remote", "set-url", "origin", "./away"];
        assert!(command("git", path).args(away).status().unwrap().success());
        let search = stand_in(path, "true");
        let output = script(name, path)
            .args(args)
            .env("PATH", search)
            .env("GH_REPO", "o/r")
            .env("GITHUB_REF", "refs/heads/main")
            .env("GITHUB_SHA", "abc")
            .output()
            .unwrap();
        assert!(!output.status.success(), "{name}: {output:?}");
        assert!(!path.join("state").exists(), "{name}: {output:?}");
    }
}
