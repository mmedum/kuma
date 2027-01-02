//! Tests of the pull and the push: two machines, each with its own clone of one bare repository.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use common::{command, said, temp_folder};

const JANE: &str = "people/jane-doe.md";
const JOHN: &str = "people/john-roe.md";
const EMPTY_CORE: &str = "---\ntitle: Core\n---\n";

/// A home folder with the stores `one` and `two` and their remote.
struct Machines {
    home: tempfile::TempDir,
}

struct Run {
    code: Option<i32>,
    out: String,
    err: String,
}

impl Run {
    fn is(self, code: i32) -> Run {
        assert_eq!(
            self.code,
            Some(code),
            "stdout: {}\nstderr: {}",
            self.out,
            self.err
        );
        self
    }

    fn says(self, text: &str) -> Run {
        assert!(self.err.contains(text), "no {text:?} in: {}", self.err);
        self
    }

    fn prints(self, text: &str) -> Run {
        assert!(self.out.contains(text), "no {text:?} in: {}", self.out);
        self
    }
}

impl Machines {
    /// Both machines hold `files`, saved by the first one.
    fn with(files: &[(&str, &str)]) -> Machines {
        let home = temp_folder();
        let machines = Machines { home };
        fs::write(machines.path("gitconfig"), "").unwrap();
        machines.kuma("one", &["init"]).is(0);
        machines.git(".", &["init", "--bare", "-q", "-b", "main", "remote.git"]);
        machines.git("one", &["remote", "add", "origin", "../remote.git"]);
        machines.git("one", &["push", "-q", "-u", "origin", "main"]);
        if !files.is_empty() {
            machines.save("one", files, &[]).is(0);
        }
        machines.git(".", &["clone", "-q", "remote.git", "two"]);
        machines
    }

    fn path(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    fn command(&self, program: &str, folder: &str) -> Command {
        let mut command = command(program, self.home.path());
        command
            .current_dir(self.path(folder))
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env_remove("GIT_CONFIG_NOSYSTEM")
            .env("GIT_CONFIG_SYSTEM", self.path("system"))
            .env("KUMA_TODAY", "2030-01-10");
        command
    }

    fn kuma(&self, store: &str, args: &[&str]) -> Run {
        self.kuma_with(store, &[], args)
    }

    fn kuma_with(&self, store: &str, vars: &[(&str, &str)], args: &[&str]) -> Run {
        let output = self
            .command(env!("CARGO_BIN_EXE_kuma"), ".")
            .envs(vars.iter().copied())
            .arg("--store")
            .arg(self.path(store))
            .args(args)
            .output()
            .unwrap();
        let (code, out, err) = said(output);
        Run { code, out, err }
    }

    fn try_git(&self, folder: &str, args: &[&str]) -> Output {
        self.command("git", folder).args(args).output().unwrap()
    }

    fn git(&self, folder: &str, args: &[&str]) -> String {
        let output = self.try_git(folder, args);
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn write(&self, store: &str, file: &str, text: &str) {
        let full = self.path(store).join(file);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    fn read(&self, store: &str, file: &str) -> String {
        fs::read_to_string(self.path(store).join(file)).unwrap()
    }

    /// Writes the files and saves them with `options`. An empty text deletes the file.
    fn save(&self, store: &str, files: &[(&str, &str)], options: &[&str]) -> Run {
        let mut args = vec!["save"];
        for (file, text) in files {
            if text.is_empty() {
                fs::remove_file(self.path(store).join(file)).unwrap();
            } else {
                self.write(store, file, text);
            }
            args.push(file);
        }
        args.extend(options);
        self.kuma(store, &args)
    }

    /// Commits the files with plain git and without a check.
    fn commit(&self, store: &str, files: &[(&str, &str)], message: &str) {
        for (file, text) in files {
            self.write(store, file, text);
            self.git(store, &["add", "-f", file]);
        }
        self.git(store, &["commit", "-q", "--no-verify", "-m", message]);
    }

    fn head(&self, store: &str) -> String {
        self.git(store, &["rev-parse", "HEAD"])
    }

    fn remote(&self) -> String {
        self.git("remote.git", &["rev-parse", "main"])
    }

    fn status(&self, store: &str) -> String {
        self.git(store, &["status", "--porcelain", "-uall"])
    }

    /// The files that `unsettled.md` names.
    fn unsettled(&self, store: &str) -> Vec<String> {
        let text = fs::read_to_string(self.path(store).join("unsettled.md")).unwrap_or_default();
        let lines = text.lines().filter_map(|line| line.strip_prefix("- `"));
        lines
            .map(|line| line.split('`').next().unwrap().to_owned())
            .collect()
    }

    /// The text of `unsettled.md` without its lines.
    fn erase_note(&self, store: &str) -> String {
        let text = self.read(store, "unsettled.md");
        text.split("\n- ").next().unwrap().trim_end().to_owned() + "\n"
    }

    /// Asserts that the first machine pushed a join and holds it, and that `unsettled.md` names
    /// `files`.
    fn joined(&self, files: &[&str]) {
        assert_eq!(self.head("one"), self.remote());
        assert_eq!(self.status("one"), "");
        assert_eq!(self.unsettled("one"), files);
    }

    /// Asserts that the last save of the first machine is kept, and that neither the remote nor
    /// anything else in the store folder changed since `remote`.
    fn only_saved(&self, remote: &str) {
        assert_eq!(self.remote(), remote, "the remote changed");
        assert_eq!(self.status("one"), "");
        assert_eq!(
            self.git("one", &["rev-list", "--count", "@{upstream}..HEAD"]),
            "1"
        );
        assert_eq!(self.git("one", &["log", "-1", "--format=%P"]).len(), 40);
    }

    /// A program that git runs on the remote while it receives a push.
    fn on_push(&self, script: &str) {
        let hook = self.path("remote.git/hooks/pre-receive");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, format!("#!/bin/sh\nunset GIT_DIR GIT_QUARANTINE_PATH GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES\n{script}\n")).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn core(&self, line: &str) -> String {
        assert!(self.home.path().exists());
        format!("{EMPTY_CORE}\n{line}\n")
    }

    /// The text of `erased.md` with one more topic.
    fn erased(&self, store: &str) -> String {
        format!(
            "{}\n\n- 2030-01-09 | A topic. | owner\n",
            self.read(store, "erased.md").trim_end()
        )
    }
}

/// A person page with `agreed` and `entries` as dated lines.
fn page(title: &str, agreed: &[&str], entries: &[&str]) -> String {
    let lines = |lines: &[&str]| {
        if lines.is_empty() {
            String::new()
        } else {
            format!("\n{}\n", lines.join("\n"))
        }
    };
    format!(
        "---\ntype: person\ntitle: {title}\ndescription: A carpenter.\nx-kuma-aliases: []\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2030-01-10T12:00:00Z\" }}\nx-kuma-origin: owner\nstatus: stable\nsuperseded_by:\n---\n\n## Role\n\n## Context\n\n## How to work with them\n\n## Agreed\n{}\n## Topics\n\n## Entries\n{}",
        lines(agreed),
        lines(entries)
    )
}

// The pull and the push.

#[test]
fn two_saves_of_different_items_meet_in_one_merge_commit() {
    let m = Machines::with(&[]);
    m.save("two", &[(JOHN, &page("John Roe", &[], &[]))], &[])
        .is(0);
    let other = m.head("two");
    m.write("one", "hot.md", &m.core("Not saved yet."));
    m.write("one", "erased.md", &m.erased("one"));
    m.git("one", &["add", "erased.md"]);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(0)
        .says(", and pushed\n");
    let this = m.git("one", &["rev-parse", "HEAD^1"]);
    assert_eq!(
        m.git("one", &["log", "-1", "--format=%s", &this]),
        format!("Save {JANE}")
    );
    assert_eq!(
        m.git("one", &["log", "-1", "--format=%P%n%an <%ae>%n%B"]),
        format!(
            "{this} {other}\nKuma Test <test@example.invalid>\nMerge the saves of another machine"
        )
    );
    assert_eq!(m.remote(), m.head("one"));
    assert!(m.path("one").join(JOHN).exists());
    // The edits that no save took stay as they are, the staged one included.
    assert_eq!(m.status("one"), "M  erased.md\n M hot.md");
    assert!(!m.path("one/.git/kuma-move").exists());

    let head = m.head("one");
    let again = m.kuma("one", &["save", JANE]).is(0);
    assert_eq!(again.err, "kuma save: nothing to do\n");
    assert_eq!((m.head("one"), m.remote()), (head.clone(), head.clone()));

    // The other machine only moves.
    m.kuma("two", &["sync"]).is(0);
    assert_eq!(m.head("two"), head);
    assert_eq!(m.status("two"), "");
}

#[test]
fn a_rejected_push_stops_after_one_merge() {
    let m = Machines::with(&[]);
    m.save("two", &[(JOHN, &page("John Roe", &[], &[]))], &[])
        .is(0);
    let remote = m.remote();
    let pushes = m.path("pushes");
    m.on_push(&format!("echo push >>{}\nexit 1", pushes.display()));
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(3)
        .says("; not pushed, because the push failed: ")
        .says("; the commit stays local, and `kuma sync` or the next save tries again\n");
    assert_eq!(fs::read_to_string(&pushes).unwrap(), "push\n");
    m.only_saved(&remote);
    assert!(!m.path("one").join(JOHN).exists());

    fs::remove_file(m.path("remote.git/hooks/pre-receive")).unwrap();
    m.kuma("one", &["save", JANE]).is(0).says(", and pushed\n");
    assert_eq!(m.remote(), m.head("one"));
    assert!(m.path("one").join(JOHN).exists());
}

#[test]
fn a_push_replaces_no_save_that_the_other_machine_pushed_after_the_fetch() {
    let m = Machines::with(&[]);
    m.commit("two", &[(JOHN, &page("John Roe", &[], &[]))], "Other");
    let other = m.head("two");
    // Git runs this program for the fetch and waits until it ends, so the other machine pushes
    // between the fetch and the push.
    let fetched = m.path("fetched");
    fs::write(
        &fetched,
        format!(
            "#!/bin/sh\ngit upload-pack \"$@\" && cd {} && git push -q origin main\n",
            m.path("two").display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fetched, fs::Permissions::from_mode(0o755)).unwrap();
    m.git(
        "one",
        &[
            "config",
            "remote.origin.uploadpack",
            fetched.to_str().unwrap(),
        ],
    );
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(3)
        .says("; the commit stays local, and `kuma sync` or the next save tries again\n");
    m.only_saved(&other);

    m.kuma("one", &["save", JANE]).is(0);
    assert_eq!(m.remote(), m.head("one"));
    assert!(m.path("one").join(JANE).exists());
    assert!(m.path("one").join(JOHN).exists());
}

#[test]
fn a_save_with_nothing_to_do_catches_up() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.git("one", &["fetch", "-q"]);
    let run = m.kuma("one", &["save", "erased.md"]).is(0);
    assert_eq!(run.err, "kuma save: nothing to do, and pulled\n");
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_save_with_nothing_to_do_needs_no_remote_when_both_sides_are_in_step() {
    let m = Machines::with(&[]);
    assert_eq!(m.head("one"), m.remote());
    fs::rename(m.path("remote.git"), m.path("away.git")).unwrap();
    assert!(!m.try_git("one", &["fetch", "-q"]).status.success());
    let run = m.kuma("one", &["save", "erased.md"]).is(0);
    assert_eq!(run.out, "");
    assert_eq!(run.err, "kuma save: nothing to do\n");
}

#[test]
fn another_store_format_on_one_side_stops_the_merge() {
    let m = Machines::with(&[]);
    let store_file = m.read("two", ".kuma.toml");
    let newer = store_file.replace("store_format = 2", "store_format = 3");
    m.commit("two", &[(".kuma.toml", &newer)], "A newer format");
    m.git("two", &["push", "-q"]);
    let remote = m.remote();
    m.save("one", &[("hot.md", &m.core("One."))], &[])
        .is(3)
        .says("`store_format` in .kuma.toml differs")
        .says("the next save tries again");
    m.only_saved(&remote);
}

#[test]
fn a_newer_store_format_of_the_remote_is_not_pulled() {
    let m = Machines::with(&[]);
    let store_file = m.read("two", ".kuma.toml");
    let newer = store_file.replace("store_format = 2", "store_format = 3");
    m.commit("two", &[(".kuma.toml", &newer)], "A newer format");
    m.git("two", &["push", "-q"]);
    let head = m.head("one");
    m.kuma("one", &["sync"])
        .is(3)
        .says("`store_format` in .kuma.toml differs")
        .says("needs a newer kuma");
    assert_eq!(m.head("one"), head);
    assert_eq!(m.read("one", ".kuma.toml"), store_file);
}

#[test]
fn a_store_file_that_the_remote_turned_into_a_symlink_is_not_pulled() {
    // With a commit of its own, the first machine would join both sides.
    for joins in [false, true] {
        let m = Machines::with(&[]);
        let store_file = m.read("two", ".kuma.toml");
        m.write(".", "outside.txt", "The shed key hangs behind the door.\n");
        let link = m.path("two").join(".kuma.toml");
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("../outside.txt", &link).unwrap();
        m.git("two", &["add", ".kuma.toml"]);
        m.git("two", &["commit", "-q", "--no-verify", "-m", "A link"]);
        m.git("two", &["push", "-q"]);
        if joins {
            m.commit("one", &[("hot.md", &m.core("One."))], "By hand");
        }
        let head = m.head("one");
        let run = m.kuma("one", &["sync"]).is(3);
        let said = run.out + &run.err + &m.start("one");
        assert!(!said.contains("shed key"), "{said}");
        assert_eq!(m.head("one"), head);
        let file = m.path("one").join(".kuma.toml");
        assert!(!file.is_symlink());
        assert_eq!(m.read("one", ".kuma.toml"), store_file);
    }
}

#[test]
fn a_remote_with_another_history_is_not_joined() {
    let m = Machines::with(&[]);
    m.git("two", &["checkout", "-q", "--orphan", "new"]);
    m.git(
        "two",
        &["commit", "-q", "--no-verify", "-m", "Another start"],
    );
    m.git("two", &["push", "-q", "--force", "origin", "new:main"]);
    let remote = m.remote();
    let head = m.head("one");
    m.save("one", &[("hot.md", &m.core("One."))], &[])
        .is(3)
        .says("do not share exactly one last commit");
    assert_eq!(m.remote(), remote);
    assert_eq!(m.git("one", &["rev-parse", "HEAD^"]), head);
}

// What the store folder and the settings of git may not decide.

#[test]
fn an_edit_of_a_forgotten_item_does_not_land_in_a_similar_one() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    let entry = "- 2030-01-08 | Called. | owner";
    m.save("two", &[(JANE, &page("Jane Doe", &[], &[entry]))], &[])
        .is(0);
    let john = page("John Roe", &[], &[]);
    let erased = m.erased("one");
    m.save(
        "one",
        &[(JANE, ""), (JOHN, &john), ("erased.md", &erased)],
        &[],
    )
    .is(0);
    assert!(!m.path("one").join(JANE).exists());
    assert_eq!(m.read("one", JOHN), john);
    m.joined(&[JANE]);
}

#[test]
fn a_file_that_git_does_not_show_stops_the_move_and_stays() {
    // An ignored file, and edits that a flag in the index hides from git status.
    for flag in ["", "--skip-worktree", "--assume-unchanged"] {
        for diverged in [false, true] {
            let m = Machines::with(&[]);
            let file = if flag.is_empty() {
                fs::write(m.path("one/.git/info/exclude"), "notes.txt\n").unwrap();
                m.commit("two", &[("notes.txt", "From two.\n")], "Two");
                m.git("two", &["push", "-q"]);
                "notes.txt"
            } else {
                m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
                m.git("one", &["update-index", flag, "hot.md"]);
                "hot.md"
            };
            let remote = m.remote();
            m.write("one", file, "Only here.\n");
            let run = if diverged {
                m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
            } else {
                m.git("one", &["fetch", "-q"]);
                m.kuma("one", &["save", "erased.md"])
            }
            .is(3);
            let reason = if flag.is_empty() {
                "the remote added notes.txt, where this machine holds a file that git ignores"
            } else {
                "edits that no save took are in files that the remote changed; save them when they are yours, or else ask the owner, because this machine and the remote stay apart until then; the edits are in hot.md"
            };
            let run = run.says(reason);
            assert_eq!(
                run.err.contains("this machine lacks the newest changes"),
                !diverged
            );
            assert_eq!(m.read("one", file), "Only here.\n");
            // Git keeps no copy of a text that nobody saved.
            let id = m.git("one", &["hash-object", file]);
            assert!(!m.try_git("one", &["cat-file", "-e", &id]).status.success());
            assert_eq!(m.remote(), remote);
            assert!(!m.path("one/.git/kuma-move").exists());
            assert!(!m.path("one/.git/kuma/aside").exists());
        }
    }
}

#[test]
fn an_ignored_file_stays_when_the_remote_adds_a_folder_of_its_name() {
    let m = Machines::with(&[]);
    fs::write(m.path("one/.git/info/exclude"), ".draft\n").unwrap();
    m.write("one", ".draft", "Only here.\n");
    m.commit("two", &[(".draft/notes.txt", "From two.\n")], "Two");
    m.git("two", &["push", "-q"]);
    let head = m.head("one");
    m.kuma("one", &["sync"]).is(3);
    assert_eq!(m.read("one", ".draft"), "Only here.\n");
    assert_eq!(m.head("one"), head);
}

#[test]
fn a_staged_edit_of_a_file_that_the_remote_changed_stops_the_pull() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.write("one", "hot.md", &m.core("Staged."));
    m.git("one", &["add", "hot.md"]);
    m.write("one", "hot.md", EMPTY_CORE);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(3)
        .says("edits that no save took are in files");
    assert_eq!(
        format!("{}\n", m.git("one", &["show", ":hot.md"])),
        m.core("Staged.")
    );
}

#[test]
fn the_owners_merge_settings_do_not_change_the_move() {
    for config in [
        "[merge]\n\tverifySignatures = true\n",
        "[branch \"main\"]\n\tmergeOptions = --squash\n",
        "[branch \"main\"]\n\tmergeOptions = --no-ff --no-commit\n",
        "[branch \"main\"]\n\tmergeOptions = -s ours\n",
        "[branch \"main\"]\n\tmergeOptions = -s subtree\n",
        "[pull]\n\ttwohead = ours\n",
        "[pull]\n\ttwohead = subtree\n",
        "[merge]\n\tff = false\n\tautoStash = true\n[commit]\n\tgpgSign = true\n",
    ] {
        let m = Machines::with(&[]);
        m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
        m.commit("one", &[("erased.md", &m.erased("one"))], "By hand");
        m.write("one", ".rumdl.toml", "# Staged.\n");
        m.git("one", &["add", ".rumdl.toml"]);
        fs::write(m.path("gitconfig"), config).unwrap();
        m.kuma("one", &["save", "erased.md"]).is(0);
        assert_eq!(m.head("one"), m.remote(), "{config}");
        assert_eq!(m.read("one", "hot.md"), m.core("Two."), "{config}");
        assert_eq!(m.status("one"), "M  .rumdl.toml", "{config}");
    }
}

#[test]
fn a_git_variable_of_another_repository_changes_nothing() {
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
    ] {
        let m = Machines::with(&[]);
        m.git(".", &["init", "--bare", "-q", "-b", "main", "other.git"]);
        m.git(".", &["clone", "-q", "other.git", "other"]);
        m.commit("other", &[("a.txt", "Pushed.\n")], "Pushed");
        m.git("other", &["push", "-q"]);
        let pushed = m.head("other");
        m.commit("other", &[("a.txt", "Private.\n")], "Private");
        m.write("other", "a.txt", "Not saved.\n");
        let folder = match name {
            "GIT_WORK_TREE" => m.path("other"),
            "GIT_INDEX_FILE" => m.path("other/.git/index"),
            "GIT_OBJECT_DIRECTORY" => m.path("other/.git/objects"),
            _ => m.path("other/.git"),
        };
        let vars = [(name, folder.to_str().unwrap())];
        let index = fs::read(m.path("other/.git/index")).unwrap();

        m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
        let run = m.kuma_with("one", &vars, &["sync"]).is(0);
        assert_eq!(run.err, "kuma sync: done, and pulled\n", "{name}");
        assert_eq!(m.read("one", "hot.md"), m.core("Two."), "{name}");
        m.write("one", JANE, &page("Jane Doe", &[], &[]));
        m.kuma_with("one", &vars, &["save", JANE]).is(0);
        assert_eq!(m.head("one"), m.remote(), "{name}");
        assert_eq!(m.status("one"), "", "{name}");
        // The first store of another folder is made there.
        m.kuma_with("three", &vars, &["init"]).is(0);
        assert!(m.path("three/.git/HEAD").exists(), "{name}");

        assert_eq!(m.git("other.git", &["rev-parse", "main"]), pushed, "{name}");
        assert_eq!(
            m.git("other", &["log", "-1", "--format=%s"]),
            "Private",
            "{name}"
        );
        assert_eq!(m.read("other", "a.txt"), "Not saved.\n", "{name}");
        assert_eq!(
            fs::read(m.path("other/.git/index")).unwrap(),
            index,
            "{name}"
        );
    }
}

#[test]
fn a_setting_for_every_repository_in_the_environment_counts_and_one_of_another_command_does_not() {
    let m = Machines::with(&[]);
    m.write("one", JANE, &page("Jane Doe", &[], &[]));
    let vars = [
        ("GIT_CONFIG_COUNT", "2"),
        ("GIT_CONFIG_KEY_0", "commit.gpgSign"),
        ("GIT_CONFIG_VALUE_0", "true"),
        ("GIT_CONFIG_KEY_1", "gpg.program"),
        ("GIT_CONFIG_VALUE_1", "false"),
    ];
    m.kuma_with("one", &vars, &["save", JANE]).is(2);
    let vars = [(
        "GIT_CONFIG_PARAMETERS",
        "'commit.gpgSign'='true' 'gpg.program'='false'",
    )];
    m.kuma_with("one", &vars, &["save", JANE]).is(0);
}

// The checks of the joined files.

#[test]
fn an_error_in_the_joined_files_is_pushed_and_corrected_later() {
    let john = page("John Roe", &[], &[]);
    let plain = page("Jane Doe", &[], &[]);
    let field = plain.replace(
        "## Topics\n",
        "## Topics\n\n## Rests on\n\n- [John Roe](john-roe.md)\n",
    );
    let link = plain.replace("## Topics\n", "## Topics\n\nSee [John Roe](john-roe.md).\n");
    let yes: &[&str] = &["--yes", JANE];
    for (jane, finding, options) in [
        (&field, "people/jane-doe.md:25: [K006]", &[][..]),
        (&link, "people/jane-doe.md:23:16: [MD057]", yes),
    ] {
        let m = Machines::with(&[(JOHN, &john)]);
        m.save("two", &[(JOHN, "")], &[]).is(0);
        m.save("one", &[(JANE, jane)], &[]).is(0).prints(finding);
        assert!(!m.path("one").join(JOHN).exists());
        m.joined(&[]);
        // The broken rule stops no save of another file, and a save corrects it.
        m.save("one", &[("hot.md", &m.core("One."))], &[]).is(0);
        m.kuma("one", &["check"]).is(1);
        let still = jane.replace(
            "## Entries\n",
            "## Entries\n\n- 2030-01-09 | Called. | owner\n",
        );
        m.save("one", &[(JANE, &still)], &[])
            .is(1)
            .prints("people/jane-doe.md");
        m.save("one", &[(JANE, &plain)], options).is(0);
        m.kuma("one", &["check"]).is(0);
        m.joined(&[]);
    }
}

#[test]
fn a_changed_kind_or_never_rule_widens_the_check_of_the_joined_files() {
    // One machine asks for a field that the item of the other lacks.
    let m = Machines::with(&[]);
    m.save("two", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(0);
    let kind = m.read("one", "kinds/person.toml");
    let template = m.read("one", "kinds/person.md");
    let stricter = kind.replace(
        "[fields.superseded_by]",
        "[fields.phone]\nrequired = true\n\n[fields.superseded_by]",
    );
    let with_phone = template.replace("\nsuperseded_by:", "\nx-kuma-phone:\nsuperseded_by:");
    m.save(
        "one",
        &[
            ("kinds/person.toml", &stricter),
            ("kinds/person.md", &with_phone),
        ],
        &[],
    )
    .is(0)
    .prints("people/jane-doe.md:")
    .prints("`x-kuma-phone`");
    m.joined(&[]);

    // Another machine makes the never rules stricter than an unchanged file allows.
    let token = format!("{EMPTY_CORE}\nToken {}\n", fake_token());
    let m = Machines::with(&[]);
    let strict = m.read("one", ".kuma.toml");
    let warns = strict.replace("\"block\"", "\"warn\"");
    m.save("one", &[(".kuma.toml", &warns)], &["--loosen"])
        .is(0);
    m.save("one", &[("hot.md", &token)], &[]).is(0);
    m.git("two", &["pull", "-q"]);
    m.commit("two", &[(".kuma.toml", &strict)], "Stricter");
    m.git("two", &["push", "-q"]);
    let remote = m.remote();
    let run = m
        .save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(3)
        .prints("hot.md:5: [K010]");
    assert!(!run.out.contains(&fake_token()), "{}", run.out);
    m.only_saved(&remote);
}

#[test]
fn hidden_characters_stop_the_join_until_they_are_gone() {
    let m = Machines::with(&[]);
    let clean = m.read("two", "hot.md");
    m.commit("two", &[("hot.md", &m.core("Two.\u{202e}"))], "By hand");
    m.git("two", &["push", "-q"]);
    let remote = m.remote();
    let run = m.save("one", &[("hot.md", &m.core("One."))], &[]).is(3);
    let run = run.prints("hot.md:").prints("[K026]");
    assert!(!run.out.contains('\u{202e}'), "{:?}", run.out);
    m.only_saved(&remote);
    m.save("two", &[("hot.md", &clean)], &[]).is(0);
    m.kuma("one", &["sync"]).is(0);
    assert!(m.read("one", "hot.md").contains("One."));
    assert_eq!(m.head("one"), m.remote());
}

/// A token in the form of a GitHub token, made at run time so that no secret sits in the source.
fn fake_token() -> String {
    format!("ghp_{}", "k8Jd3Qz9XvLm2Rt7Wb5Np1Ya4Cs6Hf0GeUi8")
}

#[test]
fn a_secret_in_a_pulled_file_is_printed_and_does_not_stop_the_move() {
    let m = Machines::with(&[]);
    let broken = format!("{EMPTY_CORE}\nToken {}\n\n[[Jane]]\n", fake_token());
    m.commit("two", &[("hot.md", &broken)], "Two");
    m.git("two", &["push", "-q"]);
    m.git("one", &["fetch", "-q"]);
    let run = m
        .kuma("one", &["save", "erased.md"])
        .is(0)
        .says(", and pulled; the check finds what the lines above name");
    assert!(run.out.starts_with("hot.md:5: [K010]"), "{}", run.out);
    // The link in brackets is no finding here, and the token is not repeated.
    assert_eq!(run.out.lines().count(), 1, "{}", run.out);
    assert!(!run.out.contains(&fake_token()), "{}", run.out);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn hidden_characters_in_a_pulled_file_are_printed_and_do_not_stop_the_move() {
    let m = Machines::with(&[]);
    let hidden = format!("{EMPTY_CORE}\nHi\u{E0061}\n");
    m.commit("two", &[("hot.md", &hidden)], "Two");
    m.git("two", &["push", "-q"]);
    m.git("one", &["fetch", "-q"]);
    let run = m
        .kuma("one", &["save", "erased.md"])
        .is(0)
        .says(", and pulled; the check finds what the lines above name");
    assert!(run.out.starts_with("hot.md:5: [K026]"), "{}", run.out);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_missing_tool_is_no_error_of_the_joined_files() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.commit("one", &[(JANE, &page("Jane Doe", &[], &[]))], "By hand");
    let tools = m.path("tools");
    fs::create_dir(&tools).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    for missing in ["betterleaks", "rumdl"] {
        for tool in ["git", "sh", "rumdl", "betterleaks"] {
            let link = tools.join(tool);
            let _ = fs::remove_file(&link);
            let found = std::env::split_paths(&path)
                .map(|folder| folder.join(tool))
                .find(|file| file.is_file())
                .unwrap();
            if tool != missing {
                std::os::unix::fs::symlink(found, link).unwrap();
            }
        }
        let remote = m.remote();
        let run = m
            .kuma_with(
                "one",
                &[("PATH", tools.to_str().unwrap())],
                &["save", "erased.md"],
            )
            .is(3)
            .says("; the commit stays local, and `kuma sync` or the next save tries again\n");
        assert!(run.err.contains(missing), "{missing}: {}", run.err);
        m.only_saved(&remote);
    }
}

// What one side answered, took away or forgot.

const SHED: &str = "- 2030-01-03 | Builds the shed. | claude | proposed";
const AROUND: [&str; 4] = [
    "- 2030-01-06 | Likes oak. | owner",
    "- 2030-01-05 | Likes ash. | owner",
    "- 2030-01-02 | Likes elm. | owner",
    "- 2030-01-01 | Likes fir. | owner",
];

/// Jane's page with `first` on top, and `shed` between the other lines.
fn sheds(first: &[&str], shed: &[&str]) -> String {
    let lines = [first, &AROUND[..2], shed, &AROUND[2..]].concat();
    page("Jane Doe", &lines, &[])
}

#[test]
fn a_proposal_with_a_yes_and_a_no_waits_again() {
    let no = sheds(&[], &[]);
    let yes = sheds(&["- 2030-01-09 | Builds the shed. | claude"], &[]);
    let (no, yes) = ((&no, "--no"), (&yes, "--yes"));
    for (first, last) in [(no, yes), (yes, no)] {
        let m = Machines::with(&[(JANE, &sheds(&[], &[SHED]))]);
        m.save("two", &[(JANE, first.0)], &[first.1, JANE]).is(0);
        m.save("one", &[(JANE, last.0)], &[last.1, JANE]).is(0);
        assert_eq!(m.read("one", JANE), sheds(&[], &[SHED]));
        m.joined(&[JANE]);
        // The owner answers again, and that answer holds on both machines.
        let answered = m.erase_note("one");
        m.save(
            "one",
            &[(JANE, yes.0), ("unsettled.md", &answered)],
            &["--yes", JANE],
        )
        .is(0);
        m.kuma("two", &["sync"]).is(0);
        assert_eq!(&m.read("two", JANE), yes.0);
        assert_eq!(m.unsettled("two").len(), 0);
    }
    let yes = yes.0;

    // The same yes against a change of another line.
    let m = Machines::with(&[(JANE, &sheds(&[], &[SHED]))]);
    let entry = "- 2030-01-08 | Called. | owner";
    let called = sheds(&[], &[SHED]).replace("## Entries\n", &format!("## Entries\n\n{entry}\n"));
    m.save("two", &[(JANE, &called)], &[]).is(0);
    m.save("one", &[(JANE, yes)], &["--yes", JANE]).is(0);
    let joined = m.read("one", JANE);
    assert!(
        joined.contains(entry) && !joined.contains("proposed"),
        "{joined}"
    );
    m.joined(&[]);
}

#[test]
fn a_proposal_that_one_side_refused_and_the_other_moved_is_named() {
    let (without, with) = (sheds(&[], &[]), sheds(&[], &[SHED]));
    let moved = page("John Roe", &[SHED], &[]);
    let m = Machines::with(&[(JANE, &with), (JOHN, &page("John Roe", &[], &[]))]);
    m.save("two", &[(JANE, &without), (JOHN, &moved)], &[])
        .is(0);
    m.save("one", &[(JANE, &without)], &["--no", JANE]).is(0);
    assert_eq!(m.read("one", JANE), without);
    assert_eq!(m.read("one", JOHN), moved);
    m.joined(&[JOHN]);
}

#[test]
fn a_fact_that_one_side_took_away_and_the_other_moved_stays_and_is_named() {
    let fact = "- 2030-01-03 | Lives in Oslo. | owner";
    let later = "- 2030-01-09 | Lives in Oslo. | owner";
    let john = |lines: &[&str]| page("John Roe", lines, &[]);
    let (with, without) = (sheds(&[], &[fact]), sheds(&[], &[]));
    let dated = sheds(&[later], &[]);
    // What the side that keeps the fact saves, and which page is named when the other side took the
    // fact away.
    for (jane, of_john, named) in [
        (&without, john(&[fact]), JOHN),
        (&without, john(&[later]), JOHN),
        (&dated, john(&[]), JANE),
    ] {
        for takes_first in [false, true] {
            let m = Machines::with(&[(JANE, &with), (JOHN, &john(&[]))]);
            let take = |name: &str| m.save(name, &[(JANE, &without)], &["--yes", JANE]).is(0);
            let keep = |name: &str| m.save(name, &[(JANE, jane), (JOHN, &of_john)], &[]).is(0);
            if takes_first {
                take("two");
                keep("one");
            } else {
                keep("two");
                take("one");
            }
            assert_eq!(&m.read("one", JANE), jane);
            assert_eq!(m.read("one", JOHN), of_john);
            m.joined(&[named]);
        }
    }

    // One side moves the fact, and the other changes only another line.
    let m = Machines::with(&[(JANE, &with), (JOHN, &john(&[]))]);
    m.save("two", &[(JANE, &without), (JOHN, &john(&[fact]))], &[])
        .is(0);
    let called = "## Entries\n\n- 2030-01-08 | Called. | owner\n";
    m.save("one", &[(JANE, &with.replace("## Entries\n", called))], &[])
        .is(0);
    assert_eq!(m.read("one", JANE), without.replace("## Entries\n", called));
    assert_eq!(m.read("one", JOHN), john(&[fact]));
    m.joined(&[]);

    // A new line with the same words on another date is another fact.
    let m = Machines::with(&[(JANE, &with), (JOHN, &john(&[]))]);
    m.save("two", &[(JANE, &without)], &["--yes", JANE]).is(0);
    m.save("one", &[(JOHN, &john(&[later]))], &[]).is(0);
    assert_eq!(m.read("one", JANE), without);
    assert_eq!(m.read("one", JOHN), john(&[later]));
    m.joined(&[]);
}

#[test]
fn a_fact_that_each_side_keeps_on_another_page_does_not_go_away() {
    let fact = "- 2030-01-03 | Lives in Oslo. | owner";
    let with = page("John Roe", &[fact], &[]);
    let touched = |page: String| page.replace("x-kuma-aliases: []", "x-kuma-aliases: [Bee]");
    let m = Machines::with(&[(JANE, &sheds(&[], &[fact])), (JOHN, &with)]);
    let john = touched(with.clone());
    m.save("two", &[(JANE, &sheds(&[], &[])), (JOHN, &john)], &[])
        .is(0);
    let jane = touched(sheds(&[], &[fact]));
    m.save(
        "one",
        &[(JANE, &jane), (JOHN, &page("John Roe", &[], &[]))],
        &[],
    )
    .is(0);
    assert_eq!(m.read("one", JANE), jane);
    assert_eq!(m.read("one", JOHN), john);
    m.joined(&[JANE, JOHN]);
}

/// What the other side did to the forgotten line, the pages of Jane and John that it saves, the
/// ones that the join holds, and what `unsettled.md` names.
type Case<'a> = (&'a str, [String; 2], [String; 2], &'a [&'a str]);

#[test]
fn a_forgotten_line_does_not_come_back() {
    let ill = "- 2030-01-03 | Is ill. | owner";
    let renewed = "- 2030-01-09 | Is ill. | owner";
    let waiting = "- 2030-01-09 | Is ill. | owner | proposed";
    let reworded = "- 2030-01-09 | Is not well. | owner";
    let john = |lines: &[&str]| page("John Roe", lines, &[]);
    let (start, gone) = (sheds(&[], &[ill]), sheds(&[], &[]));
    let cases: [Case; 6] = [
        (
            "a new date",
            [sheds(&[renewed], &[]), john(&[])],
            [gone.clone(), john(&[])],
            &[JANE],
        ),
        (
            "other words",
            [sheds(&[reworded], &[]), john(&[])],
            [sheds(&[reworded], &[]), john(&[])],
            // What the other side replaced and what was forgotten.
            &[JANE, JANE],
        ),
        (
            "a move",
            [gone.clone(), john(&[ill])],
            [gone.clone(), john(&[])],
            &[JANE, JOHN],
        ),
        (
            "a move to a new date",
            [gone.clone(), john(&[renewed])],
            [gone.clone(), john(&[])],
            &[JANE, JOHN],
        ),
        (
            "the same words on a page of their own",
            [start.clone(), john(&[waiting])],
            [gone.clone(), john(&[waiting])],
            &[],
        ),
        (
            "a line about something else",
            [start.clone(), john(&[AROUND[0]])],
            [gone.clone(), john(&[AROUND[0]])],
            &[],
        ),
    ];
    for (what, saved, joined, named) in &cases {
        for forgets_first in [false, true] {
            let m = Machines::with(&[(JANE, &start), (JOHN, &john(&[]))]);
            let forget = |store: &str| {
                let erased = m.erased(store);
                m.save(store, &[(JANE, &gone), ("erased.md", &erased)], &[])
                    .is(0);
            };
            let change = |store: &str| {
                let yes: &[&str] = if *what == "other words" {
                    &["--yes", JANE]
                } else {
                    &[]
                };
                m.save(store, &[(JANE, &saved[0]), (JOHN, &saved[1])], yes)
                    .is(0);
            };
            if forgets_first {
                forget("two");
                change("one");
            } else {
                change("two");
                forget("one");
            }
            assert_eq!(m.read("one", JANE), joined[0], "{what}");
            assert_eq!(m.read("one", JOHN), joined[1], "{what}");
            m.joined(named);
        }
    }
}

#[test]
fn a_topic_of_erased_that_is_corrected_or_removed_forgets_nothing() {
    let facts = [
        "- 2030-01-02 | Fact two. | owner",
        "- 2030-01-01 | Fact one. | owner",
    ];
    let start = page("Jane Doe", &facts, &[]);
    for (from, to) in [
        ("A topic.", "The topic."),
        ("\n\n- 2030-01-09 | A topic. | owner", ""),
    ] {
        let m = Machines::with(&[(JANE, &start)]);
        let erased = m.erased("one");
        m.save("one", &[("erased.md", &erased)], &[]).is(0);
        m.git("two", &["pull", "-q"]);
        let changed = erased.replace(from, to);
        let two = page("Jane Doe", &facts, &["- 2030-01-08 | Two. | owner"]);
        m.save(
            "two",
            &[("erased.md", &changed), (JANE, &two)],
            &["--yes", "erased.md"],
        )
        .is(0);
        let longer = ["- 2030-01-09 | One. | owner", facts[0], facts[1]];
        m.save("one", &[(JANE, &page("Jane Doe", &longer, &[]))], &[])
            .is(0);
        let both = page("Jane Doe", &longer, &["- 2030-01-08 | Two. | owner"]);
        assert_eq!(m.read("one", JANE), both, "{from}");
        m.joined(&[]);
    }
}

#[test]
fn a_line_that_the_forgetting_machine_kept_elsewhere_stops_nothing() {
    let line = "- 2030-01-03 | Is ill. | owner";
    let john = |entries: &[&str]| page("John Roe", &[line], entries);
    let m = Machines::with(&[(JANE, &sheds(&[], &[line])), (JOHN, &john(&[]))]);
    m.save(
        "two",
        &[(JOHN, &john(&["- 2030-01-08 | Called. | owner"]))],
        &[],
    )
    .is(0);
    let erased = m.erased("one");
    m.save(
        "one",
        &[(JANE, &sheds(&[], &[])), ("erased.md", &erased)],
        &[],
    )
    .is(0);
    assert_eq!(
        m.read("one", JOHN),
        john(&["- 2030-01-08 | Called. | owner"])
    );
    m.joined(&[]);
}

#[test]
fn a_line_that_nobody_forgot_stops_nothing() {
    // The first save forgets one sentence, and a later one rewords the other.
    let kept = "Jane likes oak.";
    let m = Machines::with(&[("hot.md", &format!("{EMPTY_CORE}\nJane is ill.\n{kept}\n"))]);
    let erased = m.erased("one");
    m.save(
        "one",
        &[("hot.md", &m.core(kept)), ("erased.md", &erased)],
        &[],
    )
    .is(0);
    m.save("one", &[("hot.md", &m.core("Jane likes ash."))], &[])
        .is(0);
    let john = page("John Roe", &[], &[]).replace("A carpenter.", kept);
    m.save("two", &[(JOHN, &john)], &[]).is(0);
    assert_eq!(m.read("two", JOHN), john);
    assert_eq!(m.unsettled("two"), Vec::<String>::new());

    // Two dated lines that differ only before the line break.
    let ill = "- 2030-01-03 | Is ill\n  since May. | owner";
    let home = "- 2030-01-04 | Is at home\n  since May. | owner";
    let m = Machines::with(&[(JANE, &sheds(&[], &[ill]))]);
    let erased = m.erased("one");
    m.save(
        "one",
        &[(JANE, &sheds(&[], &[])), ("erased.md", &erased)],
        &[],
    )
    .is(0);
    m.save("two", &[(JOHN, &page("John Roe", &[home], &[]))], &[])
        .is(0);
    assert_eq!(m.read("two", JOHN), page("John Roe", &[home], &[]));
    assert_eq!(m.unsettled("two"), Vec::<String>::new());
    assert_eq!(m.head("two"), m.remote());
}

#[test]
fn what_both_machines_have_already_settles_nothing_new() {
    // A yes and a "forget this" from before the last shared commit.
    let second = "- 2030-01-04 | Builds the fence. | claude | proposed";
    let line = "- 2030-01-03 | Is ill. | owner";
    let m = Machines::with(&[(JANE, &sheds(&[], &[second, SHED, line]))]);
    let fence = second.replace(" | proposed", "");
    m.save(
        "one",
        &[(JANE, &sheds(&[], &[&fence, SHED, line]))],
        &["--yes", JANE],
    )
    .is(0);
    let erased = m.erased("one");
    m.save(
        "one",
        &[(JANE, &sheds(&[], &[&fence, SHED])), ("erased.md", &erased)],
        &[],
    )
    .is(0);
    m.kuma("two", &["sync"]).is(0);

    m.save("one", &[(JANE, &sheds(&[], &[&fence]))], &["--no", JANE])
        .is(0);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    assert_eq!(m.head("two"), m.remote());
    assert_eq!(m.read("two", JANE), sheds(&[], &[&fence]));
}

// Two sessions on one machine.

#[test]
fn an_edit_or_a_commit_during_the_push_stops_the_move() {
    for (script, reason) in [
        (
            "echo Edited. >>hot.md",
            "edits that no save took are in files that the remote changed",
        ),
        (
            "git commit -q --allow-empty --no-verify -m Between",
            "another git command changed the branch meanwhile",
        ),
    ] {
        let m = Machines::with(&[]);
        m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
        m.on_push(&format!("cd {} && {script}", m.path("one").display()));
        m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
            .is(3)
            .says(reason);
        assert!(!m.path("one/.git/kuma-move").exists());
        fs::remove_file(m.path("remote.git/hooks/pre-receive")).unwrap();
        // The merge is on the remote, and the next command goes on from there.
        assert_eq!(
            m.git("remote.git", &["log", "-1", "--format=%s", "main"]),
            "Merge the saves of another machine"
        );
        if script.starts_with("echo") {
            assert_eq!(m.read("one", "hot.md"), format!("{EMPTY_CORE}Edited.\n"));
            m.git("one", &["checkout", "-q", "hot.md"]);
        }
        m.kuma("one", &["save", JANE]).is(0);
        assert_eq!(m.head("one"), m.remote());
        assert_eq!(m.read("one", "hot.md"), m.core("Two."));
    }
}

#[test]
fn a_clash_is_named_also_when_the_move_stops() {
    let start = page("Jane Doe", &[], &[]);
    let m = Machines::with(&[(JANE, &start)]);
    let theirs = start.replace("A carpenter.", "A painter.");
    m.save("two", &[("hot.md", &m.core("Two.")), (JANE, &theirs)], &[])
        .is(0);
    m.on_push(&format!(
        "cd {} && echo Edited. >>hot.md",
        m.path("one").display()
    ));
    let mine = start.replace("A carpenter.", "A teacher.");
    let run = m.save("one", &[(JANE, &mine)], &[]).is(3);
    let clash = "both sides changed the field `description`";
    assert!(run.out.contains(clash), "{}", run.out);
}

// A crash.

/// A first machine that is behind the second one by a change of `hot.md` and a new page of John,
/// with the note of a move to there. Returns the machines and both ids.
fn stopped() -> (Machines, String, String) {
    let m = Machines::with(&[]);
    m.save(
        "two",
        &[
            ("hot.md", &m.core("Two.")),
            (JOHN, &page("John Roe", &[], &[])),
        ],
        &[],
    )
    .is(0);
    m.git("one", &["fetch", "-q"]);
    let (this, target) = (m.head("one"), m.remote());
    m.write("one", ".git/kuma-move", &format!("{this}\n{target}\n"));
    (m, this, target)
}

#[test]
fn a_move_that_stopped_halfway_is_undone_and_made_again() {
    let (m, _, target) = stopped();
    // The index and one file are new, and the branch and the other file are old.
    m.git("one", &["read-tree", &target]);
    m.write("one", "hot.md", &m.core("Two."));
    m.write("one", ".git/index.lock", "");
    let run = m.kuma("one", &["save", "erased.md"]).is(0);
    assert_eq!(
        run.err,
        "kuma save: nothing to do, and pulled\nkuma save: a pull that stopped halfway was undone, and these files were missing: people/john-roe.md; if you deleted one, look whether it is back, and delete it again\n"
    );
    assert_eq!(m.head("one"), target);
    assert_eq!(m.status("one"), "");
    assert!(!m.path("one/.git/kuma-move").exists());
}

/// Writes a script to `file` that touches `reached` and waits for `go`, when `condition` holds, and
/// that then prints its input.
fn waiting_script(m: &Machines, file: &str, condition: &str) {
    let home = m.home.path().display();
    let script = format!(
        "#!/bin/sh\nif {condition}; then\n  touch '{home}/reached'\n  n=0\n  while [ ! -e '{home}/go' ] && [ $n -lt 1200 ]; do sleep 0.05; n=$((n+1)); done\nfi\nexec cat\n"
    );
    m.write(".", file, &script);
    fs::set_permissions(m.path(file), fs::Permissions::from_mode(0o755)).unwrap();
}

/// Kills `kuma save <file>` in the store `one` while its git command waits in the script, checks
/// that the lock lasts until that command ends, and returns the next run of the same save.
fn killed_and_repeated(m: &Machines, file: &str) -> Run {
    let wait = |what: &str, done: &mut dyn FnMut() -> bool| {
        for _ in 0..1200 {
            if done() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("waited too long until {what}");
    };
    let mut kuma = m
        .command(env!("CARGO_BIN_EXE_kuma"), ".")
        .arg("--store")
        .arg(m.path("one"))
        .args(["save", file])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait("git runs the script", &mut || m.path("reached").exists());
    kuma.kill().unwrap();
    kuma.wait().unwrap();
    m.kuma("one", &["save", file])
        .is(2)
        .says("another kuma command is saving or pulling in this store");

    fs::write(m.path("go"), "").unwrap();
    let lock = fs::File::open(m.path("one/.git/kuma-save.lock")).unwrap();
    wait("git ends", &mut || lock.try_lock().is_ok());
    drop(lock);
    m.kuma("one", &["save", file])
}

/// The hook that git runs before it moves the branch.
const MOVES_BRANCH: &str = "one/.git/kuma/hooks/reference-transaction";
const IS_BRANCH: &str = "[ \"$1\" = prepared ] && grep -q refs/heads/main";

#[test]
fn a_killed_pull_keeps_the_lock_until_its_git_command_ends() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.git("one", &["fetch", "-q"]);
    waiting_script(&m, MOVES_BRANCH, IS_BRANCH);
    killed_and_repeated(&m, "erased.md").is(0);
    assert_eq!(m.head("one"), m.remote());
    assert_eq!(m.read("one", "hot.md"), m.core("Two."));
    assert_eq!(m.status("one"), "");
}

#[test]
fn a_killed_undo_keeps_the_lock_until_its_git_command_ends() {
    let (m, _, target) = stopped();
    m.git("one", &["read-tree", &target]);
    m.write("one", "hot.md", &m.core("Two."));
    waiting_script(&m, "slow", "true");
    m.write("one", ".git/info/attributes", "hot.md filter=slow\n");
    let slow = m.path("slow");
    m.git(
        "one",
        &["config", "filter.slow.smudge", slow.to_str().unwrap()],
    );
    killed_and_repeated(&m, "erased.md").is(0);
    assert_eq!(m.head("one"), target);
    assert_eq!(m.read("one", "hot.md"), m.core("Two."));
    assert_eq!(m.status("one"), "");
}

#[test]
fn a_killed_save_keeps_the_lock_until_its_git_command_ends() {
    // While git commits.
    let m = Machines::with(&[]);
    m.write("one", "hot.md", &m.core("One."));
    waiting_script(&m, MOVES_BRANCH, IS_BRANCH);
    let run = killed_and_repeated(&m, "hot.md").is(0);
    assert_eq!(run.err, "kuma save: nothing to do, and pushed\n");
    assert_eq!(m.head("one"), m.remote());

    // While git stages.
    let m = Machines::with(&[]);
    m.write("one", "hot.md", &m.core("One."));
    waiting_script(&m, "slow", "[ -e .git/kuma-index.lock ]");
    m.write("one", ".git/info/attributes", "hot.md filter=slow\n");
    let slow = m.path("slow");
    m.git(
        "one",
        &["config", "filter.slow.clean", slow.to_str().unwrap()],
    );
    killed_and_repeated(&m, "hot.md")
        .is(0)
        .says(", and pushed\n");
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_save_names_the_lock_that_a_killed_git_command_left() {
    let m = Machines::with(&[]);
    m.write("one", "hot.md", &m.core("One."));
    for name in ["index.lock", "HEAD.lock", "ORIG_HEAD.lock"] {
        let lock = m.path("one/.git").join(name);
        fs::write(&lock, "").unwrap();
        let run = m.kuma("one", &["save", "hot.md"]).is(2);
        assert_eq!(
            run.err,
            format!(
                "kuma save: another git command is running in the store; when none is, delete {}\n",
                lock.display()
            )
        );
        fs::remove_file(lock).unwrap();
    }
    m.kuma("one", &["save", "hot.md"]).is(0);
}

#[test]
fn a_raw_file_keeps_its_bytes_whatever_attributes_every_repository_has() {
    let m = Machines::with(&[]);
    let attributes =
        "*.docx filter=up\n*.log ident eol=crlf\n*.yaml working-tree-encoding=UTF-16LE\n";
    m.write(".", "attributes", attributes);
    let config = format!(
        "[core]\n\tautocrlf = true\n\tattributesFile = {}\n[filter \"up\"]\n\tclean = tr a-z A-Z\n\tsmudge = tr A-Z a-z\n",
        m.path("attributes").display()
    );
    let files = [
        ("a.docx", "Mixed Case\n"),
        ("b.log", "one $Id$\ntwo\r\n"),
        ("c.yaml", "a: 1\n"),
    ];
    // Each of the two machines has the settings once.
    for saves in [true, false] {
        fs::write(
            m.path("gitconfig"),
            if saves { config.as_str() } else { "" },
        )
        .unwrap();
        for (name, text) in files {
            let text = format!("{saves} {text}");
            m.write(".", name, &text);
            let file = m.path(name);
            let title = format!("{saves} {name}");
            let new = [
                "new",
                "source",
                "--title",
                &title,
                "--description",
                "S.",
                "--origin",
                "owner",
                "--file",
            ];
            let made = m
                .kuma("one", &[&new[..], &[file.to_str().unwrap()]].concat())
                .is(0)
                .out;
            let paths: Vec<&str> = made.lines().take(2).collect();
            m.kuma("one", &["save", paths[0], paths[1]]).is(0);
        }
        fs::write(
            m.path("gitconfig"),
            if saves { "" } else { config.as_str() },
        )
        .unwrap();
        m.kuma("two", &["save", "erased.md"]).is(0);
        m.git("two", &["pull", "-q"]);
        m.kuma("two", &["check"]).is(0);
        for (name, text) in files {
            let extension = name.rsplit('.').next().unwrap();
            let raw = format!(
                "sources/2030-01-10-{saves}-{}.{extension}",
                name.replace('.', "-")
            );
            assert_eq!(m.read("two", &raw), format!("{saves} {text}"), "{raw}");
        }
    }
}

#[test]
fn a_monitor_that_lives_on_does_not_keep_the_lock() {
    let m = Machines::with(&[]);
    let monitor = "#!/bin/sh\nexec 3<&0\nsleep 5 <&3 >/dev/null 2>&1 &\n";
    m.write(".", "monitor", monitor);
    fs::set_permissions(m.path("monitor"), fs::Permissions::from_mode(0o755)).unwrap();
    let monitor = m.path("monitor");
    m.git(
        "one",
        &["config", "core.fsmonitor", monitor.to_str().unwrap()],
    );
    m.save("one", &[("hot.md", &m.core("One."))], &[]).is(0);
    let lock = fs::File::open(m.path("one/.git/kuma-save.lock")).unwrap();
    lock.try_lock().unwrap();
}

const ANN: &str = "people/ann-poe.md";

/// A first machine whose move to the second one stopped: that one changed Jane's page, deleted
/// Ann's and added John's. All three are missing here.
fn stopped_and_missing() -> Machines {
    let jane = page("Jane Doe", &[], &[]);
    let m = Machines::with(&[(JANE, &jane), (ANN, &page("Ann Poe", &[], &[]))]);
    let called = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    let john = page("John Roe", &[], &[]);
    m.save("two", &[(JANE, &called), (ANN, ""), (JOHN, &john)], &[])
        .is(0);
    m.git("one", &["fetch", "-q"]);
    let note = format!("{}\n{}\n", m.head("one"), m.remote());
    m.write("one", ".git/kuma-move", &note);
    fs::remove_file(m.path("one").join(JANE)).unwrap();
    fs::remove_file(m.path("one").join(ANN)).unwrap();
    m
}

#[test]
fn a_save_of_a_file_that_was_missing_after_a_stopped_move_stops() {
    for file in [JANE, ANN, JOHN] {
        let m = stopped_and_missing();
        let (head, remote) = (m.head("one"), m.remote());
        m.write("one", "erased.md", &m.erased("one"));
        let next = if file == JOHN {
            "the next pull brings it"
        } else {
            "it is back at the last commit"
        };
        m.kuma("one", &["save", file, "erased.md"]).is(1).says(&format!(
            "kuma save: {file} was missing after a pull that stopped halfway, and kuma cannot tell who deleted it, so nothing was committed; {next}; "
        ));
        assert_eq!((m.head("one"), m.remote()), (head, remote));
        assert_eq!(m.status("one"), "M erased.md");
        assert_eq!(m.path("one").join(file).exists(), file != JOHN);

        if file == JANE {
            // Named again, the deletion is saved, and it meets the change of the other machine.
            let run = m.save("one", &[(JANE, "")], &[]).is(0).says("saved 1 file");
            assert!(!run.err.contains("missing"), "{}", run.err);
            assert!(m.read("one", JANE).contains("Called."));
            assert_eq!(m.head("one"), m.remote());
            assert_eq!(m.unsettled("one"), [JANE]);
        }
    }
}

#[test]
fn a_file_that_was_missing_after_a_stopped_move_is_named_once() {
    let missing =
        "these files were missing: people/ann-poe.md, people/jane-doe.md, people/john-roe.md; ";
    let m = stopped_and_missing();
    m.write("one", "erased.md", &m.erased("one"));
    m.kuma("one", &["save", "erased.md"]).is(0).says(missing);
    assert_eq!(
        [JANE, ANN, JOHN].map(|file| m.path("one").join(file).exists()),
        [true, false, true]
    );
    let run = m.kuma("one", &["save", "erased.md"]).is(0);
    assert!(!run.err.contains("missing"), "{}", run.err);

    // An undo that puts one file back and then fails still knows it the next time.
    let m = stopped_and_missing();
    let lock = m.path("one/.git/index.lock");
    m.write("one", "people/jane-doe.md/kept.txt", "Kept.\n");
    m.kuma("one", &["save", "erased.md"]).is(2);
    fs::remove_dir_all(m.path("one").join(JANE)).unwrap();
    m.git("one", &["checkout", "-q", "--", ANN]);
    assert!(!lock.exists());
    m.kuma("one", &["save", ANN]).is(1).says(ANN);
}

#[test]
fn a_missing_file_that_changed_since_the_undo_is_saved() {
    // The command that undid the move was killed before it named the file.
    let jane = page("Jane Doe", &[], &[]);
    let called = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    for (text, code) in [(&*jane, 1), (&called, 0), ("", 0)] {
        let m = Machines::with(&[(JANE, &jane), (ANN, &page("Ann Poe", &[], &[]))]);
        m.write("one", ".git/kuma/missing", &format!("{JANE}\0"));
        m.save("one", &[(JANE, text)], &[])
            .is(code)
            .says("these files were missing: people/jane-doe.md; ");
        assert_eq!(m.status("one"), "");
        assert_eq!(m.head("one"), m.remote());
        let saved = m.try_git("remote.git", &["show", &format!("main:{JANE}")]);
        assert_eq!(String::from_utf8(saved.stdout).unwrap(), text);
    }
}

#[test]
fn an_undo_that_cannot_finish_copies_a_file_once() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    let called = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    m.save("two", &[("hot.md", &m.core("Two.")), (JANE, &called)], &[])
        .is(0);
    m.git("one", &["fetch", "-q"]);
    let note = format!("{}\n{}\n", m.head("one"), m.remote());
    m.write("one", ".git/kuma-move", &note);
    m.write("one", "hot.md", "---\ntitle: Co");
    // Half a copy counts as another text.
    m.write("one", ".git/kuma/aside/hot.md", "---\ntit");
    // The folder keeps the undo from its end.
    fs::remove_file(m.path("one").join(JANE)).unwrap();
    m.write("one", "people/jane-doe.md/kept.txt", "Kept.\n");
    for _ in 0..3 {
        m.kuma("one", &["save", "erased.md"]).is(2);
        let mut copies: Vec<(String, String)> = fs::read_dir(m.path("one/.git/kuma/aside"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| {
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                (name, fs::read_to_string(path).unwrap())
            })
            .collect();
        copies.sort();
        let expected = [("hot-2.md", "---\ntitle: Co"), ("hot.md", "---\ntit")];
        assert_eq!(copies, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
    }
}

#[test]
fn a_merge_that_is_not_kumas_is_no_finished_move() {
    // It keeps nothing of the other machine.
    let (m, _, target) = stopped();
    m.git("one", &["merge", "-q", "-s", "ours", "-m", "Ours", &target]);
    let head = m.head("one");
    m.kuma("one", &["save", "erased.md"])
        .is(2)
        .says("kuma-move names: a merge that is not kuma's joined ");
    assert_eq!((m.head("one"), m.remote()), (head, target));
    assert!(m.path("one/.git/kuma-move").exists());

    // A commit on top of a finished move is an ordinary one.
    let (m, _, target) = stopped();
    m.git("one", &["merge", "-q", "--ff-only", &target]);
    m.commit("one", &[("hot.md", &m.core("By hand."))], "By hand");
    m.kuma("one", &["save", "erased.md"]).is(0);
    assert_eq!(m.head("one"), m.remote());
    assert_eq!(m.read("one", "hot.md"), m.core("By hand."));
    assert!(!m.path("one/.git/kuma-move").exists());
}

#[test]
fn a_file_with_unknown_text_is_set_aside_until_it_is_removed() {
    let (m, this, _) = stopped();
    m.write("one", "hot.md", &m.core("Edited after the crash."));
    m.write("one", JOHN, "---\ntype: per");
    // An older copy keeps its name.
    m.write("one", ".git/kuma/aside/hot.md", "Older.\n");
    let hot = m.path("one/.git/kuma/aside/hot-2.md");
    let john = m.path("one/.git/kuma/aside").join(JOHN);
    m.kuma("one", &["save", "hot.md"])
        .is(1)
        .says("kuma save: hot.md is back at the last commit")
        .says(&format!("left {};", hot.display()))
        .says(&format!("left {};", john.display()));
    assert_eq!(
        fs::read_to_string(&hot).unwrap(),
        m.core("Edited after the crash.")
    );
    assert_eq!(fs::read_to_string(&john).unwrap(), "---\ntype: per");
    assert_eq!(m.read("one", ".git/kuma/aside/hot.md"), "Older.\n");
    assert_eq!(m.head("one"), this);
    assert_eq!(m.status("one"), "");
    assert!(!m.path("one").join(JOHN).exists());

    let named = |run: Run| run.err.matches("/kuma/aside/").count();
    assert_eq!(named(m.kuma("one", &["save", "erased.md"]).is(0)), 3);
    fs::remove_dir_all(m.path("one/.git/kuma/aside")).unwrap();
    assert_eq!(named(m.kuma("one", &["save", "erased.md"]).is(0)), 0);
}

#[test]
fn an_undo_follows_no_symlink_and_deletes_no_folder() {
    let (m, _, _) = stopped();
    m.write(".", "outside.md", "Outside.\n");
    fs::create_dir_all(m.path("one/people")).unwrap();
    std::os::unix::fs::symlink(m.path("outside.md"), m.path("one").join(JOHN)).unwrap();
    m.kuma("one", &["save", JOHN]).is(1);
    assert_eq!(
        fs::read_link(m.path("one/.git/kuma/aside").join(JOHN)).unwrap(),
        m.path("outside.md")
    );
    assert_eq!(m.read(".", "outside.md"), "Outside.\n");

    let (m, _, _) = stopped();
    fs::remove_file(m.path("one/hot.md")).unwrap();
    m.write("one", "hot.md/kept.txt", "Kept.\n");
    m.kuma("one", &["save", "erased.md"])
        .is(2)
        .says("hot.md is a folder where the last commit holds a file");
    assert_eq!(m.read("one", "hot.md/kept.txt"), "Kept.\n");
    assert!(m.path("one/.git/kuma-move").exists());
}

#[test]
fn an_undo_leaves_the_other_files_and_a_finished_move_alone() {
    // The edit is in a file that the move does not touch.
    let (m, _, target) = stopped();
    m.write("one", "erased.md", &m.erased("one"));
    m.kuma("one", &["save", "hot.md"]).is(0);
    assert_eq!(m.status("one"), "M erased.md");
    assert_eq!(m.head("one"), target);

    // The move reached its end, and the edit came later.
    let (m, _, target) = stopped();
    m.git("one", &["merge", "-q", "--ff-only", &target]);
    m.write("one", "hot.md", &m.core("Edited later."));
    m.kuma("one", &["save", "erased.md"]).is(0);
    assert_eq!(m.read("one", "hot.md"), m.core("Edited later."));
    assert!(!m.path("one/.git/kuma-move").exists());
    assert!(!m.path("one/.git/kuma/aside").exists());

    // The folder that the move created holds a page that no save took.
    let (m, _, _) = stopped();
    let john = m.git("two", &["show", &format!("HEAD:{JOHN}")]);
    m.write("one", JOHN, &format!("{john}\n"));
    m.write("one", JANE, "Not saved yet.\n");
    m.kuma("one", &["save", "hot.md"]).is(0);
    assert_eq!(m.read("one", JANE), "Not saved yet.\n");
}

#[test]
fn without_a_stopped_move_nothing_is_undone() {
    let (m, this, _) = stopped();
    fs::remove_file(m.path("one/.git/kuma-move")).unwrap();
    m.write("one", ".git/index.lock", "");
    m.kuma("one", &["save", "erased.md"])
        .is(3)
        .says("another git command is running in the store")
        .says("index.lock");
    assert!(m.path("one/.git/index.lock").exists());
    assert!(!m.path("one/.git/kuma-move").exists());
    assert_eq!(m.head("one"), this);
    assert_eq!(m.status("one"), "");
}

#[test]
fn a_note_that_names_no_commits_stops_every_command() {
    let (m, this, _) = stopped();
    for note in ["", "one line\n", "no\ncommits\n"] {
        m.write("one", ".git/kuma-move", note);
        m.save("one", &[("hot.md", &m.core("One."))], &[])
            .is(2)
            .says("kuma-move");
        assert_eq!(m.head("one"), this);
        assert_eq!(m.read("one", "hot.md"), m.core("One."));
        assert!(m.path("one/.git/kuma-move").exists());
    }
}

#[test]
fn a_move_that_git_cannot_finish_is_undone_at_once() {
    let (m, this, target) = stopped();
    fs::remove_file(m.path("one/.git/kuma-move")).unwrap();
    // Git writes the files first and the branch last.
    let lock = m.path("one/.git/refs/heads/main.lock");
    fs::write(&lock, "").unwrap();
    m.kuma("one", &["save", "erased.md"])
        .is(3)
        .says("the move failed: ")
        .says("refs/heads/main.lock");
    let unchanged = || {
        assert_eq!(m.head("one"), this);
        assert_eq!(m.status("one"), "");
        assert_eq!(m.read("one", "hot.md"), EMPTY_CORE);
        assert!(!m.path("one").join(JOHN).exists());
        assert!(!m.path("one/.git/kuma-move").exists());
        assert!(!m.path("one/.git/kuma/aside").exists());
    };
    unchanged();
    fs::remove_file(&lock).unwrap();

    // Git writes hot.md and fails on the page of John.
    let people = m.path("one/people");
    fs::create_dir_all(&people).unwrap();
    fs::set_permissions(&people, fs::Permissions::from_mode(0o555)).unwrap();
    m.kuma("one", &["save", "erased.md"])
        .is(3)
        .says("the move failed: ");
    fs::set_permissions(&people, fs::Permissions::from_mode(0o755)).unwrap();
    unchanged();

    m.kuma("one", &["save", "erased.md"]).is(0);
    assert_eq!(m.head("one"), target);
}

#[test]
fn a_line_that_names_a_source_that_the_other_machine_deleted_is_pushed_with_a_finding() {
    let bill = "sources/2030-01-02-bill.md";
    let source = "---\ntype: source\ntitle: Bill\ndescription: A bill.\nx-kuma-created: 2030-01-02\ngenerated: { by: \"agent:claude\", at: \"2030-01-10T12:00:00Z\" }\nx-kuma-origin: external\n---\n\nTen euro.\n";
    let john = page(
        "John Roe",
        &[&format!("- 2030-01-03 | Sent a bill. | [Bill](../{bill})")],
        &[],
    );
    for deletes in [false, true] {
        let m = Machines::with(&[(bill, source)]);
        if deletes {
            m.save("two", &[(bill, "")], &[]).is(0);
        } else {
            m.save("two", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
                .is(0);
        }
        let last = m.save("one", &[(JOHN, &john)], &["--yes", JOHN]).is(0);
        assert_eq!(last.out.contains(" [K025] "), deletes, "{}", last.out);
        m.joined(&[]);
    }
}

#[test]
fn a_source_that_stays_after_a_join_keeps_its_raw_file() {
    let (item, raw) = (
        "sources/2030-01-10-shed-plan.md",
        "sources/2030-01-10-shed-plan.txt",
    );
    // The first machine joins, so each side deletes the source once.
    for deleter in ["two", "one"] {
        let m = Machines::with(&[]);
        m.write(".", "plan.txt", "Four walls.\n");
        let plan = m.path("plan.txt");
        let args = ["new", "source", "--title", "Shed plan", "--origin", "owner"];
        let file = ["--description", "The drawing.", "--file"];
        let args = [&args[..], &file, &[plan.to_str().unwrap()]].concat();
        m.kuma("one", &args).is(0);
        m.kuma("one", &["save", item, raw]).is(0);
        m.kuma("two", &["sync"]).is(0);
        let changed = format!("{}\nThe door is red.\n", m.read("one", item).trim_end());
        for store in ["two", "one"] {
            let files = if store == deleter {
                &[(item, ""), (raw, "")][..]
            } else {
                &[(item, changed.as_str())]
            };
            m.save(store, files, &[]).is(0);
        }
        assert!(m.read("one", item).contains("\nThe door is red.\n"));
        let kept = fs::read_to_string(m.path("one").join(raw)).ok();
        assert_eq!(kept.as_deref(), Some("Four walls.\n"), "{deleter} deleted");
        m.joined(&[item]);
        m.kuma("one", &["check"]).is(0);
    }
}

// The look for saves of other machines at the start of a session.

const NEWS: &str = "- Another machine changed ";
const UNCHECKED: &str =
    " Nothing looked for secrets and hidden characters in them, so run `kuma check`.\n";
const MISSING: &str = "- New saves of another machine can be missing here: ";

impl Machines {
    /// What the hook for the core prints in a session that starts later than every one before.
    fn start(&self, store: &str) -> String {
        self.start_part(store, "core")
    }

    fn start_part(&self, store: &str, part: &str) -> String {
        let _ = fs::remove_file(self.path(store).join(".git/kuma/last-look"));
        self.kuma(store, &["start", part]).is(0).out
    }

    fn script(&self, name: &str, text: &str) -> PathBuf {
        self.write(".", name, &format!("#!/bin/sh\n{text}\n"));
        let path = self.path(name);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Makes the remote of the first machine answer a fetch with `script`.
    fn upload_pack(&self, script: &str) {
        let path = self.script("upload-pack", script);
        let setting = "remote.origin.uploadpack";
        self.git("one", &["config", setting, path.to_str().unwrap()]);
    }

    /// A `PATH` with a git that runs `script` when `pattern` fits its arguments.
    fn git_that(&self, pattern: &str, script: &str) -> String {
        let path = std::env::var("PATH").unwrap();
        let git = std::env::split_paths(&path)
            .map(|folder| folder.join("git"))
            .find(|git| git.exists())
            .unwrap();
        let git = git.display();
        self.script(
            "tools/git",
            &format!(
                "git='{git}'\ncase \" $* \" in {pattern}) {script};; esac\nexec \"$git\" \"$@\""
            ),
        );
        format!("{}:{path}", self.path("tools").display())
    }
}

#[test]
fn a_session_starts_with_the_saves_of_another_machine() {
    let m = Machines::with(&[]);
    let john = page("John Roe", &[], &[]);
    let kind = format!("{}# Mine.\n", m.read("two", "kinds/fact.toml"));
    let files = [
        ("hot.md", m.core("Two.")),
        (JOHN, john.clone()),
        ("kinds/fact.toml", kind),
        (
            ".kuma.toml",
            format!("{}# Mine.\n", m.read("two", ".kuma.toml")),
        ),
    ];
    let files = files.each_ref().map(|(path, text)| (*path, text.as_str()));
    m.save("two", &files, &[]).is(0);
    // With this setting, a plain fetch also asks a remote that has nothing to do with the store.
    m.git("one", &["remote", "add", "gone", "../gone.git"]);
    m.git("one", &["config", "fetch.all", "true"]);
    let text = m.start("one");
    let news = "- Another machine changed 4 files. Read a page again before you rely on what this session read earlier. Tell the owner what changed in .kuma.toml, hot.md, kinds/fact.toml, because it counts in every session.\n";
    assert!(text.contains(news), "{text}");
    assert!(text.ends_with("## Core\n\nTwo.\n"), "{text}");
    assert_eq!(m.head("one"), m.remote());
    assert_eq!(m.read("one", JOHN), john);
    assert_eq!(m.status("one"), "");

    let text = m.start("one");
    assert!(!text.contains("nother machine"), "{text}");
}

#[test]
fn a_session_start_names_no_page_of_another_machine() {
    let m = Machines::with(&[]);
    m.save("two", &[(JOHN, &page("John Roe", &[], &[]))], &[])
        .is(0);
    let text = m.start("one");
    assert!(
        text.contains("- Another machine changed 1 file. "),
        "{text}"
    );
    assert!(!text.contains("john-roe"), "{text}");
    assert!(!text.contains("Tell the owner what changed"), "{text}");
}

#[test]
fn the_two_hooks_of_one_session_start_share_the_look() {
    for _ in 0..3 {
        let m = Machines::with(&[]);
        m.save("two", &[(JOHN, &page("John Roe", &[], &[]))], &[])
            .is(0);
        let fetches = m.path("fetches");
        m.upload_pack(&format!(
            "echo x >> '{}'; exec git-upload-pack \"$@\"",
            fetches.display()
        ));
        let [core, index] = ["core", "index"].map(|part| {
            let mut command = m.command(env!("CARGO_BIN_EXE_kuma"), ".");
            command.arg("--store").arg(m.path("one"));
            let command = command.args(["start", part]).stdout(Stdio::piped());
            command.spawn().unwrap()
        });
        let text = |child: std::process::Child| {
            String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
        };
        let (core, index) = (text(core), text(index));
        assert!(core.contains(NEWS), "{core}");
        assert!(index.contains(JOHN), "{index}");
        assert_eq!(fs::read_to_string(fetches).unwrap(), "x\n");
    }
}

#[test]
fn a_session_start_joins_nothing() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    let remote = m.remote();
    m.commit(
        "one",
        &[(JANE, &page("Jane Doe", &[], &[]))],
        "Save people/jane-doe.md",
    );
    let text = m.start("one");
    let line = format!(
        "{MISSING}this machine has commits that the remote lacks; run `kuma sync`, which joins both sides.\n"
    );
    assert!(text.contains(&line), "{text}");
    m.only_saved(&remote);

    m.save("one", &[(JOHN, &page("John Roe", &[], &[]))], &[])
        .is(0);
    assert_eq!(m.read("one", "hot.md"), m.core("Two."));
}

#[test]
fn a_session_start_leaves_a_push_to_the_next_save() {
    let m = Machines::with(&[]);
    let remote = m.remote();
    m.commit("one", &[("hot.md", &m.core("One."))], "Save hot.md");
    let text = m.start("one");
    assert!(
        text.contains("- 1 save is not pushed. Run `kuma sync`"),
        "{text}"
    );
    assert!(!text.contains("nother machine"), "{text}");
    m.only_saved(&remote);
}

#[test]
fn a_session_start_keeps_an_edit_that_no_save_took() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    let before = m.head("one");
    m.write("one", "hot.md", &m.core("Mine."));
    let text = m.start("one");
    let line = format!(
        "{MISSING}edits that no save took are in files that the remote changed; save them when they are yours, or else ask the owner, because this machine and the remote stay apart until then; the edits are in hot.md.\n"
    );
    assert!(text.contains(&line), "{text}");
    assert_eq!(m.head("one"), before);
    assert_eq!(m.read("one", "hot.md"), m.core("Mine."));

    // A save brings the file and says so, and a start does not tell it again.
    m.start_part("one", "index");
    m.git("one", &["checkout", "-q", "hot.md"]);
    m.kuma("one", &["save", "hot.md"]).is(0).says("and pulled");
    let text = m.start("one");
    assert!(!text.contains(NEWS), "{text}");
}

#[test]
fn a_session_starts_without_the_remote() {
    let m = Machines::with(&[("hot.md", &format!("{EMPTY_CORE}\nShared.\n"))]);
    fs::rename(m.path("remote.git"), m.path("away.git")).unwrap();
    let text = m.start("one");
    assert!(
        text.contains(&format!("{MISSING}the fetch failed: fatal: ")),
        "{text}"
    );
    assert!(text.ends_with("## Core\n\nShared.\n"), "{text}");
}

#[test]
fn a_session_start_waits_three_seconds_for_the_remote() {
    let m = Machines::with(&[]);
    // It holds the outputs of git open for longer than the hook may take.
    let id = m.path("id");
    let script = format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n", id.display());
    m.write(".", "slow-ssh", &script);
    fs::set_permissions(m.path("slow-ssh"), fs::Permissions::from_mode(0o755)).unwrap();
    let slow = m.path("slow-ssh");
    m.git(
        "one",
        &["config", "core.sshCommand", slow.to_str().unwrap()],
    );
    m.git("one", &["remote", "set-url", "origin", "host:store.git"]);
    let begin = std::time::Instant::now();
    let text = m.start("one");
    let line = format!(
        "{MISSING}the fetch took too long; run `kuma sync`, which fetches without a limit.\n"
    );
    assert!(text.contains(&line), "{text}");
    assert!(
        (3..7).contains(&begin.elapsed().as_secs()),
        "{:?}",
        begin.elapsed()
    );
    let mut alive = m.command("kill", ".");
    alive.args(["-0", m.read(".", "id").trim()]);
    let ended = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        !alive.output().unwrap().status.success()
    });
    assert!(ended, "the ssh of the fetch lives on");

    m.git("one", &["remote", "set-url", "origin", "../remote.git"]);
    m.save("one", &[("hot.md", &m.core("One."))], &[]).is(0);
}

#[test]
fn a_session_starts_while_another_command_holds_the_store() {
    let m = Machines::with(&[("hot.md", &format!("{EMPTY_CORE}\nShared.\n"))]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    let lock = fs::File::create(m.path("one/.git/kuma-save.lock")).unwrap();
    lock.lock().unwrap();
    let text = m.start("one");
    let line = format!("{MISSING}another kuma command is at work in the store.\n");
    assert!(text.contains(&line), "{text}");
    assert!(text.ends_with("## Core\n\nShared.\n"), "{text}");
}

#[test]
fn a_secret_that_a_session_start_pulls_is_reported_and_not_shown() {
    let m = Machines::with(&[]);
    let text = page("Jane Doe", &[], &[]).replace("A carpenter.", &fake_token());
    m.commit("two", &[(JANE, &text)], "By hand");
    m.git("two", &["push", "-q"]);
    let text = m.start("one");
    let line =
        " A secret or hidden characters came with them. Run `kuma check` and tell the owner.\n";
    assert!(text.contains(line), "{text}");
    assert!(!text.contains(&fake_token()), "{text}");
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_session_tells_what_an_earlier_start_brought_and_could_not_tell() {
    let m = Machines::with(&[]);
    let text = page("Jane Doe", &[], &[]).replace("A carpenter.", &fake_token());
    m.commit("two", &[(JANE, &text)], "By hand");
    m.git("two", &["push", "-q"]);
    // The hook for the index prints no news, and the one for the core was stopped.
    m.kuma("one", &["start", "index"]).is(0);
    assert_eq!(m.head("one"), m.remote());
    let text = m.start("one");
    assert!(
        text.contains("- Another machine changed 1 file. "),
        "{text}"
    );
    assert!(
        text.contains(" A secret or hidden characters came "),
        "{text}"
    );
    assert!(!m.start("one").contains(NEWS));
}

#[test]
fn a_session_start_stays_before_a_store_format_that_it_cannot_read() {
    let m = Machines::with(&[]);
    let newer = m
        .read("two", ".kuma.toml")
        .replace("store_format = 2", "store_format = 3");
    m.commit("two", &[(".kuma.toml", &newer)], "By hand");
    m.git("two", &["push", "-q"]);
    let before = m.head("one");
    let text = m.start("one");
    let line = format!(
        "{MISSING}`store_format` in .kuma.toml differs between this machine and the remote, which needs a newer kuma here.\n"
    );
    assert!(text.contains(&line), "{text}");
    assert_eq!(m.head("one"), before);
}

#[test]
fn a_session_start_names_what_stops_a_join_before_it_names_the_join() {
    let edited = (
        "hot.md",
        "edits that no save took are in files that the remote changed",
    );
    let newer = (".kuma.toml", "`store_format` in .kuma.toml differs");
    for (file, reason) in [edited, newer] {
        let m = Machines::with(&[]);
        let text = m
            .read("two", file)
            .replace("store_format = 2", "store_format = 3");
        m.commit("two", &[(file, &(text + "\n# Two\n"))], "By hand");
        m.git("two", &["push", "-q"]);
        m.commit("one", &[(JANE, &page("Jane Doe", &[], &[]))], "Save Jane");
        m.write("one", "hot.md", &m.core("Mine."));
        let text = m.start("one");
        assert!(text.contains(&format!("{MISSING}{reason}")), "{text}");
        assert!(!text.contains("joins both sides"), "{text}");
        assert_eq!(m.read("one", "hot.md"), m.core("Mine."));
    }
}

#[test]
fn a_session_start_keeps_the_advice_when_many_files_are_in_the_way() {
    let pages: Vec<String> = (1..=8)
        .map(|number| format!("people/the-warranty-of-the-heat-pump-{number}.md"))
        .collect();
    let text = |entry: &str| page("Warranty", &[], &[entry]);
    let with = |entry: &str| -> Vec<(String, String)> {
        let pages = pages.iter();
        pages.map(|path| (path.clone(), text(entry))).collect()
    };
    let named = |files: &[(String, String)], machine: &str, m: &Machines| {
        for (path, text) in files {
            m.write(machine, path, text);
        }
    };
    let m = Machines::with(&[]);
    let theirs = with("- 2030-01-09 | Ends in May. | owner");
    let changed: Vec<(&str, &str)> = theirs.iter().map(|(a, b)| (&**a, &**b)).collect();
    m.save("two", &changed, &[]).is(0);
    named(&with("- 2030-01-09 | Ends in June. | owner"), "one", &m);
    let text = m.start("one");
    assert!(text.contains("or else ask the owner, because"), "{text}");
}

#[test]
fn a_page_that_one_side_forgot_is_named_as_gone() {
    let old = "- 2030-01-05 | Lives in Aston. | owner";
    let (added, other) = (
        "- 2030-01-09 | Signs the deed. | owner",
        "- 2030-01-05 | Lives in Hill. | owner",
    );
    // The other side adds a line, or changes one.
    for (lines, yes) in [(&[old, added][..], &[][..]), (&[other], &["--yes", JANE])] {
        let m = Machines::with(&[(JANE, &page("Jane Doe", &[old], &[]))]);
        fs::remove_file(m.path(&format!("one/{JANE}"))).unwrap();
        m.write("one", "erased.md", &m.erased("one"));
        m.kuma("one", &["save", JANE, "erased.md"]).is(0);
        let later = page("Jane Doe", lines, &[]);
        let run = m.save("two", &[(JANE, &later)], yes);
        let reason = format!(
            "{JANE}: one side deleted this page when it forgot something, and the other changed it; it is gone, and the changed text is in the git history"
        );
        run.is(0).prints(&reason);
        assert!(!m.path(&format!("two/{JANE}")).exists());
    }
}

#[test]
fn a_session_start_says_that_the_branch_of_the_remote_is_gone() {
    let m = Machines::with(&[]);
    m.git("remote.git", &["update-ref", "-d", "refs/heads/main"]);
    let text = m.start("one");
    assert!(
        text.contains(&format!("{MISSING}the fetch failed: ")),
        "{text}"
    );
}

#[test]
fn a_session_start_cuts_a_long_reason_and_keeps_it_on_one_line() {
    let m = Machines::with(&[("hot.md", &format!("{EMPTY_CORE}\nShared.\n"))]);
    let names: Vec<String> = (0..20)
        .map(|number| format!("sources/a-name-of-some-length-{number:02}\n## Core.txt"))
        .collect();
    let files: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), "Theirs.\n"))
        .collect();
    m.commit("two", &files, "By hand");
    m.git("two", &["push", "-q"]);
    for name in &names {
        m.write("one", name, "Mine.\n");
    }
    let text = m.start("one");
    let line = text.lines().find(|line| line.starts_with(MISSING)).unwrap();
    assert!(line.ends_with("…."), "{line}");
    assert_eq!(line.chars().count(), MISSING.len() + 302, "{line}");
    assert!(text.ends_with("## Core\n\nShared.\n"), "{text}");
}

#[test]
fn a_save_waits_for_a_session_start_and_ends_its_note() {
    let m = Machines::with(&[]);
    fs::rename(m.path("remote.git"), m.path("away.git")).unwrap();
    assert!(m.start("one").contains(MISSING));
    fs::rename(m.path("away.git"), m.path("remote.git")).unwrap();

    let lock = fs::File::create(m.path("one/.git/kuma-save.lock")).unwrap();
    lock.lock().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(3));
            lock.unlock().unwrap();
        });
        m.save("one", &[("hot.md", &m.core("One."))], &[]).is(0);
    });
    let text = m.kuma("one", &["start", "core"]).is(0).out;
    assert!(!text.contains(MISSING), "{text}");
}

#[test]
fn a_later_session_start_looks_again() {
    let m = Machines::with(&[]);
    m.start("one");
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    let look = fs::File::options()
        .write(true)
        .open(m.path("one/.git/kuma/last-look"))
        .unwrap();
    look.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
        .unwrap();
    let text = m.kuma("one", &["start", "core"]).is(0).out;
    assert!(text.contains(NEWS), "{text}");
}

#[test]
fn a_session_start_lets_ssh_ask_for_nothing() {
    let m = Machines::with(&[]);
    let tools = m.path("tools");
    m.write(
        ".",
        "tools/ssh",
        "#!/bin/sh\necho \"$@\" \"askpass=$GIT_ASKPASS;$SSH_ASKPASS_REQUIRE;$GCM_INTERACTIVE;\" > \"$HOME/ssh-args\"\n",
    );
    fs::set_permissions(tools.join("ssh"), fs::Permissions::from_mode(0o755)).unwrap();
    m.git("one", &["remote", "set-url", "origin", "host:store.git"]);
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", tools.display());
    let vars = [("PATH", path.as_str()), ("GIT_ASKPASS", "ask")];
    m.kuma_with("one", &vars, &["start", "core"]).is(0);
    let args = m.read(".", "ssh-args");
    assert!(args.contains("-o BatchMode=yes"), "{args}");
    assert!(args.contains(" askpass=;never;never;"), "{args}");
}

#[test]
fn a_save_leaves_a_silent_connection_and_keeps_the_login_of_the_owner() {
    let m = Machines::with(&[]);
    m.write(
        ".",
        "tools/ssh",
        "#!/bin/sh\necho \"$@\" \"askpass=$GIT_ASKPASS; http=$GIT_HTTP_LOW_SPEED_LIMIT/$GIT_HTTP_LOW_SPEED_TIME;\" > \"$HOME/ssh-args\"\n",
    );
    let ssh = m.path("tools/ssh");
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", m.path("tools").display());
    let vars = [("PATH", path.as_str()), ("GIT_ASKPASS", "ask")];
    // First only the push goes through ssh, and then the fetch too.
    for (option, service) in [("--push", "receive-pack"), ("--all", "upload-pack")] {
        let mut args = vec!["remote", "set-url"];
        args.extend((option == "--push").then_some(option));
        args.extend(["origin", "host:store.git"]);
        m.git("one", &args);
        m.write("one", "hot.md", &m.core(service));
        m.kuma_with("one", &vars, &["save", "hot.md"]).is(3);
        let args = m.read(".", "ssh-args");
        for part in [
            service,
            "-o ConnectTimeout=30",
            "-o ServerAliveInterval=15",
            "-o ServerAliveCountMax=4 ",
            " askpass=ask;",
            " http=1/60;",
        ] {
            assert!(args.contains(part), "{service}: no {part:?} in {args}");
        }
        assert!(!args.contains("BatchMode"), "{service}: {args}");
    }
}

#[test]
fn a_save_waits_longer_for_a_slow_remote_than_a_session_start() {
    let m = Machines::with(&[]);
    m.write(
        ".",
        "slow",
        "#!/bin/sh\nsleep 4\nexec git-upload-pack \"$@\"\n",
    );
    fs::set_permissions(m.path("slow"), fs::Permissions::from_mode(0o755)).unwrap();
    let slow = m.path("slow");
    let setting = ["config", "remote.origin.uploadpack", slow.to_str().unwrap()];
    m.git("one", &setting);
    m.save("one", &[("hot.md", &m.core("One."))], &[]).is(0);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_session_start_says_when_the_check_did_not_run() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    let tools = m.path("tools");
    m.write(".", "tools/betterleaks", "#!/bin/sh\nexit 3\n");
    fs::set_permissions(tools.join("betterleaks"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", tools.display());
    let run = m.kuma_with("one", &[("PATH", &path)], &["start", "core"]);
    let text = run.is(0).out;
    let line = " But the check did not run on the pulled files: ";
    assert!(text.contains(line), "{text}");
}

#[test]
fn a_session_starts_when_the_look_cannot_run() {
    let m = Machines::with(&[("hot.md", &format!("{EMPTY_CORE}\nShared.\n"))]);
    let lock = m.path("one/.git/kuma-save.lock");
    let _ = fs::remove_file(&lock);
    fs::create_dir(&lock).unwrap();
    let text = m.start("one");
    assert!(text.contains(MISSING), "{text}");
    assert!(text.ends_with("## Core\n\nShared.\n"), "{text}");
}

#[test]
fn a_session_start_names_what_a_stopped_pull_left() {
    let (m, _, _) = stopped();
    m.write("one", "hot.md", &m.core("Mine."));
    let text = m.start("one");
    let line = "A pull that stopped halfway left ";
    let line = text.lines().find(|text| text.contains(line)).unwrap();
    assert!(line.contains("/kuma/aside/hot.md. "), "{line}");
    assert_eq!(m.read("one", ".git/kuma/aside/hot.md"), m.core("Mine."));
}

#[test]
fn news_wait_until_a_session_start_printed_them() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    // The text cannot be built, because git fails where it lists the files of the store.
    let path = m.git_that("*' ls-tree -r -z HEAD '*", "exit 1");
    let run = m.kuma_with("one", &[("PATH", &path)], &["start", "core"]);
    let text = run.is(0).out;
    assert!(!text.contains(NEWS), "{text}");
    assert_eq!(m.head("one"), m.remote());

    let text = m.start("one");
    assert!(text.contains(NEWS), "{text}");
    assert!(!m.start("one").contains(NEWS));
}

#[test]
fn news_of_a_move_that_stopped_do_not_count() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.git("one", &["fetch", "-q"]);
    let line = format!("{} Another machine changed 1 file.", m.remote());
    m.write("one", ".git/kuma/news", &line);
    fs::rename(m.path("remote.git"), m.path("away.git")).unwrap();
    let text = m.start("one");
    assert!(!text.contains("Another machine changed"), "{text}");

    m.write("one", ".git/kuma/news", &line);
    fs::rename(m.path("away.git"), m.path("remote.git")).unwrap();
    let text = m.start("one");
    assert_eq!(text.matches("Another machine changed").count(), 1, "{text}");
}

#[test]
fn a_session_start_checks_only_what_it_can_check_in_time() {
    let words = |bytes: usize| "Some words.\n".repeat(1 + bytes / 12)[..bytes].to_owned();
    for (number, text, checked) in [
        (200, words(12), true),
        (201, words(12), false),
        (1, words(10 * 1024 * 1024), true),
        (1, words(10 * 1024 * 1024 + 1), false),
    ] {
        let m = Machines::with(&[]);
        let names: Vec<String> = (0..number)
            .map(|number| format!("sources/{number}.txt"))
            .collect();
        let files: Vec<(&str, &str)> = names
            .iter()
            .map(|name| (name.as_str(), text.as_str()))
            .collect();
        m.commit("two", &files, "By hand");
        m.git("two", &["push", "-q"]);
        let out = m.start("one");
        let case = format!("{number} files of {} bytes: {out}", text.len());
        assert!(out.contains(NEWS), "{case}");
        assert_eq!(!out.contains(UNCHECKED), checked, "{case}");
    }
}

#[test]
fn news_of_two_moves_wait_for_one_session() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.start_part("one", "index");
    let john = page("John Roe", &[], &[]);
    m.save("two", &[("hot.md", &m.core("Three.")), (JOHN, &john)], &[])
        .is(0);
    m.start_part("one", "index");
    let text = m.start("one");
    assert!(text.contains("Another machine changed 1 file. "), "{text}");
    assert!(text.contains("Another machine changed 2 files. "), "{text}");
}

#[test]
fn a_start_that_is_stopped_after_the_move_leaves_its_news() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    let path = m.git_that(
        "*' merge --quiet --ff-only '*",
        "\"$git\" \"$@\"; kill -9 $PPID; exit 1",
    );
    let mut stopped = m.command(env!("CARGO_BIN_EXE_kuma"), ".");
    stopped.env("PATH", path).arg("--store").arg(m.path("one"));
    let status = stopped.args(["start", "core"]).output().unwrap().status;
    assert_eq!(status.code(), None, "it was not stopped");
    assert_eq!(m.head("one"), m.remote());

    let text = m.start("one");
    assert!(text.contains(NEWS), "{text}");
    assert!(text.contains(UNCHECKED), "{text}");
}

#[test]
fn a_long_message_of_the_check_does_not_push_out_the_core() {
    let m = Machines::with(&[]);
    let hashes = format!("\"{}\", ", "a".repeat(64)).repeat(150);
    let store = m.read("two", ".kuma.toml");
    let store = store.replace("allowed = []", &format!("allowed = [{hashes}\"bad\"]"));
    let core = m.core("Two.");
    m.commit(
        "two",
        &[(".kuma.toml", &store), ("hot.md", &core)],
        "By hand",
    );
    m.git("two", &["push", "-q"]);
    let text = m.start("one");
    let line = text.lines().find(|line| line.starts_with(NEWS)).unwrap();
    assert!(line.contains(" But the check did not run "), "{line}");
    assert!(line.ends_with("…."), "{line}");
    assert!(text.ends_with("## Core\n\nTwo.\n"), "{text}");
}

#[test]
fn a_reason_holds_no_character_that_nobody_sees() {
    let m = Machines::with(&[]);
    // A zero-width space, an override of the text order and an escape.
    m.upload_pack(r"printf 'no\342\200\213 \342\200\256entry\033\n' >&2; exit 1");
    let text = m.start("one");
    assert!(text.contains("the fetch failed: no entry"), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
}

#[test]
fn news_stay_when_git_fails_after_the_move() {
    for (what, pattern, script) in [
        (
            "the first look at the branch after the merge fails",
            "*' merge --quiet --ff-only '*|*' rev-parse '*' HEAD'*",
            "case \" $* \" in *' merge '*) \"$git\" \"$@\"; touch \"$HOME/moved\"; exit 0;; esac; if [ -e \"$HOME/moved\" ]; then rm \"$HOME/moved\"; exit 1; fi",
        ),
        (
            "somebody commits after the merge",
            "*' merge --quiet --ff-only '*",
            "\"$git\" \"$@\"; exec \"$git\" -C \"$HOME/one\" commit -q --allow-empty --no-verify -m Mine",
        ),
        (
            "git cannot tell whether the branch holds the commit",
            "*' merge-base --is-ancestor '*",
            "exit 128",
        ),
    ] {
        let m = Machines::with(&[]);
        m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
        let path = m.git_that(pattern, script);
        let run = m.kuma_with("one", &[("PATH", &path)], &["start", "core"]);
        let text = run.is(0).out;
        assert_eq!(m.read("one", "hot.md"), m.core("Two."), "{what}");
        assert!(
            text.contains("Another machine changed 1 file. "),
            "{what}: {text}"
        );
    }
}

// The joining of one page, line by line.

const JOINED: &str =
    "people/jane-doe.md: both sides changed this page, and it holds both changes; ";

/// The dated lines of a page, in order.
fn lines_of(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.starts_with("- 20"))
        .collect()
}

#[test]
fn two_machines_add_lines_to_one_page() {
    let called = "- 2030-01-05 | Called. | owner";
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[called]))]);
    let two = "- 2030-01-07 | Wrote. | owner";
    m.save(
        "two",
        &[(JANE, &page("Jane Doe", &[], &[two, called]))],
        &[],
    )
    .is(0);
    let one = "- 2030-01-08 | Met. | owner";
    m.save(
        "one",
        &[(JANE, &page("Jane Doe", &[], &[one, called]))],
        &[],
    )
    .is(0)
    .prints(JOINED)
    .says(", and pushed\n");
    let text = page("Jane Doe", &[], &[one, two, called]);
    assert_eq!(m.read("one", JANE), text);
    assert_eq!(m.head("one"), m.remote());
    assert_eq!(m.status("one"), "");
    m.kuma("one", &["check"]).is(0);

    // The other machine only moves there, so nothing is joined.
    let run = m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    assert!(!run.out.contains(JOINED), "{}", run.out);
    assert_eq!(m.read("two", JANE), text);
}

#[test]
fn a_line_that_both_sides_changed_stays_in_both_versions() {
    let m = Machines::with(&[(
        JANE,
        &page("Jane Doe", &["- 2030-01-05 | Called. | owner"], &[]),
    )]);
    let (once, twice) = (
        "- 2030-01-05 | Called once. | owner",
        "- 2030-01-05 | Called twice. | owner",
    );
    let yes = ["--yes", JANE];
    m.save("two", &[(JANE, &page("Jane Doe", &[twice], &[]))], &yes)
        .is(0);
    m.save("one", &[(JANE, &page("Jane Doe", &[once], &[]))], &yes)
        .is(0)
        .prints("people/jane-doe.md: ")
        .prints("unsettled.md holds these lines; ");
    let lines = m.read("one", JANE);
    assert!(lines.contains(once) && lines.contains(twice), "{lines}");
    m.joined(&[JANE]);
}

#[test]
fn a_line_of_unsettled_md_waits_until_a_save_deletes_it() {
    let m = Machines::with(&[]);
    let start = |store: &str| m.kuma(store, &["start", "core"]).is(0).out;
    m.save("one", &[("hot.md", &m.core("Both."))], &[]).is(0);
    m.kuma("two", &["sync"]).is(0);
    for store in ["two", "one"] {
        let core = m.core(if store == "two" { "Two." } else { "One." });
        m.save(store, &[("hot.md", &core)], &[]).is(0);
    }
    let text = m.read("one", "hot.md");
    assert!(text.contains("One.") && text.contains("Two."), "{text}");
    m.joined(&["hot.md"]);
    m.kuma("one", &["check"]).is(0);
    m.kuma("two", &["sync"]).is(0);
    for store in ["one", "two"] {
        let text = start(store);
        assert!(text.contains("- 1 line waits in `unsettled.md`"), "{text}");
    }

    // A second join adds its line below the first one.
    let jane = |line: &str| page("Jane Doe", &[line], &[]);
    m.save(
        "two",
        &[(JANE, &jane("- 2030-01-07 | Bakes. | owner"))],
        &[],
    )
    .is(0);
    m.save(
        "one",
        &[(JANE, &jane("- 2030-01-08 | Flies. | owner"))],
        &[],
    )
    .is(0);
    m.joined(&["hot.md", JANE]);

    // What one side settled does not come back through a save of the other.
    let settled = m.erase_note("one");
    m.save(
        "one",
        &[("hot.md", &m.core("One.")), ("unsettled.md", &settled)],
        &[],
    )
    .is(0);
    m.save("two", &[(JOHN, &page("John Roe", &[], &[]))], &[])
        .is(0);
    for store in ["one", "two"] {
        m.kuma(store, &["sync"]).is(0);
        assert_eq!(m.unsettled(store).len(), 0);
        assert_eq!(m.read(store, "hot.md"), m.core("One."));
        assert!(!start(store).contains("unsettled.md"));
    }
}

#[test]
fn a_machine_that_did_not_move_after_its_push_is_joined_again() {
    let start = "- 2030-01-05 | Called. | owner";
    let [one, two, three] =
        ["08 | Met", "07 | Wrote", "09 | Flew"].map(|text| format!("- 2030-01-{text}. | owner"));
    let jane = |lines: &[&str]| page("Jane Doe", &[], lines);
    let m = Machines::with(&[(JANE, &jane(&[start]))]);
    m.save("two", &[(JANE, &jane(&[&two, start]))], &[]).is(0);
    m.save("one", &[(JANE, &jane(&[&one, start]))], &[]).is(0);
    // The commit before the join, as after a crash between the push and the move.
    m.git("one", &["reset", "--quiet", "--hard", "HEAD^1"]);
    m.save("one", &[(JANE, &jane(&[&three, &one, start]))], &[])
        .is(0);
    assert_eq!(m.read("one", JANE), jane(&[&three, &one, &two, start]));
    m.joined(&[]);
}

#[test]
fn a_joined_page_that_breaks_a_rule_keeps_every_line() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    let entries = |name: &str| -> Vec<String> {
        (0..300)
            .map(|number| format!("- 2030-01-05 | {name} {number} | owner"))
            .collect()
    };
    let text = |name: &str| {
        let entries = entries(name);
        let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
        page("Jane Doe", &[], &entries)
    };
    m.save("two", &[(JANE, &text("Two"))], &[]).is(0);
    m.save("one", &[(JANE, &text("One"))], &[])
        .is(0)
        .prints("[K012]");
    let joined = m.read("one", JANE);
    for line in entries("One").iter().chain(&entries("Two")) {
        assert!(joined.contains(line.as_str()), "{line}");
    }
    m.joined(&[]);
}

#[test]
fn each_machine_can_forget_something_at_the_same_time() {
    let shared = "---\ntitle: Erased\n---\n\n- 2030-01-08 | A shared topic. | owner\n";
    let m = Machines::with(&[("erased.md", shared)]);
    let topic = |name: &str| {
        // One machine takes the shared line away with the owner's yes.
        let text = m.read(name, "erased.md");
        let text = if name == "two" {
            text.replace("- 2030-01-08 | A shared topic. | owner\n", "")
        } else {
            text
        };
        format!(
            "{}\n\n- 2030-01-09 | A topic of {name}. | owner\n",
            text.trim_end()
        )
    };
    let yes = ["--yes", "erased.md"];
    m.save("two", &[("erased.md", &topic("two"))], &yes).is(0);
    m.save("one", &[("erased.md", &topic("one"))], &[]).is(0);
    let text = m.read("one", "erased.md");
    let mut lines = lines_of(&text);
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "- 2030-01-09 | A topic of one. | owner",
            "- 2030-01-09 | A topic of two. | owner"
        ]
    );
}

#[test]
fn three_machines_end_with_every_line_after_saves_at_the_same_moment() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    m.git(".", &["clone", "-q", "remote.git", "three"]);
    let names = ["one", "two", "three"];
    let line = |name: &str, round: usize| format!("- 2030-01-0{round} | From {name}. | owner");
    for round in 1..=3 {
        for name in names {
            let text = m.read(name, JANE);
            let line = line(name, round);
            let old = lines_of(&text);
            let mut entries = vec![line.as_str()];
            entries.extend(old);
            m.write(name, JANE, &page("Jane Doe", &[], &entries));
        }
        let saves = names.map(|name| {
            let mut command = m.command(env!("CARGO_BIN_EXE_kuma"), ".");
            command.arg("--store").arg(m.path(name));
            let command = command.args(["save", JANE]);
            command.stdout(Stdio::null()).stderr(Stdio::null());
            command.spawn().unwrap()
        });
        for mut save in saves {
            // One that lost the race keeps its commit, and the next save tries again.
            assert!(matches!(save.wait().unwrap().code(), Some(0 | 3)));
        }
        // The next save of a machine that lost joins its commit, and a start brings the result.
        for name in names {
            m.kuma(name, &["save", "hot.md"]).is(0);
        }
        for name in names {
            m.start(name);
        }
    }
    let mut expected: Vec<String> = (1..=3)
        .flat_map(|round| names.map(|name| line(name, round)))
        .collect();
    expected.sort();
    for name in names {
        assert_eq!(m.head(name), m.remote(), "{name}");
        let text = m.read(name, JANE);
        let mut lines = lines_of(&text);
        lines.sort_unstable();
        assert_eq!(lines, expected, "{name}");
    }
}

#[test]
fn a_page_that_is_no_text_keeps_the_version_of_the_remote() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    let write = |name: &str| {
        let line = format!("- 2030-01-05 | Called, says {name} \u{e9}. | owner");
        let text = page("Jane Doe", &[], &[&line]);
        // The letter in Latin-1 is one byte, which is no UTF-8.
        let split = text.find('\u{e9}').unwrap();
        let bytes = [
            &text.as_bytes()[..split],
            b"\xe9",
            &text.as_bytes()[split + 2..],
        ]
        .concat();
        fs::write(m.path(name).join(JANE), bytes).unwrap();
        m.git(name, &["commit", "-q", "--no-verify", "-am", "By hand"]);
    };
    write("two");
    m.git("two", &["push", "-q"]);
    write("one");
    let bytes = |name: &str| fs::read(m.path(name).join(JANE)).unwrap();
    assert_ne!(bytes("one"), bytes("two"));
    m.save("one", &[("hot.md", &m.core("One."))], &[]).is(0);
    assert_eq!(bytes("one"), bytes("two"));
    m.joined(&[JANE]);
}

#[test]
fn what_each_side_forgot_is_gone() {
    let line = |day: u8, words: &str| format!("- 2030-01-0{day} | {words} | owner");
    let (ill, debt) = (line(5, "Is ill."), line(3, "Has a debt."));
    let topics =
        |page: String, lines: &str| page.replace("## Topics\n", &format!("## Topics\n{lines}"));
    let empty = page("Jane Doe", &[], &[]);
    for (start, two, one, result) in [
        // Neighbors, and the last line of the file.
        (
            page("Jane Doe", &[&ill, &debt], &[]),
            page("Jane Doe", &[&debt], &[]),
            page("Jane Doe", &[&ill], &[]),
            empty.clone(),
        ),
        (
            page("Jane Doe", &[&ill], &[&debt]),
            page("Jane Doe", &[], &[&debt]),
            page("Jane Doe", &[&ill], &[]),
            empty.clone(),
        ),
        // The title and the summary.
        (
            page("Jane Oak Doe", &[], &[]).replace("description: ", "description: Is ill. "),
            page("Jane Doe", &[], &[]).replace("description: ", "description: Is ill. "),
            page("Jane Oak Doe", &[], &[]),
            empty.clone(),
        ),
        // Lines without a date.
        (
            topics(
                empty.clone(),
                "\n- Likes ash.\n- Has a cat.\n- Owes money.\n",
            ),
            topics(empty.clone(), "\n- Has a cat.\n- Owes money.\n"),
            topics(empty.clone(), "\n- Likes ash.\n- Has a cat.\n"),
            topics(empty.clone(), "\n- Has a cat.\n"),
        ),
    ] {
        let m = Machines::with(&[(JANE, &start)]);
        for (name, text) in [("two", &two), ("one", &one)] {
            let erased = m.erased(name);
            m.save(name, &[(JANE, text), ("erased.md", &erased)], &[])
                .is(0);
        }
        assert_eq!(m.read("one", JANE), result);
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn a_relation_from_one_machine_keeps_the_yes_of_the_other() {
    let fact = |status: &str, verified: &str, relations: &str| {
        format!(
            "---\ntype: fact\ntitle: Size\ndescription: The size.\nx-kuma-aliases: []\nx-kuma-created: 2026-12-20\ngenerated: {{ by: \"agent:claude\", at: \"2030-01-10T12:00:00Z\" }}\nx-kuma-origin: claude\nstatus: {status}\nverified:{verified}\nsuperseded_by:\n---\n\n## Fact\n\nThe shed is 3 by 4 meters.\n\n## Rests on\n\n{relations}"
        )
    };
    let size = "facts/size.md";
    let yes = " { by: \"human:owner\", at: \"2030-01-10T12:00:00Z\" }";
    let link = "- [John Roe](../people/john-roe.md)\n";
    let reason = "- [John Roe](../people/john-roe.md): he measured it\n";
    for (relation, unsettled) in [(link, &[][..]), (reason, &[size][..])] {
        let files = [
            (JOHN, page("John Roe", &[], &[])),
            (size, fact("draft", "", "").trim_end().to_owned() + "\n"),
        ];
        let m = Machines::with(&files.each_ref().map(|(path, text)| (*path, text.as_str())));
        m.save("two", &[(size, &fact("draft", "", relation))], &[])
            .is(0);
        let stable = fact("stable", yes, "").trim_end().to_owned() + "\n";
        m.save("one", &[(size, &stable)], &["--yes", size]).is(0);
        assert_eq!(m.read("one", size), fact("stable", yes, relation));
        m.joined(unsettled);
        m.kuma("one", &["check"]).is(0);
    }
}

#[test]
fn a_later_version_beside_another_status_can_be_repaired_after_a_join() {
    let jane = |status: &str, newer: &str| {
        page("Jane Doe", &[], &[])
            .replace("status: stable", &format!("status: {status}"))
            .replace("superseded_by:\n", &format!("superseded_by:{newer}\n"))
    };
    let john = format!(" /{JOHN}");
    // The status before, of the side that names no later version, and after the join, with the
    // option for the other side.
    for (before, other, after, back) in [
        ("draft", "stable", "draft", "--withdraw"),
        ("stable", "rejected", "rejected", "--yes"),
    ] {
        // Each way out: the later version goes, or the status follows it.
        for (status, newer) in [(after, ""), ("deprecated", &john)] {
            let what = format!("{before}, {other} to {status}");
            let m = Machines::with(&[
                (JOHN, &page("John Roe", &[], &[])),
                (JANE, &jane(before, "")),
            ]);
            m.save("two", &[(JANE, &jane(other, ""))], &["--yes", JANE])
                .is(0);
            m.save("one", &[(JANE, &jane("deprecated", &john))], &[back, JANE])
                .is(0)
                .prints("[K030]");
            assert_eq!(m.read("one", JANE), jane(after, &john), "{what}");
            assert!(m.unsettled("one").contains(&JANE.to_owned()), "{what}");
            // It stops no save of another item.
            let called = page("John Roe", &[], &["- 2030-01-10 | Called. | owner"]);
            m.save("one", &[(JOHN, &called)], &[]).is(0);
            let withdraw = ["--withdraw", JANE];
            let is_answer = after == "draft" && status == "deprecated";
            let options = if is_answer { &withdraw[..] } else { &[] };
            m.save("one", &[(JANE, &jane(status, newer))], options)
                .is(0);
            m.kuma("one", &["check"]).is(0);
        }
    }
}

// Two new files with one name.

const NOTE: &str = "sources/2030-01-10-note.md";

/// A source with a text of its own.
fn note(text: &str) -> String {
    format!(
        "---\ntype: source\ntitle: Note\ndescription: A note.\nx-kuma-created: 2030-01-10\ngenerated: {{ by: \"agent:claude\", at: \"2030-01-10T12:00:00Z\" }}\nx-kuma-origin: owner\nsuperseded_by:\n---\n\n{text}\n"
    )
}

#[test]
fn two_new_pages_with_one_name_become_one() {
    let (shed, roof) = (
        "- 2030-01-07 | Built the shed. | owner",
        "- 2030-01-08 | Fixed the roof. | owner",
    );
    let m = Machines::with(&[]);
    m.save("two", &[(JANE, &page("Jane Doe", &[], &[roof]))], &[])
        .is(0);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[shed]))], &[])
        .is(0);
    assert_eq!(m.read("one", JANE), page("Jane Doe", &[], &[roof, shed]));
    m.joined(&[JANE]);
    m.kuma("one", &["check"]).is(0);
}

#[test]
fn two_new_history_items_with_one_name_become_one() {
    let first = "history/people-jane-doe-1.md";
    let history = |line: &str| {
        format!(
            "---\ntype: history\ntitle: Jane Doe, older\ndescription: Older lines.\nx-kuma-created: 2030-01-10\ngenerated: {{ by: \"agent:claude\", at: \"2030-01-10T12:00:00Z\" }}\nx-kuma-origin: owner\nx-kuma-page: {JANE}\n---\n\nOlder lines of [Jane Doe](../{JANE}).\n\n## Entries\n\n{line}\n"
        )
    };
    let (new, old) = (
        "- 2029-01-07 | Met. | owner",
        "- 2029-01-06 | Wrote. | owner",
    );
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    m.save("two", &[(first, &history(new))], &[]).is(0);
    m.save("one", &[(first, &history(old))], &[]).is(0);
    assert_eq!(m.read("one", first), history(&format!("{new}\n{old}")));
    m.joined(&[first]);
}

#[test]
fn a_new_source_gets_the_next_name_when_the_remote_holds_another() {
    let m = Machines::with(&[]);
    let kim = page("Kim Poe", &[], &[]).replace(
        "## Topics\n",
        "## Topics\n\nWrote [it](../sources/2030-01-10-note.md).\n",
    );
    m.save(
        "two",
        &[(NOTE, &note("Two.")), ("people/kim-poe.md", &kim)],
        &[],
    )
    .is(0);
    let john = page(
        "John Roe",
        &["- 2030-01-06 | Sent `sources/2030-01-10-note.md`. | [Note](../sources/2030-01-10-note.md)"],
        &[],
    )
    .replace(
        "## Topics\n",
        "## Topics\n\nWrote [it](../sources/2030-01-10-note.md \"A note\") and [the second page][1].\n\n[1]: ../sources/2030-01-10-note.md\n\n## Rests on\n\n- [Note](/sources/2030-01-10-note.md): the size of the shed\n",
    );
    let core = m.core("Read [the note](sources/2030-01-10-note.md).");
    m.save(
        "one",
        &[(NOTE, &note("One.")), (JOHN, &john), ("hot.md", &core)],
        &["--yes", JOHN],
    )
    .is(0);
    let second = "sources/2030-01-10-note-2.md";
    assert_eq!(m.read("one", NOTE), note("Two."));
    assert_eq!(m.read("one", second), note("One."));
    assert_eq!(m.read("one", "people/kim-poe.md"), kim);
    assert_eq!(
        m.read("one", "hot.md"),
        m.core("Read [the note](sources/2030-01-10-note-2.md).")
    );
    let john = m.read("one", JOHN);
    for text in [
        "- [Note](/sources/2030-01-10-note-2.md): the size of the shed\n",
        "Wrote [it](../sources/2030-01-10-note-2.md \"A note\") and [the second page][1].",
        "[1]: ../sources/2030-01-10-note-2.md\n",
        "- 2030-01-06 | Sent `sources/2030-01-10-note.md`. | [Note](../sources/2030-01-10-note-2.md)\n",
    ] {
        assert!(john.contains(text), "no {text:?} in {john}");
    }
    m.joined(&[second]);
    m.kuma("one", &["check"]).is(0);
}

#[test]
fn a_new_name_is_one_that_no_version_of_the_store_holds() {
    let second = "sources/2030-01-10-note-2.md";
    for (is_shared, two, one) in [
        (true, None, None),
        (false, Some("Another."), None),
        // Both sides deleted the file of that name.
        (true, Some(""), Some("")),
    ] {
        let another = note("Another.");
        let shared = [(second, another.as_str())];
        let m = Machines::with(if is_shared { &shared } else { &[] });
        for (store, change, text) in [("two", two, "Two."), ("one", one, "One.")] {
            let text = note(text);
            let mut files = vec![(NOTE, text.as_str())];
            files.extend(
                change.map(|change| (second, if change.is_empty() { "" } else { &another })),
            );
            m.save(store, &files, &[]).is(0);
        }
        assert_eq!(m.read("one", "sources/2030-01-10-note-3.md"), note("One."));
        assert_eq!(m.path("one").join(second).exists(), two != Some(""));
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn any_number_of_sources_can_get_another_name() {
    let m = Machines::with(&[]);
    // Their names together are longer than Linux takes in one argument.
    let name = |number: u16| format!("sources/2030-01-10-{}{number}.md", "long-name-".repeat(20));
    for store in ["two", "one"] {
        for number in 0..300 {
            m.write(
                store,
                &name(number),
                &note(&format!("Number {number} of {store}.")),
            );
        }
        m.git(store, &["add", "sources"]);
        m.git(store, &["commit", "-q", "--no-verify", "-m", "Sources"]);
        m.kuma(store, &["sync"]).is(0);
    }
    let new = name(299).replace(".md", "-2.md");
    assert_eq!(m.read("one", &name(299)), note("Number 299 of two."));
    assert_eq!(m.read("one", &new), note("Number 299 of one."));
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn three_machines_keep_their_sources_of_one_name() {
    let m = Machines::with(&[]);
    m.git(".", &["clone", "-q", "remote.git", "three"]);
    let names = ["one", "two", "three"];
    for name in names {
        m.save(name, &[(NOTE, &note(name))], &[]).is(0);
    }
    m.kuma("one", &["sync"]).is(0);
    let files = [
        NOTE,
        "sources/2030-01-10-note-2.md",
        "sources/2030-01-10-note-3.md",
    ];
    for (name, file) in names.into_iter().zip(files) {
        assert_eq!(m.read("one", file), note(name));
    }
}

#[test]
fn a_raw_file_follows_its_item_to_the_new_name() {
    // The machines take in two files, or the same one with other notes.
    for texts in [["One.\n", "Two.\n"], ["Same.\n", "Same.\n"]] {
        let m = Machines::with(&[]);
        for (name, text) in [("two", texts[1]), ("one", texts[0])] {
            let file = m.path(&format!("{name}.txt"));
            fs::write(&file, text).unwrap();
            let summary = format!("Kept by {name}.");
            let file = file.to_str().unwrap();
            let args = ["new", "source", "--title", "Note", "--origin", "owner"];
            let args = [&args[..], &["--description", &summary, "--file", file]].concat();
            m.kuma(name, &args).is(0);
            let files = ["sources/2030-01-10-note.md", "sources/2030-01-10-note.txt"];
            m.kuma(name, &["save", files[0], files[1]]).is(0);
        }
        assert_eq!(m.head("one"), m.remote());
        assert_eq!(m.read("one", "sources/2030-01-10-note.txt"), texts[1]);
        assert_eq!(m.read("one", "sources/2030-01-10-note-2.txt"), texts[0]);
        let item = m.read("one", "sources/2030-01-10-note-2.md");
        assert!(
            item.contains("\nresource: /sources/2030-01-10-note-2.txt\n")
                && item.contains("Kept by one."),
            "{item}"
        );
        m.kuma("one", &["check"]).is(0);
    }
}

#[test]
fn a_raw_file_gets_another_name_also_when_its_item_keeps_its_own() {
    let m = Machines::with(&[]);
    let raw = "sources/2030-01-10-note.txt";
    for (name, item) in [("two", "two"), ("one", "mine")] {
        let file = m.path(&format!("{name}.txt"));
        fs::write(&file, name).unwrap();
        let args = ["new", "source", "--title", "Note", "--origin", "owner"];
        let file = ["--description", "A note.", "--file", file.to_str().unwrap()];
        m.kuma(name, &[&args[..], &file].concat()).is(0);
        let item = format!("sources/2030-01-10-{item}.md");
        let made = m.path(name).join("sources/2030-01-10-note.md");
        fs::rename(made, m.path(name).join(&item)).unwrap();
        m.kuma(name, &["save", &item, raw]).is(0);
    }
    assert_eq!(m.read("one", raw), "two");
    assert_eq!(m.read("one", "sources/2030-01-10-note-2.txt"), "one");
    let item = m.read("one", "sources/2030-01-10-mine.md");
    assert!(
        item.contains("\nresource: /sources/2030-01-10-note-2.txt\n"),
        "{item}"
    );
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_link_to_another_item_and_a_raw_text_stay() {
    let fact = "---\ntype: fact\ntitle: First\ndescription: A fact.\nx-kuma-created: 2026-12-20\ngenerated: { by: \"agent:claude\", at: \"2030-01-10T12:00:00Z\" }\nx-kuma-origin: owner\nstatus: stable\nverified: { by: \"human:owner\", at: 2026-12-20 }\nsuperseded_by:\n---\n\nFirst\n";
    let m = Machines::with(&[("facts/2030-01-10-note.md", fact)]);
    m.save("two", &[(NOTE, &note("Two."))], &[]).is(0);
    let links = "[![It](../facts/2030-01-10-note.md)][n]\n\n[n]: ../sources/2030-01-10-note.md\n";
    let john = page("John Roe", &[], &[]).replace("## Topics\n", &format!("## Topics\n\n{links}"));
    // The raw text of a source holds what somebody else wrote.
    let old = "sources/2030-01-10-old.md";
    let line = format!("- 2030-01-02 | As written there. | {NOTE}");
    let raw = |newer: &str| {
        let fields = format!("status: deprecated\nsuperseded_by: /{newer}");
        note(&line).replace("superseded_by:", &fields)
    };
    m.save(
        "one",
        &[(NOTE, &note("One.")), (JOHN, &john), (old, &raw(NOTE))],
        &[],
    )
    .is(0);
    let second = "sources/2030-01-10-note-2.md";
    assert_eq!(
        m.read("one", JOHN),
        john.replace(
            "[n]: ../sources/2030-01-10-note.md",
            "[n]: ../sources/2030-01-10-note-2.md"
        )
    );
    assert_eq!(m.read("one", old), raw(second));
    m.joined(&[second]);
}

#[test]
fn a_link_that_cannot_follow_is_named() {
    let m = Machines::with(&[]);
    m.save("two", &[(NOTE, &note("Two."))], &[]).is(0);
    // A link can write the name with coded letters.
    let john = page("John Roe", &[], &[]).replace(
        "## Topics\n",
        "## Topics\n\nWrote [it](../sources/2030-01-10%2Dnote.md).\n",
    );
    m.save("one", &[(NOTE, &note("One.")), (JOHN, &john)], &[])
        .is(0);
    assert_eq!(m.read("one", JOHN), john);
    m.joined(&[JOHN, "sources/2030-01-10-note-2.md"]);
}

#[test]
fn what_was_forgotten_before_the_first_push_does_not_come_with_a_new_page() {
    let m = Machines::with(&[]);
    let (shed, roof) = (
        "- 2030-01-07 | Built the shed. | owner",
        "- 2030-01-08 | Fixed the roof. | owner",
    );
    let ill = page("Jane Doe", &[], &[shed, "- 2030-01-06 | Is ill. | owner"]);
    m.git("one", &["remote", "set-url", "origin", "nowhere"]);
    m.save("one", &[(JANE, &ill)], &[]).is(3);
    let erased = m.erased("one");
    m.save(
        "one",
        &[
            (JANE, &page("Jane Doe", &[], &[shed])),
            ("erased.md", &erased),
        ],
        &[],
    )
    .is(3);
    m.git("one", &["remote", "set-url", "origin", "../remote.git"]);
    m.save("two", &[(JANE, &page("Jane Doe", &[], &[roof]))], &[])
        .is(0);
    m.kuma("one", &["sync"]).is(0);
    assert_eq!(m.read("one", JANE), page("Jane Doe", &[], &[roof, shed]));
    assert_eq!(m.head("one"), m.remote());
}

// The look for a newer release of kuma.

/// The start of the line about a newer release in the text of a session start.
const OUT: &str = "- Kuma ";

impl Machines {
    /// Makes a repository with `tags` answer in the place of the one on GitHub.
    fn release(&self, tags: &[&str]) {
        if !self.path("releases").exists() {
            self.git(".", &["init", "-q", "releases"]);
            self.git("releases", &["commit", "-q", "--allow-empty", "-m", "One"]);
            let setting = format!("url.{}.insteadOf", self.path("releases").display());
            let github = "https://github.com/mmedum/kuma";
            self.git(".", &["config", "--system", &setting, github]);
        }
        for tag in tags {
            self.git("releases", &["tag", tag]);
        }
    }

    /// What the hook for the core prints on `day`.
    fn start_on(&self, day: &str) -> String {
        self.kuma_with("one", &[("KUMA_TODAY", day)], &["start", "core"])
            .is(0)
            .out
    }
}

#[test]
fn the_version_names_the_commit_of_the_build() {
    let m = Machines::with(&[]);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    // The hook of this repository tests a copy of the index, which has no commit.
    let expected = if root.join(".git").exists() {
        let log = Command::new("git")
            .current_dir(root)
            .args(["log", "-1", "--no-show-signature", "--format=%h, %cs"])
            .output()
            .unwrap();
        let commit = String::from_utf8(log.stdout).unwrap();
        format!("kuma {} ({})\n", env!("CARGO_PKG_VERSION"), commit.trim())
    } else {
        format!("kuma {}\n", env!("CARGO_PKG_VERSION"))
    };
    let mut command = m.command(env!("CARGO_BIN_EXE_kuma"), ".");
    let output = command.arg("--version").output().unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn version_names_the_newest_release_by_number() {
    let m = Machines::with(&[]);
    m.release(&["v0.0.1", concat!("v", env!("CARGO_PKG_VERSION"))]);
    m.kuma("one", &["version"])
        .is(0)
        .prints("\nNo newer release exists.\n");
    // A test version and a tag of another kind are no release.
    m.release(&["v900.9.0", "v900.10.0", "v901.0.0-rc.1", "v902", "x903.0.0"]);
    m.kuma("one", &["version"])
        .is(0)
        .prints("\nKuma 900.10.0 is out.")
        .prints("--tag v900.10.0 --locked")
        .prints("https://github.com/mmedum/kuma/releases/tag/v900.10.0 ")
        .prints("`claude plugin update kuma@kuma`");
    fs::remove_dir_all(m.path("releases")).unwrap();
    m.kuma("one", &["version"])
        .is(2)
        .says("cannot look for a newer release");
}

#[test]
fn a_session_start_names_a_newer_release_and_looks_once_a_day() {
    let m = Machines::with(&[]);
    m.release(&["v900.1.0"]);
    let first = format!(
        "{OUT}900.1.0 is out, and this machine has {}. ",
        env!("CARGO_PKG_VERSION")
    );
    let text = m.start_on("2030-01-10");
    assert!(text.contains(&first), "{text}");
    assert!(text.contains("/releases/tag/v900.1.0 "), "{text}");
    m.release(&["v900.2.0"]);
    let same_day = m.start_on("2030-01-10");
    assert!(same_day.contains(&first), "{same_day}");
    let next_day = m.start_on("2030-01-11");
    assert!(next_day.contains("- Kuma 900.2.0 is out"), "{next_day}");
    // A look that fails keeps what an earlier one found.
    fs::remove_dir_all(m.path("releases")).unwrap();
    let failed = m.start_on("2030-01-12");
    assert!(failed.contains("- Kuma 900.2.0 is out"), "{failed}");
}

#[test]
fn a_session_start_is_silent_without_a_newer_release() {
    let m = Machines::with(&[]);
    // Nothing answers yet, because the tests refuse the protocol of GitHub.
    let text = m.start_on("2030-01-10");
    assert!(!text.contains(OUT), "{text}");
    m.release(&[concat!("v", env!("CARGO_PKG_VERSION"))]);
    let text = m.start_on("2030-01-11");
    assert!(!text.contains(OUT), "{text}");
}

#[test]
fn a_setting_turns_the_look_for_a_release_off() {
    let m = Machines::with(&[]);
    m.release(&["v900.1.0"]);
    for (setting, looks) in [
        ("look_for_releases = false\n", false),
        // Settings that cannot be read may hold the same wish.
        ("look_for_releases = 0\n", false),
        ("look_for_releases = true\n", true),
        // The release that the line above found stays unnamed.
        ("look_for_releases = false\n", false),
    ] {
        m.write(".", ".config/kuma/config.toml", setting);
        let text = m.start_on("2030-01-10");
        assert_eq!(text.contains(OUT), looks, "{setting}{text}");
    }
}

#[test]
fn a_slow_look_for_a_release_ends_before_the_hook() {
    let m = Machines::with(&[]);
    let path = m.git_that("*' ls-remote '*|*' fetch '*", "exec sleep 30");
    // The fetch is slow too, and each may take 3 seconds.
    let begin = std::time::Instant::now();
    let run = m.kuma_with("one", &[("PATH", &path)], &["start", "core"]);
    let run = run.is(0).prints("\nThe core page,");
    assert!(!run.out.contains(OUT), "{}", run.out);
    let took = begin.elapsed().as_secs();
    assert!((3..6).contains(&took), "{took} seconds");
}

#[test]
fn the_look_for_a_release_leaves_the_settings_of_the_owner_out() {
    let m = Machines::with(&[]);
    m.release(&["v900.1.0"]);
    for temp in [m.path("one").to_str().unwrap(), ""] {
        m.kuma_with("one", &[("TMPDIR", temp)], &["version"])
            .is(0)
            .prints("Kuma 900.1.0");
    }
    // From here on, only a setting that must not count leads to the releases, and git refuses
    // the address on GitHub.
    fs::remove_file(m.path("system")).unwrap();
    let setting = format!("url.{}.insteadOf", m.path("releases").display());
    let github = "https://github.com/mmedum/kuma";
    m.git(".", &["init", "-q", "around"]);
    m.git("around", &["config", &setting, github]);
    m.write(".", "around/sub/file", "");
    let run = |folder: &str, vars: &[(&str, &str)]| {
        let mut command = m.command(env!("CARGO_BIN_EXE_kuma"), folder);
        let output = command.envs(vars.iter().copied()).arg("version").output();
        assert_eq!(output.unwrap().status.code(), Some(2), "{folder} {vars:?}");
    };
    run("around", &[]);
    run("around", &[("TMPDIR", "sub")]);
    run(".", &[("TMPDIR", m.path("around").to_str().unwrap())]);
    let count = [
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", setting.as_str()),
        ("GIT_CONFIG_VALUE_0", github),
    ];
    run(".", &count);
    m.git(".", &["config", "--global", &setting, github]);
    run(".", &[]);
    // The same settings in the home folder, where most owners have them.
    fs::rename(m.path("gitconfig"), m.path(".gitconfig")).unwrap();
    let mut command = m.command(env!("CARGO_BIN_EXE_kuma"), ".");
    let output = command.env_remove("GIT_CONFIG_GLOBAL").arg("version");
    assert_eq!(output.output().unwrap().status.code(), Some(2));
}

#[test]
fn a_session_start_does_not_look_when_it_cannot_note_the_day() {
    let m = Machines::with(&[]);
    m.release(&["v900.1.0"]);
    fs::create_dir_all(m.path("one/.git/kuma/release/full")).unwrap();
    let text = m.start_on("2030-01-10");
    assert!(!text.contains(OUT), "{text}");
}

#[test]
fn version_shows_no_control_character_of_the_server() {
    let m = Machines::with(&[]);
    let path = m.git_that("*' ls-remote '*", "printf 'a\\033[31mb' >&2; exit 1");
    m.kuma_with("one", &[("PATH", &path)], &["version"])
        .is(2)
        .says("a [31mb");
}

#[test]
fn a_look_for_a_release_that_fails_comes_once_a_day_and_not_for_the_index() {
    let m = Machines::with(&[]);
    let looks = m.path("looks");
    let script = format!("echo look >> '{}'; exit 1", looks.display());
    let path = m.git_that("*' ls-remote '*", &script);
    m.kuma_with("one", &[("PATH", &path)], &["start", "index"])
        .is(0);
    assert!(!looks.exists());
    for _ in 0..2 {
        m.kuma_with("one", &[("PATH", &path)], &["start", "core"])
            .is(0);
    }
    assert_eq!(m.read(".", "looks"), "look\n");
}
