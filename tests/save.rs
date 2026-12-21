//! Tests of `kuma save`, the pre-commit hook of a store, and the pull of `kuma edit`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A git identity for the commits that kuma makes, because the cleared environment has none.
const GIT_IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "Kuma Test"),
    ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
    ("GIT_COMMITTER_NAME", "Kuma Test"),
    ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
];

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
            home: tempfile::tempdir().unwrap(),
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
        let output = Command::new(env!("CARGO_BIN_EXE_kuma"))
            .current_dir(self.home.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.home.path())
            .envs(GIT_IDENTITY)
            .env("KUMA_TODAY", "2026-12-20")
            .envs(vars.iter().copied())
            .args(args)
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }

    /// Creates an item with `kuma new` and returns its path from the store root.
    fn new_item(&self, kind: &str, title: &str, fields: &[&str]) -> String {
        let mut args = vec![
            "new",
            kind,
            "--title",
            title,
            "--summary",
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
        fs::write(self.store().join(path), text).unwrap();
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
    Command::new("git")
        .current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .envs(GIT_IDENTITY)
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
        .filter(|line| !line.starts_with("summary:"))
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
    let (code, stdout, stderr) = fixture.save(&[&project]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(
        stdout,
        format!("{decision}:13: [K006] a path in `project` names no file in the store\n")
    );
    assert_eq!(fixture.head(), head);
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
        ("people/nobody.md", "names no file, and git has none"),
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
        stderr.ends_with("; the commit stays local, and the next save tries again\n"),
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
fn save_rebases_onto_the_remote_and_keeps_unsaved_edits() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(clone.join("hot.md"), format!("{CORE}\nFrom the laptop.\n")).unwrap();
    push_from(&clone, "Laptop");
    let item = fixture.new_item("person", "Jane Doe", &[]);
    fixture.write("erased.md", "---\ntitle: Erased\n---\n\nA topic.\n");
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(
        git(&fixture.store(), &["log", "--format=%s"]),
        format!("Save {item}\nLaptop\nCreate the Kuma store")
    );
    assert_eq!(
        fixture.read("hot.md"),
        format!("{CORE}\nFrom the laptop.\n")
    );
    assert_eq!(fixture.status(), " M erased.md");
    assert_eq!(fixture.remote_head(), fixture.head());
}

#[test]
fn a_conflicting_pull_is_undone_and_the_commit_stays_local() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(clone.join("hot.md"), format!("{CORE}\nFrom the laptop.\n")).unwrap();
    push_from(&clone, "Laptop");
    fixture.write("hot.md", &format!("{CORE}\nFrom the desktop.\n"));
    let (code, _, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains("not pushed, because the pull failed: "),
        "{stderr}"
    );
    assert!(!fixture.store().join(".git/rebase-merge").exists());
    assert!(!fixture.store().join(".git/rebase-apply").exists());
    assert_eq!(
        git(&fixture.store(), &["log", "-1", "--format=%s"]),
        "Save hot.md"
    );
    assert_eq!(
        fixture.read("hot.md"),
        format!("{CORE}\nFrom the desktop.\n")
    );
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
fn a_save_waits_for_no_other_save_and_names_the_lock() {
    let fixture = Fixture::new();
    let item = fixture.new_item("person", "Jane Doe", &[]);
    let lock = fixture.store().join(".git/kuma-save.lock");
    fs::write(&lock, "").unwrap();
    let head = fixture.head();
    let (code, _, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert_eq!(
        stderr,
        format!(
            "kuma save: another save is running; when none is, delete {}\n",
            lock.display()
        )
    );
    assert_eq!(fixture.head(), head);
    fs::remove_file(&lock).unwrap();
    assert_eq!(fixture.save(&[&item]).0, Some(0));
    assert!(!lock.exists());
}

/// The store file of a new store with one line replaced.
fn store_file_with(fixture: &Fixture, from: &str, to: &str) {
    let text = fixture.read(".kuma.toml");
    assert!(text.contains(from), "{text}");
    fixture.write(".kuma.toml", &text.replace(from, to));
}

#[test]
fn loosening_the_never_rules_needs_confirm() {
    let fixture = Fixture::new();
    store_file_with(
        &fixture,
        "personal_numbers = \"warn\"",
        "personal_numbers = \"off\"",
    );
    let head = fixture.head();
    let (code, stdout, stderr) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(
        stdout,
        ".kuma.toml: the change loosens the never rules: personal_numbers goes from warn to off; it needs the owner's yes and kuma save --confirm\n"
    );
    assert_eq!(fixture.head(), head);
    let (code, _, stderr) = fixture.kuma(&["save", "--confirm", ".kuma.toml"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    let saved = git(&fixture.store(), &["show", "HEAD:.kuma.toml"]);
    assert!(saved.contains("personal_numbers = \"off\""), "{saved}");
}

#[test]
fn lowering_secrets_from_block_needs_confirm() {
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
fn an_allowed_hash_needs_confirm() {
    let hash = "a".repeat(64);
    let fixture = Fixture::new();
    store_file_with(&fixture, "allowed = []", &format!("allowed = [\"{hash}\"]"));
    let (code, stdout, _) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.contains(&format!(": `allowed` gains {hash};")),
        "{stdout}"
    );
    let (code, _, stderr) = fixture.kuma(&["save", "--confirm", ".kuma.toml"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    store_file_with(&fixture, &format!("allowed = [\"{hash}\"]"), "allowed = []");
    let (code, _, stderr) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(0), "removing a hash tightens: {stderr}");
}

#[test]
fn tightening_the_never_rules_needs_no_confirm() {
    let fixture = Fixture::new();
    store_file_with(
        &fixture,
        "personal_numbers = \"warn\"",
        "personal_numbers = \"block\"",
    );
    let (code, stdout, stderr) = fixture.save(&[".kuma.toml"]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
}

#[test]
fn tightening_the_never_rules_checks_the_whole_store() {
    let fixture = Fixture::new();
    fixture.write("hot.md", &format!("{CORE}\nCPR 010190-1234\n"));
    assert_eq!(
        fixture.save(&["hot.md"]).0,
        Some(0),
        "a personal number only warns"
    );
    store_file_with(
        &fixture,
        "personal_numbers = \"warn\"",
        "personal_numbers = \"block\"",
    );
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

#[test]
fn edit_pulls_before_it_opens() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(clone.join("hot.md"), format!("{CORE}\nFrom the laptop.\n")).unwrap();
    push_from(&clone, "Laptop");
    let (code, _, stderr) = fixture.kuma_with(&[("EDITOR", "true")], &["edit"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stderr, "");
    assert_eq!(fixture.head(), fixture.remote_head());
}

#[test]
fn edit_opens_the_store_when_the_pull_fails() {
    let fixture = Fixture::new();
    fs::rename(fixture.remote(), fixture.home.path().join("away.git")).unwrap();
    let marker = fixture.home.path().join("opened");
    let editor = format!("touch {}", marker.display());
    let (code, _, stderr) = fixture.kuma_with(&[("EDITOR", &editor)], &["edit"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(
        stderr.starts_with("kuma edit: the pull failed: "),
        "{stderr}"
    );
    assert!(
        stderr.ends_with("; the store opens without the newest changes\n"),
        "{stderr}"
    );
    assert!(marker.exists());
}
