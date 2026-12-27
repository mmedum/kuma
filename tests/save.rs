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

/// A folder under its real path. The temporary folder of macOS is behind a symlink, and kuma and
/// git print the real path.
fn temp_folder() -> tempfile::TempDir {
    tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap()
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
        let output = Command::new(env!("CARGO_BIN_EXE_kuma"))
            .current_dir(self.home.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.home.path())
            .envs(GIT_IDENTITY)
            .env("KUMA_TODAY", "2026-12-20")
            .env("GIT_ALLOW_PROTOCOL", "file:ssh")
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
fn a_change_that_the_formatting_undoes_is_no_change() {
    let fixture = with_jane(&[]);
    let head = fixture.head();
    let padded = format!("{}\n\n", jane(&[], "current"));
    fixture.write(JANE, &padded);
    let (code, _, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "kuma save: nothing to do\n");
    assert_eq!(fixture.head(), head);
    assert_eq!(fixture.status(), "");

    fixture.write(JANE, &padded);
    let (code, _, stderr) = fixture.kuma(&["save", JANE, "--used", "./people/jane-doe.md"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        last_message(&fixture.store()),
        "Save the record\n\nUsed: people/jane-doe.md"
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
        fixture.write(JANE, &jane(&[SHED_YES], "current"));
        git(&store, &["add", JANE]);
        fixture.write(JANE, &jane(&[], "current"));
    };
    let delete = || {
        git(&store, &["rm", "--quiet", "--cached", JANE]);
    };
    for stage in [&edit as &dyn Fn(), &delete] {
        for args in [vec!["save", JANE], vec!["save", JANE, "--used", JANE]] {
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
    fixture.write(JANE, &jane(&[SHED_YES], "current"));
    git(&fixture.store(), &["add", JANE]);
    fixture.write(JANE, &jane(&[], "current"));
    let (code, _, stderr) = fixture.kuma(&["save", JANE, "--yes", JANE]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(fixture.status(), format!("MM {JANE}"));
}

#[test]
fn a_file_whose_changes_git_skips_does_not_stop_the_notes() {
    let fixture = with_jane(&[]);
    git(&fixture.store(), &["update-index", "--skip-worktree", JANE]);
    for text in [jane(&[], "current"), jane(&[SHED_YES], "current")] {
        fixture.write(JANE, &text);
        let (code, stdout, stderr) = fixture.kuma(&["save", JANE, "--used", JANE]);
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
        format!("{decision}:13: [K006] a path in `project` names no file in the store\n")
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
fn a_conflict_stops_the_pull_and_the_commit_stays_local() {
    let fixture = Fixture::new();
    let clone = fixture.clone("laptop");
    fs::write(clone.join("hot.md"), format!("{CORE}\nFrom the laptop.\n")).unwrap();
    push_from(&clone, "Laptop");
    fixture.write("hot.md", &format!("{CORE}\nFrom the desktop.\n"));
    let (code, _, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains("; the changes of both machines to hot.md do not fit together; "),
        "{stderr}"
    );
    assert!(!fixture.store().join(".git/MERGE_HEAD").exists());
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
        b"store_format = 1\n# \xff\n[never]\nsecrets = \"off\"\nallowed = [\"".as_slice(),
        "a".repeat(64).as_bytes(),
        b"\"]\n",
    ]
    .concat();
    for broken in [
        Some(b"store_format = 1\n\n[never]\nsecrets = 1\n".as_slice()),
        Some(b"store_format = 1\n"),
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
        fixture.write("hot.md", &format!("{CORE}\nPassword: hunter22\n"));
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
    fixture.write("hot.md", &format!("{CORE}\nPassword: hunter22\n"));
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
            "{decision}:13: [K006] a path in `project` names no file in the store\nnew files that this save does not name: {project}; when a line above needs one of them, save it in the same command\n"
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
            "because the remote changed hot.md, which holds edits that no save took; save it first;"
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
        let commit = Command::new("git")
            .current_dir(&store)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &store)
            .envs(GIT_IDENTITY)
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
        .filter(|line| !line.starts_with("summary:"))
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
        stderr.contains("because the remote changed notes.md,"),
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
fn edit_without_a_remote_pulls_nothing_and_says_nothing() {
    let fixture = Fixture::without_remote();
    let (code, _, stderr) = fixture.kuma_with(&[("EDITOR", "true")], &["edit"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stderr, "");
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
        stderr.contains(&format!("because the remote changed {item},")),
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

// The owner's answers, the record of use, and the running record (D-24).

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
        "---\ntype: person\ntitle: Jane Doe\nsummary: A carpenter.\naliases: []\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\nrests_on: []\nstatus: {status}\nreplaced_by:\n---\n\n## Role\n\n## Context\n\n## How to work with them\n\n## Agreed\n\n{agreed}## Topics\n\n## Entries\n"
    )
}

/// A store with Jane's page saved, holding `lines` under "Agreed".
fn with_jane(lines: &[&str]) -> Fixture {
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(lines, "current"));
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
        fixture.write(JANE, &jane(after, "current"));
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
        fixture.write(JANE, &jane(after, "current"));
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
        .replace("status: current", "status: replaced")
        .replace("replaced_by:", &format!("replaced_by: {new}"));
    fixture.write(&old, &replaced);
    let (code, stdout, stderr) = fixture.save(&[&new, &old]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_status_that_leaves_proposed_needs_an_answer() {
    let cases = [
        ("current", &[][..], Some(1)),
        ("current", &["--yes", JANE][..], Some(0)),
        ("rejected", &["--no", JANE][..], Some(0)),
        ("rejected", &["--yes", JANE][..], Some(1)),
        ("set-aside", &[][..], Some(0)),
        ("replaced", &[][..], Some(1)),
        ("replaced", &["--no", JANE][..], Some(1)),
        ("replaced", &["--withdraw", JANE][..], Some(0)),
    ];
    for (status, options, expected) in cases {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[], "proposed"));
        assert_eq!(fixture.save(&[JANE]).0, Some(0));
        let page = jane(&[], status);
        if status == "replaced" {
            fixture.write("people/jane-d.md", &jane(&[], "current"));
            assert_eq!(fixture.save(&["people/jane-d.md"]).0, Some(0));
            let by = "replaced_by: people/jane-d.md";
            fixture.write(JANE, &page.replace("replaced_by:", by));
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
        "---\ntype: project\ntitle: {title}\nsummary: A project.\naliases: []\ncreated: 2026-12-01\nupdated: 2026-12-20\norigin: owner\nrests_on: []\nstatus: current\nstate: active\nreplaced_by:\n---\n\n## Purpose\n\n## Current state\n\n## Commitments\n\n{}\n\n## People\n\n## Tried and dropped\n\n## Where things live\n\n## Topics\n\n## Entries\n",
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
        "---\ntype: history\ntitle: Jane Doe, older lines\nsummary: Older lines of the page.\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\npage: {JANE}\n---\n\n## Agreed\n\n{}\n",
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
        let from = |page: String| page.replace("origin: owner", &format!("origin: {origin}"));
        let fixture = Fixture::new();
        fixture.write(JANE, &from(jane(&[SHED, TEA], "current")));
        let yes: Lines = if origin == "claude" {
            &["--yes", JANE]
        } else {
            &[]
        };
        assert_eq!(fixture.save(&[&[JANE], yes].concat()).0, Some(0));
        fixture.write(JANE, &from(jane(&[SHED], "current")));
        fixture.write(HISTORY, &from(history(&[TEA])));
        let (code, stdout, stderr) = fixture.save(&[JANE, HISTORY]);
        assert_eq!(code, Some(0), "{origin}, moved\n{stdout}{stderr}");

        fixture.write(JANE, &from(jane(&[], "current")));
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
    fixture.write(JANE, &jane(&[TEA], "current"));
    fixture.write(double, &jane(&[SHED, mail, oak], "current"));
    let (code, stdout, stderr) = fixture.save(&[JANE, double, "--yes", double]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fixture.write(JANE, &jane(&[SHED, TEA, mail, oak], "current"));
    let replaced = jane(&[], "replaced").replace("replaced_by:", &format!("replaced_by: {JANE}"));
    fixture.write(double, &replaced);
    let (code, stdout, stderr) = fixture.save(&[JANE, double]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_proposal_that_moves_and_stays_without_its_mark_needs_an_answer() {
    let edited = "- 2026-12-20 | She builds the shed in April. | claude";
    for left in [SHED_YES, edited] {
        let fixture = with_jane(&[SHED]);
        fixture.write(JANE, &jane(&[left], "current"));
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
                fixture.write(JANE, &jane(&[], "current"));
            }
            let ann = "people/ann-bee.md";
            fixture.write(
                ann,
                &jane(&[SHED_OWNER], "current").replace("Jane Doe", "Ann Bee"),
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
    let line_waits = jane(&[SHED], "current");
    let item_waits = jane(&[], "proposed");
    let set_aside = jane(&[], "set-aside");
    let nothing_waits = jane(&[SHED_OWNER], "current");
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
    for (before, after) in [(Some("current"), "current"), (None, "proposed")] {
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
            jane(&[&line], "current").replace("origin: owner", &format!("origin: {origin}"))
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
        let (_, stdout, _) = fixture.kuma(&["log"]);
        let confirmed = stdout.matches(" | confirmed | people/jane-doe.md\n");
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
        let (_, stdout, _) = fixture.kuma(&["log"]);
        let confirmed = format!(" | confirmed | {path}\n");
        assert!(stdout.contains(&confirmed), "{after}\n{stdout}");
    }
}

const LARCH: &str = "decisions/2026-12-20-use-larch.md";

/// A decision that the owner stated.
fn decision() -> String {
    "---\ntype: decision\ntitle: Use larch\nsummary: The shed gets larch.\naliases: []\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\nrests_on: []\nstatus: current\nverified: 2026-12-20\ndecided: 2026-12-20\nproject:\nreplaces:\nreplaced_by:\n---\n\n## Decision\n\nLarch for the walls.\n\n## Reason\n\nIt lasts without\ntreatment.\n\n## Options rejected\n\n- Pine: it rots.\n\n## Evidence\n\n## People\n\n## Topics\n".to_owned()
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
        ("status: current", "status: rejected", true),
        ("status: current", "status: proposed", true),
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
        ("verified: 2026-12-20", "verified: 2026-12-19", false),
        ("aliases: []", "aliases: [cladding]", false),
    ] {
        assert!(old.contains(from), "{from}");
        assert_words(LARCH, &old, &old.replace(from, to), needs_yes);
    }
    assert_words(LARCH, &old, "", true);
    // What waits or was refused can change, because it is no fact.
    for status in ["proposed", "set-aside", "rejected"] {
        let waits = old.replace("status: current", &format!("status: {status}"));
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
        &jane(&[&code_line.replace("noindex", "index")], "current"),
    );
    let (code, stdout, _) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}");
}

#[test]
fn a_page_loses_no_fact_through_its_status() {
    let old = project("Shed", &[OPEN]).replace("## Purpose\n", "## Purpose\n\nDry tools.\n");
    for status in ["proposed", "rejected"] {
        let new = old.replace("status: current", &format!("status: {status}"));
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
    let waits = shed.replace("status: current", "status: proposed");
    let touched = |text: &str| text.replace("summary: A project.", "summary: A shed.");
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
            project("Shed", &[OPEN]).replace("status: current", "status: proposed"),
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
        &with("Barn", "Dry tools.").replace("status: current", "status: proposed"),
    );
    assert_eq!(fixture.save(&[PROJECT, barn]).0, Some(1));
}

#[test]
fn a_dated_line_that_another_page_keeps_is_no_fact_of_this_page() {
    let ann = "people/ann-bee.md";
    let line = "- 2026-12-18 | Vegetarian. | owner";
    let guess = "- 2026-12-19 | Vegetarian. | claude";
    let of_ann = |lines: &[&str]| jane(lines, "current").replace("Jane Doe", "Ann Bee");
    for (left, expected) in [(vec![line.replace("18", "19")], 1), (vec![], 0)] {
        let fixture = with_jane(&[line]);
        fixture.write(ann, &of_ann(&[]));
        assert_eq!(fixture.save(&[ann]).0, Some(0));
        let left: Vec<&str> = left.iter().map(String::as_str).collect();
        fixture.write(JANE, &jane(&left, "current"));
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
    fixture.write(JANE, &jane(&[fact], "current"));
    assert_eq!(fixture.save(&[JANE, "--withdraw", JANE]).0, Some(0));
    fs::remove_file(fixture.store().join(JANE)).unwrap();
    let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn the_log_keeps_an_answer_after_its_kind_changes() {
    let fixture = Fixture::without_remote();
    let old = project("Shed", &[OPEN]);
    fixture.write(PROJECT, &old);
    assert_eq!(fixture.save(&[PROJECT]).0, Some(0));
    fixture.write(PROJECT, &old.replace("state: active", "state: ended"));
    assert_eq!(fixture.save(&[PROJECT, "--yes", PROJECT]).0, Some(0));
    fs::remove_file(fixture.store().join("kinds/project.toml")).unwrap();
    let (_, stdout, _) = fixture.kuma(&["log"]);
    assert!(
        stdout.contains(&format!(" | confirmed | {PROJECT}\n")),
        "{stdout}"
    );
}

#[test]
fn a_decision_is_replaced_without_a_yes_only_by_a_current_one() {
    let oak = "decisions/2026-12-21-use-oak.md";
    let old = decision()
        .replace("status: current", "status: replaced")
        .replace("replaced_by:", &format!("replaced_by: {oak}"));
    let new = decision()
        .replace("replaces:", &format!("replaces: {LARCH}"))
        .replace("2026-12-20", "2026-12-21")
        .replace("2026-12-21-use-larch", "2026-12-20-use-larch")
        .replace("Larch for", "Oak for");
    let waits = new.replace("status: current", "status: proposed");
    for (new, old, expected) in [
        (&new, old.clone(), 0),
        (&waits, old.clone(), 1),
        (&new, old.replace("status: replaced", "status: rejected"), 1),
        (&new, old.replace(oak, "hot.md"), 1),
        // It says itself what it replaces.
        (
            &new.replace(&format!("replaces: {LARCH}"), "replaces:"),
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
        text.replace("status: current", "status: replaced")
            .replace("replaced_by:", &format!("replaced_by: {oak}"))
    };
    let other = decision()
        .replace("Larch for", "Pine for")
        .replace("title: Use larch", "title: Use pine");
    let new = decision()
        .replace("replaces:", &format!("replaces: {pine}"))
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
    let page = |title: &str| jane(&[], "current").replace("Jane Doe", title);
    let left = jane(&[], "replaced").replace("replaced_by:", &format!("replaced_by: {ann}"));
    for (beside, expected) in [(ann, 0), (bo, 1)] {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[], "current"));
        fixture.write(ann, &page("Ann Bee"));
        fixture.write(bo, &page("Bo Dee"));
        assert_eq!(fixture.save(&[JANE, ann, bo]).0, Some(0));
        fixture.write(JANE, &left);
        let touched = fixture
            .read(beside)
            .replace("aliases: []", "aliases: [Bee]");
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
        (decision().replace("status: current", "status: proposed"), 1),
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
        &jane(&[&new, &old], "current"),
        &jane(&[&new], "current"),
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
        &jane(&[&new, &new], "current"),
        &jane(&[&new], "current"),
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
    let page_of_ann = |line: &str| jane(&[line], "current").replace("Jane Doe", "Ann Bee");
    let today = paid("2026-12-20", "owner");
    for renews in [true, false] {
        let fixture = Fixture::without_remote();
        fixture.write(JANE, &jane(&[&new], "current"));
        fixture.write(ann, &page_of_ann(&old));
        assert_eq!(fixture.save(&[JANE, ann]).0, Some(0));
        if renews {
            fixture.write(JANE, &jane(&[&today], "current"));
            fixture.write(ann, &page_of_ann(&today));
        } else {
            let touched = jane(&[&new], "current").replace("aliases: []", "aliases: [Ann Bee]");
            fixture.write(JANE, &touched);
            fs::remove_file(fixture.store().join(ann)).unwrap();
        }
        let (code, stdout, stderr) = fixture.save(&[JANE, ann]);
        assert_eq!(code, Some(0), "{renews}: {stdout}{stderr}");
    }

    // One of two lines of Claude moves to the history item.
    let [new, old] = ["2026-12-10", "2026-11-10"].map(|date| paid(date, "claude"));
    let fixture = Fixture::without_remote();
    fixture.write(JANE, &jane(&[&new, &old], "current"));
    assert_eq!(fixture.save(&[JANE, "--yes", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[&new], "current"));
    fixture.write(HISTORY, &history(&[&old]));
    let (code, stdout, stderr) = fixture.save(&[JANE, HISTORY]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");

    // Claude can renew the date of its line, and a second one is a new fact.
    for (lines, expected) in [(&[&*new][..], 0), (&[&*new, &*old], 1)] {
        let fixture = Fixture::without_remote();
        fixture.write(JANE, &jane(&[&old], "current"));
        assert_eq!(fixture.save(&[JANE, "--yes", JANE]).0, Some(0));
        fixture.write(JANE, &jane(lines, "current"));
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
        &jane(&[nested], "current"),
        &jane(&[&below], "current"),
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
            fixture.write(JANE, &jane(&[SHED, fact], "current"));
            assert_eq!(fixture.save(&[JANE, "--yes", JANE]).0, Some(0));
            fixture.write(JANE, &jane(&[&edited], "current"));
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
fn the_log_shows_a_yes_to_a_replacement_that_its_successor_does_not_name() {
    let oak = "decisions/2026-12-21-use-oak.md";
    let fixture = Fixture::without_remote();
    fixture.write(LARCH, &decision());
    let new = decision().replace("Larch for", "Oak for");
    fixture.write(oak, &new.replace("2026-12-20", "2026-12-21"));
    assert_eq!(fixture.save(&[LARCH, oak]).0, Some(0));
    let old = decision()
        .replace("status: current", "status: replaced")
        .replace("replaced_by:", &format!("replaced_by: {oak}"));
    fixture.write(LARCH, &old);
    let touched = fixture.read(oak).replace("aliases: []", "aliases: [oak]");
    fixture.write(oak, &touched);
    assert_eq!(fixture.save(&[LARCH, oak]).0, Some(1));
    let (code, stdout, stderr) = fixture.save(&[LARCH, oak, "--yes", LARCH]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let (_, stdout, _) = fixture.kuma(&["log"]);
    assert!(
        stdout.contains(&format!(" | confirmed | {LARCH}\n")),
        "{stdout}"
    );
}

#[test]
fn a_field_that_the_owner_added_to_a_kind_changes_only_with_a_yes() {
    let kind = "kinds/person.toml";
    let of = |birthday: &str| {
        jane(&[], "current").replace(
            "replaced_by:",
            &format!("birthday: {birthday}\nreplaced_by:"),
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
        fixture.write(ann, &of_ann.replace("aliases: []", "aliases: [Bee]"));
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
        ("state: active", "state: ended", true),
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
            "summary: A project.",
            "summary: A shed for the tools.",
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
    let waits = old.replace("status: current", "status: proposed");
    assert_words(PROJECT, &waits, &waits.replace("dry", "warm"), false);
}

/// The SHA-256 of "Pay 10 euro." and of "Pay 12 euro.", each with a line break.
const PAY_10: &str = "70c8978a1821aaf3d37cc600e12a492125ab9e3cc4593fd3a37991a4a84c0d1b";
const PAY_12: &str = "30185975381f05081fbcacf3991e8c528b837c6529ffe1cf66df32ae48f8e16a";

#[test]
fn the_raw_text_of_a_source_stays_as_it_was_added() {
    let path = "sources/2026-12-20-letter.md";
    let raw = "---\ntype: source\ntitle: Letter\nsummary: A letter.\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: external\nauthor:\npublished:\nlocation:\nfile:\nsha256:\nreplaced_by:\n---\n\nPay 10 euro.\n";
    let notes = raw.replace("replaced_by:\n", "replaced_by:\nbody: notes\n");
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
        let fields = format!("file: {file}\nsha256: {hash}\n");
        notes.replace("file:\nsha256:\n", &fields)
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
    let page_of_ann = |lines: &[&str]| jane(lines, "current").replace("Jane Doe", "Ann Bee");

    let fixture = with_jane(&[claim]);
    let (_, stdout, _) = fixture.kuma(&["start"]);
    assert!(!stdout.contains("wait"), "{stdout}");
    // Claude can reword it, move it to a history item and delete it.
    fixture.write(JANE, &jane(&[&claim.replace("40", "50")], "current"));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[], "current"));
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
                fixture.write(JANE, &jane(&[line], "current"));
            } else {
                fixture.write(JANE, &jane(&[claim, SHED], "current"));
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
    // The record keeps the answer, although no kind describes the item any more.
    let (_, stdout, _) = fixture.kuma(&["log"]);
    let confirmed = format!(" | confirmed | {LARCH}\n");
    assert!(stdout.contains(&confirmed), "{stdout}");
}

#[test]
fn a_guess_that_was_taken_back_needs_a_yes_to_come_back_as_a_fact() {
    let fixture = with_jane(&[SHED]);
    fixture.write(JANE, &jane(&[], "current"));
    assert_eq!(fixture.save(&[JANE, "--withdraw", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[SHED_YES], "current"));
    let (code, stdout, _) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}");
    let (code, stdout, stderr) = fixture.save(&[JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn a_refused_or_replaced_item_needs_a_yes_to_be_current_again() {
    let ann = "people/ann-bee.md";
    for (status, leave) in [("rejected", "--no"), ("replaced", "--withdraw")] {
        let fixture = Fixture::new();
        fixture.write(ann, &jane(&[], "current").replace("Jane Doe", "Ann Bee"));
        fixture.write(JANE, &jane(&[], "proposed"));
        assert_eq!(fixture.save(&[JANE, ann]).0, Some(0));
        let left = jane(&[], status).replace("replaced_by:", &format!("replaced_by: {ann}"));
        fixture.write(JANE, &left);
        let (code, stdout, stderr) = fixture.save(&[JANE, leave, JANE]);
        assert_eq!(code, Some(0), "{status}: {stdout}{stderr}");

        fixture.write(JANE, &jane(&[], "current"));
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
        fixture.write(JANE, &jane(&[], "proposed"));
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
            jane(&[SHED], "current"),
            jane(&[SHED_YES], "current"),
            None,
            1,
        ),
        (jane(&[], "proposed"), jane(&[], "current"), None, 1),
        (jane(&[], "proposed"), jane(&[], "rejected"), None, 1),
        (
            jane(&[SHED], "current"),
            jane(&[], "current"),
            Some(of_ann(jane(&[SHED_OWNER], "current"))),
            1,
        ),
        (
            jane(&[SHED], "current"),
            String::new(),
            Some(of_ann(jane(&[SHED_OWNER], "current"))),
            1,
        ),
        // The item under another name.
        (
            jane(&[], "proposed"),
            String::new(),
            Some(jane(&[], "current")),
            1,
        ),
        // The whole fact goes, a mention goes from a fact, and one from a line that waits.
        (jane(&[SHED, oak], "current"), jane(&[], "current"), None, 0),
        (
            jane(&[SHED, oak], "current"),
            jane(&[oak_edited], "current"),
            None,
            1,
        ),
        (
            jane(&[SHED], "current"),
            jane(&[&SHED.replace(" in March", "")], "current"),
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
    fixture.write(JANE, &jane(&[SHED_YES], "current"));
    fixture.write("erased.md", &with_topic(&fixture));
    let (code, stdout, stderr) = fixture.save(&[JANE, "erased.md", "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

/// The refusal of a fact that the owner did not state, after the path of the file.
const STATED: &str = ": the change states something as a fact that the owner did not; name the owner's yes with --yes, or mark it `proposed`, or `claimed` when a source says it, as in `- 2026-12-20 | Builds the shed. | claude | proposed`";

#[test]
fn a_new_fact_that_the_owner_did_not_state_needs_a_yes() {
    let bill = "sources/2026-12-20-bill.md";
    let from = |source: &str| format!("- 2026-12-20 | She asks for 10 euro. | {source}");
    let external = jane(&[], "current").replace("origin: owner", "origin: external");
    let inferred = external.replace("origin: external", "origin: claude");
    let guess = jane(&[SHED_YES], "current");
    let mail = jane(&[&from("<https://example.org/m/1>")], "current");
    let file = jane(&[&from(bill)], "current");
    let waits = jane(
        &[&format!("{} | proposed", from("<https://example.org/m/1>"))],
        "current",
    );
    for (page, needs) in [
        (&external, true),
        (&inferred, true),
        (&guess, true),
        (&mail, true),
        (&file, true),
        (
            &external.replace("status: current", "status: proposed"),
            false,
        ),
        (
            &inferred.replace("status: current", "status: proposed"),
            false,
        ),
        (
            &inferred.replace("status: current", "status: rejected"),
            false,
        ),
        (
            &inferred
                .replace("status: current", "status: replaced")
                .replace("replaced_by:", "replaced_by: people/jane-d.md"),
            false,
        ),
        (&jane(&[SHED], "current"), false),
        (&waits, false),
        (&jane(&[&from("owner")], "current"), false),
    ] {
        let fixture = Fixture::new();
        let source = fixture.new_item("source", "Bill", &[]);
        assert_eq!(source, bill);
        // A raw text can look like a line from outside, and it states nothing.
        let raw = fixture.read(bill) + &format!("\n{}\n", from("https://example.org/m/2"));
        fixture.write(bill, &raw);
        let other = "people/jane-d.md";
        fixture.write(other, &jane(&[], "current"));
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
        let (_, stdout, _) = fixture.kuma(&["log"]);
        assert!(
            stdout.contains(" | confirmed | people/jane-doe.md\n"),
            "{stdout}"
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
        fixture.write(JANE, &jane(&[&line], "current"));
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
    let line = format!("- 2026-12-20 | She asks for 10 euro. | {source}");
    fixture.write(JANE, &jane(&[&line], "current"));
    let (code, stdout, stderr) = fixture.save(&[&source, JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    fs::remove_file(fixture.store().join(&source)).unwrap();
    fixture.write("erased.md", &with_topic(&fixture));
    let (code, stdout, stderr) = fixture.save(&[&source, "erased.md"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.starts_with("people/jane-doe.md:22: [K025] ")
            && stdout.contains("delete the line too"),
        "{stdout}"
    );
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    fixture.write(JANE, &jane(&[], "current"));
    let (code, stdout, stderr) = fixture.save(&[&source, "erased.md", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn the_log_shows_an_answer_only_when_the_diff_agrees() {
    let commit = |fixture: &Fixture, page: Option<&str>, trailer: &str| {
        match page {
            Some(page) => fixture.write(JANE, page),
            None => fs::remove_file(fixture.store().join(JANE)).unwrap(),
        }
        let store = fixture.store();
        git(&store, &["add", "--all"]);
        let message = format!("By hand\n\n{trailer}: {JANE}");
        let args = [
            "commit",
            "-q",
            "--no-verify",
            "--allow-empty",
            "-m",
            &message,
        ];
        git(&store, &args);
        let log = fixture.kuma(&["log"]).1;
        let events = ["confirmed", "rejected", "withdrawn"];
        let shown = events
            .iter()
            .filter(|event| log.contains(&format!("| {event} |")));
        shown.copied().collect::<Vec<_>>().join(" ")
    };
    let shed = jane(&[SHED], "current");
    let yes = jane(&[SHED_YES], "current");
    let none = jane(&[], "current");
    let waits = jane(&[], "proposed");
    let rejected = jane(&[], "rejected");
    let replaced = jane(&[], "replaced");
    // The version that an older kuma accepted as a no: the text stays in another section.
    let moved = none.replace("## Entries\n", &format!("## Entries\n\n{SHED_YES}\n"));
    let cases = [
        (&shed, Some(&shed), "Yes", ""),
        (&shed, Some(&shed), "No", ""),
        (&shed, Some(&yes), "Yes", "confirmed"),
        (&shed, Some(&yes), "No", ""),
        (&shed, Some(&yes), "Withdraw", ""),
        (&shed, Some(&none), "Yes", ""),
        (&shed, Some(&none), "No", "rejected"),
        (&shed, Some(&none), "Withdraw", "withdrawn"),
        (&shed, Some(&moved), "No", "rejected"),
        (&shed, None, "No", "rejected"),
        (&waits, Some(&none), "Yes", "confirmed"),
        (&waits, Some(&none), "No", ""),
        (&waits, None, "Withdraw", "withdrawn"),
        (&waits, Some(&rejected), "Yes", ""),
        (&waits, Some(&rejected), "No", "rejected"),
        (&waits, Some(&rejected), "Withdraw", ""),
        (&waits, Some(&replaced), "Yes", ""),
        (&waits, Some(&replaced), "Withdraw", "withdrawn"),
    ];
    for (before, after, trailer, expected) in cases {
        let fixture = Fixture::without_remote();
        fixture.write(JANE, before);
        assert_eq!(fixture.save(&[JANE]).0, Some(0));
        let shown = commit(&fixture, after.map(String::as_str), trailer);
        assert_eq!(shown, expected, "{trailer} on {after:?}");
    }

    // The answer is about the file that it names, and a proposal that moves waits on.
    let fixture = with_jane(&[SHED]);
    fixture.write(HISTORY, &history(&[SHED]));
    assert_eq!(commit(&fixture, Some(&none), "No"), "");
    let fixture = with_jane(&[]);
    let ann = "people/ann-bee.md";
    fixture.write(ann, &waits.replace("Jane Doe", "Ann Bee"));
    assert_eq!(fixture.save(&[ann]).0, Some(0));
    fixture.write(ann, &none.replace("Jane Doe", "Ann Bee"));
    assert_eq!(commit(&fixture, Some(&none), "Yes"), "");

    // An older kuma accepted a no for a commitment that got a state which the store never held.
    for (trailer, expected) in [("No", "rejected"), ("Withdraw", "withdrawn")] {
        let fixture = Fixture::without_remote();
        commit(&fixture, Some(&jane(&[OPEN_WAITS], "current")), "Used");
        let done = jane(&[DONE], "current");
        assert_eq!(commit(&fixture, Some(&done), trailer), expected);
    }

    // A path that is none of the store does not stop the log.
    let fixture = with_jane(&[]);
    for path in ["../outside.md", "/etc/hosts", "./x.md", "a b.md", "people"] {
        let message = format!("By hand\n\nYes: {path}");
        git(
            &fixture.store(),
            &[
                "commit",
                "-q",
                "--no-verify",
                "--allow-empty",
                "-m",
                &message,
            ],
        );
        let (code, stdout, stderr) = fixture.kuma(&["log"]);
        assert_eq!(code, Some(0), "{path}: {stderr}");
        assert!(!stdout.contains("confirmed"), "{path}: {stdout}");
    }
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
    fixture.write(JANE, &jane(&[SHED_YES], "current"));
    fixture.write("hot.md", &format!("{CORE}\nA line.\n"));
    let (code, stdout, _) = fixture.kuma(&["save", "hot.md", "--yes", JANE]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(
        stdout.starts_with("people/jane-doe.md: --yes needs "),
        "{stdout}"
    );
}

#[test]
fn a_save_of_use_alone_commits_the_record() {
    let fixture = with_jane(&[]);
    fixture.write("hot.md", &format!("{CORE}\nStaged, not saved.\n"));
    git(&fixture.store(), &["add", "hot.md"]);
    let (code, stdout, stderr) = fixture.kuma(&["save", "--used", JANE, "--missed", JANE]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert!(
        stderr.starts_with("kuma save: saved the record in "),
        "{stderr}"
    );
    assert_eq!(
        last_message(&fixture.store()),
        "Save the record\n\nUsed: people/jane-doe.md\nMissed: people/jane-doe.md"
    );
    assert_eq!(fixture.committed(), "");
    // The edit stays out of the commit.
    assert_eq!(fixture.status(), "M  hot.md");
    assert_eq!(fixture.remote_head(), fixture.head());
}

#[test]
fn notes_on_a_path_that_is_no_item_or_a_save_of_nothing_cannot_run() {
    let fixture = with_jane(&[]);
    fixture.write(".draft.md", "A draft.\n");
    fixture.write("people/.draft.md", &jane(&[], "current"));
    let (code, stdout, stderr) = fixture.save(&["people/.draft.md"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let head = fixture.head();
    for (option, path) in [
        ("--used", "people/none.md"),
        ("--missed", "people/none.md"),
        ("--used", "hot.md"),
        ("--used", ".draft.md"),
        ("--used", "people/.draft.md"),
        ("--used", "people"),
    ] {
        let (code, _, stderr) = fixture.kuma(&["save", option, path]);
        assert_eq!(code, Some(2), "{option} {path}: {stderr}");
        assert_eq!(
            stderr,
            format!("kuma save: {path} names no item that the store holds after the save\n")
        );
    }
    let (code, _, stderr) = fixture.kuma(&["save"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(
        stderr,
        "kuma save: name the files to save, also a file that --yes, --no or --withdraw names; only a save with --used, --missed or --health-done may name none\n"
    );
    assert_eq!(fixture.head(), head);
}

#[test]
fn a_save_of_a_miss_alone_commits_the_record() {
    let fixture = with_jane(&[]);
    let (code, stdout, stderr) = fixture.kuma(&["save", "--missed", JANE]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(
        last_message(&fixture.store()),
        "Save the record\n\nMissed: people/jane-doe.md"
    );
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
    let (code, stdout, stderr) = fixture.kuma(&["save", "--used", &decision]);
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
        fixture.write(JANE, &jane(&[], "current"));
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
fn the_record_shows_a_deletion_beside_a_corrected_topic() {
    // The save corrects the topic, and either adds another one or not.
    for (more, forgets) in [
        ("", false),
        ("- 2026-12-21 | Another topic. | owner\n", true),
    ] {
        let fixture = with_jane(&[]);
        let topic = with_topic(&fixture);
        fixture.write("erased.md", &topic);
        assert_eq!(fixture.save(&["erased.md"]).0, Some(0));
        let fixed = topic.replace(
            "- 2026-12-20 | A topic.",
            &format!("{more}- 2026-12-20 | The topic."),
        );
        fixture.write("erased.md", &fixed);
        fs::remove_file(fixture.store().join(JANE)).unwrap();
        let (code, stdout, stderr) = fixture.save(&["erased.md", JANE, "--yes", "erased.md"]);
        assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
        let (code, log, stderr) = fixture.kuma(&["log"]);
        assert_eq!(code, Some(0), "{stderr}");
        assert_eq!(log.contains("people/jane-doe.md"), !forgets, "{log}");
        assert_eq!(log.contains("changed | erased.md"), !forgets, "{log}");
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
fn log_refuses_zero_days_and_more_than_the_calendar_holds() {
    let fixture = with_jane(&[]);
    // The last number is the largest that the option can hold.
    for days in ["0", "7304485", "4294967295"] {
        let (code, stdout, stderr) = fixture.kuma(&["log", "--days", days]);
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{days}: {stderr}");
    }
}

#[test]
fn a_merge_keeps_a_save_that_another_machine_already_made() {
    let fixture = with_jane(&[SHED]);
    let clone = fixture.clone("laptop");
    fs::write(clone.join(JANE), jane(&[SHED_YES], "current")).unwrap();
    push_from(&clone, "Laptop");
    fixture.write(JANE, &jane(&[SHED_YES], "current"));
    let (code, stdout, stderr) = fixture.kuma(&["save", JANE, "--yes", JANE]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(fixture.remote_head(), fixture.head());
    assert_eq!(
        git(&fixture.store(), &["log", "-1", "--format=%B", "HEAD^1"]),
        "Save people/jane-doe.md\n\nYes: people/jane-doe.md"
    );
}

/// Runs kuma with its commits dated `date` and today set to 2030-01-10.
fn kuma_on(fixture: &Fixture, date: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let stamp = format!("{date}T12:00:00+00:00");
    fixture.kuma_with(
        &[("GIT_AUTHOR_DATE", &stamp), ("KUMA_TODAY", "2030-01-10")],
        args,
    )
}

#[test]
fn the_log_derives_the_events_from_the_history() {
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[SHED], "current"));
    assert_eq!(kuma_on(&fixture, "2030-01-08", &["save", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[SHED_YES], "current"));
    let saved = kuma_on(
        &fixture,
        "2030-01-09",
        &["save", JANE, "--yes", JANE, "--used", JANE],
    );
    assert_eq!(saved.0, Some(0), "{saved:?}");
    let used = kuma_on(
        &fixture,
        "2030-01-09",
        &["save", "--used", JANE, "--missed", JANE],
    );
    assert_eq!(used.0, Some(0), "{used:?}");
    let (code, stdout, stderr) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "3"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout,
        "- 2030-01-09 | used | people/jane-doe.md\n\
         - 2030-01-09 | missed | people/jane-doe.md\n\
         - 2030-01-09 | changed | people/jane-doe.md\n\
         - 2030-01-09 | confirmed | people/jane-doe.md\n\
         - 2030-01-08 | added | people/jane-doe.md\n\
         - 2030-01-08 | proposed | people/jane-doe.md\n"
    );
    let (_, stdout, _) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "2"]);
    assert!(!stdout.contains("2030-01-08"), "{stdout}");
    assert!(stdout.starts_with("- 2030-01-09 | used |"), "{stdout}");
}

/// The events of a log, sorted within each day, because the order of the events of one commit is
/// no promise. The newest day comes first.
fn by_day(log: &str) -> Vec<&str> {
    let day = |line: &str| line[2..12].to_owned();
    let mut lines: Vec<&str> = log.lines().collect();
    assert!(lines.is_sorted_by(|a, b| day(a) >= day(b)), "{log}");
    lines.sort_by(|a, b| day(b).cmp(&day(a)).then(a.cmp(b)));
    lines
}

#[test]
fn the_log_names_an_item_once_per_event_and_commit() {
    let fixture = with_jane(&[SHED]);
    fixture.write(JANE, &jane(&[SHED_YES], "current"));
    for args in [
        vec![
            "save", JANE, "--yes", JANE, "--yes", JANE, "--missed", JANE, "--missed", JANE,
        ],
        // A miss in a second save is a second miss.
        vec!["save", "--missed", JANE],
    ] {
        let saved = kuma_on(&fixture, "2030-01-09", &args);
        assert_eq!(saved.0, Some(0), "{saved:?}");
    }
    let (code, stdout, stderr) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "2"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        by_day(&stdout),
        [
            "- 2030-01-09 | changed | people/jane-doe.md",
            "- 2030-01-09 | confirmed | people/jane-doe.md",
            "- 2030-01-09 | missed | people/jane-doe.md",
            "- 2030-01-09 | missed | people/jane-doe.md",
        ]
    );
}

#[test]
fn the_log_hides_an_erased_path_until_the_erasure() {
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[], "current"));
    assert_eq!(kuma_on(&fixture, "2030-01-08", &["save", JANE]).0, Some(0));
    fs::remove_file(fixture.store().join(JANE)).unwrap();
    fixture.write(
        "erased.md",
        &format!(
            "{}\n- 2030-01-09 | A person. | owner\n",
            fixture.read("erased.md")
        ),
    );
    let erased = kuma_on(&fixture, "2030-01-09", &["save", JANE, "erased.md"]);
    assert_eq!(erased.0, Some(0), "{erased:?}");
    fixture.write(JANE, &jane(&[], "current"));
    assert_eq!(kuma_on(&fixture, "2030-01-10", &["save", JANE]).0, Some(0));
    let (code, stdout, stderr) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "3"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout,
        "- 2030-01-10 | added | people/jane-doe.md\n\
         - 2030-01-09 | erased | erased.md\n"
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
fn the_log_does_not_count_a_moved_proposal_as_proposed() {
    let history = "history/people-jane-doe-1.md";
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[SHED, TEA], "current"));
    assert_eq!(kuma_on(&fixture, "2030-01-09", &["save", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[SHED], "current"));
    fixture.write(
        history,
        &format!("---\ntype: history\ntitle: Jane Doe, older lines\nsummary: Older lines of the page.\ncreated: 2030-01-10\nupdated: 2030-01-10\norigin: owner\npage: {JANE}\n---\n\n## Agreed\n\n{TEA}\n"),
    );
    let moved = kuma_on(&fixture, "2030-01-10", &["save", JANE, history]);
    assert_eq!(moved.0, Some(0), "{moved:?}");
    let (code, stdout, stderr) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "1"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout,
        "- 2030-01-10 | added | history/people-jane-doe-1.md\n\
         - 2030-01-10 | changed | people/jane-doe.md\n"
    );
}

#[test]
fn the_log_counts_a_proposal_that_goes_over_two_lines() {
    let first = "- 2026-12-20 | She builds the shed\n  in March. | claude | proposed";
    for (lines, proposes) in [
        (first, true),
        (
            "- 2026-12-20 | She builds the shed\nin March. | claude | proposed",
            true,
        ),
        (
            "- 2026-12-20 | She builds the shed\n  in March. | owner",
            false,
        ),
        // Markdown reads each of these as one line, too.
        (
            "- 2026-12-20 | She builds the shed\n  in March. | claude | proposed <!-- asked\n  twice -->",
            true,
        ),
        (
            "- 2026-12-20 | The shed is done in\n  2027. Then she paints it. | claude | proposed",
            true,
        ),
        (
            "- 2026-12-20 | She read issue\n  #52 of the club. | claude | proposed",
            true,
        ),
        (
            "- 2026-12-20 | She paints the shed\n\n  in May. | claude | proposed",
            true,
        ),
    ] {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[lines], "current"));
        assert_eq!(kuma_on(&fixture, "2030-01-10", &["save", JANE]).0, Some(0));
        let (_, stdout, _) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "1"]);
        assert_eq!(
            stdout.contains("| proposed |"),
            proposes,
            "{lines}: {stdout}"
        );
    }

    // Other words in its second line make another proposal, and a move makes none.
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[first], "current"));
    assert_eq!(kuma_on(&fixture, "2030-01-08", &["save", JANE]).0, Some(0));
    let reworded = first.replace("March", "April");
    fixture.write(JANE, &jane(&[&reworded], "current"));
    let saved = kuma_on(&fixture, "2030-01-09", &["save", JANE, "--withdraw", JANE]);
    assert_eq!(saved.0, Some(0), "{saved:?}");
    // So do other words in its first line alone.
    let again = reworded.replace("shed", "barn");
    fixture.write(JANE, &jane(&[&again], "current"));
    let saved = kuma_on(&fixture, "2030-01-09", &["save", JANE, "--withdraw", JANE]);
    assert_eq!(saved.0, Some(0), "{saved:?}");
    fixture.write(JANE, &jane(&[], "current"));
    fixture.write(HISTORY, &history(&[&again]));
    let moved = kuma_on(&fixture, "2030-01-10", &["save", JANE, HISTORY]);
    assert_eq!(moved.0, Some(0), "{moved:?}");
    let (_, stdout, _) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "3"]);
    let days: Vec<&str> = stdout
        .lines()
        .filter(|line| line.contains("| proposed |"))
        .map(|line| &line[2..12])
        .collect();
    assert_eq!(days, ["2030-01-09", "2030-01-09", "2030-01-08"], "{stdout}");
}

#[test]
fn the_log_knows_a_moved_proposal_whose_page_keeps_a_part_of_it() {
    let first = "- 2026-12-20 | She builds the shed\n  in March. | claude | proposed";
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[first], "current"));
    assert_eq!(kuma_on(&fixture, "2030-01-08", &["save", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[&first.replace("March", "April")], "current"));
    fixture.write(HISTORY, &history(&[first]));
    let moved = kuma_on(&fixture, "2030-01-10", &["save", JANE, HISTORY]);
    assert_eq!(moved.0, Some(0), "{moved:?}");
    let (_, stdout, _) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "1"]);
    assert_eq!(
        by_day(&stdout),
        [
            "- 2030-01-10 | added | history/people-jane-doe-1.md",
            "- 2030-01-10 | changed | people/jane-doe.md",
            "- 2030-01-10 | proposed | people/jane-doe.md",
        ]
    );
}

#[test]
fn the_log_counts_a_long_proposal_that_loses_a_line_and_no_comment_beside_one() {
    let long = "- 2026-12-20 | She builds\n  the big\n  shed in March. | claude | proposed";
    let four =
        "- 2026-12-20 | She builds\n  the big\n  green\n  shed in March. | claude | proposed";
    let note = format!("{SHED}\n  <!-- a note -->");
    for (before, after, options, proposes) in [
        (
            long,
            long.replace("  the big\n", ""),
            &["--withdraw", JANE][..],
            true,
        ),
        (
            four,
            four.replace("She", "Ann"),
            &["--withdraw", JANE],
            true,
        ),
        (long, format!("{long}\n{TEA}"), &[], true),
        (
            long,
            format!("{long}\n- 2026-12-19 | Tea. | owner"),
            &[],
            false,
        ),
        (long, long.replace("big", "big <!-- a note -->"), &[], false),
        (SHED, note, &[], false),
    ] {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[before], "current"));
        assert_eq!(kuma_on(&fixture, "2030-01-08", &["save", JANE]).0, Some(0));
        fixture.write(JANE, &jane(&[&after], "current"));
        let saved = kuma_on(&fixture, "2030-01-10", &[&["save", JANE], options].concat());
        assert_eq!(saved.0, Some(0), "{after}: {saved:?}");
        let (_, stdout, _) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "1"]);
        assert_eq!(
            stdout.contains("| proposed |"),
            proposes,
            "{after}: {stdout}"
        );
    }
}

#[test]
fn the_log_counts_a_long_proposal_of_the_first_commit() {
    let long = "- 2026-12-20 | She builds the shed\n  in March. | claude | proposed";
    let fixture = Fixture::without_remote();
    fixture.write(JANE, &jane(&[long], "current"));
    assert_eq!(fixture.save(&[JANE]).0, Some(0));
    let store = fixture.store();
    let no_hooks = "core.hooksPath=/dev/null";
    git(
        &store,
        &["-c", no_hooks, "checkout", "--quiet", "--orphan", "fresh"],
    );
    git(
        &store,
        &["-c", no_hooks, "commit", "--quiet", "--message=All"],
    );
    let (_, stdout, _) = fixture.kuma(&["log"]);
    assert!(
        stdout.contains(&format!("| proposed | {JANE}\n")),
        "{stdout}"
    );
}

#[test]
fn the_log_counts_a_proposal_that_is_copied_to_another_page() {
    let long = "- 2026-12-20 | She builds the shed\n  in March. | claude | proposed";
    let ann = "people/ann-bee.md";
    for line in [SHED, long] {
        let fixture = Fixture::new();
        fixture.write(JANE, &jane(&[line], "current"));
        assert_eq!(kuma_on(&fixture, "2030-01-08", &["save", JANE]).0, Some(0));
        fixture.write(JANE, &jane(&[line, TEA], "current"));
        fixture.write(
            ann,
            &jane(&[line], "current").replace("Jane Doe", "Ann Bee"),
        );
        let saved = kuma_on(&fixture, "2030-01-10", &["save", JANE, ann]);
        assert_eq!(saved.0, Some(0), "{saved:?}");
        let (_, stdout, _) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "1"]);
        let event = format!("| proposed | {ann}\n");
        assert!(stdout.contains(&event), "{line}: {stdout}");
    }
}

#[test]
fn a_heading_of_only_a_link_without_a_text_needs_no_yes() {
    let kind = "[texts]\nwhat = \"One recipe.\"\nwhen = \"The owner cooks.\"\nname = \"short-name\"\n\n[kind]\nfolder = \"recipes\"\npage = true\nstatus = false\nverified = false\nfile_name = \"short-name\"\n";
    let fields = "---\ntype: recipe\ntitle: Bread\nsummary: Bread.\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\n---\n";
    let page = format!("{fields}\n## Steps\n\nHEADING\n\nKnead.\n");
    for heading in ["### [](../hot.md)", "## [](../hot.md)"] {
        let fixture = Fixture::without_remote();
        fixture.write("kinds/recipe.toml", kind);
        fixture.write(
            "kinds/recipe.md",
            "---\ntype: recipe\ntitle:\nsummary:\ncreated:\nupdated:\norigin:\n---\n",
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
fn the_log_names_each_kind_of_event() {
    let ann = "people/ann-bee.md";
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[], "proposed"));
    assert_eq!(kuma_on(&fixture, "2030-01-04", &["save", JANE]).0, Some(0));
    fixture.write(JANE, &jane(&[SHED, TEA], "proposed"));
    let second = kuma_on(&fixture, "2030-01-05", &["save", JANE, "--used", JANE]);
    assert_eq!(second.0, Some(0), "{second:?}");
    fixture.write(JANE, &jane(&[SHED], "proposed"));
    fixture.write(ann, &jane(&[], "current"));
    let third = kuma_on(
        &fixture,
        "2030-01-06",
        &[
            "save",
            JANE,
            ann,
            "--withdraw",
            JANE,
            "--used",
            JANE,
            "--used",
            ann,
        ],
    );
    assert_eq!(third.0, Some(0), "{third:?}");
    let erased = fixture
        .read("erased.md")
        .replace("title: Erased", "title: Erased topics");
    fixture.write("erased.md", &erased);
    fs::rename(
        fixture.store().join(ann),
        fixture.store().join("people/ann-b.md"),
    )
    .unwrap();
    let fourth = kuma_on(
        &fixture,
        "2030-01-07",
        &["save", "erased.md", ann, "people/ann-b.md"],
    );
    assert_eq!(fourth.0, Some(0), "{fourth:?}");
    let (code, stdout, stderr) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "7"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        by_day(&stdout),
        [
            "- 2030-01-07 | added | people/ann-b.md",
            "- 2030-01-07 | changed | erased.md",
            "- 2030-01-07 | removed | people/ann-bee.md",
            "- 2030-01-06 | added | people/ann-bee.md",
            "- 2030-01-06 | changed | people/jane-doe.md",
            "- 2030-01-06 | used | people/ann-bee.md",
            "- 2030-01-06 | used | people/jane-doe.md",
            "- 2030-01-06 | withdrawn | people/jane-doe.md",
            "- 2030-01-05 | changed | people/jane-doe.md",
            "- 2030-01-05 | proposed | people/jane-doe.md",
            "- 2030-01-05 | used | people/jane-doe.md",
            "- 2030-01-04 | added | people/jane-doe.md",
            "- 2030-01-04 | proposed | people/jane-doe.md",
        ]
    );
}

#[test]
fn the_log_ignores_the_owners_git_settings() {
    let configs = [
        "[color]\n\tui = always\n[diff]\n\tnoprefix = true\n[log]\n\tshowRoot = false\n",
        "[diff \"up\"]\n\ttextconv = tr a-z A-Z <\n",
        "",
    ];
    let attributes = ["", "*.md diff=up\n", "*.md -diff\n"];
    for (config, attributes) in configs.into_iter().zip(attributes) {
        let fixture = Fixture::new();
        fs::write(fixture.home.path().join(".gitconfig"), config).unwrap();
        let git_config = fixture.home.path().join(".config/git");
        fs::create_dir_all(&git_config).unwrap();
        fs::write(git_config.join("attributes"), attributes).unwrap();
        // A mark with no space after the bar is still a mark.
        fixture.write(
            JANE,
            &jane(&[&SHED.replace("| proposed", "|proposed")], "current"),
        );
        assert_eq!(kuma_on(&fixture, "2030-01-10", &["save", JANE]).0, Some(0));
        let (code, stdout, stderr) = kuma_on(&fixture, "2030-01-10", &["log", "--days", "1"]);
        assert_eq!(code, Some(0), "{stderr}");
        assert_eq!(
            stdout,
            "- 2030-01-10 | added | people/jane-doe.md\n\
             - 2030-01-10 | proposed | people/jane-doe.md\n",
            "{config:?} {attributes:?}"
        );
        // The first commit of the store shows its files even when log.showRoot is off.
        let (_, stdout, _) = kuma_on(&fixture, "2030-01-10", &["log"]);
        assert!(stdout.contains(" | added | .kuma.toml\n"), "{stdout}");
    }
}

#[test]
fn the_log_dates_a_commit_in_the_local_time_zone() {
    let fixture = Fixture::new();
    fixture.write(JANE, &jane(&[], "current"));
    let late = [
        ("GIT_AUTHOR_DATE", "2030-01-10T01:00:00+14:00"),
        ("KUMA_TODAY", "2030-01-10"),
        ("TZ", "UTC"),
    ];
    assert_eq!(fixture.kuma_with(&late, &["save", JANE]).0, Some(0));
    let (code, stdout, stderr) = fixture.kuma_with(&late, &["log", "--days", "2"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stdout.starts_with("- 2030-01-09 | added | people/jane-doe.md\n"),
        "{stdout}"
    );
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
    let text = "# Outside\n\n\n\nA line.   \n";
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
fn a_refusal_for_an_answer_repeats_no_secret_of_a_heading() {
    let fixture = Fixture::new();
    let line = "- 2026-12-01 | Brings the ladder. | owner";
    let page = jane(&[line], "current").replace("## Agreed", "## Agreed password: hunter22");
    fixture.write(JANE, &(page.clone() + "\n## Earlier\n"));
    git(&fixture.store(), &["add", JANE]);
    git(
        &fixture.store(),
        &["commit", "-q", "--no-verify", "-m", "By hand"],
    );
    let moved = page.replace(&format!("{line}\n\n"), "") + &format!("\n## Earlier\n\n{line}\n");
    fixture.write(JANE, &moved);
    let (code, stdout, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("K010"), "{stdout}");
    assert!(
        !format!("{stdout}{stderr}").contains("hunter22"),
        "{stdout}{stderr}"
    );
}

#[test]
fn a_filter_of_the_owner_hides_no_secret_from_a_save() {
    let fixture = Fixture::new();
    let attributes = fixture.home.path().join("attributes");
    fs::write(&attributes, "*.md filter=x\n").unwrap();
    let config = fixture.home.path().join(".gitconfig");
    let before = fs::read_to_string(&config).unwrap_or_default();
    let filter = "[filter \"x\"]\n\tclean = cat\n\tsmudge = sed s/hunter22/redacted/\n";
    let global = format!("[core]\n\tattributesFile = {}\n", attributes.display());
    fs::write(&config, before + &global + filter).unwrap();
    fixture.write("hot.md", &format!("{CORE}\nPassword: hunter22\n"));
    let (code, stdout, stderr) = fixture.save(&["hot.md"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("K010"), "{stdout}{stderr}");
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
        &format!("{CORE}\nPassword: hunter22\n\n## A\n\nA line.\n\n## A\n"),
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
    let rules = fixture.read(".rumdl.toml");
    fixture.write("people/.rumdl.toml", &rules);
    fixture.write("hot.md", &format!("{CORE}\nPassword: hunter22\n"));
    fixture.write(
        "erased.md",
        "---\ntitle: Erased\n---\n\n## hunter22\n\nA line.\n\n## hunter22\n",
    );
    let token = fake_token();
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
        for secret in ["hunter22", token.as_str()] {
            assert!(
                !format!("{stdout}{stderr}").contains(secret),
                "{stdout}{stderr}"
            );
        }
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
    let password = "Wifi password is Sommer2024!\n";
    let refused = |case: &str| {
        let output = git_output(&store, &["commit", "--quiet", "-m", "By hand"]);
        assert!(!output.status.success(), "{case}");
        assert_eq!(fixture.head(), head, "{case}");
        git(&store, &["reset", "--quiet"]);
    };

    // The file system of macOS takes no such name.
    if cfg!(not(target_os = "macos")) {
        let name = std::ffi::OsStr::from_bytes(b".note\xff");
        fs::write(store.join(name), password).unwrap();
        git(&store, &["add", "--all"]);
        refused("a name that is not UTF-8");
        fs::remove_file(store.join(name)).unwrap();
    }

    fixture.write(".env", password);
    git(&store, &["add", ".env"]);
    git(&store, &["update-index", "--skip-worktree", ".env"]);
    refused("a file with the skip-worktree flag");

    let utf16: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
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
            &format!("file={raw}"),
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
fn a_line_in_a_pasted_text_proposes_nothing_in_the_record() {
    let fixture = Fixture::new();
    let item = fixture.new_item("source", "Letter", &[]);
    let pasted = "\n- 2026-12-03 | Pay the bill | claude | proposed\n";
    fixture.write(&item, &format!("{}{pasted}", fixture.read(&item)));
    let (code, stdout, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let (_, stdout, _) = fixture.kuma(&["log"]);
    assert!(stdout.contains(&format!(" | added | {item}\n")), "{stdout}");
    assert!(!stdout.contains("| proposed |"), "{stdout}");

    // The line proposes something once it stands on a page, also when the text goes.
    let page = fixture.new_item("project", "Bills", &["state=active"]);
    let text = fixture.read(&page);
    let heading = "## Entries\n";
    assert!(text.contains(heading), "{text}");
    fixture.write(&page, &text.replace(heading, &format!("{heading}{pasted}")));
    fs::remove_file(fixture.store().join(&item)).unwrap();
    let (code, stdout, stderr) = fixture.save(&[&item, &page]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let (_, stdout, _) = fixture.kuma(&["log"]);
    assert!(
        stdout.contains(&format!(" | proposed | {page}\n")),
        "{stdout}"
    );
}

#[test]
fn a_markdown_finding_keeps_its_text_unless_its_file_holds_a_secret() {
    let fixture = Fixture::new();
    let rules = fixture.read(".rumdl.toml");
    fixture.write("people/.rumdl.toml", &rules);
    let page = |line: &str| format!("---\ntitle: X\n---\n\n## A\n\n{line}\n\n## A\n");
    for (line, message) in [
        // The page breaks other rules of Kuma, which hide nothing.
        ("A line.", "Duplicate heading: 'A'"),
        ("Password: hunter22", "the text is left out"),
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
    fixture.write("people/hot.md", &page("Password: hunter22"));
    fixture.write("hot.md", &page("A line."));
    let (_, stdout, _) = fixture.save(&["hot.md", "people/hot.md"]);
    assert!(
        stdout.contains("\nhot.md:9:4: [MD024] Duplicate heading: 'A'"),
        "{stdout}"
    );
}

#[test]
fn a_save_names_what_the_source_does_not_hold_and_refuses_nothing() {
    let fixture = Fixture::new();
    let offer = "Larch costs 40 kr a meter, and it lasts for many years.\n";
    fs::write(fixture.store().join("../offer.txt"), offer).unwrap();
    let (code, stdout, stderr) = fixture.kuma(&[
        "new",
        "source",
        "--title",
        "Offer",
        "--summary",
        "The price of larch.",
        "--origin",
        "external",
        "--file",
        fixture.store().join("../offer.txt").to_str().unwrap(),
    ]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let mut paths = stdout.lines();
    let (item, raw) = (paths.next().unwrap(), paths.next().unwrap());
    let notes = "\nIt costs 40 kr, and \"it lasts for many years\".\n";
    fixture.write(item, &(fixture.read(item) + notes));
    let (code, stdout, stderr) = fixture.save(&[item, raw]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");

    // The page of a project names the source by a link or as the source of a line.
    let page = fixture.new_item("project", "Shed", &["state=active"]);
    let paragraph = format!("Larch from [the offer](../{item}) lasts \"for a few years only\".");
    let line = format!("- 2026-12-03 | Larch costs 48 kr | {raw} | proposed");
    let shed = fixture
        .read(&page)
        .replace(
            "## Purpose\n",
            &format!("## Purpose\n\n{paragraph}\n\nWe need 77 meters.\n"),
        )
        .replace("## Entries\n", &format!("## Entries\n\n{line}\n"));
    fixture.write(&page, &shed);
    let (code, stdout, stderr) = fixture.save(&[&page]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let saved = fixture.read(&page);
    let named = |line: &str, what: &str| {
        let at = saved.lines().position(|l| l == line).unwrap() + 1;
        format!("{page}:{at}: the source does not hold {what}; look whether it was copied wrong")
    };
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            named(&paragraph, "\"for a few years only\""),
            named(&line, "48 kr")
        ],
        "{stderr}"
    );

    // What did not change is not named again.
    let saved = saved.replace("We need 77", "We need 78");
    fixture.write(&page, &saved);
    let (code, stdout, stderr) = fixture.save(&[&page, "--yes", &page]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");

    // The source of a claim is no part of what the claim says.
    let topic = fixture.new_item("concept", "Top 7 km", &[]);
    let claim = format!("- 2026-12-04 | [The offer](../{item}) names 40 kr | {topic} | claimed");
    let claimed = saved.replace("## Entries\n\n", &format!("## Entries\n\n{claim}\n"));
    fixture.write(&page, &claimed);
    let (code, stdout, stderr) = fixture.save(&[&page, &topic]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
}

#[test]
fn a_save_says_when_it_cannot_compare_a_source() {
    let fixture = Fixture::new();
    // An item with an address alone holds only what Claude wrote about it.
    let item = fixture.new_item("source", "Video", &["location=https://example.com/v"]);
    fixture.write(&item, &(fixture.read(&item) + "\nIt says 40 kr.\n"));
    let (code, stdout, stderr) = fixture.save(&[&item]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains(&format!(
            "not compared with {item}, because kuma cannot read it"
        )),
        "{stdout}"
    );
    // Without a quote or a number there is nothing to compare.
    fixture.write(&item, &(fixture.read(&item) + "\nIt is about larch.\n"));
    let (code, stdout, stderr) = fixture.save(&[&item]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_comparison_reads_no_file_outside_the_store() {
    let fixture = Fixture::new();
    let home = fixture.home.path().canonicalize().unwrap();
    fs::write(home.join("outside.txt"), "It costs 4321 kr.\n").unwrap();
    let up = "../".repeat(home.components().count() + 9);
    let outside = home.join("outside.txt");
    let outside = outside.to_str().unwrap().trim_start_matches('/');
    let page = fixture.new_item("project", "Shed", &["state=active"]);
    let claim = format!("- 2026-12-03 | It costs 4321 kr | sources/{up}{outside} | proposed");
    let text = fixture.read(&page);
    fixture.write(
        &page,
        &text.replace("## Purpose\n", &format!("## Purpose\n\nCompare {claim}\n")),
    );
    // The path leads out only when its first folder is there.
    let source = fixture.new_item("source", "Letter", &[]);
    let (code, stdout, stderr) = fixture.save(&[&page, &source]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    // Kuma says the same as for a file that is not there.
    assert!(
        stdout.contains("because kuma cannot read it"),
        "{stdout}{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn a_pdf_that_cannot_be_read_in_time_stops_no_save() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    let home = fixture.home.path();
    fs::write(home.join("plan.pdf"), b"%PDF-1.7\n\0").unwrap();
    let (code, stdout, stderr) = fixture.kuma(&[
        "new",
        "source",
        "--title",
        "Plan",
        "--summary",
        "The plan.",
        "--origin",
        "external",
        "--file",
        "plan.pdf",
    ]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let mut paths = stdout.lines();
    let (item, raw) = (paths.next().unwrap(), paths.next().unwrap());
    let bin = home.join("bin");
    fs::create_dir(&bin).unwrap();
    let tool = bin.join("pdftotext");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    for (script, note, said) in [
        (
            "echo It costs 40 kr",
            "It costs 48 kr.",
            "does not hold 48 kr",
        ),
        (
            "exec sleep 60",
            "It costs 49 kr.",
            "because kuma cannot read it",
        ),
        (
            "exec yes 50 kr",
            "It costs 50 kr.",
            "because kuma cannot read it",
        ),
        (
            "echo 51 kr; exit 1",
            "It costs 51 kr.",
            "because kuma cannot read it",
        ),
        // A scanned page holds no text.
        ("true", "It costs 52 kr.", "because kuma cannot read it"),
    ] {
        fs::write(&tool, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        fixture.write(item, &format!("{}\n{note}\n", fixture.read(item)));
        let start = std::time::Instant::now();
        let (code, stdout, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", item, raw]);
        assert_eq!(code, Some(0), "{script}: {stdout}{stderr}");
        assert!(stdout.contains(said), "{script}: {stdout}{stderr}");
        assert!(start.elapsed().as_secs() < 40, "{script}");
    }
}

#[test]
fn a_comparison_prints_no_text_that_can_hold_a_secret() {
    let fixture = Fixture::new();
    let item = fixture.new_item("source", "Letter", &[]);
    // Without a raw file, the text of an older source is what it is compared with.
    fixture.write(
        &item,
        &fixture.read(&item).replace("body: notes\n", "\nHello.\n"),
    );
    let text = fixture
        .read(&item)
        .replace("\n\nHello.\n---\n", "\n---\n\nHello.\n");
    fixture.write(&item, &text);
    let page = fixture.new_item("project", "Shed", &["state=active"]);
    let shed = fixture.read(&page);
    let note = |words: &str| {
        let line = format!("[The letter](../{item}) says \"{words}\".");
        fixture.write(
            &page,
            &shed.replace("## Purpose\n", &format!("## Purpose\n\n{line}\n")),
        );
    };
    note("the first four words");
    let (code, stdout, stderr) = fixture.save(&[&item, &page]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("does not hold \"the first four words\""),
        "{stdout}"
    );

    save_secrets_at_warn(&fixture);
    note("some other four words");
    let (code, stdout, stderr) = fixture.save(&[&page, "--yes", &page]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("does not hold a quote or a number"),
        "{stdout}"
    );
    assert!(!stdout.contains("four words"), "{stdout}");
    store_file_with(&fixture, "secrets = \"warn\"", "secrets = \"block\"");

    let store_file = fixture.read(".kuma.toml");
    let allowed = format!("allowed = [\"{}\"]", "ab".repeat(32));
    fixture.write(".kuma.toml", &store_file.replace("allowed = []", &allowed));
    note("the other four words");
    let (code, stdout, stderr) =
        fixture.kuma(&["save", "--loosen", ".kuma.toml", &page, "--yes", &page]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("does not hold a quote or a number"),
        "{stdout}"
    );
    assert!(!stdout.contains("four words"), "{stdout}");
}

/// The page of Jane with these lines under "Role" and under "Earlier".
fn role(now: &str, earlier: &str) -> String {
    format!(
        "---\ntype: person\ntitle: Jane Doe\nsummary: A carpenter.\naliases: []\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\nrests_on: []\nstatus: current\nreplaced_by:\n---\n\n## Role\n\n{now}\n## Context\n\n## Earlier\n\n{earlier}"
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
            let (_, stdout, _) = fixture.kuma(&["log"]);
            assert!(
                stdout.contains(&format!(" | confirmed | {JANE}\n")),
                "{stdout}"
            );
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
                "---\ntype: history\ntitle: Jane Doe, older entries 1\nsummary: Older lines.\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\npage: {JANE}\n---\n\n## {heading}\n\n{CARPENTER}"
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
    let template =
        "---\ntype: recipe\ntitle:\nsummary:\ncreated:\nupdated:\norigin:\n---\n\n## Steps\n";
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
}

/// A topic page of Claude with this text under "What is known" and these dated lines.
fn topic(known: &str, lines: &str) -> String {
    format!(
        "---\ntype: concept\ntitle: Larch\nsummary: Larch as an outdoor wood.\naliases: []\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: claude\nstatus: current\nreplaced_by:\n---\n\n## What is known\n\n{known}\n\n## What follows from it\n\n{lines}"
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
            topic(known, "").replace("origin: claude", "origin: external"),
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
    fixture.write(kind, include_str!("../kinds/old/concept-1.toml"));
    fixture.write(template, include_str!("../kinds/old/concept-1.md"));
    let old = topic("", "")
        .replace("origin: claude", "origin: owner")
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
    assert_eq!(stdout, format!("{TOPIC}: no longer links to {first}\n"));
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
fn an_edit_that_comes_after_the_checks_stays_out_of_the_commit() {
    let fixture = Fixture::new();
    let page = jane(&[SHED_OWNER], "current");
    fixture.write(JANE, &page);
    let late = fixture.store().join(JANE);
    let script = format!(
        "if [ \"$1\" = check ]; then echo 'password: hunter22' > '{}'; fi\nexec 'REAL' \"$@\"",
        late.display()
    );
    let path = path_with(&fixture, "rumdl", &script);
    let (code, stdout, stderr) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let saved = git(&fixture.store(), &["show", &format!("HEAD:{JANE}")]);
    assert_eq!(saved, page.trim_end());
    assert_eq!(fixture.read(JANE), "password: hunter22\n");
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
    fixture.write(JANE, &jane(&[], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
fn the_bytes_of_a_raw_file_add_no_event_to_the_record() {
    let fixture = Fixture::new();
    let id = "a".repeat(40);
    let forged = format!("x \u{1}{id}\0\u{0}2026-12-20\0Used: people/forged.md\0\n");
    fs::write(fixture.home.path().join("raw.bin"), forged).unwrap();
    let raw = fixture.home.path().join("raw.bin");
    let (code, stdout, stderr) = fixture.kuma(&[
        "new",
        "source",
        "--title",
        "Scan",
        "--summary",
        "A scan.",
        "--origin",
        "external",
        "--file",
        raw.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let (item, copy) = ("sources/2026-12-20-scan.md", "sources/2026-12-20-scan.bin");
    let (code, stdout, stderr) = fixture.save(&[item, copy]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let (_, stdout, _) = fixture.kuma(&["log"]);
    let events: Vec<&str> = stdout
        .lines()
        .filter_map(|line| line.split_once(" | "))
        .map(|(_, event)| event)
        .filter(|event| event.contains("sources/") || event.contains("forged"))
        .collect();
    let added = [format!("added | {copy}"), format!("added | {item}")];
    assert_eq!(events, added, "{stdout}");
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
    git(&fixture.store(), &["add", JANE]);
    fixture.write(JANE, &jane(&[], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
        fixture.write(JANE, &jane(lines, "current"));
        let (code, stdout, stderr) = fixture.save(&[JANE]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        let commit = git(&store, &["cat-file", "commit", "HEAD"]);
        assert_eq!(commit.matches("\ngpgsig ").count(), count, "{commit}");
    }
    // A value that git cannot read stops the save, as it stops `git commit`.
    git(&store, &["config", "commit.gpgSign", "maybe"]);
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
            fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
        fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
            fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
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
    fixture.write(JANE, &jane(&[SHED_OWNER], "current"));
    let (code, _, _) = fixture.kuma_with(&[("PATH", &path)], &["save", JANE]);
    assert_eq!(code, None);
    git(&store, &["prune", "--expire=now"]);
    let (code, _, stderr) = fixture.save(&[JANE]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(fixture.committed(), JANE);
    assert_eq!(fixture.status(), "");
}
