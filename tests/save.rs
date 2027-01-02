//! Tests of `kuma save`, and the pre-commit hook of a store.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{command, said, temp_folder};

/// A store made by `kuma init` in an empty home, with a bare repository as its remote.
struct Fixture {
    home: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let fixture = Fixture::without_remote();
        let remote = fixture.remote();
        git(
            fixture.home.path(),
            &[
                "init",
                "--bare",
                "--quiet",
                "--initial-branch=main",
                remote.to_str().unwrap(),
            ],
        );
        git(
            &fixture.store(),
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(
            &fixture.store(),
            &["push", "--quiet", "-u", "origin", "main"],
        );
        fixture
    }

    fn without_remote() -> Fixture {
        let fixture = Fixture {
            home: temp_folder(),
        };
        let (code, _, stderr) = fixture.kuma(&["init"]);
        assert_eq!(code, Some(0), "stderr: {stderr}");
        fixture
    }

    fn store(&self) -> PathBuf {
        self.home.path().join(".local/share/kuma")
    }

    fn remote(&self) -> PathBuf {
        self.home.path().join("remote.git")
    }

    fn kuma(&self, args: &[&str]) -> (Option<i32>, String, String) {
        self.kuma_with(&[], args)
    }

    /// Runs kuma with only PATH, HOME, a git identity, a fixed date and `vars` set.
    fn kuma_with(&self, vars: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String, String) {
        said(
            command(env!("CARGO_BIN_EXE_kuma"), self.home.path())
                .env("KUMA_TODAY", "2026-12-20")
                .envs(vars.iter().copied())
                .args(args)
                .output()
                .unwrap(),
        )
    }

    /// Creates an item with `kuma new` and returns its path from the store root.
    fn new_item(&self, kind: &str, title: &str, fields: &[&str]) -> String {
        let mut args = vec![
            "new",
            kind,
            "--title",
            title,
            "--description",
            "Someone to remember.",
            "--origin",
            "owner",
        ];
        for field in fields {
            args.extend(["--field", field]);
        }
        let (code, stdout, stderr) = self.kuma(&args);
        assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
        let path = PathBuf::from(stdout.lines().next().unwrap());
        path.strip_prefix(self.store())
            .unwrap_or(&path)
            .to_str()
            .unwrap()
            .to_owned()
    }

    fn save(&self, paths: &[&str]) -> (Option<i32>, String, String) {
        let mut args = vec!["save"];
        args.extend(paths);
        self.kuma(&args)
    }

    fn head(&self) -> String {
        git(&self.store(), &["rev-parse", "HEAD"])
    }

    fn remote_head(&self) -> String {
        git(&self.remote(), &["rev-parse", "main"])
    }

    /// The files that the last commit changed.
    fn committed(&self) -> String {
        git(&self.store(), &["show", "--name-only", "--format=", "HEAD"])
    }

    /// The short status, with each untracked file named and the leading spaces kept.
    fn status(&self) -> String {
        let output = git_output(
            &self.store(),
            &["status", "--porcelain", "--untracked-files=all"],
        );
        assert!(output.status.success());
        String::from_utf8(output.stdout)
            .unwrap()
            .trim_end()
            .to_owned()
    }

    /// A second clone of the remote, as on another machine, without kuma's hook.
    fn clone(&self, name: &str) -> PathBuf {
        let clone = self.home.path().join(name);
        git(
            self.home.path(),
            &[
                "clone",
                "--quiet",
                self.remote().to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        );
        clone
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.store().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.store().join(path)).unwrap()
    }
}

/// Runs git in `dir` with a clean environment and returns its trimmed output; it must succeed.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = git_output(dir, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn git_output(dir: &Path, args: &[&str]) -> std::process::Output {
    command("git", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap()
}

/// Commits everything in a clone and pushes it.
fn push_from(clone: &Path, message: &str) {
    git(clone, &["add", "--all"]);
    git(clone, &["commit", "--quiet", "-m", message]);
    git(clone, &["push", "--quiet"]);
}

const CORE: &str = "---\ntitle: Core\n---\n";

#[test]
fn init_commits_the_store_and_installs_the_hook() {
    let fixture = Fixture::without_remote();
    let store = fixture.store();
    assert_eq!(git(&store, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(fixture.status(), "");
    assert_eq!(
        git(&store, &["config", "core.hooksPath"]),
        ".git/kuma/hooks"
    );
    let hook = store.join(".git/kuma/hooks/pre-commit");
    let script = fs::read_to_string(&hook).unwrap();
    assert!(script.contains(env!("CARGO_BIN_EXE_kuma")), "{script}");
    assert_eq!(
        fs::metadata(&hook).unwrap().permissions().mode() & 0o111,
        0o111
    );
}

#[test]
fn save_commits_and_pushes_a_good_item() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(stderr.contains("saved 1 file in "), "{stderr}");
    assert!(stderr.ends_with(", and pushed\n"), "{stderr}");
    assert_eq!(fixture.committed(), item);
    assert_eq!(fixture.remote_head(), fixture.head());
    assert_eq!(fixture.status(), "");
}

#[test]
fn save_refuses_a_bad_item_and_commits_nothing() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let text = fixture.read(&item);
    let mut broken: String = text
        .lines()
        .filter(|line| !line.starts_with("description:"))
        .collect::<Vec<_>>()
        .join("\n");
    broken.push('\n');
    assert_ne!(broken, text);
    fixture.write(&item, &broken);
    let head = fixture.head();
    let (code, stdout, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.starts_with(&format!("{item}:")), "{stdout}");
    assert_eq!(stderr, "kuma save: refused, so nothing was committed\n");
    assert_eq!(fixture.head(), head);
    assert_eq!(fixture.status(), format!("?? {item}"));
}

#[test]
fn save_reports_nothing_to_do_twice() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    assert_eq!(fixture.save(&[&item]).0, Some(0));
    let head = fixture.head();
    for _ in 0..2 {
        let (code, stdout, stderr) = fixture.save(&[&item]);
        assert_eq!(code, Some(0), "stderr: {stderr}");
        assert_eq!(stdout, "");
        assert_eq!(stderr, "kuma save: nothing to do\n");
        assert_eq!(fixture.head(), head);
    }
}

#[test]
fn save_takes_only_the_named_files() {
    let fixture = Fixture::new();
    let first = fixture.new_item("person", "Jane Doe", &[]);
    let second = fixture.new_item("person", "John Roe", &[]);
    fixture.write("erased.md", "---\ntitle: Erased\n---\n\nA topic.\n");
    let (code, _, stderr) = fixture.save(&[&first]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(fixture.committed(), first);
    assert_eq!(fixture.status(), format!(" M erased.md\n?? {second}"));
}

#[test]
fn save_fixes_spacing_before_it_commits() {
    let fixture = Fixture::new();
    fixture.write(
        "hot.md",
        &format!("{CORE}\nA line with trailing spaces.   \n\n\n\nAnother line.\n"),
    );
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    let saved = git(&fixture.store(), &["show", "HEAD:hot.md"]);
    assert_eq!(
        format!("{saved}\n"),
        format!("{CORE}\nA line with trailing spaces.\n\nAnother line.\n")
    );
}

#[test]
fn a_page_that_is_not_utf_8_gets_one_reason() {
    let fixture = Fixture::new();
    let jane = fixture.new_item("person", "Jane Doe", &[]);
    let mut page = fixture.read(&jane).into_bytes();
    page.extend(b"- 2026-12-01 | The \xE9. | owner\n");
    fs::write(fixture.store().join(&jane), page).unwrap();
    let (code, stdout, stderr) = fixture.save(&[&jane]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("[K016]"), "{stdout}");
    // rumdl would call the bytes of the page something else.
    assert!(!stdout.contains("[MD"), "{stdout}");
}

#[test]
fn a_save_puts_dated_lines_in_order() {
    let fixture = Fixture::new();
    let jane = fixture.new_item("person", "Jane Doe", &[]);
    let (one, two) = (
        "- 2026-12-01 | Sends a price. | owner",
        "- 2026-12-02 | Builds the shed. | owner",
    );
    let new = fixture.read(&jane);
    let written = new.replace("## Agreed\n", &format!("## Agreed\n\n{one}\n{two}\n"));
    let sorted = new.replace("## Agreed\n", &format!("## Agreed\n\n{two}\n{one}\n"));
    fixture.write(&jane, &written);
    let (code, stdout, stderr) = fixture.save(&[&jane]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.read(&jane), sorted);
    assert_eq!(fixture.status(), "");
    // The other order alone is no change.
    let head = fixture.head();
    fixture.write(&jane, &written);
    let (code, stdout, stderr) = fixture.save(&[&jane]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!((fixture.read(&jane), fixture.head()), (sorted, head));
}

#[test]
fn the_order_of_dated_lines_comes_from_the_kind_that_the_commit_holds() {
    let fixture = Fixture::new();
    let jane = fixture.new_item("person", "Jane Doe", &[]);
    let (old, new) = (
        "- 2026-12-01 | Sends a price. | owner\n",
        "- 2026-12-02 | Builds the shed. | owner\n",
    );
    let page = fixture.read(&jane);
    let with = |lines: String| page.replace("## Agreed\n", &format!("## Agreed\n\n{lines}"));
    fixture.write(&jane, &with(format!("{old}{new}")));
    // Another session changes the kind, and nobody saved that.
    let kind = "kinds/person.toml";
    let agreed = "name = \"Agreed\"\n";
    let text = fixture.read(kind);
    assert!(text.contains(agreed), "{text}");
    let oldest_first = text.replace(agreed, &format!("{agreed}order = \"oldest-first\"\n"));
    fixture.write(kind, &oldest_first);
    let (code, stdout, stderr) = fixture.save(&[&jane]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.read(&jane), with(format!("{new}{old}")));
    // A save that names the kind sorts by it.
    let more = "- 2026-12-03 | Pays. | owner\n";
    fixture.write(&jane, &with(format!("{more}{new}{old}")));
    let (code, stdout, stderr) = fixture.save(&[&jane, kind]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.read(&jane), with(format!("{old}{new}{more}")));
}

#[test]
fn a_change_that_the_formatting_undoes_is_no_change() {
    let fixture = with_jane(&[]);
    let head = fixture.head();
    let padded = format!("{}\n\n", jane(&[], "stable"));
    fixture.write(JANE, &padded);
    let (code, _, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "kuma save: nothing to do\n");
    assert_eq!(fixture.head(), head);
    assert_eq!(fixture.status(), "");

    fixture.write(JANE, &padded);
    let (code, _, stderr) = fixture.kuma(&["save", JANE, "--health-done", &head]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        last_message(&fixture.store()),
        format!("Save the record\n\nChecked: {head}")
    );
    assert_eq!(fixture.committed(), "");

    git(
        &fixture.store(),
        &["commit", "--quiet", "--allow-empty", "-m", "By hand"],
    );
    fixture.write(JANE, &padded);
    let (code, _, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "kuma save: nothing to do, and pushed\n");
    assert_eq!(fixture.remote_head(), fixture.head());
}

#[test]
fn a_save_without_a_change_leaves_no_other_version_staged() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    // Staged with another text, or staged as deleted, while the file on disk equals HEAD.
    let edit = || {
        fixture.write(JANE, &jane(&[SHED_YES], "stable"));
        git(&store, &["add", JANE]);
        fixture.write(JANE, &jane(&[], "stable"));
    };
    let delete = || {
        git(&store, &["rm", "--quiet", "--cached", JANE]);
    };
    for stage in [&edit as &dyn Fn(), &delete] {
        for args in [
            vec!["save", JANE],
            vec!["save", JANE, "--health-done", "HEAD"],
        ] {
            stage();
            assert_ne!(fixture.status(), "");
            let (code, _, stderr) = fixture.kuma(&args);
            assert_eq!(code, Some(0), "{args:?}: {stderr}");
            assert_eq!(fixture.status(), "", "{args:?}");
            assert_eq!(fixture.remote_head(), fixture.head());
        }
    }
}

#[test]
fn a_refused_save_without_a_change_keeps_what_is_staged() {
    let fixture = with_jane(&[]);
    fixture.write(JANE, &jane(&[SHED_YES], "stable"));
    git(&fixture.store(), &["add", JANE]);
    fixture.write(JANE, &jane(&[], "stable"));
    let (code, _, stderr) = fixture.kuma(&["save", JANE, "--yes", JANE]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(fixture.status(), format!("MM {JANE}"));
}

#[test]
fn a_file_whose_changes_git_skips_does_not_stop_the_notes() {
    let fixture = with_jane(&[]);
    git(&fixture.store(), &["update-index", "--skip-worktree", JANE]);
    for text in [jane(&[], "stable"), jane(&[SHED_YES], "stable")] {
        fixture.write(JANE, &text);
        let (code, stdout, stderr) = fixture.kuma(&["save", JANE, "--health-done", "HEAD"]);
        assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
        assert_eq!(fixture.committed(), "");
        assert_eq!(fixture.read(JANE), text);
    }
}

#[test]
fn save_refuses_a_markdown_finding_that_is_not_spacing() {
    let fixture = Fixture::new();
    fixture.write("hot.md", &format!("{CORE}\n* a list item\n"));
    let head = fixture.head();
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.starts_with("hot.md:5:1: [MD004]"), "{stdout}");
    assert_eq!(fixture.head(), head);
    assert_eq!(fixture.read("hot.md"), format!("{CORE}\n* a list item\n"));
}

#[test]
fn save_leaves_a_source_byte_for_byte() {
    let fixture = Fixture::new();
    let source = fixture.new_item("source", "A letter", &[]);
    let text = format!("{}\nDear friend,   \n* as written\n", fixture.read(&source));
    fixture.write(&source, &text);
    let (code, stdout, stderr) = fixture.save(&[&source]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.read(&source), text);
    assert_eq!(fixture.status(), "");
}

#[test]
fn save_commits_a_deleted_item() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    assert_eq!(fixture.save(&[&item]).0, Some(0));
    fs::remove_file(fixture.store().join(&item)).unwrap();
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(fixture.committed(), item);
    assert_eq!(
        git(
            &fixture.store(),
            &["ls-tree", "-r", "--name-only", "HEAD", &item]
        ),
        ""
    );
}

#[test]
fn save_refuses_to_delete_the_front_page() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.store().join("index.md")).unwrap();
    let head = fixture.head();
    let (code, stdout, stderr) = fixture.save(&["index.md"]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.starts_with("index.md:1: [K034] "), "{stdout}");
    assert_eq!(fixture.head(), head);
    // A save of another file leaves the deletion out, so it goes ahead.
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.committed(), "hot.md");
}

#[test]
fn a_store_that_lacks_its_front_page_still_takes_items_and_saves() {
    let fixture = Fixture::new();
    let store = fixture.store();
    git(&store, &["rm", "--quiet", "index.md"]);
    git(
        &store,
        &["commit", "--quiet", "--no-verify", "-m", "By hand"],
    );
    let (code, stdout, stderr) = fixture.kuma(&["check", "hot.md"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    let person = fixture.new_item("person", "Jane Doe", &[]);
    let (code, stdout, stderr) = fixture.save(&[&person]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.committed(), person);
}

#[test]
fn save_refuses_to_delete_an_item_that_a_field_names() {
    let fixture = Fixture::new();
    let project = fixture.new_item("project", "Garden", &[]);
    let decision = fixture.new_item(
        "decision",
        "Plant roses",
        &[&format!("project={project}"), "decided=2026-12-20"],
    );
    assert_eq!(fixture.save(&[&project, &decision]).0, Some(0));
    fs::remove_file(fixture.store().join(&project)).unwrap();
    let head = fixture.head();
    let (code, stdout, stderr) = fixture.save(&[&project, "--yes", &project]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(
        stdout,
        format!(
            "{decision}:25: [K006] a link under \"Project\" names no file in the store; correct it, or delete the line when the file was deleted\n"
        )
    );
    assert_eq!(fixture.head(), head);
}

/// Removes both files of the person kind, as a deletion of the kind does.
fn delete_person_kind(fixture: &Fixture) {
    for file in PERSON_KIND {
        fs::remove_file(fixture.store().join(file)).unwrap();
    }
}

const PERSON_KIND: [&str; 2] = ["kinds/person.toml", "kinds/person.md"];

#[test]
fn a_kind_is_deleted_only_when_no_item_is_left() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let john = fixture.new_item("person", "John Roe", &[]);
    assert_eq!(fixture.save(&[&john]).0, Some(0));
    delete_person_kind(&fixture);
    let head = fixture.head();
    let orphan: String = [JANE, &john]
        .map(|item| format!("{item}:1: [K018] no kind declares the folder `people/`; put the item in the folder of its kind, or add the kind in `kinds/`\n"))
        .concat();
    let (code, stdout, stderr) = fixture.save(&PERSON_KIND);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(stdout, orphan);
    git(&store, &["add", "--all", "kinds"]);
    let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.starts_with(&orphan), "{stderr}");
    assert_eq!(fixture.head(), head);

    for item in [JANE, &john] {
        fs::remove_file(store.join(item)).unwrap();
    }
    let (code, stdout, stderr) = fixture.save(&[PERSON_KIND[0], PERSON_KIND[1], JANE, &john]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
}

#[test]
fn deleting_only_the_definition_of_a_kind_checks_its_items() {
    let fixture = with_jane(&[]);
    let definition = PERSON_KIND[0];
    fs::remove_file(fixture.store().join(definition)).unwrap();
    let (code, stdout, stderr) = fixture.save(&[definition]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stdout.contains("people/jane-doe.md:1: [K018]"), "{stdout}");
}

#[test]
fn save_refuses_a_path_that_is_no_file_of_the_store() {
    let fixture = Fixture::new();
    let outside = fixture.home.path().join("outside.md");
    fs::write(&outside, CORE).unwrap();
    for (path, why) in [
        ("../outside.md", "is outside the store"),
        (outside.to_str().unwrap(), "is outside the store"),
        (".git/config", "is not a file of the store"),
        ("kinds", "is a folder; name its files"),
        (
            "people/nobody.md",
            "names no file, and the last commit has none",
        ),
    ] {
        let (code, _, stderr) = fixture.save(&[path]);
        assert_eq!(code, Some(2), "{path}: {stderr}");
        assert_eq!(stderr, format!("kuma save: {path} {why}\n"));
    }
}

#[test]
fn save_takes_an_absolute_path_inside_the_store() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let full = fixture.store().join(&item);
    let (code, _, stderr) = fixture.save(&[full.to_str().unwrap()]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(fixture.committed(), item);
}

#[test]
fn a_failed_push_keeps_the_commit_and_the_next_save_pushes_it() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let away = fixture.home.path().join("away.git");
    fs::rename(fixture.remote(), &away).unwrap();
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains("; not pushed, because the pull failed: "),
        "{stderr}"
    );
    assert!(
        stderr
            .ends_with("; the commit stays local, and `kuma sync` or the next save tries again\n"),
        "{stderr}"
    );
    assert_eq!(fixture.committed(), item);
    fs::rename(&away, fixture.remote()).unwrap();
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stderr, "kuma save: nothing to do, and pushed\n");
    assert_eq!(fixture.remote_head(), fixture.head());
}

#[test]
fn save_joins_the_remote_and_keeps_unsaved_edits() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(clone.join("hot.md"), format!("{CORE}\nFrom the laptop.\n")).unwrap();
    push_from(&clone, "Laptop");
    let item = fixture.new_item("person", "Jane Doe", &[]);
    fixture.write("erased.md", "---\ntitle: Erased\n---\n\nA topic.\n");
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(
        git(&fixture.store(), &["log", "--first-parent", "--format=%s"]),
        format!("Merge the saves of another machine\nSave {item}\nCreate the Kuma store")
    );
    assert_eq!(
        fixture.read("hot.md"),
        format!("{CORE}\nFrom the laptop.\n")
    );
    assert_eq!(fixture.status(), " M erased.md");
    assert_eq!(fixture.remote_head(), fixture.head());
}

#[test]
fn a_change_on_both_sides_is_joined_and_pushed() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(clone.join("hot.md"), format!("{CORE}\nFrom the laptop.\n")).unwrap();
    push_from(&clone, "Laptop");
    fixture.write("hot.md", &format!("{CORE}\nFrom the desktop.\n"));
    let (code, _, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(stderr.ends_with(", and pushed\n"), "{stderr}");
    let text = fixture.read("hot.md");
    for line in ["From the desktop.", "From the laptop."] {
        assert_eq!(text.matches(line).count(), 1, "{text}");
    }
    assert_eq!(fixture.status(), "");
}

#[test]
fn save_without_a_remote_commits_locally() {
    let fixture = Fixture::without_remote();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(
        stderr.ends_with("; the store has no remote, so nothing was pushed\n"),
        "{stderr}"
    );
    assert_eq!(fixture.committed(), item);
}

#[test]
fn a_save_waits_for_no_other_save_and_a_killed_one_blocks_nothing() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let lock = fixture.store().join(".git/kuma-save.lock");
    let holder = fs::File::create(&lock).unwrap();
    holder.lock().unwrap();
    let head = fixture.head();
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert_eq!(
        stderr,
        "kuma save: another kuma command is saving or pulling in this store; run this again when it is done\n"
    );
    assert_eq!(fixture.head(), head);
    // The file of a command that was killed stays, and its lock does not.
    drop(holder);
    fs::write(&lock, "process 1").unwrap();
    assert_eq!(fixture.save(&[&item]).0, Some(0));
    // A command that waits to open the file must not lock one that is gone.
    assert!(lock.exists());
}

/// The store file of a new store with one line replaced.
fn store_file_with(fixture: &Fixture, from: &str, to: &str) {
    let text = fixture.read(".kuma.toml");
    assert!(text.contains(from), "{text}");
    fixture.write(".kuma.toml", &text.replace(from, to));
}

/// Saves the level `warn` for secrets, as the owner confirmed it.
fn save_secrets_at_warn(fixture: &Fixture) {
    store_file_with(fixture, "secrets = \"block\"", "secrets = \"warn\"");
    let (code, _, stderr) = fixture.kuma(&["save", "--loosen", ".kuma.toml"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
}

#[test]
fn loosening_the_never_rules_needs_loosen() {
    let fixture = Fixture::new();
    store_file_with(&fixture, "secrets = \"block\"", "secrets = \"off\"");
    let head = fixture.head();
    let (code, stdout, stderr) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(
        stdout,
        ".kuma.toml: the change loosens the never rules: secrets goes from block to off; it needs the owner's yes and kuma save --loosen\n"
    );
    assert_eq!(fixture.head(), head);
    let (code, _, stderr) = fixture.kuma(&["save", "--loosen", ".kuma.toml"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    let saved = git(&fixture.store(), &["show", "HEAD:.kuma.toml"]);
    assert!(saved.contains("secrets = \"off\""), "{saved}");
}

#[test]
fn lowering_secrets_from_block_needs_loosen() {
    let fixture = Fixture::new();
    store_file_with(&fixture, "secrets = \"block\"", "secrets = \"warn\"");
    let (code, stdout, _) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.contains(": secrets goes from block to warn;"),
        "{stdout}"
    );
}

#[test]
fn lowering_secrets_from_warn_needs_loosen() {
    let fixture = Fixture::new();
    save_secrets_at_warn(&fixture);
    store_file_with(&fixture, "secrets = \"warn\"", "secrets = \"off\"");
    let (code, stdout, _) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.contains(": secrets goes from warn to off;"),
        "{stdout}"
    );
}

#[test]
fn a_change_from_rules_that_kuma_cannot_read_needs_loosen_unless_they_are_the_strictest() {
    let not_utf8 = [
        b"store_format = 2\n# \xff\n[never]\nsecrets = \"off\"\nallowed = [\"".as_slice(),
        "a".repeat(64).as_bytes(),
        b"\"]\n",
    ]
    .concat();
    for broken in [
        Some(b"store_format = 2\n\n[never]\nsecrets = 1\n".as_slice()),
        Some(b"store_format = 2\n"),
        Some(&not_utf8),
        None,
    ] {
        let fixture = Fixture::new();
        let strict = fixture.read(".kuma.toml");
        let break_head = || {
            match broken {
                Some(bytes) => fs::write(fixture.store().join(".kuma.toml"), bytes).unwrap(),
                None => fs::remove_file(fixture.store().join(".kuma.toml")).unwrap(),
            }
            git(&fixture.store(), &["add", ".kuma.toml"]);
            git(
                &fixture.store(),
                &["commit", "--quiet", "--no-verify", "-m", "Broken"],
            );
        };
        let hash = "a".repeat(64);
        for (from, to, change) in [
            (
                "secrets = \"block\"",
                "secrets = \"off\"".to_owned(),
                "secrets goes from block to off".to_owned(),
            ),
            (
                "secrets = \"block\"",
                "secrets = \"warn\"".to_owned(),
                "secrets goes from block to warn".to_owned(),
            ),
            (
                "allowed = []",
                format!("allowed = [\"{hash}\"]"),
                format!("`allowed` gains {hash}"),
            ),
        ] {
            break_head();
            let head = fixture.head();
            fixture.write(".kuma.toml", &strict.replace(from, &to));
            let (code, stdout, stderr) = fixture.save(&[".kuma.toml"]);
            assert_eq!(code, Some(1), "{broken:?}: {stdout}{stderr}");
            assert!(stdout.contains(&change), "{broken:?}: {stdout}");
            // The hook refuses it in a plain commit too.
            git(&fixture.store(), &["add", ".kuma.toml"]);
            let output = git_output(&fixture.store(), &["commit", "--quiet", "-m", "By hand"]);
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(!output.status.success(), "{broken:?}: {stderr}");
            assert!(stderr.contains(&change), "{broken:?}: {stderr}");
            assert_eq!(fixture.head(), head);
            let (code, _, stderr) = fixture.kuma(&["save", "--loosen", ".kuma.toml"]);
            assert_eq!(code, Some(0), "{broken:?}: {stderr}");
        }
        break_head();
        fixture.write(".kuma.toml", &strict);
        let (code, stdout, stderr) = fixture.save(&[".kuma.toml"]);
        assert_eq!(code, Some(0), "{broken:?}: {stdout}{stderr}");

        // A repair checks the whole store, because the broken rules checked nothing.
        fixture.write("hot.md", &format!("{CORE}\nToken {}\n", fake_token()));
        git(&fixture.store(), &["add", "hot.md"]);
        break_head();
        fixture.write(".kuma.toml", &strict);
        let (code, stdout, stderr) = fixture.save(&[".kuma.toml"]);
        assert_eq!(code, Some(1), "{broken:?}: {stdout}{stderr}");
        assert!(stdout.starts_with("hot.md:5:"), "{broken:?}: {stdout}");
    }
}

#[test]
fn an_allowed_hash_needs_loosen() {
    let hash = "a".repeat(64);
    let fixture = Fixture::new();
    store_file_with(&fixture, "allowed = []", &format!("allowed = [\"{hash}\"]"));
    let (code, stdout, _) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.contains(&format!(": `allowed` gains {hash};")),
        "{stdout}"
    );
    let (code, _, stderr) = fixture.kuma(&["save", "--loosen", ".kuma.toml"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    store_file_with(&fixture, &format!("allowed = [\"{hash}\"]"), "allowed = []");
    let (code, _, stderr) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(0), "removing a hash tightens: {stderr}");
}

#[test]
fn tightening_the_never_rules_needs_no_loosen() {
    let fixture = Fixture::new();
    save_secrets_at_warn(&fixture);
    store_file_with(&fixture, "secrets = \"warn\"", "secrets = \"block\"");
    let (code, stdout, stderr) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
}

#[test]
fn tightening_the_never_rules_checks_the_whole_store() {
    let fixture = Fixture::new();
    save_secrets_at_warn(&fixture);
    fixture.write("hot.md", &format!("{CORE}\nToken {}\n", fake_token()));
    assert_eq!(
        fixture.save(&["hot.md"]).0,
        Some(0),
        "at warn, a secret refuses no save"
    );
    store_file_with(&fixture, "secrets = \"warn\"", "secrets = \"block\"");
    let (code, stdout, _) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(1));
    assert!(stdout.starts_with("hot.md:5:"), "{stdout}");
}

#[test]
fn the_hook_checks_a_plain_git_commit() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    git(&store, &["add", &item]);
    git(&store, &["commit", "--quiet", "-m", "By hand"]);
    fixture.write("hot.md", &format!("{CORE}\n* a list item\n"));
    git(&store, &["add", "hot.md"]);
    let head = fixture.head();
    let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
    assert!(!output.status.success());
    // Git shows the output of a hook on its standard error.
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr,
        "hot.md:5:1: [MD004] List marker '*' does not match expected style '-'\nkuma hook: the commit breaks Kuma's rules, so git stops it\n"
    );
    assert_eq!(fixture.head(), head);
}

#[test]
fn the_hook_refuses_to_loosen_the_never_rules_in_a_plain_git_commit() {
    let fixture = Fixture::new();
    let store = fixture.store();
    store_file_with(&fixture, "secrets = \"block\"", "secrets = \"off\"");
    git(&store, &["add", ".kuma.toml"]);
    let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains(": secrets goes from block to off;"),
        "{stderr}"
    );
}

#[test]
fn use_installs_the_hook_in_a_clone() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    let (code, _, stderr) = fixture.kuma(&["use", clone.to_str().unwrap()]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(
        git(&clone, &["config", "core.hooksPath"]),
        ".git/kuma/hooks"
    );
    fs::write(clone.join("hot.md"), format!("{CORE}\n* a list item\n")).unwrap();
    git(&clone, &["add", "hot.md"]);
    assert!(
        !git_output(&clone, &["commit", "--quiet", "-m", "By hand"])
            .status
            .success()
    );
}

/// A token in the form of a GitHub token, made at run time so that no secret sits in the source.
fn fake_token() -> String {
    format!("ghp_{}", "k8Jd3Qz9XvLm2Rt7Wb5Np1Ya4Cs6Hf0GeUi8")
}

#[test]
fn an_unsaved_never_change_does_not_switch_off_the_check() {
    let fixture = Fixture::new();
    store_file_with(&fixture, "secrets = \"block\"", "secrets = \"off\"");
    fixture.write("hot.md", &format!("{CORE}\nToken {}\n", fake_token()));
    let head = fixture.head();
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.starts_with("hot.md:5: [K010]"), "{stdout}");
    assert_eq!(fixture.head(), head);
}

#[test]
fn the_hook_checks_what_the_commit_stores() {
    let fixture = Fixture::new();
    let store = fixture.store();
    fixture.write("hot.md", &format!("{CORE}\nToken {}\n", fake_token()));
    git(&store, &["add", "hot.md"]);
    fixture.write("hot.md", &format!("{CORE}\nNo token.\n"));
    let head = fixture.head();
    let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.starts_with("hot.md:5: [K010]"), "{stderr}");
    assert_eq!(fixture.head(), head);
}

#[test]
fn the_hook_checks_the_index_of_a_commit_of_named_files() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let bad = format!("{CORE}\n* a list item\n");
    let commit =
        |file: &str| git_output(&store, &["commit", "--quiet", "-m", "By hand", "--", file]);

    // The index of the store does not hold the text, and the one of the commit does.
    fixture.write("hot.md", &bad);
    let head = fixture.head();
    let output = commit("hot.md");
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.starts_with("hot.md:5:1: [MD004]"), "{stderr}");
    assert_eq!(fixture.head(), head);

    // A staged file that the commit leaves out does not count.
    git(&store, &["add", "hot.md"]);
    fixture.write(".rumdl.toml", "# By hand.\n");
    let output = commit(".rumdl.toml");
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn the_save_checks_the_named_files_against_the_last_commit() {
    let fixture = Fixture::new();
    let project = fixture.new_item("project", "Garden", &[]);
    let decision = fixture.new_item(
        "decision",
        "Plant roses",
        &[&format!("project={project}"), "decided=2026-12-20"],
    );
    let (code, stdout, stderr) = fixture.save(&[&decision]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(
        stdout,
        format!(
            "{decision}:25: [K006] a link under \"Project\" names no file in the store; correct it, or delete the line when the file was deleted\n{decision}:25:12: [MD057] Relative link '../projects/garden.md' does not exist\nnew files that this save does not name: {project}; when a line above needs one of them, save it in the same command\n"
        )
    );
    assert_eq!(fixture.save(&[&decision, &project]).0, Some(0));
}

#[test]
fn an_unsaved_edit_to_a_file_that_the_remote_changed_stops_the_pull() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(clone.join("hot.md"), format!("{CORE}\nFrom the laptop.\n")).unwrap();
    push_from(&clone, "Laptop");
    fixture.write("hot.md", &format!("{CORE}\nNot saved yet.\n"));
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains(
            "because edits that no save took are in files that the remote changed; save them when they are yours, or else ask the owner, because this machine and the remote stay apart until then; the edits are in hot.md;"
        ),
        "{stderr}"
    );
    assert_eq!(fixture.committed(), item);
    assert_eq!(fixture.read("hot.md"), format!("{CORE}\nNot saved yet.\n"));
    assert_eq!(fixture.status(), " M hot.md");
    assert_eq!(git(&fixture.store(), &["stash", "list"]), "");
}

#[test]
fn a_detached_head_is_refused() {
    let fixture = Fixture::new();
    git(&fixture.store(), &["checkout", "--quiet", "--detach"]);
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let head = fixture.head();
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert_eq!(
        stderr,
        "kuma save: the store is on no branch; switch to its branch, such as main, and save again\n"
    );
    assert_eq!(fixture.head(), head);
}

#[test]
fn a_branch_without_an_upstream_is_not_pushed() {
    let fixture = Fixture::new();
    git(&fixture.store(), &["branch", "--quiet", "--unset-upstream"]);
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains(&format!("not pushed, because the branch main has no upstream; run git -C \"{}\" push --set-upstream origin main once;", fixture.store().display())),
        "{stderr}"
    );
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(
        code,
        Some(3),
        "a waiting commit keeps the save from reporting success: {stderr}"
    );
}

#[test]
fn a_file_that_git_ignores_is_refused() {
    let fixture = Fixture::new();
    fs::write(fixture.store().join(".git/info/exclude"), "ignored.md\n").unwrap();
    fixture.write("ignored.md", CORE);
    let (code, _, stderr) = fixture.save(&["ignored.md"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert_eq!(
        stderr,
        "kuma save: ignored.md is ignored by git, so no save can take it\n"
    );
}

#[test]
fn save_leaves_other_staged_files_out_of_the_commit() {
    let fixture = Fixture::new();
    fixture.write("erased.md", "---\ntitle: Erased\n---\n\nA topic.\n");
    git(&fixture.store(), &["add", "erased.md"]);
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(fixture.committed(), item);
    assert_eq!(fixture.status(), "M  erased.md");
}

#[test]
fn a_path_named_twice_is_saved_once() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let full = fixture.store().join(&item);
    let (code, _, stderr) = fixture.save(&[&item, full.to_str().unwrap()]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(
        stderr.starts_with("kuma save: saved 1 file in "),
        "{stderr}"
    );
    assert_eq!(
        git(&fixture.store(), &["log", "-1", "--format=%s"]),
        format!("Save {item}")
    );
}

#[test]
fn the_hook_loosens_only_when_the_variable_is_1() {
    let fixture = Fixture::new();
    let store = fixture.store();
    store_file_with(&fixture, "secrets = \"block\"", "secrets = \"off\"");
    git(&store, &["add", ".kuma.toml"]);
    for (value, accepted) in [("0", false), ("1", true)] {
        let commit = command("git", &store)
            .env("KUMA_SAVE_LOOSEN", value)
            .args(["commit", "--quiet", "-m", "By hand"])
            .output()
            .unwrap();
        assert_eq!(commit.status.success(), accepted, "{value}: {commit:?}");
    }
}

#[test]
fn a_failed_push_after_a_good_pull_keeps_the_commit() {
    let fixture = Fixture::new();
    let hook = fixture.remote().join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\necho refused by the remote >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains("; not pushed, because the push failed: "),
        "{stderr}"
    );
    assert!(stderr.contains("refused by the remote"), "{stderr}");
    assert_eq!(fixture.committed(), item);
}

#[test]
fn an_error_in_a_file_that_the_save_leaves_out_does_not_stop_it() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let broken = fixture.new_item("person", "John Roe", &[]);
    let text = fixture.read(&broken);
    let mut without_summary = text
        .lines()
        .filter(|line| !line.starts_with("description:"))
        .collect::<Vec<_>>()
        .join("\n");
    without_summary.push('\n');
    fixture.write(&broken, &without_summary);
    git(&store, &["add", &broken]);
    git(
        &store,
        &["commit", "--quiet", "--no-verify", "-m", "Broken by hand"],
    );
    let (code, _, _) = fixture.kuma(&["check"]);
    assert_eq!(code, Some(1), "the store holds an error");
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, stdout, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
}

#[test]
fn an_unsaved_new_file_that_the_remote_also_adds_stops_the_pull() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(
        clone.join("notes.md"),
        format!("{CORE}\nFrom the laptop.\n"),
    )
    .unwrap();
    push_from(&clone, "Laptop");
    fixture.write("notes.md", &format!("{CORE}\nNot saved yet.\n"));
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains("then; the edits are in notes.md;"),
        "{stderr}"
    );
    assert_eq!(
        fixture.read("notes.md"),
        format!("{CORE}\nNot saved yet.\n")
    );
}

#[test]
fn a_local_commit_is_no_clash_with_an_unsaved_edit_of_the_same_file() {
    let fixture = Fixture::new();
    let away = fixture.home.path().join("away.git");
    fs::rename(fixture.remote(), &away).unwrap();
    fixture.write("hot.md", &format!("{CORE}\nSaved offline.\n"));
    assert_eq!(fixture.save(&["hot.md"]).0, Some(3));
    fs::rename(&away, fixture.remote()).unwrap();
    fixture.write(
        "hot.md",
        &format!("{CORE}\nSaved offline.\n\nNot saved yet.\n"),
    );
    let clone = fixture.clone("laptop");
    fs::write(
        clone.join("erased.md"),
        "---\ntitle: Erased\n---\n\nA topic.\n",
    )
    .unwrap();
    push_from(&clone, "Laptop");
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(fixture.remote_head(), fixture.head());
    assert_eq!(fixture.status(), " M hot.md");
}

#[test]
fn a_failing_rumdl_fmt_stops_the_save() {
    let fixture = Fixture::new();
    let config = fixture.read(".rumdl.toml");
    fixture.write(
        ".rumdl.toml",
        &format!("{config}\n[global.nonsense]\nkey = 1\n"),
    );
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    let head = fixture.head();
    let (code, _, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert!(
        stderr.starts_with("kuma save: rumdl fmt failed: "),
        "{stderr}"
    );
    assert_eq!(fixture.head(), head);
}

#[test]
fn save_leaves_a_hidden_markdown_file_unformatted() {
    let fixture = Fixture::new();
    fixture.write(".draft.md", "A draft line.   \n");
    let (code, stdout, stderr) = fixture.save(&[".draft.md"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.read(".draft.md"), "A draft line.   \n");
}

#[test]
fn a_remote_rename_of_a_file_with_unsaved_edits_stops_the_pull() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    assert_eq!(fixture.save(&[&item]).0, Some(0));
    let clone = fixture.clone("laptop");
    git(&clone, &["mv", &item, "people/jane-d.md"]);
    git(&clone, &["commit", "--quiet", "-m", "Rename"]);
    git(&clone, &["push", "--quiet"]);
    let edited = format!("{}\nNot saved yet.\n", fixture.read(&item));
    fixture.write(&item, &edited);
    let other = fixture.new_item("person", "Ann Bee", &[]);
    let (code, _, stderr) = fixture.save(&[&other]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains(&format!("then; the edits are in {item};")),
        "{stderr}"
    );
    assert_eq!(fixture.read(&item), edited);
}

/// Adds the line to the section "Role" of the person at `path`.
fn add_role(fixture: &Fixture, path: &str, line: &str) {
    let page = fixture.read(path);
    let page = page.replacen("## Role\n", &format!("## Role\n\n{line}\n"), 1);
    fixture.write(path, &page);
}

/// Whether a line of the output starts with the path and holds the code.
fn names(stdout: &str, path: &str, code: &str) -> bool {
    stdout
        .lines()
        .any(|line| line.starts_with(&format!("{path}:")) && line.contains(code))
}

#[test]
fn an_item_is_deleted_only_together_with_the_links_to_it() {
    let fixture = Fixture::new();
    let ann = fixture.new_item("person", "Ann Lee", &[]);
    let bob = fixture.new_item("person", "Bob Roe", &[]);
    let kim = fixture.new_item("person", "Kim Poe", &[]);
    for page in [&bob, &kim] {
        add_role(
            &fixture,
            page,
            "- 2026-12-20 | Works with [Ann](ann-lee.md) | owner",
        );
    }
    let (code, stdout, stderr) = fixture.save(&[&ann, &bob, &kim]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");

    fs::remove_file(fixture.store().join(&ann)).unwrap();
    let (code, stdout, _) = fixture.save(&[&ann]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(names(&stdout, &bob, "[K032]"), "{stdout}");
    assert!(names(&stdout, &kim, "[K032]"), "{stdout}");

    // rumdl names the target of a dead link in a file of the save, so kuma does not repeat it.
    fixture.write(&bob, &fixture.read(&bob).replace("Works", "Worked"));
    let (code, stdout, _) = fixture.save(&[&ann, &bob, "--yes", &bob]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(names(&stdout, &bob, "[MD057]"), "{stdout}");
    assert!(!names(&stdout, &bob, "[K032]"), "{stdout}");
    assert!(names(&stdout, &kim, "[K032]"), "{stdout}");

    for page in [&bob, &kim] {
        let text = fixture
            .read(page)
            .replace("[Ann](ann-lee.md)", "a carpenter");
        fixture.write(page, &text);
    }
    let (code, stdout, stderr) = fixture.save(&[&ann, &bob, &kim, "--yes", &bob, "--yes", &kim]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_dead_link_of_an_earlier_commit_stops_only_a_save_of_its_page() {
    let fixture = Fixture::new();
    let bob = fixture.new_item("person", "Bob Roe", &[]);
    add_role(
        &fixture,
        &bob,
        "- 2026-12-20 | Works with [Ann](ann-lee.md) | owner",
    );
    let store = fixture.store();
    git(&store, &["add", "."]);
    git(
        &store,
        &["commit", "--quiet", "--no-verify", "-m", "By hand"],
    );
    for (path, more) in [
        ("kinds/person.toml", "\n# A remark.\n"),
        (".kuma.toml", "\n# A remark.\n"),
        ("hot.md", "\nA remark.\n"),
    ] {
        fixture.write(path, &(fixture.read(path) + more));
        let (code, stdout, stderr) = fixture.save(&[path]);
        assert_eq!(code, Some(0), "{path}: {stdout}{stderr}");
    }
    add_role(&fixture, &bob, "- 2026-12-20 | Is tall | owner");
    let (code, stdout, _) = fixture.save(&[&bob]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(names(&stdout, &bob, "[MD057]"), "{stdout}");
}

#[test]
fn the_last_file_of_a_folder_that_a_page_links_to_is_not_deleted() {
    let fixture = Fixture::new();
    let bob = fixture.new_item("person", "Bob Roe", &[]);
    let fact = fixture.new_item("fact", "Shoe size", &[]);
    add_role(
        &fixture,
        &bob,
        "- 2026-12-20 | See [the facts](../facts/) | owner",
    );
    let (code, stdout, stderr) = fixture.save(&[&bob, &fact]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fs::remove_file(fixture.store().join(&fact)).unwrap();
    let (code, stdout, _) = fixture.save(&[&fact]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(names(&stdout, &bob, "[K032]"), "{stdout}");
}

#[test]
fn a_refused_save_that_misses_a_file_names_the_new_files() {
    let hint = "new files that this save does not name: people/ann-lee.md; when a line above needs one of them, save it in the same command";
    for (line, code, hinted) in [
        (
            "- 2026-12-20 | Works with [Ann](ann-lee.md) | owner",
            "[MD057]",
            true,
        ),
        // rumdl accepts this link and finds the bare address on the same line.
        (
            "- 2026-12-20 | [Site](www.example.com), https://example.com | owner",
            "[K032]",
            true,
        ),
        ("- 2026-12-20 | Is tall | people/ann-lee.md", "[K025]", true),
        ("- 2026-12-20 | Is tall", "[K009]", false),
    ] {
        let fixture = Fixture::new();
        fixture.new_item("person", "Ann Lee", &[]);
        fixture.write(".draft.md", "x\n");
        let bob = fixture.new_item("person", "Bob Roe", &[]);
        add_role(&fixture, &bob, line);
        let (exit, stdout, _) = fixture.save(&[&bob]);
        assert_eq!(exit, Some(1), "{line}: {stdout}");
        assert!(names(&stdout, &bob, code), "{line}: {stdout}");
        let found = stdout.lines().any(|line| line == hint);
        assert_eq!(found, hinted, "{line}: {stdout}");
    }
}

#[test]
fn a_new_file_that_is_staged_and_then_deleted_is_refused_plainly() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    git(&fixture.store(), &["add", &item]);
    fs::remove_file(fixture.store().join(&item)).unwrap();
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert_eq!(
        stderr,
        format!("kuma save: {item} names no file, and the last commit has none\n")
    );
}

// The owner's answers (D-24).

const JANE: &str = "people/jane-doe.md";
const SHED: &str = "- 2026-12-20 | She builds the shed in March. | claude | proposed";
const SHED_YES: &str = "- 2026-12-20 | She builds the shed in March. | claude";
/// The same text from the owner, which needs no answer of its own.
const SHED_OWNER: &str = "- 2026-12-20 | She builds the shed in March. | owner";
const TEA: &str = "- 2026-12-19 | She drinks tea. | claude | proposed";

/// Lines of a page, or the options of a save.
type Lines<'a> = &'a [&'a str];

/// A person page with `lines` under "Agreed".
fn jane(lines: &[&str], status: &str) -> String {
    let agreed = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n\n", lines.join("\n"))
    };
    format!(
        "---\ntype: person\ntitle: Jane Doe\ndescription: A carpenter.\nx-kuma-aliases: []\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }}\nx-kuma-origin: owner\nstatus: {status}\nsuperseded_by:\n---\n\n## Role\n\n## Context\n\n## How to work with them\n\n## Agreed\n\n{agreed}## Topics\n\n## Entries\n"
    )
}

/// A store with Jane's page saved, holding `lines` under "Agreed".
fn with_jane(lines: &[&str]) -> Fixture {
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(lines, "stable"));
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    fixture
}

/// The message of the last commit.
fn last_message(store: &Path) -> String {
    git(store, &["log", "-1", "--format=%B"])
}

#[test]
fn an_answer_that_agrees_with_the_change_is_saved_as_a_trailer() {
    let edited = "- 2026-12-20 | She builds the shed in April. | claude";
    let set_aside = "- 2026-12-20 | She builds the shed in March. | claude | set-aside";
    let cases: [(Lines, Lines, Lines, &str); 5] = [
        (
            &[SHED],
            &[SHED_YES],
            &["--yes", JANE],
            "Yes: people/jane-doe.md",
        ),
        (
            &[SHED],
            &[edited],
            &["--yes", JANE],
            "Yes: people/jane-doe.md",
        ),
        (&[SHED], &[], &["--no", JANE], "No: people/jane-doe.md"),
        (
            &[SHED, TEA],
            &[SHED],
            &["--withdraw", JANE],
            "Withdraw: people/jane-doe.md",
        ),
        (&[SHED], &[set_aside], &[], ""),
    ];
    for (before, after, options, trailer) in cases {
        let fixture = with_jane(before);
        fixture.write(JANE, &jane(after, "stable"));
        let mut args = vec!["save", JANE];
        args.extend(options);
        let (code, stdout, stderr) = fixture.kuma(&args);
        assert_eq!(
            code,
            Some(0),
            "{options:?}\nstdout: {stdout}\nstderr: {stderr}"
        );
        let expected = if trailer.is_empty() {
            "Save people/jane-doe.md".to_owned()
        } else {
            format!("Save people/jane-doe.md\n\n{trailer}")
        };
        assert_eq!(last_message(&fixture.store()), expected, "{options:?}");
        assert_eq!(fixture.remote_head(), fixture.head());
    }
}

#[test]
fn a_save_of_several_files_lists_them_before_the_trailers() {
    let fixture = with_jane(&[SHED]);
    let john = "people/john-roe.md";
    fixture.write("hot.md", "---\ntitle: Core\n---\n\nJane builds sheds.\n");
    fixture.write(JANE, &jane(&[SHED_YES], "stable"));
    fixture.write(john, &jane(&[], "stable").replace("Jane Doe", "John Roe"));
    let (code, stdout, stderr) = fixture.kuma(&["save", "hot.md", JANE, john, "--yes", JANE]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(
        last_message(&fixture.store()),
        "Save 3 files\n\n- hot.md\n- people/jane-doe.md\n- people/john-roe.md\n\nYes: people/jane-doe.md"
    );
    assert_eq!(
        git(
            &fixture.store(),
            &["log", "-1", "--format=%(trailers:only)"]
        ),
        "Yes: people/jane-doe.md"
    );
}

#[test]
fn an_answer_that_the_change_does_not_show_is_refused() {
    let cases: [(Lines, Lines, Lines); 8] = [
        (&[SHED], &[SHED_YES], &[]),
        (&[SHED], &[], &[]),
        (&[SHED], &[], &["--yes", JANE]),
        (&[SHED], &[SHED_YES], &["--no", JANE]),
        (&[SHED], &[SHED_YES], &["--withdraw", JANE]),
        (&[SHED, TEA], &[SHED_YES], &["--yes", JANE]),
        (&[SHED], &[], &["--no", JANE, "--withdraw", JANE]),
        (&[SHED], &[SHED], &["--yes", JANE]),
    ];
    for (before, after, options) in cases {
        let fixture = with_jane(before);
        fixture.write(JANE, &jane(after, "stable"));
        let head = fixture.head();
        let mut args = vec!["save", JANE];
        args.extend(options);
        let (code, stdout, stderr) = fixture.kuma(&args);
        assert_eq!(
            code,
            Some(1),
            "{options:?}\nstdout: {stdout}\nstderr: {stderr}"
        );
        assert!(
            stdout.starts_with("people/jane-doe.md: "),
            "{options:?}: {stdout}"
        );
        assert_eq!(stderr, "kuma save: refused, so nothing was committed\n");
        assert_eq!(fixture.head(), head, "{options:?}");
    }
}

#[test]
fn a_heading_of_a_kind_without_sections_counts_as_words() {
    let fixture = Fixture::without_remote();
    let definition = fixture.read("kinds/fact.toml");
    let fields = definition.split("[[sections]]").next().unwrap();
    fixture.write("kinds/fact.toml", fields);
    let template = fixture.read("kinds/fact.md");
    let block = template.split("\n## ").next().unwrap();
    fixture.write("kinds/fact.md", block);
    let (code, stdout, stderr) = fixture.save(&["kinds/fact.toml", "kinds/fact.md"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");

    let fact = fixture.new_item("fact", "Oak", &[]);
    let base = fixture.read(&fact);
    // Nothing stands below the heading, so only its own words change.
    let page = |heading: &str| format!("{base}\nOak\n\n## {heading}\n");
    let (allowed, forbidden) = (page("Allowed above"), page("Forbidden above"));
    fixture.write(&fact, &allowed);
    let (code, stdout, stderr) = fixture.save(&[&fact]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(&fact, &forbidden);
    let (code, stdout, _) = fixture.save(&[&fact]);
    assert_eq!(code, Some(1), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[&fact, "--yes", &fact]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_new_version_of_a_fact_is_created_first_and_saved_with_the_old_one() {
    let fixture = Fixture::new();
    let old = fixture.new_item("fact", "Shoe size", &[]);
    assert_eq!(fixture.save(&[&old]).0, Some(0));
    let new = fixture.new_item("fact", "New shoe size", &[&format!("replaces={old}")]);

    // Two current versions are no fact.
    let head = fixture.head();
    let (code, stdout, _) = fixture.save(&[&new]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(
        stdout.starts_with(&format!("{old}:")) && stdout.contains("[K030]"),
        "{stdout}"
    );
    assert_eq!(fixture.head(), head);

    let replaced = fixture
        .read(&old)
        .replace("status: stable", "status: deprecated")
        .replace("superseded_by:", &format!("superseded_by: /{new}"));
    fixture.write(&old, &replaced);
    let (code, stdout, stderr) = fixture.save(&[&new, &old]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_status_that_leaves_proposed_needs_an_answer() {
    let cases = [
        ("stable", &[][..], Some(1)),
        ("stable", &["--yes", JANE][..], Some(0)),
        ("rejected", &["--no", JANE][..], Some(0)),
        ("rejected", &["--yes", JANE][..], Some(1)),
        ("set-aside", &[][..], Some(0)),
        ("deprecated", &[][..], Some(1)),
        ("deprecated", &["--no", JANE][..], Some(1)),
        ("deprecated", &["--withdraw", JANE][..], Some(0)),
    ];
    for (status, options, expected) in cases {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[], "draft"));
        assert_eq!(fixture.save(&[JANE]).0, Some(0));
        let page = jane(&[], status);
        if status == "deprecated" {
            fixture.write("people/jane-d.md", &jane(&[], "stable"));
            assert_eq!(fixture.save(&["people/jane-d.md"]).0, Some(0));
            let by = "superseded_by: /people/jane-d.md";
            fixture.write(JANE, &page.replace("superseded_by:", by));
        } else {
            fixture.write(JANE, &page);
        }
        let mut args = vec!["save", JANE];
        args.extend(options);
        let (code, stdout, stderr) = fixture.kuma(&args);
        assert_eq!(
            code, expected,
            "{status} {options:?}\nstdout: {stdout}\nstderr: {stderr}"
        );
    }
}

/// A project page with `lines` under "Commitments".
fn project(title: &str, lines: &[&str]) -> String {
    format!(
        "---\ntype: project\ntitle: {title}\ndescription: A project.\nx-kuma-aliases: []\nx-kuma-created: 2026-12-01\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }}\nx-kuma-origin: owner\nstatus: stable\nx-kuma-state: active\nsuperseded_by:\n---\n\n## Purpose\n\n## Current state\n\n## Commitments\n\n{}\n\n## People\n\n## Tried and dropped\n\n## Where things live\n\n## Topics\n\n## Entries\n",
        lines.join("\n")
    )
}

const PROJECT: &str = "projects/shed.md";
const OPEN: &str = "- 2026-12-01 | open | Order the boards | owner";
const DROPPED: &str = "- 2026-12-01 | dropped 2026-12-10 | Order the boards | owner";
const DONE: &str = "- 2026-12-01 | done 2026-12-20 | Order the boards | claude";
const DONE_WAITS: &str = "- 2026-12-01 | done 2026-12-20 | Order the boards | claude | proposed";
const OPEN_WAITS: &str = "- 2026-12-01 | open | Order the boards | claude | proposed";

/// Saves the page of the shed with each of `lines` in turn. A proposal in the place of a
/// commitment takes a fact away, so that save needs a yes.
fn hold_in_turn(fixture: &Fixture, lines: &[&str]) {
    for (index, line) in lines.iter().enumerate() {
        fixture.write(PROJECT, &project("Shed", &[line]));
        let yes: Lines = if index > 0 && *line == DONE_WAITS {
            &["--yes", PROJECT]
        } else {
            &[]
        };
        let (code, stdout, stderr) = fixture.save(&[&[PROJECT], yes].concat());
        assert_eq!(code, Some(0), "{line}: {stdout}{stderr}");
    }
}

#[test]
fn a_no_on_a_commitment_puts_back_its_earlier_state() {
    // The lines that the store held in turn, the edit, and the options that fit it.
    let cases: [(&[&str], &str, Lines); 7] = [
        (&[OPEN, DONE_WAITS], OPEN, &["--no", "--withdraw"]),
        (&[OPEN, DONE_WAITS], DONE, &["--yes"]),
        (&[DONE_WAITS], OPEN, &[]),
        (&[OPEN_WAITS], DONE, &[]),
        // The source differs from the one that the store held.
        (
            &[OPEN, DONE_WAITS],
            "- 2026-12-01 | open | Order the boards | claude",
            &[],
        ),
        // A later fact replaced the open state.
        (&[OPEN, DROPPED, DONE_WAITS], OPEN, &[]),
        (
            &[OPEN, DROPPED, DONE_WAITS],
            DROPPED,
            &["--no", "--withdraw"],
        ),
    ];
    for (held, after, fits) in cases {
        for option in ["--yes", "--no", "--withdraw"] {
            let fixture = Fixture::without_remote();
            hold_in_turn(&fixture, held);
            fixture.write(PROJECT, &project("Shed", &[after]));
            let (code, stdout, stderr) = fixture.save(&[PROJECT, option, PROJECT]);
            assert_eq!(
                code,
                Some(i32::from(!fits.contains(&option))),
                "{held:?} -> {after} {option}\nstdout: {stdout}\nstderr: {stderr}"
            );
        }
    }
}

#[test]
fn a_proposed_commitment_that_changes_with_its_yes_takes_two_saves() {
    let message = "projects/shed.md: a proposed commitment loses its mark and changes its state or text in one save; for the owner's yes, remove only the mark and save with --yes, ";
    let open = "- 2026-12-01 | open | Order the boards | claude";
    let reworded = "- 2026-12-01 | open | Order the long boards | claude";
    let restated = "- 2026-12-01 | open | Order the long boards | owner";
    let every: [Lines; 4] = [
        &[],
        &["--yes", PROJECT],
        &["--no", PROJECT],
        &["--withdraw", PROJECT],
    ];
    let fixture = Fixture::without_remote();
    fixture.write(PROJECT, &project("Shed", &[OPEN_WAITS]));
    assert_eq!(fixture.save(&[PROJECT]).0, Some(0));
    let cases = [
        (DONE, &every[..]),
        (reworded, &every[..]),
        // The owner's own commitment can stand in for a refused one, so only the yes is refused.
        (restated, &every[1..2]),
    ];
    for (after, refused) in cases {
        fixture.write(PROJECT, &project("Shed", &[after]));
        for options in refused {
            let (code, stdout, _) = fixture.save(&[&[PROJECT], *options].concat());
            assert_eq!(code, Some(1), "{after} {options:?}: {stdout}");
            assert!(stdout.starts_with(message), "{after} {options:?}: {stdout}");
            assert_eq!(stdout.lines().count(), 1, "{stdout}");
        }
    }
    // A "forget this" frees only what goes away.
    fixture.write(PROJECT, &project("Shed", &[DONE]));
    fixture.write("erased.md", &with_topic(&fixture));
    let (code, stdout, _) = fixture.save(&[PROJECT, "erased.md"]);
    assert_eq!(code, Some(1), "{stdout}");

    for (line, options) in [(open, &["--yes", PROJECT][..]), (DONE, &[])] {
        fixture.write(PROJECT, &project("Shed", &[line]));
        let (code, stdout, stderr) = fixture.save(&[&[PROJECT], options].concat());
        assert_eq!(code, Some(0), "{line}: {stdout}{stderr}");
    }
}

#[test]
fn a_proposed_commitment_that_moves_leaves_no_other_state_behind() {
    let barn = "projects/barn.md";
    for (after, expected) in [(DROPPED, 1), (OPEN, 0)] {
        let fixture = Fixture::without_remote();
        hold_in_turn(&fixture, &[OPEN, DONE_WAITS]);
        fixture.write(PROJECT, &project("Shed", &[after]));
        fixture.write(barn, &project("Barn", &[DONE_WAITS]));
        let (code, stdout, stderr) = fixture.save(&[PROJECT, barn]);
        assert_eq!(code, Some(expected), "{after}: {stdout}{stderr}");
    }
}

/// A history item of Jane's page with `lines` under "Agreed".
fn history(lines: &[&str]) -> String {
    format!(
        "---\ntype: history\ntitle: Jane Doe, older lines\ndescription: Older lines of the page.\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }}\nx-kuma-origin: owner\nx-kuma-page: {JANE}\n---\n\nOlder lines of [Jane Doe](../{JANE}).\n\n## Agreed\n\n{}\n",
        lines.join("\n")
    )
}

const HISTORY: &str = "history/people-jane-doe-1.md";

/// `erased.md` with one more topic.
fn with_topic(fixture: &Fixture) -> String {
    let erased = fixture.read("erased.md");
    format!("{}\n\n- 2026-12-20 | A topic. | owner\n", erased.trim_end())
}

#[test]
fn a_moved_or_erased_proposal_needs_no_answer() {
    for origin in ["owner", "claude"] {
        let from = |page: String| {
            page.replace("x-kuma-origin: owner", &format!("x-kuma-origin: {origin}"))
        };
        let fixture = Fixture::new();
        fixture.write(JANE, &from(jane(&[SHED, TEA], "stable")));
        let yes: Lines = if origin == "claude" {
            &["--yes", JANE]
        } else {
            &[]
        };
        assert_eq!(fixture.save(&[&[JANE], yes].concat()).0, Some(0));
        fixture.write(JANE, &from(jane(&[SHED], "stable")));
        fixture.write(HISTORY, &from(history(&[TEA])));
        let (code, stdout, stderr) = fixture.save(&[JANE, HISTORY]);
        assert_eq!(code, Some(0), "{origin}, moved\n{stdout}{stderr}");

        fixture.write(JANE, &from(jane(&[], "stable")));
        fixture.write("erased.md", &with_topic(&fixture));
        let (code, stdout, stderr) = fixture.save(&[JANE, "erased.md"]);
        assert_eq!(code, Some(0), "{origin}, erased\n{stdout}{stderr}");
    }
}

#[test]
fn a_merge_of_two_pages_about_one_person_needs_no_answer() {
    let mail = "- 2026-12-18 | She sent an offer. | <https://example.org/m/1>";
    let oak = "- 2026-12-17 | She likes oak. | claude";
    let double = "people/jane-d.md";
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[TEA], "stable"));
    fixture.write(double, &jane(&[SHED, mail, oak], "stable"));
    let (code, stdout, stderr) = fixture.save(&[JANE, double, "--yes", double]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(JANE, &jane(&[SHED, TEA, mail, oak], "stable"));
    let replaced =
        jane(&[], "deprecated").replace("superseded_by:", &format!("superseded_by: /{JANE}"));
    fixture.write(double, &replaced);
    let (code, stdout, stderr) = fixture.save(&[JANE, double]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_proposal_that_moves_and_stays_without_its_mark_needs_an_answer() {
    let edited = "- 2026-12-20 | She builds the shed in April. | claude";
    for left in [SHED_YES, edited] {
        let fixture = with_jane(&[SHED]);
        fixture.write(JANE, &jane(&[left], "stable"));
        fixture.write(HISTORY, &history(&[SHED]));
        let head = fixture.head();
        let (code, stdout, _) = fixture.save(&[JANE, HISTORY]);
        assert_eq!(code, Some(1), "{left}: {stdout}");
        assert_eq!(fixture.head(), head);
        let (code, stdout, stderr) = fixture.save(&[JANE, HISTORY, "--yes", JANE]);
        assert_eq!(code, Some(0), "{left}: {stdout}{stderr}");
    }
}

#[test]
fn a_proposal_that_loses_its_mark_on_the_way_is_refused_with_every_answer() {
    let options: [Lines; 4] = [
        &[],
        &["--yes", JANE],
        &["--no", JANE],
        &["--withdraw", JANE],
    ];
    for deleted in [false, true] {
        for options in options {
            let fixture = with_jane(&[SHED]);
            if deleted {
                fs::remove_file(fixture.store().join(JANE)).unwrap();
            } else {
                fixture.write(JANE, &jane(&[], "stable"));
            }
            let ann = "people/ann-bee.md";
            fixture.write(
                ann,
                &jane(&[SHED_OWNER], "stable").replace("Jane Doe", "Ann Bee"),
            );
            let (code, stdout, _) = fixture.save(&[&[JANE, ann], options].concat());
            assert_eq!(code, Some(1), "{deleted} {options:?}: {stdout}");
            assert!(
                stdout.starts_with("people/jane-doe.md: a proposal goes away here, and "),
                "{deleted} {options:?}: {stdout}"
            );
            assert_eq!(stdout.lines().count(), 1, "{stdout}");
        }
    }
}

#[test]
fn a_deleted_file_that_waits_needs_a_no_or_a_withdrawal() {
    let line_waits = jane(&[SHED], "stable");
    let item_waits = jane(&[], "draft");
    let set_aside = jane(&[], "set-aside");
    let nothing_waits = jane(&[SHED_OWNER], "stable");
    let cases: [(&str, Lines, i32); 13] = [
        (&line_waits, &[], 1),
        (&line_waits, &["--yes", JANE], 1),
        (&line_waits, &["--no", JANE], 0),
        (&line_waits, &["--withdraw", JANE], 0),
        (&item_waits, &[], 1),
        (&item_waits, &["--no", JANE], 0),
        (&item_waits, &["--withdraw", JANE], 0),
        (&set_aside, &[], 1),
        (&set_aside, &["--no", JANE], 0),
        (&set_aside, &["--withdraw", JANE], 0),
        (&nothing_waits, &[], 1),
        (&nothing_waits, &["--yes", JANE], 0),
        (&nothing_waits, &["--no", JANE], 1),
    ];
    for (page, options, expected) in cases {
        let fixture = Fixture::new();
        fixture.write(JANE, page);
        assert_eq!(fixture.save(&[JANE]).0, Some(0));
        fs::remove_file(fixture.store().join(JANE)).unwrap();
        let (code, stdout, stderr) = fixture.save(&[&[JANE], options].concat());
        assert_eq!(code, Some(expected), "{options:?} {page}\n{stdout}{stderr}");
    }

    // Another item of the same title is no copy of the proposal when it is a fact already, or waits.
    let other = "people/jane-d.md";
    for (before, after) in [(Some("stable"), "stable"), (None, "draft")] {
        let fixture = Fixture::new();
        fixture.write(JANE, &item_waits);
        if let Some(status) = before {
            fixture.write(other, &jane(&[], status));
            assert_eq!(fixture.save(&[other]).0, Some(0));
        }
        assert_eq!(fixture.save(&[JANE]).0, Some(0));
        fs::remove_file(fixture.store().join(JANE)).unwrap();
        fixture.write(other, &jane(&[TEA], after));
        let (code, stdout, stderr) = fixture.save(&[JANE, other, "--withdraw", JANE]);
        assert_eq!(code, Some(0), "{before:?} -> {after}\n{stdout}{stderr}");
    }

    // The same deletions need no option in a "forget this".
    for page in [&line_waits, &item_waits] {
        let fixture = Fixture::new();
        fixture.write(JANE, page);
        assert_eq!(fixture.save(&[JANE]).0, Some(0));
        fs::remove_file(fixture.store().join(JANE)).unwrap();
        fixture.write("erased.md", &with_topic(&fixture));
        let (code, stdout, stderr) = fixture.save(&[JANE, "erased.md"]);
        assert_eq!(code, Some(0), "{page}\n{stdout}{stderr}");
    }
}

#[test]
fn a_fact_takes_a_new_date_freely_and_other_words_with_a_yes() {
    for (origin, source, yes) in [
        (
            "external",
            "<https://example.org/m/1>",
            &["--yes", JANE][..],
        ),
        ("claude", "claude", &["--yes", JANE]),
        ("owner", "owner", &[]),
    ] {
        let page = |date: &str, text: &str| {
            let line = format!("- {date} | {text} | {source}");
            jane(&[&line], "stable")
                .replace("x-kuma-origin: owner", &format!("x-kuma-origin: {origin}"))
        };
        let fixture = Fixture::new();
        fixture.write(JANE, &page("2026-12-18", "She asks for 10 euro."));
        let (code, stdout, stderr) = fixture.save(&[&[JANE], yes].concat());
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        fixture.write(JANE, &page("2026-12-20", "She asks for 10 euro."));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(0), "{source}: {stdout}{stderr}");
        fixture.write(JANE, &page("2026-12-20", "She asks for 12 euro."));
        let (code, stdout, _) = fixture.save(&[JANE]);
        assert_eq!(code, Some(1), "{source}: {stdout}");
        assert_eq!(fixture.save(&[JANE, "--no", JANE]).0, Some(1), "{source}");
        let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
        assert_eq!(code, Some(0), "{source}: {stdout}{stderr}");
        let messages = git(&fixture.store(), &["log", "--format=%B"]);
        let confirmed = messages.matches("Yes: people/jane-doe.md\n");
        assert_eq!(confirmed.count(), 1 + usize::from(source != "owner"));
    }
}

/// Saves `before` as `path`, then `after` without an option and, when that is refused, with a yes.
fn assert_words(path: &str, before: &str, after: &str, needs_yes: bool) {
    let fixture = Fixture::without_remote();
    fixture.write(path, before);
    let (code, stdout, stderr) = fixture.save(&[path]);
    assert_eq!(code, Some(0), "{before}\n{stdout}{stderr}");
    if after.is_empty() {
        fs::remove_file(fixture.store().join(path)).unwrap();
    } else {
        fixture.write(path, after);
    }
    let (code, stdout, stderr) = fixture.save(&[path]);
    let case = format!("{after}\n{stdout}{stderr}");
    assert_eq!(code, Some(i32::from(needs_yes)), "{case}");
    if needs_yes {
        let start = format!("{path}: the change takes away or changes the words of a fact");
        assert!(stdout.starts_with(&start), "{case}");
        assert_eq!(fixture.save(&[path, "--no", path]).0, Some(1), "{case}");
        let (code, stdout, stderr) = fixture.save(&[path, "--yes", path]);
        assert_eq!(code, Some(0), "{after}\n{stdout}{stderr}");
        let message = last_message(&fixture.store());
        assert!(message.ends_with(&format!("\nYes: {path}")), "{message}");
    }
}

const LARCH: &str = "decisions/2026-12-20-use-larch.md";

/// A decision that the owner stated.
fn decision() -> String {
    "---\ntype: decision\ntitle: Use larch\ndescription: The shed gets larch.\nx-kuma-aliases: []\nx-kuma-created: 2026-12-20\ngenerated: { by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }\nx-kuma-origin: owner\nstatus: stable\nverified: { by: \"human:owner\", at: 2026-12-20 }\nx-kuma-decided: 2026-12-20\nsuperseded_by:\n---\n\n## Decision\n\nLarch for the walls.\n\n## Reason\n\nIt lasts without\ntreatment.\n\n## Options rejected\n\n- Pine: it rots.\n\n## Evidence\n\n## People\n\n## Topics\n".to_owned()
}

#[test]
fn the_words_of_a_decision_change_only_with_a_yes() {
    let old = decision();
    for (from, to, needs_yes) in [
        ("title: Use larch", "title: Use oak", true),
        ("The shed gets larch.", "The house gets larch.", true),
        ("Larch for the walls.", "Larch for the roof.", true),
        ("- Pine: it rots.\n", "", true),
        ("## Evidence\n", "## Evidence\n\nThe owner said so.\n", true),
        // The same words under a heading that turns them around.
        (
            "Larch for the walls.\n\n## Reason\n\nIt lasts without\ntreatment.\n\n## Options rejected\n\n- Pine: it rots.",
            "Pine: it rots.\n\n## Reason\n\nIt lasts without\ntreatment.\n\n## Options rejected\n\n- Larch for the walls.",
            true,
        ),
        ("status: stable", "status: rejected", true),
        ("status: stable", "status: draft", true),
        // The same words in another form, a link, and the fields that Claude keeps.
        (
            "It lasts without\ntreatment.",
            "It lasts without treatment.",
            false,
        ),
        (
            "Larch for the walls.",
            "[Larch](../hot.md) for the walls.",
            false,
        ),
        (
            "## Topics\n",
            "## Topics\n\n- [The core](../hot.md)\n",
            false,
        ),
        (
            "verified: { by: \"human:owner\", at: 2026-12-20 }",
            "verified: { by: \"human:owner\", at: 2026-12-19 }",
            false,
        ),
        ("x-kuma-aliases: []", "x-kuma-aliases: [cladding]", false),
    ] {
        assert!(old.contains(from), "{from}");
        assert_words(LARCH, &old, &old.replace(from, to), needs_yes);
    }
    assert_words(LARCH, &old, "", true);
    // What waits or was refused can change, because it is no fact.
    for status in ["draft", "set-aside", "rejected"] {
        let waits = old.replace("status: stable", &format!("status: {status}"));
        assert_words(LARCH, &waits, &waits.replace("walls", "roof"), false);
    }
}

#[test]
fn text_that_only_looks_like_a_dated_line_changes_with_a_yes() {
    // A free section takes any text, so such an item can end in something else than a source.
    for (before, after) in [
        (
            "- 2026-12-10 | Pay Ann | not before May",
            "- 2026-12-10 | Pay Ann | not before June",
        ),
        (
            "- 2026-12-10 | Pay Ann. | owner\n\n  Not before May.",
            "- 2026-12-10 | Pay Ann. | owner\n\n  Not before June.",
        ),
        (
            "Use oak.",
            "Use oak.\n\n- But only | when he agrees | <https://example.org/a> | claimed",
        ),
        (
            "Use oak.",
            "Use oak.\n\n- 2026-12-20 | Pine is best. | owner | claimed",
        ),
    ] {
        let of = |text: &str| decision().replace("Larch for the walls.", text);
        assert_words(LARCH, &of(before), &of(after), true);
    }
}

/// Each pair of texts reads differently, or the same when no yes is needed.
#[test]
fn the_words_of_a_fact_are_what_a_reader_sees() {
    for (before, after, needs_yes) in [
        ("24. december we rest.", "27. december we rest.", true),
        (
            "- 2026-12-20 | - 5 degrees | owner",
            "- 2026-12-20 | 5 degrees | owner",
            true,
        ),
        (
            "- 2026-12-20 | Ask Ann. | owner",
            "- 2026-12-20 | Ask **[Ann](../hot.md)**. | owner",
            false,
        ),
        (
            "It must stand in\n2027. It is for tools.",
            "It must stand in\n2029. It is for tools.",
            true,
        ),
        (
            "- [ ] The boards are paid.",
            "- [x] The boards are paid.",
            true,
        ),
        ("1. Oak\n2. Pine", "1. Pine\n2. Oak", true),
        ("Use oak.", "Use oak.\n\n> ### All above is void", true),
        ("Use oak.", "~~Use oak.~~", true),
        // A first word that is a state makes no commitment of other text.
        (
            "- 2026-12-01 | open relationship | Ann and Bo | owner",
            "- 2026-12-01 | open conflict | Ann and Bo | owner",
            true,
        ),
        // `<!-->` is a whole comment.
        ("Use oak.", "Use oak.\n\n<!--> Not oak. -->", true),
        ("Use oak.", "### [Refused](../hot.md)\n\nUse oak.", true),
        ("Use ~~oak.~~", "~~Use oak.~~", true),
        ("- Beer\n  - Wine", "- Beer\n- Wine", true),
        ("3. Oak", "4. Oak", true),
        (
            "- Allowed:\n  - Beer\n- Forbidden:\n  - Wine",
            "- Allowed:\n  - Wine\n- Forbidden:\n  - Beer",
            true,
        ),
        (
            "### Approved\n\nOak boards.\n\n### Refused\n\nPine boards.",
            "### Approved\n\nPine boards.\n\n### Refused\n\nOak boards.",
            true,
        ),
        (
            "Put `<!-- noindex -->` there.",
            "Put `<!-- index -->` there.",
            true,
        ),
        ("Call `run[0](10)` first.", "Call `run[0](20)` first.", true),
        ("Pays [net](10 euro).", "Pays [net](90 euro).", true),
        ("Use oak.", "Use **oak**.", false),
        (
            "Use oak.",
            "Use [oak](https://example.org/Oak_(tree)).",
            false,
        ),
        (
            "Use oak.",
            "Use [oak][1].\n\n[1]: https://example.org/oak",
            false,
        ),
        ("Use oak.", "Use oak.\n\n- <https://example.org/oak>", false),
        ("Use oak.", "Use oak. <!-- Checked. -->", false),
        (
            "| A | B |\n|---|---|\n| 1 | 2 |",
            "|A|B|\n|-|-|\n|1|2|",
            false,
        ),
    ] {
        let of = |text: &str| decision().replace("Larch for the walls.", text);
        assert_words(LARCH, &of(before), &of(after), needs_yes);
    }
    let refused = decision().replace(
        "- Pine: it rots.",
        "### Refused by the owner\n\n- Pine: it rots.",
    );
    assert_words(LARCH, &decision(), &refused, true);
    let heading = decision().replace("## People\n", "### All above is void\n\n## People\n");
    assert_words(LARCH, &decision(), &heading, true);
    // The date and the source of a dated line stay free where a section has other text too.
    let line = "- 2026-12-01 | Oak is best. | claude";
    let dated = |line: &str| decision().replace("Larch for the walls.", line);
    let fixture = Fixture::without_remote();
    fixture.write(LARCH, &dated(line));
    assert_eq!(fixture.save(&[LARCH, "--yes", LARCH]).0, Some(0));
    fixture.write(LARCH, &dated("- 2026-12-05 | Oak is best. | claude"));
    let (code, stdout, stderr) = fixture.save(&[LARCH]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    // What looks like a comment inside code is text in a dated line too.
    let code_line = "- 2026-12-05 | Put `<!-- noindex -->` there. | owner";
    let fixture = with_jane(&[code_line]);
    fixture.write(
        JANE,
        &jane(&[&code_line.replace("noindex", "index")], "stable"),
    );
    let (code, stdout, _) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}");
}

#[test]
fn a_page_loses_no_fact_through_its_status() {
    let old = project("Shed", &[OPEN]).replace("## Purpose\n", "## Purpose\n\nDry tools.\n");
    for status in ["draft", "rejected"] {
        let new = old.replace("status: stable", &format!("status: {status}"));
        assert_words(PROJECT, &old, &new, true);
    }
}

#[test]
fn only_a_fact_that_leaves_a_current_page_moves_without_a_yes() {
    let barn = "projects/barn.md";
    let with = |title: &str, purpose: &str| {
        project(title, &[OPEN]).replace("## Purpose\n", &format!("## Purpose\n\n{purpose}\n"))
    };
    let shed = with("Shed", "Dry tools.");
    let waits = shed.replace("status: stable", "status: draft");
    let touched = |text: &str| text.replace("description: A project.", "description: A shed.");
    let empty = project("Barn", &[OPEN]);
    for (from, to, barn_before, barn_after, expected) in [
        // It leaves the one page for the other.
        (
            &shed,
            project("Shed", &[OPEN]),
            empty.clone(),
            with("Barn", "Dry tools."),
            0,
        ),
        // It stays where it was, so the other page only copies it.
        (
            &shed,
            touched(&shed),
            empty.clone(),
            with("Barn", "Dry tools."),
            1,
        ),
        // Another heading can turn the words around.
        (
            &shed,
            project("Shed", &[OPEN]),
            empty.clone(),
            empty.replace(
                "## Where things live\n",
                "## Where things live\n\nDry tools.\n",
            ),
            1,
        ),
        // A guess on a page that waits is no fact.
        (
            &waits,
            project("Shed", &[OPEN]).replace("status: stable", "status: draft"),
            empty.clone(),
            with("Barn", "Dry tools."),
            1,
        ),
    ] {
        let fixture = Fixture::without_remote();
        fixture.write(PROJECT, from);
        fixture.write(barn, &barn_before);
        assert_eq!(fixture.save(&[PROJECT, barn]).0, Some(0));
        fixture.write(PROJECT, &to);
        fixture.write(barn, &barn_after);
        let (code, stdout, stderr) = fixture.save(&[PROJECT, barn]);
        assert_eq!(code, Some(expected), "{to}{barn_after}\n{stdout}{stderr}");
    }
    // A page that waits holds no fact, so a text that moves there goes away.
    let fixture = Fixture::without_remote();
    fixture.write(PROJECT, &shed);
    assert_eq!(fixture.save(&[PROJECT]).0, Some(0));
    fixture.write(PROJECT, &project("Shed", &[OPEN]));
    fixture.write(
        barn,
        &with("Barn", "Dry tools.").replace("status: stable", "status: draft"),
    );
    assert_eq!(fixture.save(&[PROJECT, barn]).0, Some(1));
}

#[test]
fn a_dated_line_that_another_page_keeps_is_no_fact_of_this_page() {
    let ann = "people/ann-bee.md";
    let line = "- 2026-12-18 | Vegetarian. | owner";
    let guess = "- 2026-12-19 | Vegetarian. | claude";
    let of_ann = |lines: &[&str]| jane(lines, "stable").replace("Jane Doe", "Ann Bee");
    for (left, expected) in [(vec![line.replace("18", "19")], 1), (vec![], 0)] {
        let fixture = with_jane(&[line]);
        fixture.write(ann, &of_ann(&[]));
        assert_eq!(fixture.save(&[ann]).0, Some(0));
        let left: Vec<&str> = left.iter().map(String::as_str).collect();
        fixture.write(JANE, &jane(&left, "stable"));
        fixture.write(ann, &of_ann(&[guess]));
        let (code, stdout, stderr) = fixture.save(&[JANE, ann]);
        assert_eq!(code, Some(expected), "{left:?}\n{stdout}{stderr}");
    }
}

#[test]
fn a_page_with_a_proposal_and_a_fact_goes_away_in_two_saves() {
    let fact = "- 2026-12-18 | A carpenter. | owner";
    let fixture = with_jane(&[SHED, fact]);
    fs::remove_file(fixture.store().join(JANE)).unwrap();
    for option in ["--yes", "--withdraw"] {
        let (code, stdout, _) = fixture.save(&[JANE, option, JANE]);
        assert_eq!(code, Some(1), "{option}: {stdout}");
        assert!(
            stdout.contains("a proposal and the words of a fact"),
            "{stdout}"
        );
    }
    fixture.write(JANE, &jane(&[fact], "stable"));
    assert_eq!(fixture.save(&[JANE, "--withdraw", JANE]).0, Some(0));
    fs::remove_file(fixture.store().join(JANE)).unwrap();
    let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

/// The section that says which item a decision replaces, and the one after it.
fn replaces(path: &str) -> String {
    format!("## Replaces\n\n- [The old one](../{path})\n\n## People\n")
}

#[test]
fn a_reason_of_a_relation_needs_a_yes_and_a_link_alone_does_not() {
    let topics = "## Topics\n";
    let with = |line: &str| {
        let section = format!("## Rests on\n\n{line}\n\n{topics}");
        jane(&[], "stable").replace(topics, &section)
    };
    let bare = jane(&[], "stable").replace(topics, &format!("## Rests on\n\n{topics}"));
    let link = with("- [Letter](../sources/2026-12-20-letter.md)");
    let reason = with("- [Letter](../sources/2026-12-20-letter.md): her new address");
    let other = with("- [Letter](../sources/2026-12-20-letter.md): her old address");
    let title = with("- [A letter](../sources/2026-12-20-letter.md): her new address");
    for (what, before, after, needs_yes) in [
        ("a link comes", &bare, &link, false),
        ("a link goes", &link, &bare, false),
        ("a reason comes", &link, &reason, true),
        ("another reason", &reason, &other, true),
        ("a reason goes", &reason, &link, true),
        ("a relation goes with its reason", &reason, &bare, true),
        ("the words of the link change", &reason, &title, false),
    ] {
        let fixture = Fixture::without_remote();
        let letter = fixture.new_item("source", "Letter", &[]);
        fixture.write(JANE, before);
        let (code, stdout, stderr) = fixture.save(&[JANE, &letter]);
        assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        fixture.write(JANE, after);
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        let expected = Some(i32::from(needs_yes));
        assert_eq!(code, expected, "{what}: {stdout}{stderr}");
        if needs_yes {
            let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
            assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        }
    }
}

/// The decision with these lines under "Project" and "Rests on".
fn decision_with(project: &str, rests_on: &str) -> String {
    let sections = format!("## Project\n\n{project}\n## Rests on\n\n{rests_on}\n## People\n");
    decision().replace("## People\n", &sections)
}

/// What a save prints about a file that lost one statement under a yes, after the path.
const ONE_STATEMENT: &str = "1 statement went away, got other words or got a mark; check that the owner wanted it, or put it back";

#[test]
fn a_save_prints_each_relation_that_went_away() {
    let oak = "decisions/2026-12-20-use-oak.md";
    let [shed, barn] = ["projects/shed.md", "projects/barn.md"];
    let link = |path: &str| format!("- [It](../{path})\n");
    let why = |path: &str| format!("- [It](../{path}): it is dry\n");
    let both = link(shed) + &link(barn);
    let empty = decision_with("", "");
    let gone = |path: &str, section: &str, target: &str| {
        format!("{path}: the section `{section}` no longer links to {target}\n")
    };
    // The two decisions before and after, the answer, and what the save prints.
    for (what, before, after, answer, expected) in [
        (
            "a link goes",
            [decision_with("", &both), empty.clone()],
            [decision_with("", &link(barn)), empty.clone()],
            &[][..],
            gone(LARCH, "Rests on", shed),
        ),
        (
            "a link goes with its reason",
            [decision_with(&why(shed), ""), empty.clone()],
            [empty.clone(), empty.clone()],
            &["--yes", LARCH],
            format!("{LARCH}: {ONE_STATEMENT}\n") + &gone(LARCH, "Project", shed),
        ),
        (
            "a link leads to another file",
            [decision_with("", &link(shed)), empty.clone()],
            [decision_with("", &link(barn)), empty.clone()],
            &[],
            gone(LARCH, "Rests on", shed),
        ),
        (
            "a link moves to another section",
            [decision_with("", &link(shed)), empty.clone()],
            [decision_with(&link(shed), ""), empty.clone()],
            &[],
            String::new(),
        ),
        (
            "a link moves to another item",
            [decision_with("", &link(shed)), empty.clone()],
            [empty.clone(), decision_with("", &link(shed))],
            &[],
            gone(LARCH, "Rests on", shed),
        ),
        (
            "another item had the link all along",
            [
                decision_with("", &link(shed)),
                decision_with("", &link(shed)),
            ],
            [
                empty.clone(),
                decision_with("", &(link(shed) + &link(barn))),
            ],
            &[],
            gone(LARCH, "Rests on", shed),
        ),
        (
            "a link gets a reason and another place",
            [decision_with("", &both), empty.clone()],
            [decision_with("", &(link(barn) + &why(shed))), empty.clone()],
            &["--yes", LARCH],
            String::new(),
        ),
        (
            "an item goes",
            [
                decision_with("", &link(barn)),
                decision_with(&link(shed), &link(barn)),
            ],
            [decision_with("", &link(barn)), String::new()],
            &["--yes", oak],
            format!("{oak}: this save deleted the file\n{oak}: {ONE_STATEMENT}\n"),
        ),
    ] {
        let fixture = Fixture::without_remote();
        fixture.write(shed, &project("Shed", &[]));
        fixture.write(barn, &project("Barn", &[]));
        let write = |[larch, other]: &[String; 2]| {
            fixture.write(LARCH, larch);
            if other.is_empty() {
                fs::remove_file(fixture.store().join(oak)).unwrap();
            } else {
                let other = other.replace("walls", "roof") + "\nIt is long.\n";
                fixture.write(oak, &other);
            }
        };
        write(&before);
        let (code, stdout, stderr) = fixture.save(&[shed, barn, LARCH, oak]);
        assert_eq!((code, stdout.as_str()), (Some(0), ""), "{what}: {stderr}");
        write(&after);
        let (code, stdout, stderr) = fixture.save(&[&[LARCH, oak][..], answer].concat());
        assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        assert_eq!(stdout, expected, "{what}");
    }
}

#[test]
fn a_link_in_the_history_of_a_page_hides_no_relation_that_went_away() {
    let kind = "kinds/person.toml";
    let section =
        "\n[[sections]]\nname = \"Works on\"\nlines = \"relation\"\nabout = \"One project.\"\n";
    let john = "people/john-roe.md";
    let line = "- 2026-12-01 | Works on [Shed](../projects/shed.md) | owner\n";
    let gone = format!("{JANE}: the section `Works on` no longer links to {PROJECT}\n");
    // The page of the history item, its line in the last save, and what the save prints.
    for (page, before, expected) in [
        (JANE, None, &*gone),
        (john, None, &*gone),
        (JANE, Some(line), &*gone),
    ] {
        let fixture = Fixture::without_remote();
        fixture.write(kind, &(fixture.read(kind) + section));
        fixture.write(PROJECT, &project("Shed", &[]));
        fixture.write(john, &jane(&[], "stable").replace("Jane Doe", "John Roe"));
        let with = |lines: &str| jane(&[], "stable") + "\n## Works on\n" + lines;
        fixture.write(JANE, &with("\n- [Shed](../projects/shed.md)\n"));
        let stem = page.trim_end_matches(".md").replace('/', "-");
        let history = format!("history/{stem}-1.md");
        let item = |lines: &str| {
            format!(
                "---\ntype: history\ntitle: Older lines\ndescription: Older lines.\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }}\nx-kuma-origin: owner\nx-kuma-page: {page}\n---\n\nOlder lines of [The page](../{page}).\n\n## Entries\n\n{lines}"
            )
        };
        let other = "- 2026-12-02 | Has a van | owner\n";
        let mut files = vec![kind, PROJECT, john, JANE];
        if let Some(line) = before {
            fixture.write(&history, &item(line));
            files.push(&history);
        }
        let (code, stdout, stderr) = fixture.save(&files);
        assert_eq!(code, Some(0), "{page} {before:?}: {stdout}{stderr}");
        fixture.write(JANE, &with(""));
        fixture.write(&history, &item(&(other.to_owned() + line)));
        let (code, stdout, stderr) = fixture.save(&[JANE, &history]);
        assert_eq!(code, Some(0), "{page} {before:?}: {stdout}{stderr}");
        assert_eq!(stdout, expected, "{page} {before:?}");
    }
}

#[test]
fn a_source_that_leaves_a_relation_of_a_topic_page_is_named_once() {
    let fixture = Fixture::without_remote();
    let kind = "kinds/concept.toml";
    let section =
        "\n[[sections]]\nname = \"Rests on\"\nlines = \"relation\"\nabout = \"Sources.\"\n";
    fixture.write(kind, &(fixture.read(kind) + section));
    let letter = fixture.new_item("source", "Letter", &[]);
    let page = topic("", "");
    let linked = format!("{page}\n## Rests on\n\n- [Letter](../{letter})\n");
    fixture.write(TOPIC, &linked);
    let (code, stdout, stderr) = fixture.save(&[kind, &letter, TOPIC]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
    fixture.write(TOPIC, &page);
    let (code, stdout, stderr) = fixture.save(&[TOPIC]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let expected = format!("{TOPIC}: the section `Rests on` no longer links to {letter}\n");
    assert_eq!(stdout, expected);
}

#[test]
fn a_relation_follows_a_renamed_or_deleted_file_without_a_message() {
    let fixture = Fixture::without_remote();
    let letter = fixture.new_item("source", "Letter", &[]);
    let mail = fixture.new_item("source", "Mail", &[]);
    let link = |path: &str| format!("- [It](../{path})\n");
    fixture.write(LARCH, &decision_with("", &(link(&letter) + &link(&mail))));
    let (code, stdout, stderr) = fixture.save(&[&letter, &mail, LARCH]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
    let renamed = "sources/2026-12-20-old-letter.md";
    fixture.write(renamed, &fixture.read(&letter));
    for path in [&letter, &mail] {
        fs::remove_file(fixture.store().join(path)).unwrap();
    }
    fixture.write(LARCH, &decision_with("", &link(renamed)));
    let (code, stdout, stderr) = fixture.save(&[&letter, &mail, renamed, LARCH]);
    assert_eq!(code, Some(0), "{stderr}");
    // Under its old name, the letter is gone too.
    let deleted = [&letter, &mail].map(|path| format!("{path}: this save deleted the file\n"));
    assert_eq!(stdout, deleted.concat());
}

#[test]
fn a_reason_needs_a_yes_when_its_link_leads_to_another_file() {
    let fixture = Fixture::without_remote();
    let [shed, barn] = ["projects/shed.md", "projects/barn.md"];
    fixture.write(shed, &project("Shed", &[]));
    fixture.write(barn, &project("Barn", &[]));
    let with = |path: &str| decision_with("", &format!("- [It](../{path}): it is dry\n"));
    fixture.write(LARCH, &with(shed));
    assert_eq!(fixture.save(&[shed, barn, LARCH]).0, Some(0));
    fixture.write(LARCH, &with(barn));
    let (code, stdout, _) = fixture.save(&[LARCH]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(stdout.contains("the reason of a link"), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[LARCH, "--yes", LARCH]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn no_status_becomes_stable_without_a_yes() {
    for before in ["draft", "set-aside", "rejected"] {
        let fixture = Fixture::without_remote();
        fixture.write(JANE, &jane(&[], before));
        assert_eq!(fixture.save(&[JANE]).0, Some(0), "{before}");
        fixture.write(JANE, &jane(&[], "stable"));
        let (code, stdout, _) = fixture.save(&[JANE]);
        assert_eq!(code, Some(1), "{before}: {stdout}");
        assert!(stdout.contains("--yes"), "{before}: {stdout}");
        let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
        assert_eq!(code, Some(0), "{before}: {stdout}{stderr}");
    }
}

#[test]
fn a_decision_is_replaced_without_a_yes_only_by_a_current_one() {
    let oak = "decisions/2026-12-21-use-oak.md";
    let old = decision()
        .replace("status: stable", "status: deprecated")
        .replace("superseded_by:", &format!("superseded_by: /{oak}"));
    let new = decision()
        .replace("## People\n", &replaces(LARCH))
        .replace("2026-12-20", "2026-12-21")
        .replace("2026-12-21-use-larch", "2026-12-20-use-larch")
        .replace("Larch for", "Oak for");
    let waits = new.replace("status: stable", "status: draft");
    for (new, old, expected) in [
        (&new, old.clone(), 0),
        (&waits, old.clone(), 1),
        (
            &new,
            old.replace("status: deprecated", "status: rejected"),
            1,
        ),
        (&new, old.replace(oak, "hot.md"), 1),
        // It says itself what it replaces.
        (
            &new.replace(&replaces(LARCH), "## People\n"),
            old.clone(),
            1,
        ),
        // The words of the old one stay as they were.
        (&new, old.replace("walls", "roof"), 1),
    ] {
        let fixture = Fixture::without_remote();
        fixture.write(LARCH, &decision());
        assert_eq!(fixture.save(&[LARCH]).0, Some(0));
        fixture.write(LARCH, &old);
        fixture.write(oak, new);
        let (code, stdout, stderr) = fixture.save(&[LARCH, oak]);
        assert_eq!(code, Some(expected), "{new}{old}\n{stdout}{stderr}");
    }
}

#[test]
fn a_decision_that_replaces_another_one_does_not_replace_this_one_without_a_yes() {
    let (oak, pine) = [
        "decisions/2026-12-21-use-oak.md",
        "decisions/2026-12-20-use-pine.md",
    ]
    .into();
    let left = |text: &str| {
        text.replace("status: stable", "status: deprecated")
            .replace("superseded_by:", &format!("superseded_by: /{oak}"))
    };
    let other = decision()
        .replace("Larch for", "Pine for")
        .replace("title: Use larch", "title: Use pine");
    let new = decision()
        .replace("## People\n", &replaces(pine))
        .replace("2026-12-20", "2026-12-21")
        .replace("2026-12-21-use-pine", "2026-12-20-use-pine")
        .replace("Larch for", "Oak for")
        .replace("title: Use larch", "title: Use oak");
    let fixture = Fixture::without_remote();
    fixture.write(LARCH, &decision());
    fixture.write(pine, &other);
    assert_eq!(fixture.save(&[LARCH, pine]).0, Some(0));
    fixture.write(oak, &new);
    fixture.write(pine, &left(&other));
    let (code, stdout, stderr) = fixture.save(&[oak, pine]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(LARCH, &left(&decision()));
    let (code, stdout, _) = fixture.save(&[LARCH, oak]);
    assert_eq!(code, Some(1), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[LARCH, oak, "--yes", LARCH]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_page_is_replaced_without_a_yes_only_by_the_item_that_it_names() {
    let [ann, bo] = ["people/ann-bee.md", "people/bo-dee.md"];
    let page = |title: &str| jane(&[], "stable").replace("Jane Doe", title);
    let left = jane(&[], "deprecated").replace("superseded_by:", &format!("superseded_by: /{ann}"));
    for (beside, expected) in [(ann, 0), (bo, 1)] {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[], "stable"));
        fixture.write(ann, &page("Ann Bee"));
        fixture.write(bo, &page("Bo Dee"));
        assert_eq!(fixture.save(&[JANE, ann, bo]).0, Some(0));
        fixture.write(JANE, &left);
        let touched = fixture
            .read(beside)
            .replace("x-kuma-aliases: []", "x-kuma-aliases: [Bee]");
        fixture.write(beside, &touched);
        let (code, stdout, stderr) = fixture.save(&[JANE, beside]);
        assert_eq!(code, Some(expected), "{beside}: {stdout}{stderr}");
    }
}

#[test]
fn two_items_with_the_same_words_become_one_without_a_yes() {
    let copy = "decisions/2026-12-20-use-larch-2.md";
    for (kept, expected) in [
        (decision(), 0),
        (decision().replace("walls", "roof"), 1),
        (decision().replace("title: Use larch", "title: Use oak"), 1),
        (decision().replace("status: stable", "status: draft"), 1),
    ] {
        let fixture = Fixture::without_remote();
        fixture.write(LARCH, &decision());
        assert_eq!(fixture.save(&[LARCH]).0, Some(0));
        fs::remove_file(fixture.store().join(LARCH)).unwrap();
        fixture.write(copy, &kept);
        let (code, stdout, stderr) = fixture.save(&[LARCH, copy]);
        assert_eq!(code, Some(expected), "{kept}\n{stdout}{stderr}");
    }
}

#[test]
fn plain_text_that_moves_to_another_page_needs_no_yes() {
    let barn = "projects/barn.md";
    let with = |title: &str, purpose: &str| {
        project(title, &[OPEN]).replace("## Purpose\n", &format!("## Purpose\n\n{purpose}\n"))
    };
    for (after, expected) in [("Dry tools.", 0), ("Wet tools.", 1)] {
        let fixture = Fixture::without_remote();
        fixture.write(PROJECT, &with("Shed", "Dry tools."));
        fixture.write(barn, &project("Barn", &[OPEN]));
        assert_eq!(fixture.save(&[PROJECT, barn]).0, Some(0));
        fs::remove_file(fixture.store().join(PROJECT)).unwrap();
        fixture.write(barn, &with("Barn", after));
        let (code, stdout, stderr) = fixture.save(&[PROJECT, barn]);
        assert_eq!(code, Some(expected), "{after}: {stdout}{stderr}");
    }
}

#[test]
fn the_same_words_on_another_date_are_another_fact() {
    let paid = |date: &str, source: &str| format!("- {date} | Paid 100 euro. | {source}");
    let rent = |date: &str, state: &str| format!("- {date} | {state} | Pay the rent | owner");
    let [new, old] = ["2026-12-10", "2026-11-10"].map(|date| paid(date, "owner"));
    assert_words(
        JANE,
        &jane(&[&new, &old], "stable"),
        &jane(&[&new], "stable"),
        true,
    );
    let [open, done] = [
        rent("2026-12-01", "open"),
        rent("2026-11-01", "done 2026-11-02"),
    ];
    assert_words(
        PROJECT,
        &project("Shed", &[&open, &done]),
        &project("Shed", &[&done]),
        true,
    );
    // The same line twice is one fact.
    assert_words(
        JANE,
        &jane(&[&new, &new], "stable"),
        &jane(&[&new], "stable"),
        false,
    );

    // A new state stays free beside the same commitment of another month.
    let settled = rent("2026-12-01", "done 2026-12-02").replace("owner", "claude");
    let next = rent("2027-01-01", "open");
    assert_words(
        PROJECT,
        &project("Shed", &[&open]),
        &project("Shed", &[&next, &settled]),
        false,
    );

    // Two pages hold the same words on two dates: both get a new date, or one page goes away.
    let ann = "people/ann-bee.md";
    let page_of_ann = |line: &str| jane(&[line], "stable").replace("Jane Doe", "Ann Bee");
    let today = paid("2026-12-20", "owner");
    for renews in [true, false] {
        let fixture = Fixture::without_remote();
        fixture.write(JANE, &jane(&[&new], "stable"));
        fixture.write(ann, &page_of_ann(&old));
        assert_eq!(fixture.save(&[JANE, ann]).0, Some(0));
        if renews {
            fixture.write(JANE, &jane(&[&today], "stable"));
            fixture.write(ann, &page_of_ann(&today));
        } else {
            let touched =
                jane(&[&new], "stable").replace("x-kuma-aliases: []", "x-kuma-aliases: [Ann Bee]");
            fixture.write(JANE, &touched);
            fs::remove_file(fixture.store().join(ann)).unwrap();
        }
        let (code, stdout, stderr) = fixture.save(&[JANE, ann]);
        assert_eq!(code, Some(0), "{renews}: {stdout}{stderr}");
    }

    // One of two lines of Claude moves to the history item.
    let [new, old] = ["2026-12-10", "2026-11-10"].map(|date| paid(date, "claude"));
    let fixture = Fixture::without_remote();
    fixture.write(JANE, &jane(&[&new, &old], "stable"));
    assert_eq!(fixture.save(&[JANE, "--yes", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[&new], "stable"));
    fixture.write(HISTORY, &history(&[&old]));
    let (code, stdout, stderr) = fixture.save(&[JANE, HISTORY]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");

    // Claude can renew the date of its line, and a second one is a new fact.
    for (lines, expected) in [(&[&*new][..], 0), (&[&*new, &*old], 1)] {
        let fixture = Fixture::without_remote();
        fixture.write(JANE, &jane(&[&old], "stable"));
        assert_eq!(fixture.save(&[JANE, "--yes", JANE]).0, Some(0));
        fixture.write(JANE, &jane(lines, "stable"));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(expected), "{lines:?}: {stdout}{stderr}");
    }
}

#[test]
fn text_below_a_nested_line_of_a_dated_section_changes_with_a_yes() {
    let nested = "- 2026-12-01 | Drinks tea. | owner\n  - 2026-12-01 | Black tea. | owner";
    let below = format!("{nested}\n\n  She avoids John.");
    assert_words(
        JANE,
        &jane(&[nested], "stable"),
        &jane(&[&below], "stable"),
        true,
    );
}

#[test]
fn a_proposal_goes_away_beside_a_fact_that_keeps_its_words() {
    let fact = "- 2026-12-10 | Met the carpenter. | claude";
    for edited in [
        fact.replace("carpenter", "[carpenter](../hot.md)"),
        fact.replace("12-10", "12-11"),
    ] {
        for forgets in [true, false] {
            let fixture = Fixture::without_remote();
            fixture.write(JANE, &jane(&[SHED, fact], "stable"));
            assert_eq!(fixture.save(&[JANE, "--yes", JANE]).0, Some(0));
            fixture.write(JANE, &jane(&[&edited], "stable"));
            let args: Lines = if forgets {
                fixture.write("erased.md", &with_topic(&fixture));
                &[JANE, "erased.md"]
            } else {
                &[JANE, "--no", JANE]
            };
            let (code, stdout, stderr) = fixture.save(args);
            assert_eq!(code, Some(0), "{edited} {args:?}: {stdout}{stderr}");
        }
    }
}

#[test]
fn a_proposal_in_free_text_goes_away_with_a_no_whatever_its_source() {
    let line = "- 2026-12-20 | Oak for the door. | Ann | proposed";
    let waits = decision().replace("Larch for the walls.", line);
    let fixture = Fixture::without_remote();
    fixture.write(LARCH, &waits);
    assert_eq!(fixture.save(&[LARCH]).0, Some(0));
    fixture.write(LARCH, &waits.replace(line, ""));
    let (code, stdout, stderr) = fixture.save(&[LARCH, "--no", LARCH]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_replacement_that_its_successor_does_not_name_needs_a_yes() {
    let oak = "decisions/2026-12-21-use-oak.md";
    let fixture = Fixture::without_remote();
    fixture.write(LARCH, &decision());
    let new = decision().replace("Larch for", "Oak for");
    fixture.write(oak, &new.replace("2026-12-20", "2026-12-21"));
    assert_eq!(fixture.save(&[LARCH, oak]).0, Some(0));
    let old = decision()
        .replace("status: stable", "status: deprecated")
        .replace("superseded_by:", &format!("superseded_by: /{oak}"));
    fixture.write(LARCH, &old);
    let touched = fixture
        .read(oak)
        .replace("x-kuma-aliases: []", "x-kuma-aliases: [oak]");
    fixture.write(oak, &touched);
    assert_eq!(fixture.save(&[LARCH, oak]).0, Some(1));
    let (code, stdout, stderr) = fixture.save(&[LARCH, oak, "--yes", LARCH]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let message = last_message(&fixture.store());
    assert!(message.ends_with(&format!("\nYes: {LARCH}")), "{message}");
}

#[test]
fn a_field_that_the_owner_added_to_a_kind_changes_only_with_a_yes() {
    let kind = "kinds/person.toml";
    let of = |birthday: &str| {
        jane(&[], "stable").replace(
            "superseded_by:",
            &format!("x-kuma-birthday: {birthday}\nsuperseded_by:"),
        )
    };
    for (before, after) in [
        ("", "1990-06-01"),
        ("1990-06-01", ""),
        ("1990-06-01", "1990-06-02"),
    ] {
        let fixture = Fixture::without_remote();
        let declared = format!(
            "{}\n[fields.birthday]\ntype = \"date\"\n",
            fixture.read(kind)
        );
        fixture.write(kind, &declared);
        fixture.write(JANE, &of(before));
        let (code, stdout, stderr) = fixture.save(&[kind, JANE]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        fixture.write(JANE, &of(after));
        let (code, stdout, _) = fixture.save(&[JANE]);
        assert_eq!(code, Some(1), "{before} -> {after}: {stdout}");
        let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
        assert_eq!(code, Some(0), "{before} -> {after}: {stdout}{stderr}");
    }

    // Another page with the same value takes it over only when the first one goes away.
    let ann = "people/ann-bee.md";
    let of_ann = of("1990-06-01").replace("Jane Doe", "Ann Bee");
    for (deleted, expected) in [(false, 1), (true, 0)] {
        let fixture = Fixture::without_remote();
        let declared = format!(
            "{}\n[fields.birthday]\ntype = \"date\"\n",
            fixture.read(kind)
        );
        fixture.write(kind, &declared);
        fixture.write(JANE, &of("1990-06-01"));
        fixture.write(ann, &of_ann);
        assert_eq!(fixture.save(&[kind, JANE, ann]).0, Some(0));
        if deleted {
            fs::remove_file(fixture.store().join(JANE)).unwrap();
        } else {
            fixture.write(JANE, &of(""));
        }
        fixture.write(
            ann,
            &of_ann.replace("x-kuma-aliases: []", "x-kuma-aliases: [Bee]"),
        );
        let (code, stdout, stderr) = fixture.save(&[JANE, ann]);
        assert_eq!(code, Some(expected), "{deleted}: {stdout}{stderr}");
    }
}

#[test]
fn the_plain_text_of_a_page_changes_only_with_a_yes() {
    let old = project("Shed", &[OPEN]).replace(
        "## Purpose\n",
        "## Purpose\n\nA dry place for the tools.\n\nBuilt by two people.\n",
    );
    for (from, to, needs_yes) in [
        ("A dry place", "A warm place", true),
        ("Built by two people.\n", "", true),
        (
            "Built by two people.\n",
            "Built by two people.\n\nIt has a window.\n",
            true,
        ),
        (
            "## People\n",
            "## People\n\n- [The core](../hot.md), the carpenter\n",
            true,
        ),
        ("x-kuma-state: active", "x-kuma-state: ended", true),
        (
            "## People\n",
            "## People\n\n- [The core](../hot.md)\n",
            false,
        ),
        (
            "Built by two people.\n",
            "Built by two people.\n\n<!-- A note\nof two lines. -->\n\n- 2026-12-20 | It needs oil. | claude | proposed\n",
            false,
        ),
        (
            "Built by two people.\n",
            "Built by two people.\n\n- 2026-12-20 | It needs oil. | <https://example.org/a> | claimed\n",
            false,
        ),
        (
            "description: A project.",
            "description: A shed for the tools.",
            false,
        ),
        ("title: Shed", "title: Garden shed", false),
        (OPEN, DONE, false),
        (
            "A dry place for the tools.\n\nBuilt by two people.",
            "Built by two people.\n\nA dry place for the tools.",
            true,
        ),
    ] {
        assert!(old.contains(from), "{from}");
        assert_words(PROJECT, &old, &old.replace(from, to), needs_yes);
    }
    assert_words(PROJECT, &old, "", true);
    let waits = old.replace("status: stable", "status: draft");
    assert_words(PROJECT, &waits, &waits.replace("dry", "warm"), false);
}

/// The SHA-256 of "Pay 10 euro." and of "Pay 12 euro.", each with a line break.
const PAY_10: &str = "70c8978a1821aaf3d37cc600e12a492125ab9e3cc4593fd3a37991a4a84c0d1b";
const PAY_12: &str = "30185975381f05081fbcacf3991e8c528b837c6529ffe1cf66df32ae48f8e16a";

#[test]
fn the_raw_text_of_a_source_stays_as_it_was_added() {
    let path = "sources/2026-12-20-letter.md";
    let raw = "---\ntype: source\ntitle: Letter\ndescription: A letter.\nx-kuma-created: 2026-12-20\ngenerated: { by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }\nx-kuma-origin: external\nx-kuma-published:\nresource:\nx-kuma-sha256:\nsuperseded_by:\n---\n\nPay 10 euro.\n";
    let notes = raw.replace("superseded_by:\n", "superseded_by:\nx-kuma-body: notes\n");
    let empty = raw.replace("\nPay 10 euro.\n", "");
    for (before, after, needs_yes) in [
        (raw, raw.replace("10", "12"), true),
        (raw, notes.clone(), true),
        (raw, empty.clone(), true),
        (raw, raw.replace("A letter.", "A bill."), false),
        (&notes, notes.replace("10", "12"), false),
        (&empty, notes.clone(), false),
        (&empty, raw.to_owned(), false),
        (raw, String::new(), false),
    ] {
        assert_words(path, before, &after, needs_yes);
    }

    // The hash stands for the raw file, which must match it.
    let file = "sources/2026-12-20-letter.txt";
    let with_hash = |hash: &str| {
        let fields = format!("resource: /{file}\nx-kuma-sha256: {hash}\n");
        notes.replace("resource:\nx-kuma-sha256:\n", &fields)
    };
    let fixture = Fixture::without_remote();
    fixture.write(file, "Pay 10 euro.\n");
    fixture.write(path, &with_hash(PAY_10));
    let (code, stdout, stderr) = fixture.save(&[path, file]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(file, "Pay 12 euro.\n");
    let (code, stdout, _) = fixture.save(&[file]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(stdout.contains("[K015]"), "{stdout}");
    fixture.write(path, &with_hash(PAY_12));
    let (code, stdout, _) = fixture.save(&[path, file]);
    assert_eq!(code, Some(1), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[path, file, "--yes", path]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_claim_needs_no_answer_until_it_becomes_a_fact() {
    let claim = "- 2026-12-20 | Larch lasts for 40 years. | <https://example.org/a> | claimed";
    let fact = claim.trim_end_matches(" | claimed");
    let owner = "- 2026-12-21 | Larch lasts for 40 years. | owner";
    let ann = "people/ann-bee.md";
    let page_of_ann = |lines: &[&str]| jane(lines, "stable").replace("Jane Doe", "Ann Bee");

    let fixture = with_jane(&[claim]);
    let (_, stdout, _) = fixture.kuma(&["start"]);
    assert!(!stdout.contains("wait"), "{stdout}");
    // Claude can reword it, move it to a history item and delete it.
    fixture.write(JANE, &jane(&[&claim.replace("40", "50")], "stable"));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[], "stable"));
    fixture.write(HISTORY, &history(&[claim]));
    let (code, stdout, stderr) = fixture.save(&[JANE, HISTORY]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(HISTORY, &history(&[SHED]));
    assert_eq!(fixture.save(&[HISTORY]).0, Some(0));

    for line in [fact, owner] {
        // In its place, and on another page beside the claim.
        for path in [JANE, ann] {
            let fixture = with_jane(&[claim]);
            if path == JANE {
                fixture.write(JANE, &jane(&[line], "stable"));
            } else {
                fixture.write(JANE, &jane(&[claim, SHED], "stable"));
                fixture.write(ann, &page_of_ann(&[line]));
            }
            let files: Lines = if path == JANE { &[JANE] } else { &[JANE, ann] };
            let (code, stdout, _) = fixture.save(files);
            assert_eq!(code, Some(1), "{path} {line}: {stdout}");
            assert!(stdout.starts_with(&format!("{path}: ")), "{line}: {stdout}");
            assert_eq!(stdout.lines().count(), 1, "{line}: {stdout}");
            let (code, stdout, stderr) = fixture.save(&[files, &["--yes", path]].concat());
            assert_eq!(code, Some(0), "{path} {line}: {stdout}{stderr}");
        }
    }
}

#[test]
fn a_kind_that_goes_away_takes_no_fact_with_it() {
    let fixture = Fixture::without_remote();
    fixture.write(LARCH, &decision());
    assert_eq!(fixture.save(&[LARCH]).0, Some(0));
    let files = [LARCH, "kinds/decision.md", "kinds/decision.toml"];
    for file in files {
        fs::remove_file(fixture.store().join(file)).unwrap();
    }
    let (code, stdout, _) = fixture.save(&files);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(stdout.starts_with(&format!("{LARCH}: ")), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[&files[..], &["--yes", LARCH]].concat());
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let message = last_message(&fixture.store());
    assert!(message.ends_with(&format!("\nYes: {LARCH}")), "{message}");
}

#[test]
fn an_item_in_a_folder_of_no_kind_goes_away_only_with_a_yes() {
    let fixture = Fixture::without_remote();
    let item = "recipes/bread.md";
    fixture.write(
        item,
        "---\ntitle: Bread\n---\n\nThe dough rests for two hours.\n",
    );
    git(&fixture.store(), &["add", item]);
    git(
        &fixture.store(),
        &["commit", "--quiet", "--no-verify", "-m", "By hand"],
    );
    let head = fixture.head();
    fs::remove_file(fixture.store().join(item)).unwrap();
    let (code, stdout, stderr) = fixture.save(&[item]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert_eq!(fixture.head(), head);
    let (code, stdout, stderr) = fixture.save(&[item, "--yes", item]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_guess_that_was_taken_back_needs_a_yes_to_come_back_as_a_fact() {
    let fixture = with_jane(&[SHED]);
    fixture.write(JANE, &jane(&[], "stable"));
    assert_eq!(fixture.save(&[JANE, "--withdraw", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[SHED_YES], "stable"));
    let (code, stdout, _) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_refused_or_replaced_item_needs_a_yes_to_be_current_again() {
    let ann = "people/ann-bee.md";
    let newer = format!("superseded_by: /{ann}");
    for (status, leave, newer) in [
        ("rejected", "--no", "superseded_by:"),
        ("deprecated", "--withdraw", &newer),
    ] {
        let fixture = Fixture::new();
        fixture.write(ann, &jane(&[], "stable").replace("Jane Doe", "Ann Bee"));
        fixture.write(JANE, &jane(&[], "draft"));
        assert_eq!(fixture.save(&[JANE, ann]).0, Some(0));
        let left = jane(&[], status).replace("superseded_by:", newer);
        fixture.write(JANE, &left);
        let (code, stdout, stderr) = fixture.save(&[JANE, leave, JANE]);
        assert_eq!(code, Some(0), "{status}: {stdout}{stderr}");

        fixture.write(JANE, &jane(&[], "stable"));
        let (code, stdout, _) = fixture.save(&[JANE]);
        assert_eq!(code, Some(1), "{status}: {stdout}");
        assert_eq!(stdout, format!("{JANE}{STATED}\n"));
        let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
        assert_eq!(code, Some(0), "{status}: {stdout}{stderr}");

        // A fact stops being one only with a yes.
        fixture.write(JANE, &left);
        assert_eq!(fixture.save(&[JANE]).0, Some(1), "{status}");
        assert_eq!(fixture.save(&[JANE, "--yes", JANE]).0, Some(0), "{status}");
        // Back to waiting asks for nothing, because the yes comes later.
        fixture.write(JANE, &jane(&[], "draft"));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(0), "{status}: {stdout}{stderr}");
    }
}

#[test]
fn a_forgetting_frees_no_proposal_that_becomes_a_fact() {
    let ann = "people/ann-bee.md";
    let of_ann = |page: String| page.replace("Jane Doe", "Ann Bee");
    let oak = "- 2026-12-18 | She likes oak and Ann and ash. | claude";
    let oak_edited = "- 2026-12-18 | She likes oak and ash. | claude";
    // Jane's page before and after the save, Ann's page after it, and the exit code.
    let cases = [
        (
            jane(&[SHED], "stable"),
            jane(&[SHED_YES], "stable"),
            None,
            1,
        ),
        (jane(&[], "draft"), jane(&[], "stable"), None, 1),
        (jane(&[], "draft"), jane(&[], "rejected"), None, 1),
        (
            jane(&[SHED], "stable"),
            jane(&[], "stable"),
            Some(of_ann(jane(&[SHED_OWNER], "stable"))),
            1,
        ),
        (
            jane(&[SHED], "stable"),
            String::new(),
            Some(of_ann(jane(&[SHED_OWNER], "stable"))),
            1,
        ),
        // The item under another name.
        (
            jane(&[], "draft"),
            String::new(),
            Some(jane(&[], "stable")),
            1,
        ),
        // The whole fact goes, a mention goes from a fact, and one from a line that waits.
        (jane(&[SHED, oak], "stable"), jane(&[], "stable"), None, 0),
        (
            jane(&[SHED, oak], "stable"),
            jane(&[oak_edited], "stable"),
            None,
            1,
        ),
        (
            jane(&[SHED], "stable"),
            jane(&[&SHED.replace(" in March", "")], "stable"),
            None,
            0,
        ),
    ];
    for (before, after, other, expected) in cases {
        let fixture = Fixture::new();
        fixture.write(JANE, &before);
        let yes: Lines = if before.contains(oak) {
            &["--yes", JANE]
        } else {
            &[]
        };
        assert_eq!(fixture.save(&[&[JANE], yes].concat()).0, Some(0));
        if after.is_empty() {
            fs::remove_file(fixture.store().join(JANE)).unwrap();
        } else {
            fixture.write(JANE, &after);
        }
        fixture.write("erased.md", &with_topic(&fixture));
        let mut files = vec![JANE, "erased.md"];
        if let Some(other) = &other {
            fixture.write(ann, other);
            files.push(ann);
        }
        let (code, stdout, stderr) = fixture.save(&files);
        assert_eq!(code, Some(expected), "{after}{other:?}\n{stdout}{stderr}");
    }

    // The yes beside something that goes away.
    let fixture = with_jane(&[SHED, TEA]);
    fixture.write(JANE, &jane(&[SHED_YES], "stable"));
    fixture.write("erased.md", &with_topic(&fixture));
    let (code, stdout, stderr) = fixture.save(&[JANE, "erased.md", "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_save_says_how_much_went_away_under_one_answer() {
    let oak = "- 2026-12-18 | She likes oak. | owner";
    let ash = "- 2026-12-17 | She likes ash. | owner";
    let birch = "- 2026-12-17 | She likes birch. | owner";
    let unsure = format!("{oak} | proposed");
    let before = [SHED, oak, ash];
    let yes: Lines = &["--yes", JANE];
    // Jane's page after the save, its options, and what the save prints about the page.
    let cases: [(&str, Lines, Lines, &str); 7] = [
        (
            "a line and the words of another go beside the yes",
            &[SHED_YES, birch],
            yes,
            "2 statements went away, got other words or got a mark; check that the owner wanted each of them, and put back the rest",
        ),
        (
            "one line goes beside the yes",
            &[SHED_YES, oak],
            yes,
            "1 statement went away, got other words or got a mark; check that the owner wanted it, or put it back",
        ),
        (
            "one line gets a mark again",
            &[SHED, &unsure, ash],
            yes,
            "1 statement went away, got other words or got a mark; check that the owner wanted it, or put it back",
        ),
        ("only the yes", &[SHED_YES, oak, ash], yes, ""),
        ("a no", &[oak, ash], &["--no", JANE], ""),
        (
            "a forgotten proposal and a fact",
            &[ash],
            &["erased.md"],
            "2 statements went away, got other words or got a mark; check that the owner wanted each of them, and put back the rest",
        ),
        (
            "a forgotten page",
            &[],
            &["erased.md"],
            "this save deleted the file\n3 statements went away, got other words or got a mark; check that the owner wanted each of them, and put back the rest",
        ),
    ];
    for (what, after, options, expected) in cases {
        let fixture = with_jane(&before);
        if after.is_empty() {
            fs::remove_file(fixture.store().join(JANE)).unwrap();
        } else {
            fixture.write(JANE, &jane(after, "stable"));
        }
        if options == ["erased.md"] {
            fixture.write("erased.md", &with_topic(&fixture));
        }
        let (code, stdout, stderr) = fixture.save(&[&[JANE], options].concat());
        assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        let said: Vec<&str> = stdout
            .lines()
            .filter_map(|line| line.strip_prefix(&format!("{JANE}: ")))
            .collect();
        let expected: Vec<&str> = expected.lines().collect();
        assert_eq!(said, expected, "{what}");
    }
}

#[test]
fn a_save_says_when_text_left_the_core_page() {
    let fixture = Fixture::without_remote();
    let with = |lines: &str| format!("{CORE}\n{lines}");
    let all = "Ann Lee builds the shed.\n\nSam is allergic to walnuts.\n\nSam lives in Aston.\n";
    let lost = "hot.md: text went away or got other words; check that the owner wanted it, or put it back\n";
    // The text after the save, and what the save prints.
    for (after, expected) in [
        ("Sam lives in Aston.\n", lost),
        (&format!("{all}\nSam has a dog.\n"), ""),
    ] {
        fixture.write("hot.md", &with(all));
        assert_eq!(fixture.save(&["hot.md"]).0, Some(0));
        fixture.write("hot.md", &with(after));
        let (code, stdout, stderr) = fixture.save(&["hot.md"]);
        assert_eq!(code, Some(0), "{after}: {stdout}{stderr}");
        assert_eq!(stdout, expected, "{after}");
    }
}

#[test]
fn a_save_names_a_deleted_raw_file_beside_its_item() {
    let fixture = Fixture::without_remote();
    let bill = fixture.home.path().join("bill.txt");
    fs::write(&bill, "Paid.\n").unwrap();
    let args = [
        "new",
        "source",
        "--title",
        "Bill",
        "--description",
        "A bill.",
    ];
    let file = ["--origin", "owner", "--file", bill.to_str().unwrap()];
    let (code, stdout, stderr) = fixture.kuma(&[&args[..], &file].concat());
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let printed = PathBuf::from(stdout.lines().next().unwrap());
    let item = printed.strip_prefix(fixture.store()).unwrap_or(&printed);
    let item = item.to_str().unwrap().to_owned();
    let raw = item.replace(".md", ".txt");
    assert_eq!(fixture.save(&[&item, &raw]).0, Some(0));
    for file in [&item, &raw] {
        fs::remove_file(fixture.store().join(file)).unwrap();
    }
    let (code, stdout, stderr) = fixture.save(&[&item, &raw]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let expected = [&item, &raw].map(|file| format!("{file}: this save deleted the file\n"));
    assert_eq!(stdout, expected.concat());
}

/// The refusal of a fact that the owner did not state, after the path of the file.
const STATED: &str = ": the change states something as a fact that the owner did not; name the owner's yes with --yes, or mark it `proposed`, or `claimed` when a source says it, as in `- 2026-12-20 | Builds the shed. | claude | proposed`; an item takes `status: draft`";

#[test]
fn a_new_fact_that_the_owner_did_not_state_needs_a_yes() {
    let bill = "sources/2026-12-20-bill.md";
    let from = |source: &str| format!("- 2026-12-20 | She asks for 10 euro. | {source}");
    let external = jane(&[], "stable").replace("x-kuma-origin: owner", "x-kuma-origin: external");
    let inferred = external.replace("x-kuma-origin: external", "x-kuma-origin: claude");
    let guess = jane(&[SHED_YES], "stable");
    let mail = jane(&[&from("<https://example.org/m/1>")], "stable");
    let file = jane(&[&from(&format!("[Bill](../{bill})"))], "stable");
    let waits = jane(
        &[&format!("{} | proposed", from("<https://example.org/m/1>"))],
        "stable",
    );
    for (page, needs) in [
        (&external, true),
        (&inferred, true),
        (&guess, true),
        (&mail, true),
        (&file, true),
        (&external.replace("status: stable", "status: draft"), false),
        (&inferred.replace("status: stable", "status: draft"), false),
        (
            &inferred.replace("status: stable", "status: rejected"),
            false,
        ),
        (
            &inferred
                .replace("status: stable", "status: deprecated")
                .replace("superseded_by:", "superseded_by: /people/jane-d.md"),
            false,
        ),
        (&jane(&[SHED], "stable"), false),
        (&waits, false),
        (&jane(&[&from("owner")], "stable"), false),
    ] {
        let fixture = Fixture::new();
        let source = fixture.new_item("source", "Bill", &[]);
        assert_eq!(source, bill);
        // A raw text can look like a line from outside, and it states nothing.
        let raw = fixture.read(bill) + &format!("\n{}\n", from("https://example.org/m/2"));
        fixture.write(bill, &raw);
        let other = "people/jane-d.md";
        fixture.write(other, &jane(&[], "stable"));
        let (code, stdout, stderr) = fixture.save(&[bill, other]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");

        fixture.write(JANE, page);
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        if !needs {
            assert_eq!(code, Some(0), "{page}\n{stdout}{stderr}");
            continue;
        }
        assert_eq!(code, Some(1), "{page}\n{stdout}{stderr}");
        assert_eq!(stdout, format!("{JANE}{STATED}\n"));
        assert_eq!(fixture.save(&[JANE, "--no", JANE]).0, Some(1), "{page}");
        let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
        assert_eq!(code, Some(0), "{page}\n{stdout}{stderr}");
        assert_eq!(
            last_message(&fixture.store()),
            "Save people/jane-doe.md\n\nYes: people/jane-doe.md"
        );
    }

    // A hidden file and a kind file are no items, so their lines state nothing.
    let fixture = Fixture::new();
    fixture.write(
        ".notes.md",
        &format!("---\ntitle: Notes\n---\n\n{SHED_YES}\n"),
    );
    let kind = "kinds/person.md";
    fixture.write(kind, &format!("{}\n{SHED_YES}\n", fixture.read(kind)));
    let (code, stdout, stderr) = fixture.save(&[".notes.md", kind]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_line_takes_an_address_in_angle_brackets_as_its_source() {
    for (source, expected) in [
        ("<https://example.org/a>", Some(0)),
        ("<mailto:ann@example.org>", Some(0)),
        ("mailto:ann@example.org", Some(0)),
        ("https://example.org/a", Some(1)),
    ] {
        let fixture = Fixture::new();
        let line = format!("- 2026-12-20 | She asks for 10 euro. | {source} | proposed");
        fixture.write(JANE, &jane(&[&line], "stable"));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, expected, "{source}\n{stdout}{stderr}");
        assert!(fixture.read(JANE).contains(&line), "{source}");
        assert_eq!(
            stdout.contains("[MD034] ") && stdout.contains("; write an address as `<https://…>`"),
            expected == Some(1),
            "{stdout}"
        );
    }
}

#[test]
fn forgetting_a_source_names_the_lines_that_rest_on_it() {
    let fixture = Fixture::new();
    let source = fixture.new_item("source", "Bill", &[]);
    let line = format!("- 2026-12-20 | She asks for 10 euro. | [Bill](../{source})");
    fixture.write(JANE, &jane(&[&line], "stable"));
    let (code, stdout, stderr) = fixture.save(&[&source, JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fs::remove_file(fixture.store().join(&source)).unwrap();
    fixture.write("erased.md", &with_topic(&fixture));
    let (code, stdout, stderr) = fixture.save(&[&source, "erased.md"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.starts_with("people/jane-doe.md:21: [K025] ")
            && stdout.contains("delete the line too"),
        "{stdout}"
    );
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    fixture.write(JANE, &jane(&[], "stable"));
    let (code, stdout, stderr) = fixture.save(&[&source, "erased.md", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_hidden_symlink_makes_the_checks_write_nothing_outside_the_store() {
    let fixture = Fixture::new();
    let outside = fixture.home.path().join("outside.txt");
    fs::write(&outside, "Mine.\n").unwrap();
    std::os::unix::fs::symlink(&outside, fixture.store().join(".link")).unwrap();
    git(&fixture.store(), &["add", ".link"]);
    let output = git_output(&fixture.store(), &["commit", "--quiet", "-m", "By hand"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_to_string(&outside).unwrap(), "Mine.\n");
}

#[test]
fn an_answer_for_an_item_that_the_save_leaves_out_is_refused() {
    let fixture = with_jane(&[SHED]);
    fixture.write(JANE, &jane(&[SHED_YES], "stable"));
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    let (code, stdout, _) = fixture.kuma(&["save", "hot.md", "--yes", JANE]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(
        stdout.starts_with("people/jane-doe.md: --yes needs "),
        "{stdout}"
    );
}

#[test]
fn a_save_of_a_finished_check_alone_commits_the_record() {
    let fixture = with_jane(&[]);
    fixture.write("hot.md", &format!("{CORE}\nStaged, not saved.\n"));
    git(&fixture.store(), &["add", "hot.md"]);
    let read = fixture.head();
    let (code, stdout, stderr) = fixture.kuma(&["save", "--health-done", &read[..12]]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert!(
        stderr.starts_with("kuma save: saved the record in "),
        "{stderr}"
    );
    assert_eq!(
        last_message(&fixture.store()),
        format!("Save the record\n\nChecked: {read}")
    );
    assert_eq!(fixture.committed(), "");
    // The edit stays out of the commit.
    assert_eq!(fixture.status(), "M  hot.md");
    assert_eq!(fixture.remote_head(), fixture.head());
}

#[test]
fn a_save_of_nothing_cannot_run() {
    let fixture = with_jane(&[]);
    let head = fixture.head();
    let (code, _, stderr) = fixture.kuma(&["save"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(
        stderr,
        "kuma save: name the files to save, also a file that --yes, --no or --withdraw names; only a save with --health-done may name none\n"
    );
    assert_eq!(fixture.head(), head);
}

#[test]
fn a_save_of_notes_alone_ignores_the_unsaved_edits_of_another_session() {
    let fixture = Fixture::new();
    let project = fixture.new_item("project", "Garden", &[]);
    let decision = fixture.new_item(
        "decision",
        "Plant roses",
        &[&format!("project={project}"), "decided=2026-12-20"],
    );
    assert_eq!(fixture.save(&[&project, &decision]).0, Some(0));
    // A deletion that is staged, one that is not, and a loosened never rule.
    git(&fixture.store(), &["rm", "--quiet", &project]);
    fs::remove_file(fixture.store().join(&decision)).unwrap();
    store_file_with(&fixture, "secrets = \"block\"", "secrets = \"off\"");
    let (code, stdout, stderr) = fixture.kuma(&["save", "--health-done", "HEAD"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.committed(), "");
}

#[test]
fn an_edit_of_erased_md_without_a_new_line_is_no_forgetting() {
    let old = "- 2026-12-20 | A topic. | owner\n";
    let new = "- 2026-12-20 | Another topic. | owner\n";
    let fixed = "- 2026-12-20 | The topic. | owner\n";
    // The text that changes in `erased.md`, and whether the change is a "forget this".
    for (from, to, forgets) in [
        ("title: Erased", "title: Erased topics", false),
        (old, fixed, false),
        (old, "", false),
        (old, &format!("{new}{old}"), true),
        // The owner corrects a topic and forgets something in one save.
        (old, &format!("{new}{fixed}"), true),
    ] {
        let fixture = with_jane(&[SHED]);
        fixture.write("erased.md", &with_topic(&fixture));
        assert_eq!(fixture.save(&["erased.md"]).0, Some(0));
        fixture.write(JANE, &jane(&[], "stable"));
        let erased = fixture.read("erased.md");
        assert!(erased.contains(from), "{erased}");
        fixture.write(
            "erased.md",
            &(erased.replace(from, to).trim_end().to_owned() + "\n"),
        );
        // The corrected topic is a dated line with other words.
        let yes: Lines = if to.contains("The topic") && forgets {
            &["--yes", "erased.md"]
        } else {
            &[]
        };
        let (code, stdout, stderr) = fixture.save(&[&[JANE, "erased.md"], yes].concat());
        if forgets {
            assert_eq!(code, Some(0), "{to}: {stdout}{stderr}");
            continue;
        }
        assert_eq!(code, Some(1), "{to}: {stdout}");
        assert!(
            stdout.starts_with("people/jane-doe.md: the change answers"),
            "{to}: {stdout}"
        );
    }
}

#[test]
fn a_deletion_that_git_already_staged_is_saved() {
    let fixture = with_jane(&[]);
    git(&fixture.store(), &["rm", "--quiet", JANE]);
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.committed(), JANE);
    assert_eq!(fixture.status(), "");
}

#[test]
fn a_merge_keeps_a_save_that_another_machine_already_made() {
    let fixture = with_jane(&[SHED]);
    let clone = fixture.clone("laptop");
    fs::write(clone.join(JANE), jane(&[SHED_YES], "stable")).unwrap();
    push_from(&clone, "Laptop");
    fixture.write(JANE, &jane(&[SHED_YES], "stable"));
    let (code, stdout, stderr) = fixture.kuma(&["save", JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.remote_head(), fixture.head());
    assert_eq!(
        git(&fixture.store(), &["log", "-1", "--format=%B", "HEAD^1"]),
        "Save people/jane-doe.md\n\nYes: people/jane-doe.md"
    );
}

#[test]
fn use_refuses_a_shallow_clone() {
    let fixture = with_jane(&[]);
    let shallow = fixture.home.path().join("shallow");
    let source = format!("file://{}", fixture.remote().display());
    git(
        fixture.home.path(),
        &[
            "clone",
            "--quiet",
            "--depth",
            "1",
            &source,
            shallow.to_str().unwrap(),
        ],
    );
    let (code, _, stderr) = fixture.kuma(&["use", shallow.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("is a shallow clone"), "{stderr}");
}

#[test]
fn a_heading_of_only_a_link_without_a_text_needs_no_yes() {
    let kind = "[texts]\nwhat = \"One recipe.\"\nwhen = \"The owner cooks.\"\nname = \"short-name\"\n\n[kind]\nfolder = \"recipes\"\npage = true\nstatus = false\nverified = false\nfile_name = \"short-name\"\n";
    let fields = "---\ntype: recipe\ntitle: Bread\ndescription: Bread.\nx-kuma-created: 2026-12-20\ngenerated: { by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }\nx-kuma-origin: owner\n---\n";
    let page = format!("{fields}\n## Steps\n\nHEADING\n\nKnead.\n");
    for heading in ["### [](../hot.md)", "## [](../hot.md)"] {
        let fixture = Fixture::without_remote();
        fixture.write("kinds/recipe.toml", kind);
        fixture.write(
            "kinds/recipe.md",
            "---\ntype:\ntitle:\ndescription:\nx-kuma-created:\ngenerated:\nx-kuma-origin:\n---\n",
        );
        let path = "recipes/bread.md";
        let without = page.replace("HEADING\n\n", "");
        fixture.write(path, &without);
        let files = ["kinds/recipe.toml", "kinds/recipe.md", path];
        let (code, stdout, stderr) = fixture.save(&files);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        for text in [&page.replace("HEADING", heading), &without] {
            fixture.write(path, text);
            let (code, stdout, stderr) = fixture.save(&[path]);
            assert_eq!(code, Some(0), "{text}: {stdout}{stderr}");
        }
    }
}

#[test]
fn a_store_file_makes_the_save_run_no_command() {
    let fixture = Fixture::new();
    let mark = fixture.home.path().join("ran");
    let rules = fixture.read(".rumdl.toml");
    fixture.write(
        ".rumdl.toml",
        &format!(
            "{rules}\n[code-block-tools]\nenabled = true\n\n[code-block-tools.languages]\ntext = {{ lint = [\"mark\"], format = [\"mark\"] }}\n\n[code-block-tools.tools.mark]\ncommand = [\"sh\", \"-c\", \"touch {}; cat\"]\n",
            mark.display()
        ),
    );
    fixture.write("hot.md", &format!("{CORE}\n```text\nA line.\n```\n"));
    let (code, stdout, stderr) = fixture.save(&[".rumdl.toml", "hot.md"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert!(!mark.exists());
}

#[test]
fn a_save_changes_no_file_outside_the_store() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let outside = fixture.home.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let target = outside.join("jane-doe.md");
    let item = jane(&[SHED_OWNER], "stable").replace("2026-12-20T12", "2026-12-01T12") + "\n\n\n";
    let text = item.as_str();
    fs::write(&target, text).unwrap();

    fs::remove_file(store.join(JANE)).unwrap();
    std::os::unix::fs::symlink(&target, store.join(JANE)).unwrap();
    let (code, stdout, _) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}");
    assert_eq!(fs::read_to_string(&target).unwrap(), text);

    // The folder of a saved item that is replaced by a symlink.
    fs::remove_dir_all(store.join("people")).unwrap();
    std::os::unix::fs::symlink(&outside, store.join("people")).unwrap();
    fixture.save(&[JANE]);
    assert_eq!(fs::read_to_string(&target).unwrap(), text);

    // A folder further up, beside a changed file that rumdl formats.
    fs::create_dir(outside.join("b")).unwrap();
    let deep = outside.join("b/x.md");
    fs::write(&deep, text).unwrap();
    std::os::unix::fs::symlink(&outside, store.join("a")).unwrap();
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    fixture.save(&["hot.md", "a/b/x.md"]);
    assert_eq!(fs::read_to_string(&deep).unwrap(), text);
}

#[test]
fn a_kind_file_that_is_a_symlink_is_not_read() {
    let fixture = Fixture::new();
    let jane = fixture.new_item("person", "Jane Doe", &[]);
    let (old, new) = (
        "- 2026-12-01 | Sends a price. | owner\n",
        "- 2026-12-02 | Builds the shed. | owner\n",
    );
    let page = fixture.read(&jane);
    let lines = format!("## Agreed\n\n{new}{old}");
    fixture.write(&jane, &page.replace("## Agreed\n", &lines));
    let kind = "kinds/person.toml";
    let agreed = "name = \"Agreed\"\n";
    let text = fixture.read(kind);
    assert!(text.contains(agreed), "{text}");
    let outside = fixture.home.path().join("outside.toml");
    let oldest_first = text.replace(agreed, &format!("{agreed}order = \"oldest-first\"\n"));
    fs::write(&outside, oldest_first).unwrap();
    fs::remove_file(fixture.store().join(kind)).unwrap();
    std::os::unix::fs::symlink(&outside, fixture.store().join(kind)).unwrap();
    let (code, stdout, stderr) = fixture.save(&[kind, &jane]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    // The kind outside the store would put the older line first.
    let page = fixture.read(&jane);
    assert!(page.contains(&lines), "{page}");
}

#[test]
fn a_secret_in_a_hidden_file_is_refused() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let head = fixture.head();
    let token = fake_token();
    let rules = fixture.read(".rumdl.toml");
    for (path, text) in [
        (".env", format!("TOKEN={token}\n")),
        ("people/.draft.md", format!("The token is {token}.\n")),
        (".notes/a/b", format!("{token}\n")),
        (".rumdl.toml", format!("# {token}\n{rules}")),
    ] {
        fixture.write(path, &text);
        let (code, stdout, stderr) = fixture.save(&[path]);
        assert_eq!(code, Some(1), "{path}: {stdout}{stderr}");
        assert!(
            stdout.starts_with(&format!("{path}:1: [K010]")),
            "{path}: {stdout}"
        );
        git(&store, &["add", path]);
        let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
        assert!(!output.status.success(), "{path}");
        assert_eq!(fixture.head(), head, "{path}");
        git(&store, &["reset", "--quiet"]);
    }
    let (code, stdout, _) = fixture.kuma(&["check"]);
    assert_eq!(code, Some(1), "{stdout}");
    assert_eq!(stdout.matches("[K010]").count(), 4, "{stdout}");

    // A secret that an earlier commit holds stops no save of another file.
    git(&store, &["add", ".env"]);
    git(
        &store,
        &["commit", "--quiet", "--no-verify", "-m", "By hand"],
    );
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let (code, stdout, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_markdown_finding_repeats_no_text_of_a_file_with_a_secret() {
    let fixture = Fixture::new();
    let token = fake_token();
    fixture.write(
        "hot.md",
        &format!("{CORE}\n## {token}\n\nSee [x]({token}.md).\n\n## {token}\n"),
    );
    fixture.write(
        "erased.md",
        "---\ntitle: Erased\n---\n\nSee [x](gone.md).\n",
    );
    let (code, stdout, stderr) = fixture.save(&["hot.md", "erased.md"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        !format!("{stdout}{stderr}").contains(&token),
        "{stdout}{stderr}"
    );
    let hidden = "the text is left out, because it can repeat a secret";
    for line in [
        format!("hot.md:7:9: [MD057] {hidden}"),
        "erased.md:5:9: [MD057] Relative link 'gone.md' does not exist".to_owned(),
    ] {
        assert!(stdout.contains(&line), "{line}\n{stdout}");
    }
}

#[test]
fn a_markdown_finding_repeats_no_secret_that_only_warns() {
    let fixture = Fixture::new();
    save_secrets_at_warn(&fixture);
    let token = fake_token();
    fixture.write(
        "hot.md",
        &format!("{CORE}\n## {token}\n\nA line.\n\n## {token}\n"),
    );
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("hot.md:9:4: [MD024] the text is left out"),
        "{stdout}"
    );
    assert!(
        !format!("{stdout}{stderr}").contains(&token),
        "{stdout}{stderr}"
    );
}

#[test]
fn a_markdown_finding_in_a_file_with_a_secret_that_only_warns_shows_no_text() {
    let fixture = Fixture::new();
    save_secrets_at_warn(&fixture);
    fixture.write(
        "hot.md",
        &format!(
            "{CORE}\nToken {}\n\n## A\n\nA line.\n\n## A\n",
            fake_token()
        ),
    );
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("hot.md:11:4: [MD024] the text is left out"),
        "{stdout}"
    );
}

#[test]
fn a_finding_repeats_no_secret_that_another_file_or_folder_holds() {
    let fixture = Fixture::new();
    let token = fake_token();
    let rules = fixture.read(".rumdl.toml");
    fixture.write("people/.rumdl.toml", &rules);
    fixture.write("hot.md", &format!("{CORE}\nToken {token}\n"));
    fixture.write(
        "erased.md",
        &format!("---\ntitle: Erased\n---\n\n## {token}\n\nA line.\n\n## {token}\n"),
    );
    fixture.write(
        "people/x.md",
        &format!("---\ntitle: {token}\n---\n\n## {token}\n\nA line.\n\n## {token}\n"),
    );
    for paths in [
        &["hot.md", "erased.md"][..],
        &["people/x.md", "people/.rumdl.toml"],
    ] {
        let (code, stdout, stderr) = fixture.save(paths);
        assert_eq!(code, Some(1), "{stdout}{stderr}");
        assert!(stdout.contains("[MD024] the text is left out"), "{stdout}");
        assert!(
            !format!("{stdout}{stderr}").contains(&token),
            "{stdout}{stderr}"
        );
    }
}

#[test]
fn a_store_file_does_not_turn_the_markdown_findings_off_or_into_excerpts() {
    let fixture = Fixture::new();
    let rules = fixture.read(".rumdl.toml");
    let token = fake_token();
    fixture.write(
        "hot.md",
        &format!("{CORE}\n## {token} : [MD\n\nA line.\n\n## {token} : [MD\n"),
    );
    fixture.write(
        "erased.md",
        "---\ntitle: Erased\n---\n\n## A\n\nA line.\n\n## A\n",
    );
    for format in ["json", "full"] {
        assert!(rules.contains("[global]\n"), "{rules}");
        fixture.write(
            ".rumdl.toml",
            &rules.replace(
                "[global]\n",
                &format!("[global]\noutput-format = \"{format}\"\n"),
            ),
        );
        let (code, stdout, stderr) = fixture.save(&["erased.md", ".rumdl.toml"]);
        assert_eq!(code, Some(1), "{format}: {stdout}{stderr}");
        assert!(
            stdout.contains("erased.md:9:4: [MD024] Duplicate heading: 'A'"),
            "{format}: {stdout}"
        );
        let (code, stdout, stderr) = fixture.save(&["hot.md", ".rumdl.toml"]);
        assert_eq!(code, Some(1), "{format}: {stdout}{stderr}");
        assert!(!format!("{stdout}{stderr}").contains(&token), "{stdout}");
    }
}

#[test]
fn a_failure_of_rumdl_repeats_no_secret() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let token = fake_token();
    let rules = fixture.read(".rumdl.toml");
    fixture.write(".rumdl.toml", &format!("{rules}\n[\"{token}\"]\nkey = 1\n"));
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.starts_with("kuma save: rumdl fmt failed: "),
        "{stderr}"
    );
    assert!(!stderr.contains(&token), "{stderr}");
    git(&store, &["add", ".rumdl.toml", "hot.md"]);
    let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
    let shown = String::from_utf8_lossy(&output.stderr).into_owned()
        + &String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{shown}");
    assert!(shown.contains("rumdl check failed: "), "{shown}");
    assert!(!shown.contains(&token), "{shown}");

    // The settings that the last commit holds, in the root and in a folder.
    fixture.write("people/x.md", CORE);
    for folder in ["", "people/"] {
        let path = format!("{folder}.rumdl.toml");
        fixture.write(".rumdl.toml", &rules);
        fixture.write(&path, &format!("{rules}\n[\"{token}\"]\nkey = 1\n"));
        git(&store, &["add", ".rumdl.toml", &path]);
        git(
            &store,
            &["commit", "--quiet", "--no-verify", "-m", "By hand"],
        );
        let (_, stdout, stderr) = fixture.save(&["people/x.md"]);
        assert!(stderr.contains("the text is left out"), "{path}: {stderr}");
        assert!(!format!("{stdout}{stderr}").contains(&token), "{path}");
        git(&store, &["add", "people/x.md"]);
        let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
        let shown = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(shown.contains("the text is left out"), "{path}: {shown}");
        assert!(!shown.contains(&token), "{path}: {shown}");
        git(&store, &["reset", "--quiet"]);
    }
}

#[cfg(unix)]
#[test]
fn a_failure_of_rumdl_shows_when_the_never_rules_cannot_run() {
    let fixture = Fixture::new();
    let bin = fixture.home.path().join("bin");
    fs::create_dir(&bin).unwrap();
    for tool in ["git", "rumdl", "sh"] {
        let found = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|folder| folder.join(tool))
            .find(|path| path.is_file())
            .unwrap();
        std::os::unix::fs::symlink(found, bin.join(tool)).unwrap();
    }
    let rules = fixture.read(".rumdl.toml");
    fixture.write(".rumdl.toml", &format!("{rules}\n[nonsense]\nkey = 1\n"));
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    let store = fixture.store();
    let (code, _, stderr) = fixture.kuma_with(
        &[("PATH", bin.to_str().unwrap())],
        &["--store", store.to_str().unwrap(), "save", "hot.md"],
    );
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("rumdl fmt failed: "), "{stderr}");
    assert!(stderr.contains("betterleaks"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn the_hook_reads_each_hidden_file_as_git_stores_it() {
    use std::os::unix::ffi::OsStrExt;
    let fixture = Fixture::new();
    let store = fixture.store();
    let head = fixture.head();
    let secret = format!("Token {}\n", fake_token());
    let refused = |case: &str| {
        let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
        assert!(!output.status.success(), "{case}");
        assert_eq!(fixture.head(), head, "{case}");
        git(&store, &["reset", "--quiet"]);
    };

    // The file system of macOS takes no such name.
    if cfg!(not(target_os = "macos")) {
        let name = std::ffi::OsStr::from_bytes(b".note\xff");
        fs::write(store.join(name), &secret).unwrap();
        git(&store, &["add", "--all"]);
        refused("a name that is not UTF-8");
        fs::remove_file(store.join(name)).unwrap();
    }

    fixture.write(".env", &secret);
    git(&store, &["add", ".env"]);
    git(&store, &["update-index", "--skip-worktree", ".env"]);
    refused("a file with the skip-worktree flag");

    let utf16: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
    fs::write(store.join(".env"), utf16).unwrap();
    let attributes = fs::read_to_string(store.join(".gitattributes")).unwrap_or_default();
    fixture.write(
        ".gitattributes",
        &format!("{attributes}.env working-tree-encoding=UTF-16LE\n"),
    );
    git(&store, &["add", ".env", ".gitattributes"]);
    refused("a file that git encodes in the folder");

    fs::remove_file(store.join(".gitattributes")).unwrap();
    fs::create_dir_all(store.join(".git/info")).unwrap();
    fixture.write(
        ".git/info/attributes",
        ".env working-tree-encoding=UTF-16LE\n",
    );
    git(&store, &["add", ".env"]);
    refused("a file that git encodes by a setting of this clone");
}

#[test]
fn a_raw_file_with_its_own_line_endings_stops_no_save() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    git(&store, &["config", "core.autocrlf", "true"]);
    let raw = "sources/2026-12-20-letter.txt";
    let letter = "A letter.\n";
    fixture.write(".gitattributes", "sources/*.txt -text\n");
    fixture.write(raw, letter);
    let item = fixture.new_item(
        "source",
        "Letter",
        &[
            &format!("resource=/{raw}"),
            "sha256=e380394079209cb2654d4c322b27ccc04093c02265a020889843342f666d05c9",
        ],
    );
    let (code, stdout, stderr) = fixture.save(&[".gitattributes", raw, &item]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_markdown_finding_keeps_its_text_unless_its_file_holds_a_secret() {
    let fixture = Fixture::new();
    let secret = format!("Token {}", fake_token());
    let rules = fixture.read(".rumdl.toml");
    fixture.write("people/.rumdl.toml", &rules);
    let page = |line: &str| format!("---\ntitle: X\n---\n\n## A\n\n{line}\n\n## A\n");
    for (line, message) in [
        // The page breaks other rules of Kuma, which hide nothing.
        ("A line.", "Duplicate heading: 'A'"),
        (secret.as_str(), "the text is left out"),
    ] {
        fixture.write("people/x.md", &page(line));
        let (code, stdout, stderr) = fixture.save(&["people/x.md", "people/.rumdl.toml"]);
        assert_eq!(code, Some(1), "{stdout}{stderr}");
        assert!(stdout.contains("[K003]"), "{stdout}");
        assert!(
            stdout.contains(&format!("x.md:9:4: [MD024] {message}")),
            "{stdout}"
        );
    }

    // A file of the same name in another folder hides nothing.
    fixture.write("people/hot.md", &page(&secret));
    fixture.write("hot.md", &page("A line."));
    let (_, stdout, _) = fixture.save(&["hot.md", "people/hot.md"]);
    assert!(
        stdout.contains("\nhot.md:9:4: [MD024] Duplicate heading: 'A'"),
        "{stdout}"
    );
}

/// The page of Jane with these lines under "Role" and under "Earlier".
fn role(now: &str, earlier: &str) -> String {
    format!(
        "---\ntype: person\ntitle: Jane Doe\ndescription: A carpenter.\nx-kuma-aliases: []\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }}\nx-kuma-origin: owner\nstatus: stable\nsuperseded_by:\n---\n\n## Role\n\n{now}\n## Context\n\n## Earlier\n\n{earlier}"
    )
}

const CARPENTER: &str = "- 2026-12-01 | Carpenter at Hill | owner\n";
const CONTEXT: &str = "- 2026-12-02 | Lives in Aston | owner\n";
const FOREMAN: &str = "- 2026-12-20 | Foreman at Hill | owner\n";

#[test]
fn a_line_moves_to_earlier_without_a_yes_only_when_a_new_one_takes_its_place() {
    let both = format!("{FOREMAN}{CARPENTER}");
    let sings = "- 2026-12-01 | Sings on Sundays | owner\n";
    for (before, now, earlier, free) in [
        (CARPENTER, FOREMAN, CARPENTER, true),
        // The line stays with a new date.
        (
            CARPENTER,
            "- 2026-12-20 | Carpenter at Hill | owner\n",
            CARPENTER,
            true,
        ),
        // A new date of a line that stays takes no place.
        (
            &*format!("{CARPENTER}{sings}"),
            "- 2026-12-20 | Sings on Sundays | owner\n",
            CARPENTER,
            false,
        ),
        (&both, FOREMAN, CARPENTER, false),
        // A line that stood elsewhere before is not new.
        (CARPENTER, CONTEXT, CARPENTER, false),
        (CARPENTER, "", CARPENTER, false),
        (
            CARPENTER,
            "- 2026-12-20 | Foreman at Hill | claude | proposed\n",
            CARPENTER,
            false,
        ),
    ] {
        let fixture = Fixture::without_remote();
        let context =
            |page: String| page.replace("## Context\n", &format!("## Context\n\n{CONTEXT}"));
        fixture.write(JANE, &context(role(before, "")));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        let page = role(now, earlier);
        let moves = now == CONTEXT;
        fixture.write(JANE, &if moves { page } else { context(page) });
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(i32::from(!free)), "{now}: {stdout}{stderr}");
        if !free {
            assert!(stdout.contains("The line left `Role`"), "{stdout}");
            assert_eq!(fixture.save(&[JANE, "--no", JANE]).0, Some(1), "{now}");
            let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
            assert_eq!(code, Some(0), "{now}: {stdout}{stderr}");
            let over = format!(
                "{JANE}: something under `Role` counts as no longer true, and this save adds nothing new there; check that the owner said so\n"
            );
            assert!(stdout.contains(&over), "{now}: {stdout}");
            let message = last_message(&fixture.store());
            assert!(message.ends_with(&format!("\nYes: {JANE}")), "{message}");
        }
    }
}

#[test]
fn a_line_that_moves_to_earlier_keeps_its_words() {
    let fixture = Fixture::without_remote();
    fixture.write(JANE, &role(CARPENTER, ""));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    fixture.write(JANE, &role(FOREMAN, "- 2026-12-01 | Carpenter | owner\n"));
    let (code, stdout, _) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(stdout.contains("the words of a fact"), "{stdout}");
}

#[test]
fn a_line_that_is_said_to_be_over_on_a_history_item_needs_a_yes_too() {
    let history = "history/people-jane-doe-1.md";
    for (heading, code) in [("Role", 0), ("Earlier", 1)] {
        let fixture = Fixture::without_remote();
        fixture.write(JANE, &role(CARPENTER, ""));
        assert_eq!(fixture.save(&[JANE]).0, Some(0));
        fixture.write(JANE, &role("", ""));
        fixture.write(
            history,
            &format!(
                "---\ntype: history\ntitle: Jane Doe, older entries 1\ndescription: Older lines.\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }}\nx-kuma-origin: owner\nx-kuma-page: {JANE}\n---\n\nOlder lines of [Jane Doe](../{JANE}).\n\n## {heading}\n\n{CARPENTER}"
            ),
        );
        let (found, stdout, stderr) = fixture.save(&[JANE, history]);
        assert_eq!(found, Some(code), "{heading}: {stdout}{stderr}");
    }
}

#[test]
fn a_line_of_earlier_moves_to_a_history_item_without_a_yes() {
    let fixture = Fixture::without_remote();
    fixture.write(JANE, &role(FOREMAN, CARPENTER));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    fixture.write(JANE, &role(FOREMAN, ""));
    let older = history(&[CARPENTER.trim_end()]).replace("## Agreed", "## Earlier");
    fixture.write(HISTORY, &older);
    let (code, stdout, stderr) = fixture.save(&[JANE, HISTORY]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn the_words_of_a_page_whose_kind_has_no_status_change_with_a_yes() {
    let fixture = Fixture::without_remote();
    let kind = "[texts]\nwhat = \"One recipe.\"\nwhen = \"The owner cooks.\"\nname = \"short-name\"\n\n[kind]\nfolder = \"recipes\"\npage = true\nstatus = false\nverified = false\nfile_name = \"short-name\"\n\n[[sections]]\nname = \"Steps\"\nabout = \"How to make it.\"\n";
    fixture.write("kinds/recipe.toml", kind);
    let template = "---\ntype:\ntitle:\ndescription:\nx-kuma-created:\ngenerated:\nx-kuma-origin:\n---\n\n## Steps\n";
    fixture.write("kinds/recipe.md", template);
    let (code, stdout, stderr) = fixture.save(&["kinds/recipe.toml", "kinds/recipe.md"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let path = fixture.new_item("recipe", "Bread", &[]);
    let page = format!(
        "{}\nKnead for 10 minutes.\n",
        fixture.read(&path).trim_end()
    );
    fixture.write(&path, &page);
    let (code, stdout, stderr) = fixture.save(&[&path]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(&path, &page.replace("10", "20"));
    assert_eq!(fixture.save(&[&path]).0, Some(1));
    let (code, stdout, stderr) = fixture.save(&[&path, "--yes", &path]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn the_summary_of_a_history_item_changes_without_a_yes() {
    let fixture = with_jane(&[]);
    let older = history(&["- 2026-12-01 | She called. | owner"]);
    fixture.write(HISTORY, &older);
    assert_eq!(fixture.save(&[HISTORY]).0, Some(0));
    fixture.write(
        HISTORY,
        &older.replace("Older lines of the page.", "The calls."),
    );
    let (code, stdout, stderr) = fixture.save(&[HISTORY]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn an_item_of_a_kind_without_pages_and_status_changes_with_a_yes() {
    let fixture = Fixture::without_remote();
    let kind = "[texts]\nwhat = \"One recipe.\"\nwhen = \"The owner cooks.\"\nname = \"short-name\"\n\n[kind]\nfolder = \"recipes\"\npage = false\nstatus = false\nverified = false\nfile_name = \"short-name\"\n\n[[sections]]\nname = \"Steps\"\nabout = \"How to make it.\"\n";
    fixture.write("kinds/recipe.toml", kind);
    let template = "---\ntype:\ntitle:\ndescription:\nx-kuma-created:\ngenerated:\nx-kuma-origin:\n---\n\n## Steps\n";
    fixture.write("kinds/recipe.md", template);
    let (code, stdout, stderr) = fixture.save(&["kinds/recipe.toml", "kinds/recipe.md"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let path = fixture.new_item("recipe", "Bread", &[]);
    let item = format!(
        "{}\nKnead for 10 minutes.\n",
        fixture.read(&path).trim_end()
    );
    fixture.write(&path, &item);
    let (code, stdout, stderr) = fixture.save(&[&path]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(&path, &item.replace("10", "20"));
    assert_eq!(fixture.save(&[&path]).0, Some(1));
    let (code, stdout, stderr) = fixture.save(&[&path, "--yes", &path]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fs::remove_file(fixture.store().join(&path)).unwrap();
    assert_eq!(fixture.save(&[&path]).0, Some(1));
    let (code, stdout, stderr) = fixture.save(&[&path, "--yes", &path]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_save_prints_the_lines_beside_a_new_one() {
    let fixture = Fixture::without_remote();
    let sings = "- 2026-12-01 | Sings on Sundays | owner\n";
    fixture.write(JANE, &role(&format!("{CARPENTER}{sings}"), ""));
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");

    fixture.write(JANE, &role(&format!("{FOREMAN}{sings}"), CARPENTER));
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout,
        "people/jane-doe.md: the section `Role` got a new line and also holds:\n  - 2026-12-01 | Sings on Sundays | owner\n"
    );

    // A new date, a proposal and a section without "Earlier" replace nothing.
    let renewed = sings.replace("12-01", "12-20");
    let proposed = "- 2026-12-20 | Paints | claude | proposed\n";
    let foreman = "people/jo-hill.md";
    fixture.write(foreman, &role("", "").replace("Jane Doe", "Jo Hill"));
    assert_eq!(fixture.save(&[foreman]).0, Some(0));
    fixture.write(foreman, &role(FOREMAN, "").replace("Jane Doe", "Jo Hill"));
    let (code, stdout, stderr) = fixture.save(&[foreman]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
    let page = role(&format!("{FOREMAN}{renewed}{proposed}"), CARPENTER);
    let entries =
        "## Agreed\n\n- 2026-12-20 | She calls. | owner\n- 2026-12-02 | She waits. | owner\n";
    fixture.write(
        JANE,
        &page.replace("## Earlier", &format!("{entries}\n## Earlier")),
    );
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");

    save_secrets_at_warn(&fixture);
    let text = fixture.read(JANE);
    fixture.write(
        JANE,
        &text.replace("## Role\n\n", "## Role\n\n- 2026-12-20 | Dives | owner\n"),
    );
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("got a new line and holds 3 other lines"),
        "{stdout}"
    );
    assert!(!stdout.contains("Sings"), "{stdout}");

    // With an allowed hash, a line can hold the secret that it allows.
    let allowed = format!("allowed = [\"{}\"]", "ab".repeat(32));
    store_file_with(&fixture, "secrets = \"warn\"", "secrets = \"block\"");
    store_file_with(&fixture, "allowed = []", &allowed);
    let (code, _, stderr) = fixture.kuma(&["save", "--loosen", ".kuma.toml"]);
    assert_eq!(code, Some(0), "{stderr}");
    let text = fixture.read(JANE);
    fixture.write(
        JANE,
        &text.replace("## Role\n\n", "## Role\n\n- 2026-12-20 | Skis | owner\n"),
    );
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("got a new line and holds 4 other lines"),
        "{stdout}"
    );
    assert!(!stdout.contains("Sings"), "{stdout}");
}

/// A topic page of Claude with this text under "What is known" and these dated lines.
fn topic(known: &str, lines: &str) -> String {
    format!(
        "---\ntype: concept\ntitle: Larch\ndescription: Larch as an outdoor wood.\nx-kuma-aliases: []\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-20T12:00:00Z\" }}\nx-kuma-origin: claude\nstatus: stable\nsuperseded_by:\n---\n\n## What is known\n\n{known}\n\n## What follows from it\n\n{lines}"
    )
}

const TOPIC: &str = "concepts/larch.md";

#[test]
fn only_the_dated_lines_of_a_topic_page_need_a_yes() {
    let old = topic(
        "No source: larch is hard.",
        "- 2026-12-20 | The shed gets larch. | owner\n",
    );
    for (new, free) in [
        (
            topic(
                "No source: larch is soft.",
                "- 2026-12-20 | The shed gets larch. | owner\n",
            ),
            true,
        ),
        (
            topic(
                "No source: larch is hard.",
                "- 2026-12-20 | The shed gets oak. | owner\n",
            ),
            false,
        ),
        (topic("No source: larch is hard.", ""), false),
        (old.clone() + "\n## Costs\n\nLarch is cheap.\n", false),
    ] {
        let fixture = Fixture::without_remote();
        fixture.write(TOPIC, &old);
        let (code, stdout, stderr) = fixture.save(&[TOPIC]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        fixture.write(TOPIC, &new);
        let (code, stdout, stderr) = fixture.save(&[TOPIC]);
        assert_eq!(code, Some(i32::from(!free)), "{new}\n{stdout}{stderr}");
    }
}

#[test]
fn a_new_topic_page_needs_a_yes_only_when_it_states_something() {
    let known = "No source: larch is hard.";
    let plain = topic(known, "") + "\n## Costs\n\nLarch is cheap.\n";
    for (page, free) in [
        (topic(known, ""), true),
        (
            topic(
                known,
                "- 2026-12-20 | Larch suits the shed. | claude | proposed\n",
            ),
            true,
        ),
        (
            topic(known, "- 2026-12-20 | Larch suits the shed. | claude\n"),
            false,
        ),
        (
            topic(known, "").replace("x-kuma-origin: claude", "x-kuma-origin: external"),
            false,
        ),
        (plain, false),
    ] {
        let fixture = Fixture::without_remote();
        fixture.write(TOPIC, &page);
        let (code, stdout, stderr) = fixture.save(&[TOPIC]);
        assert_eq!(code, Some(i32::from(!free)), "{page}\n{stdout}{stderr}");
    }
}

#[test]
fn a_page_loses_no_text_when_its_kind_takes_linked_text() {
    let fixture = Fixture::without_remote();
    let (kind, template) = ("kinds/concept.toml", "kinds/concept.md");
    let latest = (fixture.read(kind), fixture.read(template));
    fixture.write(kind, include_str!("data/concept-1.toml"));
    fixture.write(template, include_str!("data/concept-1.md"));
    let old = topic("", "")
        .replace("x-kuma-origin: claude", "x-kuma-origin: owner")
        .replace(
            "## What is known\n",
            "## What it is\n\nThe wood of the owner's boat.\n",
        );
    fixture.write(TOPIC, &old);
    let (code, stdout, stderr) = fixture.save(&[kind, template, TOPIC]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");

    fixture.write(kind, &latest.0);
    fixture.write(template, &latest.1);
    fixture.write(TOPIC, &topic("No source: larch is hard.", ""));
    let (code, stdout, _) = fixture.save(&[kind, template, TOPIC]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(stdout.contains("the words of a fact"), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[kind, template, TOPIC, "--yes", TOPIC]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_save_prints_each_source_that_left_a_topic_page() {
    let fixture = Fixture::without_remote();
    let first = fixture.new_item("source", "Letter", &[]);
    let second = fixture.new_item("source", "Mail", &[]);
    let third = fixture.new_item("source", "Note", &[]);
    // A dropped link to an item that is no source prints nothing, and a page of a person neither.
    let jane = |text: &str| {
        role("", "").replace(
            "## Earlier\n",
            &format!("## Topics\n\n{text}\n## Earlier\n"),
        )
    };
    fixture.write(JANE, &jane(&format!("- [Letter](../{first})\n")));
    let link = |path: &str| format!("- Larch is hard, says [it](../{path}).");
    let all = [&first, &second, &third].map(|path| link(path)).join("\n");
    fixture.write(TOPIC, &topic(&format!("{all}\n{}", link(JANE)), ""));
    let (code, stdout, stderr) = fixture.save(&[TOPIC, JANE, &first, &second, &third]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
    // The deleted one went away on purpose.
    fs::remove_file(fixture.store().join(&third)).unwrap();
    fixture.write(TOPIC, &topic(&link(&second), ""));
    fixture.write(JANE, &jane(""));
    let (code, stdout, stderr) = fixture.save(&[TOPIC, JANE, &third]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(
        stdout,
        format!("{third}: this save deleted the file\n{TOPIC}: no longer links to {first}\n")
    );
}

#[test]
fn a_line_needs_a_yes_to_be_over_when_the_save_also_changes_the_kind() {
    let kind = "kinds/person.toml";
    let fixture = Fixture::without_remote();
    fixture.write(JANE, &role(CARPENTER, ""));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    let changed = fixture.read(kind).replace("moves_to = \"Earlier\"\n", "");
    fixture.write(kind, &changed);
    fixture.write(JANE, &role("", CARPENTER));
    let (code, stdout, stderr) = fixture.save(&[JANE, kind]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
}

#[test]
fn a_copy_in_earlier_frees_no_line_that_goes_away_later() {
    let fixture = Fixture::without_remote();
    fixture.write(JANE, &role(CARPENTER, CARPENTER));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    fixture.write(JANE, &role("", CARPENTER));
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
}

#[test]
fn lines_that_move_to_the_same_sections_of_another_file_need_no_yes() {
    let jo = "people/jo-hill.md";
    let old = CARPENTER.replace("2026-12-01", "2020-12-01");
    let agreed = "- 2026-12-03 | She calls. | owner\n";
    let page = |lines: &str, over: &str, agreed: &str| {
        role(lines, over).replace("## Earlier", &format!("## Agreed\n\n{agreed}\n## Earlier"))
    };
    let fixture = Fixture::without_remote();
    fixture.write(jo, &page(CARPENTER, &old, agreed));
    fixture.write(JANE, &page("", "", ""));
    let (code, stdout, stderr) = fixture.save(&[JANE, jo]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fs::remove_file(fixture.store().join(jo)).unwrap();
    fixture.write(JANE, &page(&format!("{agreed}{CARPENTER}"), &old, ""));
    let (code, stdout, stderr) = fixture.save(&[JANE, jo]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_forgetting_frees_no_line_that_is_said_to_be_over() {
    let fixture = Fixture::without_remote();
    let sings = "- 2026-12-01 | Sings on Sundays | owner\n";
    fixture.write(JANE, &role(&format!("{CARPENTER}{sings}"), ""));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    fixture.write(JANE, &role("", CARPENTER));
    let erased = fixture.read("erased.md") + "\n- 2026-12-20 | Singing | owner\n";
    fixture.write("erased.md", &erased);
    let (code, stdout, stderr) = fixture.save(&[JANE, "erased.md"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("The line left `Role`"), "{stdout}");
}

#[test]
fn a_line_is_over_only_when_earlier_is_the_only_place_that_takes_it() {
    let jo = "people/jo-hill.md";
    let old = CARPENTER.replace("2026-12-01", "2020-12-01");
    let of_jo = |now: &str, earlier: &str| role(now, earlier).replace("Jane Doe", "Jo Hill");
    let context =
        |page: &str, line: &str| page.replace("## Context\n", &format!("## Context\n\n{line}"));
    // Jane before and after, Jo before and after, and whether the save needs a yes.
    for (jane, jane_after, page, page_after, needs_yes) in [
        // The same words on the page of Jo keep nothing on the page of Jane.
        (
            role(CARPENTER, ""),
            role("", CARPENTER),
            of_jo(CARPENTER, ""),
            context(&of_jo(CARPENTER, ""), CONTEXT),
            true,
        ),
        // The line moves to another section, and an old copy of its words stands in "Earlier".
        (
            role(CARPENTER, &old),
            context(&role("", &old), CARPENTER),
            of_jo("", &old),
            context(&of_jo("", &old), CONTEXT),
            false,
        ),
        // The page of Jo goes away, and Jane's page already said that the line is over.
        (
            role(FOREMAN, CARPENTER),
            role(FOREMAN, CARPENTER),
            of_jo(CARPENTER, ""),
            String::new(),
            false,
        ),
        // The line comes from a page whose kind has no "Earlier".
        (
            role("", ""),
            role("", CARPENTER),
            topic("No source: larch is hard.", CARPENTER),
            topic("No source: larch is hard.", ""),
            true,
        ),
    ] {
        let fixture = Fixture::without_remote();
        let other = if page.contains("type: concept") {
            TOPIC
        } else {
            jo
        };
        fixture.write(JANE, &jane);
        fixture.write(other, &page);
        let (code, stdout, stderr) = fixture.save(&[JANE, other]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        fixture.write(JANE, &jane_after);
        if page_after.is_empty() {
            fs::remove_file(fixture.store().join(other)).unwrap();
        } else {
            fixture.write(other, &page_after);
        }
        let (code, stdout, stderr) = fixture.save(&[JANE, other]);
        let case = format!("{jane_after}\n{page_after}\n{stdout}{stderr}");
        assert_eq!(code, Some(i32::from(needs_yes)), "{case}");
    }
}

#[test]
fn an_unchanged_file_makes_no_new_line_an_old_one() {
    let fixture = Fixture::without_remote();
    let jo = "people/jo-hill.md";
    fixture.write(JANE, &role(CARPENTER, ""));
    fixture.write(jo, &role(FOREMAN, "").replace("Jane Doe", "Jo Hill"));
    assert_eq!(fixture.save(&[JANE, jo]).0, Some(0));
    fixture.write(JANE, &role(FOREMAN, CARPENTER));
    // The record reads only the files that changed, so it could not show a yes to this.
    let (code, stdout, stderr) = fixture.save(&[JANE, jo]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

/// A PATH whose first folder holds `script` as the command `name`. In the script, `REAL` stands
/// for the real command.
fn path_with(fixture: &Fixture, name: &str, script: &str) -> String {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|folder| folder.join(name))
        .find(|file| file.is_file())
        .unwrap_or_default();
    let bin = fixture.home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = script.replace("REAL", real.to_str().unwrap());
    fs::write(bin.join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{path}", bin.display())
}

#[test]
fn a_name_that_git_reads_as_a_pattern_takes_no_other_file() {
    let fixture = Fixture::new();
    fixture.write(".nother", "Another session writes this.\n");
    // An ignored file that a pattern fits does not make the name an ignored one.
    fs::write(fixture.store().join(".git/info/exclude"), ".xa\n").unwrap();
    let head = fixture.head();
    for name in [":(top)", ":/", ":(glob)**"] {
        let (code, _, stderr) = fixture.save(&[name]);
        assert_eq!(code, Some(2), "{name}: {stderr}");
        assert_eq!(fixture.head(), head, "{name}");
    }
    for name in [".n*", ".x[ab]"] {
        fixture.write(".xa", "Another session writes this.\n");
        fixture.write(name, "Text.\n");
        let (code, stdout, stderr) = fixture.save(&[name]);
        assert_eq!(code, Some(0), "{name}: {stdout}{stderr}");
        assert_eq!(fixture.committed(), name);
        assert_eq!(fixture.status(), "?? .nother", "{name}");
    }
}

#[test]
fn a_deleted_folder_is_no_file_to_save() {
    let fixture = with_jane(&[SHED]);
    fs::remove_dir_all(fixture.store().join("people")).unwrap();
    let head = fixture.head();
    let (code, _, stderr) = fixture.save(&["people"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(fixture.head(), head);
    // The deletion of the page itself asks for the answer to its proposal.
    assert_eq!(fixture.save(&[JANE]).0, Some(1));
    let (code, stdout, stderr) = fixture.save(&[JANE, "--no", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn only_the_user_can_open_the_copies_that_a_save_makes() {
    // Each program, when it works on a copy, and the folder of the copy.
    for (name, condition, folder) in [
        ("rumdl", "[ \"$1\" = check ]", "."),
        ("betterleaks", "[ \"$1\" = fs ]", "."),
        (
            "git",
            // The index in the git folder is no copy.
            "[ -n \"$GIT_INDEX_FILE\" ] && [ \"${GIT_INDEX_FILE#*/.git/}\" = \"$GIT_INDEX_FILE\" ]",
            "$(dirname \"$GIT_INDEX_FILE\")",
        ),
    ] {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
        let seen = fixture.home.path().join("seen");
        let script = format!(
            "if {condition}; then ls -ld \"{folder}\" >> '{}'; fi\nexec 'REAL' \"$@\"",
            seen.display()
        );
        let path = path_with(&fixture, name, &script);
        let (code, stdout, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
        assert_eq!(code, Some(0), "{name}: {stdout}{stderr}");
        let seen = fs::read_to_string(seen).unwrap();
        assert!(!seen.is_empty(), "{name}");
        assert!(
            seen.lines().all(|line| line.starts_with("drwx------")),
            "{name}: {seen}"
        );
    }
}

#[test]
fn an_edit_that_comes_after_the_checks_stays_out_of_the_commit() {
    let fixture = Fixture::new();
    let page = jane(&[SHED_OWNER], "stable");
    fixture.write(JANE, &page);
    let late = fixture.store().join(JANE);
    let script = format!(
        "if [ \"$1\" = check ]; then echo 'A later edit.' > '{}'; fi\nexec 'REAL' \"$@\"",
        late.display()
    );
    let path = path_with(&fixture, "rumdl", &script);
    let (code, stdout, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let saved = git(&fixture.store(), &["show", &format!("HEAD:{JANE}")]);
    assert_eq!(saved, page.trim_end());
    assert_eq!(fixture.read(JANE), "A later edit.\n");
    assert_eq!(fixture.status(), format!(" M {JANE}"));
}

#[test]
fn a_line_break_in_a_name_writes_no_answer_into_the_record() {
    let fixture = Fixture::new();
    let head = fixture.head();
    for name in [".a\n\nYes: people/jane-doe.md", ".a\rb", ".a\u{85}b"] {
        fixture.write(name, "Text.\n");
        let (code, _, stderr) = fixture.save(&[name]);
        assert_eq!(code, Some(2), "{name:?}: {stderr}");
        assert_eq!(fixture.head(), head, "{name:?}");
    }
}

#[test]
fn a_store_behind_a_symlink_takes_the_real_path_of_a_file() {
    let fixture = Fixture::new();
    let link = fixture.home.path().join("link");
    std::os::unix::fs::symlink(fixture.store(), &link).unwrap();
    fixture.write(JANE, &jane(&[], "stable"));
    let real = fixture.store().join(JANE);
    let args = [
        "--store",
        link.to_str().unwrap(),
        "save",
        real.to_str().unwrap(),
    ];
    let (code, stdout, stderr) = fixture.kuma(&args);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.committed(), JANE);

    // A path from the store root means the same file.
    fixture.write(JANE, &jane(&[SHED], "stable"));
    let relative = [&args[..3], &[JANE]].concat();
    let (code, stdout, stderr) = fixture.kuma(&relative);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(JANE, &jane(&[], "stable"));
    let withdrawn = [&args[..], &["--withdraw", real.to_str().unwrap()]].concat();
    let (code, stdout, stderr) = fixture.kuma(&withdrawn);
    assert_eq!(code, Some(0), "{stdout}{stderr}");

    // The path of an answer is read in the same way.
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[], "stable"));
    let args = [&args[..], &["--yes", real.to_str().unwrap()]].concat();
    let (code, stdout, stderr) = fixture.kuma(&args);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_save_counts_only_the_files_that_changed() {
    let fixture = with_jane(&[]);
    fixture.write(
        "hot.md",
        "---\ntitle: Core\n---\n\nThe owner builds a shed.\n",
    );
    let (code, stdout, stderr) = fixture.save(&["hot.md", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stderr.contains("saved 1 file in "), "{stderr}");
    assert_eq!(
        git(&fixture.store(), &["log", "-1", "--format=%s"]),
        "Save hot.md"
    );
}

#[test]
fn a_page_in_a_folder_that_git_ignores_everywhere_is_saved() {
    let fixture = with_jane(&[]);
    fs::write(fixture.home.path().join("ignore"), "people/\n").unwrap();
    fs::write(
        fixture.home.path().join(".gitconfig"),
        "[core]\n\texcludesFile = ~/ignore\n",
    )
    .unwrap();
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.committed(), JANE);
}

#[test]
fn a_save_does_not_end_a_merge_of_plain_git() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    git(&store, &["switch", "--quiet", "-c", "other"]);
    fixture.write(".other", "Text.\n");
    git(&store, &["add", ".other"]);
    git(&store, &["commit", "--quiet", "--no-verify", "-m", "Other"]);
    git(&store, &["switch", "--quiet", "main"]);
    git(
        &store,
        &["merge", "--quiet", "--no-ff", "--no-commit", "other"],
    );
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let head = fixture.head();
    // Git keeps the state of a cherry-pick in a file of the same form.
    for state in ["MERGE_HEAD", "CHERRY_PICK_HEAD"] {
        let (code, _, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(2), "{state}: {stderr}");
        assert_eq!(fixture.head(), head, "{state}");
        assert!(store.join(".git").join(state).exists(), "{state}");
        if state == "MERGE_HEAD" {
            let from = store.join(".git/MERGE_HEAD");
            fs::rename(from, store.join(".git/CHERRY_PICK_HEAD")).unwrap();
        }
    }
}

#[test]
fn a_commit_that_another_command_makes_during_a_save_stays_whole() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    fixture.write(
        "hot.md",
        "---\ntitle: Core\n---\n\nThe owner builds a shed.\n",
    );
    let script = format!(
        "if [ \"$1\" = check ]; then cd '{}' && sed -i.old s/carpenter/baker/ {JANE} && rm {JANE}.old && git commit -qnm Baker {JANE} && cd \"$OLDPWD\"; fi\nexec 'REAL' \"$@\"",
        store.display()
    );
    let path = path_with(&fixture, "rumdl", &script);
    let (code, _, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", "hot.md"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(git(&store, &["log", "-1", "--format=%s"]), "Baker");
    assert_eq!(fixture.status(), " M hot.md");
    // The same save works once the store stands still.
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.committed(), "hot.md");
    assert!(git(&store, &["show", &format!("HEAD:{JANE}")]).contains("A baker."));
    assert_eq!(fixture.status(), "");
}

#[test]
fn a_named_file_that_did_not_change_leaves_nothing_staged() {
    let fixture = with_jane(&[]);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    git(&fixture.store(), &["add", JANE]);
    fixture.write(JANE, &jane(&[], "stable"));
    fixture.write(
        "hot.md",
        "---\ntitle: Core\n---\n\nThe owner builds a shed.\n",
    );
    let (code, stdout, stderr) = fixture.save(&["hot.md", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.status(), "");
}

#[test]
fn a_name_with_an_accent_of_its_own_is_saved() {
    // The accent is a character of its own, and on macOS git joins the two.
    let fixture = Fixture::new();
    let name = ".cafe\u{301}";
    fixture.write(name, "Text.\n");
    let (code, stdout, stderr) = fixture.save(&[name]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stderr.contains("saved 1 file in "), "{stderr}");
    assert_eq!(fixture.status(), "");
}

#[test]
fn a_file_that_takes_the_place_of_others_deletes_none_unasked() {
    let fixture = with_jane(&[SHED]);
    let store = fixture.store();
    let head = fixture.head();
    fs::remove_file(store.join(JANE)).unwrap();
    let hidden = format!("{JANE}/.note");
    fixture.write(&hidden, "Text.\n");
    let (code, _, stderr) = fixture.save(&[&hidden]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains(JANE), "{stderr}");
    assert_eq!(fixture.head(), head);

    // A file in the place of a folder.
    fs::remove_dir_all(store.join(JANE)).unwrap();
    git(&store, &["checkout", "--", JANE]);
    fixture.write(".d/a", "Text.\n");
    assert_eq!(fixture.save(&[".d/a"]).0, Some(0));
    fs::remove_dir_all(store.join(".d")).unwrap();
    fixture.write(".d", "Text.\n");
    let (code, _, stderr) = fixture.save(&[".d"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains(".d/a"), "{stderr}");
}

#[test]
fn a_commit_during_the_signing_takes_nothing_of_the_save() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let script = format!(
        "git -C '{}' commit -qn --allow-empty --no-gpg-sign -m Other\nexit 1",
        store.display()
    );
    let path = path_with(&fixture, "gpg-of-the-test", &script);
    git(&store, &["config", "gpg.program", "gpg-of-the-test"]);
    git(&store, &["config", "commit.gpgSign", "true"]);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, _, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(git(&store, &["log", "-1", "--format=%s"]), "Other");
    assert_eq!(fixture.committed(), "");
    assert_eq!(fixture.status(), format!(" M {JANE}"));
}

#[test]
fn a_save_signs_its_commit_when_git_is_set_to_sign() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let key = fixture.home.path().join("key");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "test", "-f"])
        .arg(&key)
        .status()
        .unwrap();
    assert!(made.success());
    git(&store, &["config", "gpg.format", "ssh"]);
    git(
        &store,
        &["config", "user.signingKey", key.to_str().unwrap()],
    );
    let lines: [&[&str]; 2] = [&[SHED_OWNER], &[SHED_OWNER, TEA]];
    for ((signs, count), lines) in [("true", 1), ("false", 0)].into_iter().zip(lines) {
        git(&store, &["config", "commit.gpgSign", signs]);
        fixture.write(JANE, &jane(lines, "stable"));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        let commit = git(&store, &["cat-file", "commit", "HEAD"]);
        assert_eq!(commit.matches("\ngpgsig ").count(), count, "{commit}");
    }
    // A value that git cannot read stops the save, as it stops `git commit`.
    git(&store, &["config", "commit.gpgSign", "maybe"]);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, _, stderr) = fixture.save(&[JANE, "--no", JANE]);
    assert_eq!(code, Some(2), "{stderr}");
}

#[test]
fn no_other_command_commits_while_the_branch_and_the_index_change() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let script = format!(
        "for word; do if [ \"$word\" = update-ref ]; then 'REAL' -C '{}' commit -qn --allow-empty -m Other; fi; done\nexec 'REAL' \"$@\"",
        store.display()
    );
    let path = path_with(&fixture, "git", &script);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, _, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        git(&store, &["log", "-1", "--format=%s"]),
        format!("Save {JANE}")
    );
    assert_eq!(fixture.status(), "");
}

#[test]
fn a_save_that_is_killed_after_its_commit_takes_nothing_back() {
    for deletes in [false, true] {
        let fixture = with_jane(&[]);
        let store = fixture.store();
        let script = "for word; do if [ \"$word\" = update-ref ]; then 'REAL' \"$@\"; kill -9 $PPID; exit 1; fi; done\nexec 'REAL' \"$@\"";
        let path = path_with(&fixture, "git", script);
        if deletes {
            fs::remove_file(store.join(JANE)).unwrap();
        } else {
            fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
        }
        let (code, _, _) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
        assert_eq!(code, None);
        let saved = fixture.head();
        // Until the next command of kuma, git makes no commit from the older index.
        let other = git_output(&store, &["commit", "--quiet", "--no-verify", "-m", "Other"]);
        assert!(!other.status.success());
        // A failing git command does not say that the commit is missing.
        let script =
            "for word; do [ \"$word\" != merge-base ] || exit 128; done\nexec 'REAL' \"$@\"";
        let fails = path_with(&fixture, "git", script);
        let (code, _, _) = fixture.kuma_with(&[("PATH", &fails)], &["save", "hot.md"]);
        assert_eq!(code, Some(2));
        assert_eq!(fixture.kuma(&["save", "hot.md"]).0, Some(0));
        assert_eq!(fixture.head(), saved);
        assert_eq!(fixture.status(), "");
        assert!(!store.join(".git/index.lock").exists());
    }
}

#[test]
fn a_lock_of_another_git_command_stays() {
    let fixture = with_jane(&[]);
    let lock = fixture.store().join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    fs::write(fixture.store().join(".git/kuma/index-note"), "a\nb\n").unwrap();
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let head = fixture.head();
    let (code, _, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains(lock.to_str().unwrap()), "{stderr}");
    assert!(lock.exists());
    assert_eq!(fixture.head(), head);
}

#[test]
fn a_foreign_commit_with_a_slow_hook_takes_nothing_of_a_save() {
    // Git reads the index again after the hook, and holds no lock while the hook runs.
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let (ready, go) = (
        fixture.home.path().join("ready"),
        fixture.home.path().join("go"),
    );
    let hooks = fixture.home.path().join("hooks");
    fs::create_dir(&hooks).unwrap();
    let hook = format!(
        "#!/bin/sh\ntouch '{}'\nwhile [ ! -e '{}' ]; do sleep 0.01; done\n",
        ready.display(),
        go.display()
    );
    fs::write(hooks.join("pre-commit"), hook).unwrap();
    fs::set_permissions(hooks.join("pre-commit"), fs::Permissions::from_mode(0o755)).unwrap();
    fixture.write(".other", "Text.\n");
    git(&store, &["add", ".other"]);
    let script = format!(
        "for word; do if [ \"$word\" = update-ref ]; then touch '{}'; while [ \"$('REAL' -C '{}' log -1 --format=%s)\" != Other ]; do sleep 0.01; done; fi; done\nexec 'REAL' \"$@\"",
        go.display(),
        store.display()
    );
    let path = path_with(&fixture, "git", &script);
    std::thread::scope(|scope| {
        let hooks = format!("core.hooksPath={}", hooks.display());
        let store = &store;
        let other = scope.spawn(move || git(store, &["-c", &hooks, "commit", "-qm", "Other"]));
        while !ready.exists() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
        let (code, _, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
        assert_eq!(code, Some(2), "{stderr}");
        other.join().unwrap();
    });
    assert_eq!(fixture.committed(), ".other");
    assert_eq!(fixture.status(), format!(" M {JANE}"));
}

#[test]
fn a_save_that_is_killed_at_its_commit_can_be_repeated() {
    for deletes in [false, true] {
        let fixture = with_jane(&[]);
        let store = fixture.store();
        let script = "for word; do if [ \"$word\" = update-ref ]; then kill -9 $PPID; exit 1; fi; done\nexec 'REAL' \"$@\"";
        let path = path_with(&fixture, "git", script);
        if deletes {
            fs::remove_file(store.join(JANE)).unwrap();
        } else {
            fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
        }
        let head = fixture.head();
        let (code, _, _) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
        assert_eq!((code, fixture.head()), (None, head));
        // A save of another file leaves the edit as it was before.
        assert_eq!(fixture.save(&["hot.md"]).0, Some(0));
        let state = if deletes { "D" } else { "M" };
        assert_eq!(fixture.status(), format!(" {state} {JANE}"));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        assert_eq!(fixture.committed(), JANE);
        assert_eq!(fixture.status(), "");
    }
}

#[test]
fn an_edit_in_the_second_of_a_save_stays_visible() {
    // Git compares the time of a file with the time of the index to see such an edit.
    let fixture = with_jane(&[]);
    let store = fixture.store();
    fixture.write(".note", "Day 11.\n");
    assert_eq!(fixture.save(&[".note"]).0, Some(0));
    // Git trusts the times alone, without the change time that nobody can set.
    git(&store, &["config", "core.trustctime", "false"]);
    git(&store, &["config", "core.checkStat", "minimal"]);
    git(&store, &["update-index", "--refresh"]);
    let (note, index) = (store.join(".note"), store.join(".git/index"));
    let script = format!(
        "for word; do if [ \"$word\" = commit-tree ]; then cp -p '{0}' '{0}.x'; printf 'Day 12.\\n' > '{0}'; touch -r '{0}.x' '{0}' '{1}'; rm '{0}.x'; fi; done\nexec 'REAL' \"$@\"",
        note.display(),
        index.display()
    );
    let path = path_with(&fixture, "git", &script);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, stdout, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.status(), " M .note");
}

#[test]
fn a_file_that_another_command_stages_during_a_save_stays_staged() {
    let fixture = with_jane(&[]);
    fixture.write(".other", "Text.\n");
    let script = format!(
        "for word; do if [ \"$word\" = --refresh ]; then (unset GIT_INDEX_FILE; 'REAL' -C '{}' add .other); fi; done\nexec 'REAL' \"$@\"",
        fixture.store().display()
    );
    let path = path_with(&fixture, "git", &script);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, stdout, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(fixture.committed(), JANE);
    assert_eq!(fixture.status(), "A  .other");
}

#[test]
fn a_save_that_cannot_ask_git_for_the_branch_is_finished_by_the_next_one() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let flag = fixture.home.path().join("moved");
    let script = format!(
        "for word; do case \"$word\" in update-ref) 'REAL' \"$@\"; touch '{0}'; exit 1;; rev-parse) [ ! -e '{0}' ] || exit 128;; esac; done\nexec 'REAL' \"$@\"",
        flag.display()
    );
    let path = path_with(&fixture, "git", &script);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, _, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(store.join(".git/index.lock").exists());
    assert_eq!(fixture.kuma(&["save", "hot.md"]).0, Some(0));
    assert_eq!(fixture.committed(), JANE);
    assert_eq!(fixture.status(), "");
}

#[test]
fn a_killed_save_whose_commit_git_removed_stops_no_later_one() {
    let fixture = with_jane(&[]);
    let store = fixture.store();
    let script = "for word; do if [ \"$word\" = update-ref ]; then kill -9 $PPID; exit 1; fi; done\nexec 'REAL' \"$@\"";
    let path = path_with(&fixture, "git", script);
    fixture.write(JANE, &jane(&[SHED_OWNER], "stable"));
    let (code, _, _) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, None);
    git(&store, &["prune", "--expire=now"]);
    let (code, _, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(fixture.committed(), JANE);
    assert_eq!(fixture.status(), "");
}

/// The day of December 2026 on which a save of these tests runs, as the value of a time.
fn noon(day: u8) -> String {
    format!("at: \"2026-12-{day}T12:00:00Z\" }}\n")
}

fn written(day: u8) -> String {
    format!("generated: {{ by: \"agent:claude\", {}", noon(day))
}

fn confirmed(day: u8) -> String {
    format!("verified: {{ by: \"human:owner\", {}", noon(day))
}

/// The path of a decision, its text as saved on December 20, and the same decision as a draft.
fn timed_decision() -> (&'static str, String, String) {
    let first = decision().replace(
        "verified: { by: \"human:owner\", at: 2026-12-20 }\n",
        &confirmed(20),
    );
    let draft = first
        .replace("status: stable", "status: draft")
        .replace(&confirmed(20), "verified:\n");
    ("decisions/2026-12-20-use-larch.md", first, draft)
}

#[test]
fn a_save_writes_the_time_of_a_change_and_of_a_yes() {
    let (path, first, draft) = timed_decision();
    let rejected = first.replace("status: stable", "status: rejected");
    let oak = first.replace("Larch for the walls.", "Oak for the walls.");
    let link = first.replace(
        "## People\n",
        "## People\n\n- [Jane Doe](../people/jane-doe.md)\n",
    );
    let other_time = link.replace(&written(20), &written(28));
    for (what, before, after, days) in [
        ("a link comes", &first, &link, (20, 20)),
        (
            "a link comes, and Claude writes a time",
            &first,
            &other_time,
            (20, 20),
        ),
        ("the words change", &first, &oak, (22, 22)),
        ("the owner agrees with a proposal", &draft, &first, (20, 22)),
        ("the owner takes a no back", &rejected, &first, (20, 22)),
    ] {
        let fixture = with_jane(&[]);
        fixture.write(path, before);
        let (code, stdout, stderr) = fixture.save(&[path]);
        assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        fixture.write(path, after);
        let args = ["save", path, "--yes", path];
        let args = if days.1 == 20 { &args[..2] } else { &args };
        let (code, stdout, stderr) = fixture.kuma_with(&[("KUMA_TODAY", "2026-12-22")], args);
        assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        let saved = fixture.read(path);
        assert!(saved.contains(&written(days.0)), "{what}: {saved}");
        assert!(saved.contains(&confirmed(days.1)), "{what}: {saved}");
        assert_eq!(
            git(&fixture.store(), &["status", "--porcelain"]),
            "",
            "{what}"
        );
    }
}

#[test]
fn a_save_renews_no_confirmation_of_what_the_owner_did_not_state() {
    let (path, first, draft) = timed_decision();
    let evidence = |line: &str| first.replace("## Evidence\n", &format!("## Evidence\n\n{line}\n"));
    let claimed = evidence("- 2026-12-20 | It lasts. | <https://example.com/larch> | claimed");
    let proposed = evidence("- 2026-12-20 | It lasts. | claude | proposed");
    let owned = evidence("- 2026-12-20 | It lasts. | owner");
    let new_day = owned.replace("- 2026-12-20 | It", "- 2026-12-21 | It");
    let again = owned.replace(
        "| It lasts. | owner\n",
        "| It lasts. | owner\n- 2026-12-19 | It lasts. | owner\n",
    );
    let by_hand = draft.replace("verified:\n", &confirmed(21));
    let tagged = first.replace("superseded_by:\n", "superseded_by:\ntags: [wood]\n");
    for (what, before, after, answer, written_on, confirmed_on) in [
        ("a claim comes", &first, &claimed, "", 22, Some(20)),
        ("a proposal comes", &first, &proposed, "", 22, Some(20)),
        (
            "a proposal goes",
            &proposed,
            &first,
            "--withdraw",
            22,
            Some(20),
        ),
        (
            "a line gets another day",
            &owned,
            &new_day,
            "",
            22,
            Some(20),
        ),
        ("the owner states more", &first, &owned, "", 22, Some(22)),
        ("the owner says it again", &owned, &again, "", 22, Some(22)),
        ("a tag comes", &first, &tagged, "", 20, Some(20)),
        (
            "a draft gets a time by hand",
            &draft,
            &by_hand,
            "",
            20,
            None,
        ),
    ] {
        let fixture = with_jane(&[]);
        fixture.write(path, before);
        let (code, stdout, stderr) = fixture.save(&[path]);
        assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        fixture.write(path, after);
        let args = ["save", path, answer, path];
        let args = if answer.is_empty() { &args[..2] } else { &args };
        let (code, stdout, stderr) = fixture.kuma_with(&[("KUMA_TODAY", "2026-12-22")], args);
        assert_eq!(code, Some(0), "{what}: {stdout}{stderr}");
        let saved = fixture.read(path);
        let verified = confirmed_on.map_or("verified:\n".to_owned(), confirmed);
        assert!(saved.contains(&written(written_on)), "{what}: {saved}");
        assert!(saved.contains(&verified), "{what}: {saved}");
    }
}

#[test]
fn a_page_gets_the_time_of_its_new_words_and_no_confirmation() {
    let fixture = with_jane(&[]);
    fixture.write(JANE, &jane(&[SHED], "stable"));
    let today = [("KUMA_TODAY", "2026-12-22")];
    let (code, stdout, stderr) = fixture.kuma_with(&today, &["save", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let saved = fixture.read(JANE);
    assert!(
        saved.contains(&written(22)) && !saved.contains("verified"),
        "{saved}"
    );
}
