//! Tests of the pull and the push: two machines, each with its own clone of one bare repository.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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

    /// The keys of the questions that `kuma sync` printed.
    fn keys(&self) -> Vec<String> {
        let keys = self
            .out
            .lines()
            .filter_map(|line| line.split_once(" sync --this "));
        keys.map(|(_, rest)| rest[..10].to_owned()).collect()
    }

    fn prints(self, text: &str) -> Run {
        assert!(self.out.contains(text), "no {text:?} in: {}", self.out);
        self
    }
}

impl Machines {
    /// Both machines hold `files`, saved by the first one.
    fn with(files: &[(&str, &str)]) -> Machines {
        let home = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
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
        let mut command = Command::new(program);
        command
            .current_dir(self.path(folder))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.home.path())
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_SYSTEM", self.path("system"))
            .env("GIT_ALLOW_PROTOCOL", "file:ssh")
            .env("GIT_AUTHOR_NAME", "Kuma Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Kuma Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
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
        Run {
            code: output.status.code(),
            out: String::from_utf8(output.stdout).unwrap(),
            err: String::from_utf8(output.stderr).unwrap(),
        }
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
        "---\ntype: person\ntitle: {title}\nsummary: A carpenter.\naliases: []\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\nrests_on: []\nstatus: current\nreplaced_by:\n---\n\n## Role\n\n## Context\n\n## How to work with them\n\n## Agreed\n{}\n## Topics\n\n## Entries\n{}",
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
    m.kuma_with("two", &[("EDITOR", "true")], &["edit"]).is(0);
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
        .says("; the commit stays local, and the next save tries again\n");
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
        .says("; the commit stays local, and the next save tries again\n");
    m.only_saved(&other);

    m.kuma("one", &["save", JANE]).is(0);
    assert_eq!(m.remote(), m.head("one"));
    assert!(m.path("one").join(JANE).exists());
    assert!(m.path("one").join(JOHN).exists());
}

#[test]
fn edit_pushes_the_saves_that_wait() {
    let m = Machines::with(&[]);
    m.commit("one", &[("hot.md", &m.core("By hand."))], "By hand");
    let run = m.kuma_with("one", &[("EDITOR", "true")], &["edit"]).is(0);
    assert_eq!(run.err, "");
    assert_eq!(m.remote(), m.head("one"));
}

#[test]
fn edit_opens_the_store_as_it_is_when_the_pull_stops() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.save("one", &[("hot.md", &m.core("One."))], &[]).is(3);
    let editor = [("EDITOR", "touch ../opened.txt;:")];
    m.kuma_with("one", &editor, &["edit"])
        .is(0)
        .says("kuma edit: the changes of both machines to hot.md do not fit together; ")
        .says("; the store opens without the newest changes\n");
    assert!(m.path("opened.txt").exists());

    // Another command holds the lock.
    fs::remove_file(m.path("opened.txt")).unwrap();
    let held = fs::File::create(m.path("one/.git/kuma-save.lock")).unwrap();
    held.lock().unwrap();
    m.kuma_with("one", &editor, &["edit"])
        .is(0)
        .says("another kuma command is saving or pulling in this store");
    assert!(m.path("opened.txt").exists());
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
fn another_store_format_on_one_side_stops_the_merge() {
    let m = Machines::with(&[]);
    let store_file = m.read("two", ".kuma.toml");
    let newer = store_file.replace("store_format = 1", "store_format = 2");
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

// What git may not decide.

#[test]
fn no_setting_or_attributes_file_joins_a_conflict() {
    let union = "* merge=union\n";
    let places: [(&str, &str, &str); 7] = [
        ("one/.git/info/attributes", union, ""),
        (
            "attributes",
            union,
            "[core]\n\tattributesFile = ~/attributes\n",
        ),
        (".config/git/attributes", union, ""),
        ("unused", "", "[merge]\n\tdefault = union\n"),
        (".gitconfig", "[merge]\n\tdefault = union\n", ""),
        ("one/.gitattributes", union, ""),
        ("unused", "", ""),
    ];
    for (place, text, config) in places {
        let m = Machines::with(&[]);
        if place == "one/.gitattributes" {
            m.save("one", &[(".gitattributes", text)], &[]).is(0);
            m.git("two", &["pull", "-q"]);
        } else {
            m.write(".", place, text);
        }
        fs::write(m.path("gitconfig"), config).unwrap();
        m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
        let remote = m.remote();
        m.write("one", "hot.md", &m.core("One."));
        // The last case sets union in the environment.
        let vars = if text.is_empty() && config.is_empty() {
            vec![
                ("GIT_CONFIG_COUNT", "1"),
                ("GIT_CONFIG_KEY_0", "merge.default"),
                ("GIT_CONFIG_VALUE_0", "union"),
            ]
        } else {
            Vec::new()
        };
        let run = m.kuma_with("one", &vars, &["save", "hot.md"]);
        assert_eq!(run.code, Some(3), "{place} {config}: {}", run.err);
        assert!(
            run.err.contains(
                "; the changes of both machines to hot.md do not fit together; nothing was pushed, the commits stay local and the store folder did not change; run kuma sync to see and settle it\n"
            ),
            "{place} {config}: {}",
            run.err
        );
        m.only_saved(&remote);
        assert_eq!(m.read("one", "hot.md"), m.core("One."));
    }
}

#[test]
fn an_edit_of_a_forgotten_item_does_not_land_in_a_similar_one() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    let entry = "- 2030-01-08 | Called. | owner";
    m.save("two", &[(JANE, &page("Jane Doe", &[], &[entry]))], &[])
        .is(0);
    let remote = m.remote();
    m.save(
        "one",
        &[
            (JANE, ""),
            (JOHN, &page("John Roe", &[], &[])),
            ("erased.md", &m.erased("one")),
        ],
        &[],
    )
    .is(3)
    .says("the changes of both machines to people/jane-doe.md do not fit together");
    m.only_saved(&remote);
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
                "the remote changed hot.md, which holds edits that no save took"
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
fn a_staged_edit_of_a_file_that_the_remote_changed_stops_the_pull() {
    let m = Machines::with(&[]);
    m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
    m.write("one", "hot.md", &m.core("Staged."));
    m.git("one", &["add", "hot.md"]);
    m.write("one", "hot.md", EMPTY_CORE);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(3)
        .says("the remote changed hot.md, which holds edits");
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
        let vars = [(name, folder.to_str().unwrap()), ("EDITOR", "true")];
        let index = fs::read(m.path("other/.git/index")).unwrap();

        m.save("two", &[("hot.md", &m.core("Two."))], &[]).is(0);
        let run = m.kuma_with("one", &vars, &["edit"]).is(0);
        assert_eq!(run.err, "", "{name}");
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
fn an_error_in_the_joined_files_stops_the_pull() {
    let john = page("John Roe", &[], &[]);
    let field =
        page("Jane Doe", &[], &[]).replace("rests_on: []", "rests_on: [people/john-roe.md]");
    let link = page("Jane Doe", &[], &[])
        .replace("## Topics\n", "## Topics\n\nSee [John Roe](john-roe.md).\n");
    for (jane, finding) in [
        (&field, "people/jane-doe.md:9: [K006]"),
        (&link, "people/jane-doe.md:24:16: [MD057]"),
    ] {
        let m = Machines::with(&[(JOHN, &john)]);
        m.save("two", &[(JOHN, "")], &[]).is(0);
        let remote = m.remote();
        m.save("one", &[(JANE, jane)], &[])
            .is(3)
            .prints(finding)
            .says("; the joined files need the changes that the lines above name; nothing was pushed, ");
        m.only_saved(&remote);
        assert!(m.path("one").join(JOHN).exists());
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
        "[fields.rests_on]",
        "[fields.phone]\nrequired = true\n\n[fields.rests_on]",
    );
    let with_phone = template.replace("\nrests_on:", "\nphone:\nrests_on:");
    let remote = m.remote();
    m.save(
        "one",
        &[
            ("kinds/person.toml", &stricter),
            ("kinds/person.md", &with_phone),
        ],
        &[],
    )
    .is(3)
    .prints("people/jane-doe.md:")
    .prints("`phone`");
    assert_eq!(m.remote(), remote);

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
            .says("; the commit stays local, and the next save tries again\n");
        assert!(run.err.contains(missing), "{missing}: {}", run.err);
        m.only_saved(&remote);
    }
}

// Marks and answers.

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
fn a_yes_against_a_no_stops_also_when_git_joins_them() {
    let no = sheds(&[], &[]);
    let yes = sheds(&["- 2030-01-09 | Builds the shed. | claude"], &[]);
    let (no, yes) = ((&no, "--no"), (&yes, "--yes"));
    for (first, last) in [(no, yes), (yes, no)] {
        let m = Machines::with(&[(JANE, &sheds(&[], &[SHED]))]);
        m.save("two", &[(JANE, first.0)], &[first.1, JANE]).is(0);
        let remote = m.remote();
        m.save("one", &[(JANE, last.0)], &[last.1, JANE])
            .is(3)
            .says("the changes of both machines to people/jane-doe.md do not fit together");
        m.only_saved(&remote);
        let asked = m.kuma("one", &["sync"]).is(1);
        assert_eq!(asked.keys().len(), 1, "{}", asked.out);
        m.only_saved(&remote);

        // The way out that the README gives.
        let merge = [
            "merge",
            "-q",
            "--no-ff",
            "--no-commit",
            "-s",
            "ort",
            "-X",
            "no-renames",
            "@{upstream}",
        ];
        m.git("one", &merge);
        m.git("one", &["commit", "-q", "-m", "By hand"]);
        m.kuma("one", &["save", JANE]).is(0);
        assert_eq!(m.head("one"), m.remote());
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
}

#[test]
fn an_answered_proposal_that_the_other_machine_moved_does_not_come_back() {
    let john = page("John Roe", &[], &[]);
    let m = Machines::with(&[(JANE, &sheds(&[], &[SHED])), (JOHN, &john)]);
    m.save(
        "two",
        &[
            (JANE, &sheds(&[], &[])),
            (JOHN, &page("John Roe", &[SHED], &[])),
        ],
        &[],
    )
    .is(0);
    let remote = m.remote();
    m.save("one", &[(JANE, &sheds(&[], &[]))], &["--no", JANE])
        .is(3)
        .prints("people/john-roe.md: the merge would bring back a proposal that one machine answered or withdrew\n");
    m.only_saved(&remote);
}

#[test]
fn a_fact_that_one_machine_took_away_does_not_come_back_through_a_move() {
    let john = page("John Roe", &[], &[]);
    let fact = "- 2030-01-03 | Lives in Oslo. | owner";
    for (kept, expected) in [(vec![], 3), (vec![fact], 0)] {
        let m = Machines::with(&[(JANE, &sheds(&[], &[fact])), (JOHN, &john)]);
        m.save(
            "two",
            &[
                (JANE, &sheds(&[], &[])),
                (JOHN, &page("John Roe", &[fact], &[])),
            ],
            &[],
        )
        .is(0);
        let called = sheds(&[], &kept).replace(
            "## Entries\n",
            "## Entries\n\n- 2030-01-08 | Called. | owner\n",
        );
        let last = m.save(
            "one",
            &[(JANE, &called)],
            &["--yes", JANE][..2 * usize::from(kept.is_empty())],
        );
        if expected == 0 {
            last.is(0);
        } else {
            last.is(3).prints("people/john-roe.md: the merge would bring back a fact that one machine took away or changed\n");
        }
    }

    // The other machine took the fact away, and this one moves it, also with a new date.
    let start = [(JANE, &*sheds(&[], &[fact])), (JOHN, &*john)];
    for date in ["2030-01-03", "2030-01-09"] {
        let m = Machines::with(&start);
        m.save("two", &[(JANE, &sheds(&[], &[]))], &["--yes", JANE])
            .is(0);
        let moved = page("John Roe", &[&fact.replace("2030-01-03", date)], &[]);
        m.save("one", &[(JANE, &sheds(&[], &[])), (JOHN, &moved)], &[])
            .is(3);
    }

    // The other machine took the fact away, and this one gives it a new date on its page.
    let m = Machines::with(&start);
    m.save("two", &[(JANE, &sheds(&[], &[]))], &["--yes", JANE])
        .is(0);
    let renewed = fact.replace("2030-01-03", "2030-01-09");
    m.save("one", &[(JANE, &sheds(&[&renewed], &[]))], &[])
        .is(3);

    // A new line with the same words on another date is another fact.
    let m = Machines::with(&start);
    m.save("two", &[(JANE, &sheds(&[], &[]))], &["--yes", JANE])
        .is(0);
    let again = fact.replace("2030-01-03", "2030-01-09");
    m.save("one", &[(JOHN, &page("John Roe", &[&again], &[]))], &[])
        .is(0);
}

#[test]
fn a_fact_that_each_machine_keeps_on_another_page_does_not_go_away() {
    let fact = "- 2030-01-03 | Lives in Oslo. | owner";
    let with = page("John Roe", &[fact], &[]);
    let touched = |page: String| page.replace("aliases: []", "aliases: [Bee]");
    let m = Machines::with(&[(JANE, &sheds(&[], &[fact])), (JOHN, &with)]);
    m.save(
        "two",
        &[(JANE, &sheds(&[], &[])), (JOHN, &touched(with.clone()))],
        &[],
    )
    .is(0);
    let remote = m.remote();
    m.save(
        "one",
        &[
            (JANE, &touched(sheds(&[], &[fact]))),
            (JOHN, &page("John Roe", &[], &[])),
        ],
        &[],
    )
    .is(3)
    .prints("people/jane-doe.md: the merge would drop a fact that both machines keep\npeople/john-roe.md: the merge would drop a fact that both machines keep\n");
    m.only_saved(&remote);

    let keys = m.kuma("one", &["sync"]).is(1).keys();
    assert_eq!(keys.len(), 2);
    m.kuma("one", &["sync", "--this", &keys[0], "--this", &keys[1]])
        .is(0);
    assert!(m.read("one", JANE).contains(fact));
    assert!(!m.read("one", JOHN).contains(fact));
    assert_eq!(m.remote(), m.head("one"));
}

#[test]
fn a_forgotten_line_does_not_come_back() {
    let line = "- 2030-01-03 | Is ill. | owner";
    let start = sheds(&[], &[line]);
    let john = page("John Roe", &[], &[]);
    let renewed = "- 2030-01-09 | Is ill. | owner";
    let reworded = "- 2030-01-09 | Is not well. | owner";
    for (file, text, message) in [
        (
            JANE,
            sheds(&[renewed], &[]),
            "both machines changed the whole file, and one of them forgot something in it; ",
        ),
        (
            JANE,
            sheds(&[reworded], &[]),
            "both machines changed the whole file, and one of them forgot something in it; ",
        ),
        (
            JOHN,
            page("John Roe", &[renewed], &[]),
            "the merge would bring back a line that one machine forgot",
        ),
        (JOHN, page("John Roe", &[AROUND[0]], &[]), ""),
        // The forgotten line waited for an answer.
        (
            JOHN,
            page(
                "John Roe",
                &["- 2030-01-09 | Is ill. | owner | proposed"],
                &[],
            ),
            "the merge would bring back a line that one machine forgot",
        ),
    ] {
        for forgets_first in [false, true] {
            let m = Machines::with(&[(JANE, &start), (JOHN, &john)]);
            let forget = |store: &str| {
                let erased = m.erased(store);
                m.save(
                    store,
                    &[(JANE, &sheds(&[], &[])), ("erased.md", &erased)],
                    &[],
                )
            };
            let yes: &[&str] = if text.contains("Is not well") {
                &["--yes", JANE]
            } else {
                &[]
            };
            let last = if forgets_first {
                forget("two").is(0);
                m.save("one", &[(file, &text)], yes)
            } else {
                m.save("two", &[(file, &text)], yes).is(0);
                forget("one")
            };
            if message.is_empty() {
                last.is(0);
                assert_eq!(m.remote(), m.head("one"));
            } else if file == JOHN {
                last.is(3).prints(&format!("{file}: {message}\n"));
                assert_ne!(m.remote(), m.head("one"));
                let keys = m.kuma("one", &["sync"]).is(1).keys();
                let forgets = if forgets_first { "--other" } else { "--this" };
                m.kuma("one", &["sync", forgets, &keys[0]]).is(0);
                assert_eq!(m.read("one", JOHN), john);
                assert_eq!(m.remote(), m.head("one"));
            } else {
                last.is(3);
                let asked = m.kuma("one", &["sync"]).is(1);
                assert!(asked.out.contains(message), "{}", asked.out);
                let (forgets, keeps) = if forgets_first {
                    ("--other", "--this")
                } else {
                    ("--this", "--other")
                };
                let key = asked.keys().remove(0);
                // Nothing brings back the words that a machine forgot.
                if text.contains("Is ill") {
                    m.kuma("one", &["sync", keeps, &key]).is(1).prints(
                        "people/jane-doe.md: the merge would bring back a line that one machine forgot\n",
                    );
                    assert_ne!(m.remote(), m.head("one"));
                }
                m.kuma("one", &["sync", forgets, &key]).is(0);
                assert_eq!(m.remote(), m.head("one"));
                assert_eq!(m.read("one", JANE), sheds(&[], &[]));
            }
        }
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
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_forgotten_sentence_that_is_no_dated_line_does_not_come_back() {
    let sentence = "Jane is ill.";
    let john = page("John Roe", &[], &[]);
    let body = |line: &str| john.replace("## Topics\n", &format!("## Topics\n\n{line}\n"));
    let summary = |text: &str| john.replace("A carpenter.", text);
    let title = |text: &str| john.replace("John Roe", text);
    let oak = |title: &str| {
        page(title, &[], &[])
            .replace(
                "## Topics\n",
                "## Topics\n\n- [Ann Poe](ann-poe.md)\n\n### Oak\n",
            )
            .replace("updated: 2026-12-20", "updated: 2026-12-21")
    };
    let core = format!("{EMPTY_CORE}\n{sentence}\n");
    let hot = "hot.md";
    // The file with the forgotten sentence, its text before and after, and the page of John that
    // the other machine saves.
    let cases = [
        (hot, &*core, EMPTY_CORE, body(sentence), true),
        (hot, &core, EMPTY_CORE, body("- Jane is ill."), true),
        (hot, &core, EMPTY_CORE, body("1. Jane is ill."), true),
        (hot, &core, EMPTY_CORE, body("1) Jane is ill."), true),
        (hot, &core, EMPTY_CORE, body("> Jane is ill."), true),
        (hot, &core, EMPTY_CORE, body("- [ ] Jane is ill."), true),
        (hot, &core, EMPTY_CORE, body("> - [x] Jane is ill."), true),
        (hot, &core, EMPTY_CORE, summary(sentence), true),
        (hot, &core, EMPTY_CORE, title(sentence), true),
        (
            JANE,
            &page("Jane Doe", &[], &[]).replace("A carpenter.", sentence),
            &page("Jane Doe", &[], &[]),
            body(sentence),
            true,
        ),
        (
            JANE,
            &page(sentence, &[], &[]),
            &page("Jane Doe", &[], &[]),
            body(sentence),
            true,
        ),
        // Headings, links and the other fields repeat in every item, and other text is not forgotten.
        (JANE, &page("Jane Doe", &[], &[]), "", john.clone(), false),
        (JANE, &oak("Jane Doe"), "", oak("John Roe"), false),
        (hot, &core, EMPTY_CORE, body("Jane is well."), false),
    ];
    for (number, (file, before, after, saved, stops)) in cases.iter().enumerate() {
        // The first case runs in both orders, and the others alternate.
        for forgets_first in [false, true] {
            if number > 0 && forgets_first == (number % 2 == 0) {
                continue;
            }
            let m = Machines::with(&[
                (file, before),
                ("people/ann-poe.md", &page("Ann Poe", &[], &[])),
            ]);
            let forget = |store: &str| {
                let erased = m.erased(store);
                m.save(store, &[(file, after), ("erased.md", &erased)], &[])
            };
            let last = if forgets_first {
                forget("two").is(0);
                m.save("one", &[(JOHN, saved)], &[])
            } else {
                m.save("two", &[(JOHN, saved)], &[]).is(0);
                forget("one")
            };
            if *stops {
                last.is(3).prints(&format!(
                    "{JOHN}: the merge would bring back a line that one machine forgot\n"
                ));
                assert_ne!(m.remote(), m.head("one"));
            } else {
                last.is(0);
                assert_eq!(m.remote(), m.head("one"));
            }
        }
    }

    // The machine that forgot keeps the sentence in an item that nobody changed.
    let ann = page("Ann Poe", &[], &[]).replace("A carpenter.", sentence);
    let m = Machines::with(&[(hot, &core), ("people/ann-poe.md", &ann)]);
    m.save("two", &[(JOHN, &body(sentence))], &[]).is(0);
    let erased = m.erased("one");
    m.save("one", &[(hot, EMPTY_CORE), ("erased.md", &erased)], &[])
        .is(0);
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
    m.kuma_with("two", &[("EDITOR", "true")], &["edit"]).is(0);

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
            "the remote changed hot.md, which holds edits",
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
                "--summary",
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
            let run = m.save("one", &[(JANE, "")], &[]).is(3);
            let run = run
                .says("saved 1 file")
                .says("people/jane-doe.md do not fit");
            assert!(!run.err.contains("missing"), "{}", run.err);
        }
    }
}

#[test]
fn a_file_that_was_missing_after_a_stopped_move_is_named_once() {
    let missing =
        "these files were missing: people/ann-poe.md, people/jane-doe.md, people/john-roe.md; ";
    let editor = [("EDITOR", "true")];
    for args in [&["edit"][..], &["save", "erased.md"]] {
        let m = stopped_and_missing();
        m.write("one", "erased.md", &m.erased("one"));
        m.kuma_with("one", &editor, args).is(0).says(missing);
        assert_eq!(
            [JANE, ANN, JOHN].map(|file| m.path("one").join(file).exists()),
            [true, false, true]
        );
        let run = m.kuma_with("one", &editor, args).is(0);
        assert!(!run.err.contains("missing"), "{}", run.err);
    }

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
    let editor = [("EDITOR", "true")];
    m.kuma("one", &["save", "erased.md"])
        .is(2)
        .says("kuma-move names: a merge that is not kuma's joined ");
    m.kuma_with("one", &editor, &["edit"])
        .is(0)
        .says("a merge that is not kuma's joined ");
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
    assert_eq!(
        named(m.kuma_with("one", &[("EDITOR", "true")], &["edit"]).is(0)),
        3
    );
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
fn a_line_that_names_a_source_that_the_other_machine_deleted_stops_the_merge() {
    let bill = "sources/2030-01-02-bill.md";
    let source = "---\ntype: source\ntitle: Bill\nsummary: A bill.\ncreated: 2030-01-02\nupdated: 2030-01-02\norigin: external\n---\n\nTen euro.\n";
    let john = page(
        "John Roe",
        &[&format!("- 2030-01-03 | Sent a bill. | {bill}")],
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
        let remote = m.remote();
        let last = m.save("one", &[(JOHN, &john)], &["--yes", JOHN]);
        if deletes {
            last.is(3).prints("people/john-roe.md:").prints(" [K025] ");
            m.only_saved(&remote);
        } else {
            last.is(0);
            assert_eq!(m.remote(), m.head("one"));
        }
    }
}

// The running record.

#[test]
fn the_log_shows_an_answer_of_a_merge_commit_to_a_proposal_of_either_machine() {
    let [john, ann] = ["John Roe", "Ann Poe"].map(|name| page(name, &[], &[SHED]));
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    m.save("two", &[(JOHN, &john)], &[]).is(0);
    m.save("one", &[(ANN, &ann)], &[]).is(0);
    for (path, text) in [(JOHN, &john), (ANN, &ann)] {
        m.write("one", path, &text.replace("claude | proposed", "owner"));
        m.git("one", &["add", path]);
    }
    let message = format!("Settle\n\nYes: {JOHN}\nYes: {ANN}");
    m.git("one", &["commit", "-q", "--amend", "-m", &message]);
    let log = m.kuma("one", &["log"]).is(0).out;
    for path in [JOHN, ANN] {
        assert_eq!(
            log.matches(&format!("| confirmed | {path}\n")).count(),
            1,
            "{log}"
        );
    }
}

#[test]
fn the_log_shows_the_answers_of_a_merge_commit_and_no_other_event_of_it() {
    let m = Machines::with(&[(JANE, &sheds(&[], &[SHED]))]);
    m.save("two", &[(JOHN, &page("John Roe", &[], &[]))], &[])
        .is(0);
    let entry = sheds(&[], &[SHED]).replace(
        "## Entries\n",
        "## Entries\n\n- 2030-01-08 | Called. | owner\n",
    );
    m.save("one", &[(JANE, &entry)], &[]).is(0);
    let events = |m: &Machines| -> BTreeSet<String> {
        let log = m.kuma("one", &["log"]).is(0).out;
        let count = log.lines().count();
        let events: BTreeSet<String> = log
            .lines()
            .map(|line| line.split_once(" | ").unwrap().1.to_owned())
            .filter(|event| event.contains("people/"))
            .collect();
        assert_eq!(
            log.matches("people/").count(),
            events.len(),
            "{count} lines: {log}"
        );
        events
    };
    let mut expected: BTreeSet<String> = [
        format!("added | {JANE}"),
        format!("proposed | {JANE}"),
        format!("changed | {JANE}"),
        format!("added | {JOHN}"),
    ]
    .into();
    assert_eq!(events(&m), expected);

    let amend = [
        "commit",
        "-q",
        "--amend",
        "-m",
        "Settle\n\nYes: people/jane-doe.md",
    ];
    m.git("one", &amend);
    assert_eq!(events(&m), expected, "a merge that answers nothing");

    m.write("one", JANE, &entry.replace(" | proposed", ""));
    m.git("one", &["add", JANE]);
    m.git("one", &amend);
    expected.insert(format!("confirmed | {JANE}"));
    assert_eq!(events(&m), expected);
}

#[test]
fn the_log_hides_a_path_that_another_machine_forgot() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    // The use is recorded after the "forget this", on a machine that does not know of it.
    m.save("two", &[(JANE, ""), ("erased.md", &m.erased("two"))], &[])
        .is(0);
    m.kuma("one", &["save", "--used", JANE]).is(0);
    let log = m.kuma("one", &["log"]).is(0).out;
    assert!(log.contains("| erased | erased.md\n"), "{log}");
    assert!(!log.contains(JANE), "{log}");

    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(0);
    let log = m.kuma("one", &["log"]).is(0).out;
    assert_eq!(log.matches(JANE).count(), 1, "{log}");
    assert!(log.contains(&format!("| added | {JANE}\n")), "{log}");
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
        "{MISSING}this machine has commits that the remote lacks, and the next save tries to join both sides.\n"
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
    assert!(text.contains("- 1 save is not pushed. "), "{text}");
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
    let line =
        format!("{MISSING}the remote changed hot.md, which holds edits that no save took.\n");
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
        "{MISSING}the fetch took too long, and the next save of a change fetches without a limit.\n"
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
    let text = page("Jane Doe", &[], &[]).replace("A carpenter.", "password: hunter22");
    m.commit("two", &[(JANE, &text)], "By hand");
    m.git("two", &["push", "-q"]);
    let text = m.start("one");
    let line =
        " A secret or hidden characters came with them. Run `kuma check` and tell the owner.\n";
    assert!(text.contains(line), "{text}");
    assert!(!text.contains("hunter22"), "{text}");
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_session_tells_what_an_earlier_start_brought_and_could_not_tell() {
    let m = Machines::with(&[]);
    let text = page("Jane Doe", &[], &[]).replace("A carpenter.", "password: hunter22");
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
        .replace("store_format = 1", "store_format = 2");
    m.commit("two", &[(".kuma.toml", &newer)], "By hand");
    m.git("two", &["push", "-q"]);
    let before = m.head("one");
    let text = m.start("one");
    let line = format!(
        "{MISSING}`store_format` in .kuma.toml differs between this machine and the remote.\n"
    );
    assert!(text.contains(&line), "{text}");
    assert_eq!(m.head("one"), before);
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
        "#!/bin/sh\necho \"$@\" \"askpass=$GIT_ASKPASS;\" > \"$HOME/ssh-args\"\n",
    );
    fs::set_permissions(tools.join("ssh"), fs::Permissions::from_mode(0o755)).unwrap();
    m.git("one", &["remote", "set-url", "origin", "host:store.git"]);
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", tools.display());
    let vars = [("PATH", path.as_str()), ("GIT_ASKPASS", "ask")];
    m.kuma_with("one", &vars, &["start", "core"]).is(0);
    let args = m.read(".", "ssh-args");
    assert!(args.contains("-o BatchMode=yes"), "{args}");
    assert!(args.contains(" askpass=;"), "{args}");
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

const JOINED: &str = "people/jane-doe.md: the changes of both machines were joined line by line; read the page, and ask the owner when two lines contradict each other\n";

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
fn a_line_that_both_machines_changed_stops_the_pull() {
    let called = "- 2030-01-05 | Called. | owner";
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[called], &[]))]);
    let changed = |state: &str| {
        let line = format!("- 2030-01-05 | Called {state}. | owner");
        page("Jane Doe", &[&line], &[])
    };
    m.commit("two", &[(JANE, &changed("twice"))], "By hand");
    m.git("two", &["push", "-q"]);
    m.commit("one", &[(JANE, &changed("once"))], "By hand");
    let remote = m.remote();
    m.kuma("one", &["save", JANE])
        .is(3)
        .says("the changes of both machines to people/jane-doe.md do not fit together");
    m.only_saved(&remote);
    assert_eq!(m.read("one", JANE), changed("once"));
}

#[test]
fn a_joined_page_that_breaks_a_rule_is_not_pushed() {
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
    let remote = m.remote();
    let run = m.save("one", &[(JANE, &text("One"))], &[]).is(3);
    assert!(!run.out.contains(JOINED), "{}", run.out);
    m.only_saved(&remote);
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
fn a_page_that_is_no_text_is_not_joined() {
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
    let remote = m.remote();
    m.save("one", &[("hot.md", &m.core("One."))], &[])
        .is(3)
        .says("the changes of both machines to people/jane-doe.md do not fit together");
    assert_eq!(m.remote(), remote);
}

// The questions and their answers.

/// Two machines that changed one line, one field and one line each that nobody disputes.
fn disputed() -> (Machines, [String; 2]) {
    let called = "- 2030-01-05 | Called. | owner";
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[called], &[]))]);
    let text = |state: &str, day: &str| {
        let agreed = format!("- 2030-01-05 | Called {state}. | owner");
        let entry = format!("- 2030-01-{day} | Saw a machine. | owner");
        page("Jane Doe", &[&agreed], &[&entry])
            .replace("aliases: []", &format!("aliases: [{state}]"))
    };
    let texts = [text("once", "08"), text("twice", "07")];
    let yes = ["--yes", JANE];
    m.save("two", &[(JANE, &texts[1])], &yes).is(0);
    m.save("one", &[(JANE, &texts[0])], &yes).is(3);
    (m, texts)
}

#[test]
fn an_answer_to_each_question_settles_the_join() {
    let (m, _) = disputed();
    let remote = m.remote();
    let asked = m.kuma("one", &["sync"]).is(1);
    let keys = asked.keys();
    let line = |key: &str, part: &str| {
        format!(
            "people/jane-doe.md: both machines changed {part}; keep one version with kuma sync --this {key} or kuma sync --other {key}\n"
        )
    };
    let versions = |one: &str, two: &str| {
        format!(
            "  The version of this machine:\n    {one}\n  The version of the other machine:\n    {two}\n"
        )
    };
    let field =
        line(&keys[0], "the field `aliases`") + &versions("aliases: [once]", "aliases: [twice]");
    let section = line(&keys[1], "the section \"Agreed\"")
        + &versions(
            "- 2030-01-05 | Called once. | owner",
            "- 2030-01-05 | Called twice. | owner",
        );
    assert_eq!(asked.out, format!("{field}{section}"));
    assert!(asked.err.contains("nothing was pushed"), "{}", asked.err);
    m.only_saved(&remote);

    // The first answer waits for the second.
    let run = m.kuma("one", &["sync", "--this", &keys[0]]).is(1);
    assert_eq!(run.out, section);
    m.only_saved(&remote);
    m.kuma("one", &["sync", "--other", &keys[1]])
        .is(0)
        .prints(JOINED);
    let entries = [
        "- 2030-01-08 | Saw a machine. | owner",
        "- 2030-01-07 | Saw a machine. | owner",
    ];
    let text = page(
        "Jane Doe",
        &["- 2030-01-05 | Called twice. | owner"],
        &entries,
    )
    .replace("aliases: []", "aliases: [once]");
    assert_eq!(m.read("one", JANE), text);
    assert_eq!(m.head("one"), m.remote());
    assert_eq!(m.status("one"), "");
    assert!(!m.path("one/.git/kuma/answers").exists());

    let run = m.kuma("one", &["sync"]).is(0);
    assert_eq!(
        (run.out.as_str(), run.err.as_str()),
        ("", "kuma sync: done\n")
    );
}

#[test]
fn an_answer_holds_only_for_the_versions_that_it_names() {
    let (m, texts) = disputed();
    let remote = m.remote();
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    m.kuma("one", &["sync", "--this", &keys[0]]).is(1);
    // The other machine changes the line that waits, and not the field.
    let text = texts[1].replace("Called twice", "Called three times");
    m.save("two", &[(JANE, &text)], &["--yes", JANE]).is(0);
    let run = m.kuma("one", &["sync", "--this", &keys[1]]).is(1);
    assert!(
        run.err.contains(&format!(
            "no question has the key {}, so no answer was taken",
            keys[1]
        )),
        "{}",
        run.err
    );
    assert_ne!(m.remote(), remote);
    assert_ne!(m.remote(), m.head("one"));
    let left = m.kuma("one", &["sync"]).is(1).keys();
    assert_eq!(left.len(), 1);
    // The refused answer does not count either when the old text is back.
    m.save("two", &[(JANE, &texts[1])], &["--yes", JANE]).is(0);
    assert_eq!(m.kuma("one", &["sync"]).is(1).keys(), [keys[1].clone()]);
    m.save("two", &[(JANE, &text)], &["--yes", JANE]).is(0);
    m.kuma("one", &["sync", "--other", &left[0]]).is(0);
    let text = m.read("one", JANE);
    assert!(
        text.contains("aliases: [once]") && text.contains("Called three times."),
        "{text}"
    );

    let both = ["sync", "--this", "abc", "--other", "abc"];
    m.kuma("one", &both).is(2).says("abc has two answers");
}

#[test]
fn a_deleted_page_that_the_other_machine_changed_is_a_question() {
    let entry = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    for (answer, stays) in [("--this", false), ("--other", true)] {
        let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
        m.save("two", &[(JANE, &entry)], &[]).is(0);
        m.save("one", &[(JANE, "")], &[]).is(3);
        let asked = m.kuma("one", &["sync"]).is(1);
        assert!(
            asked.out.contains("both machines changed the whole file; "),
            "{}",
            asked.out
        );
        assert!(
            asked.out.contains("this machine:\n    (deleted)\n"),
            "{}",
            asked.out
        );
        m.kuma("one", &["sync", answer, &asked.keys()[0]]).is(0);
        assert_eq!(m.path("one").join(JANE).exists(), stays);
        if stays {
            assert_eq!(m.read("one", JANE), entry);
        }
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn a_page_that_a_machine_made_again_gets_no_line_of_the_old_one() {
    let old = page("Jane Doe", &[], &[]);
    let edited = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    let new = page("Jane Doe", &["- 2030-01-09 | Sells bread. | owner"], &[]);
    // Whether machine one, two or both made the page again.
    for makes in [[true, false], [false, true], [true, true]] {
        let m = Machines::with(&[(JANE, &old)]);
        for (machine, makes) in ["two", "one"].into_iter().zip([makes[1], makes[0]]) {
            if makes {
                // The same deletion in the same second would be one commit.
                // A copy of the page under another path is no new name of it.
                let by = format!("people/copy-of-{machine}.md");
                m.save(machine, &[(JANE, ""), (&by, &old)], &[]);
            }
            let text = if makes { &new } else { &edited };
            let text = text.replace("bread", if machine == "one" { "bread" } else { "books" });
            m.save(machine, &[(JANE, &text)], &[]);
        }
        let mine = m.read("one", JANE);
        let asked = m.kuma("one", &["sync"]).is(1);
        for (machine, makes) in ["This machine", "The other machine"].iter().zip(makes) {
            let note = format!("{machine} deleted the file and made another one under its name.");
            assert_eq!(asked.out.contains(&note), makes, "{makes}: {}", asked.out);
        }
        m.kuma("one", &["sync", "--this", &asked.keys()[0]]).is(0);
        assert_eq!(m.read("one", JANE), mine);
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn a_line_about_the_new_page_does_not_land_on_the_old_one_that_an_answer_kept() {
    let old = page("Jane Doe", &[], &[]);
    let edited = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    let bakes = "- 2030-01-09 | Sells bread. | owner";
    let new = page("Jane Roe", &[bakes], &[]);
    let m = Machines::with(&[(JANE, &old)]);
    m.save("one", &[(JANE, "")], &[]).is(0);
    m.save("one", &[(JANE, &new)], &[]).is(0);
    m.save("two", &[(JANE, &edited)], &[]).is(3);
    let asked = m.kuma("two", &["sync"]).is(1);
    m.kuma("two", &["sync", "--this", &asked.keys()[0]]).is(0);
    // Machine one has not seen the answer.
    let debt = page(
        "Jane Roe",
        &[bakes],
        &["- 2030-01-10 | Has a debt. | owner"],
    );
    m.save("one", &[(JANE, &debt)], &[]).is(3);
    let asked = m.kuma("one", &["sync"]).is(1);
    assert_eq!(asked.keys().len(), 1, "{}", asked.out);
    m.kuma("one", &["sync", "--other", &asked.keys()[0]]).is(0);
    assert_eq!(m.read("one", JANE), edited);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_page_whose_new_version_an_answer_kept_is_joined_again() {
    let bakes = "- 2030-01-09 | Sells bread. | owner";
    let new = page("Jane Roe", &[bakes], &[]);
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    m.save("one", &[(JANE, "")], &[]).is(0);
    m.save("one", &[(JANE, &new)], &[]).is(0);
    let edited = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    m.save("two", &[(JANE, &edited)], &[]).is(3);
    let asked = m.kuma("two", &["sync"]).is(1);
    m.kuma("two", &["sync", "--other", &asked.keys()[0]]).is(0);
    let (moved, debt) = (
        "- 2030-01-11 | Moved to Oslo. | owner",
        "- 2030-01-10 | Has a debt. | owner",
    );
    let text = page("Jane Roe", &[moved, bakes], &[]);
    m.save("two", &[(JANE, &text)], &[]).is(0);
    let text = page("Jane Roe", &[debt, bakes], &[]);
    m.save("one", &[(JANE, &text)], &[]).is(0);
    assert_eq!(lines_of(&m.read("one", JANE)), [moved, debt, bakes]);
}

#[test]
fn an_edit_that_an_answer_kept_against_a_deletion_makes_no_new_page() {
    let start = "- 2030-01-05 | Likes ash. | owner";
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[start], &[]))]);
    m.save("two", &[(JANE, "")], &["--yes", JANE]).is(0);
    let one = "- 2030-01-08 | Moved to Oslo. | owner";
    m.save("one", &[(JANE, &page("Jane Doe", &[one, start], &[]))], &[])
        .is(3);
    let asked = m.kuma("one", &["sync"]).is(1);
    m.kuma("one", &["sync", "--this", &asked.keys()[0]]).is(0);
    // A clone that saw neither the deletion nor the answer.
    m.git("two", &["reset", "--quiet", "--hard", "HEAD^"]);
    let third = "- 2030-01-09 | Has a dog. | owner";
    m.save(
        "two",
        &[(JANE, &page("Jane Doe", &[third, start], &[]))],
        &[],
    )
    .is(0);
    assert_eq!(lines_of(&m.read("two", JANE)), [third, one, start]);
}

#[test]
fn a_new_proposal_does_not_stand_for_a_line_that_both_machines_took_away() {
    let line = |words: &str| format!("- 2030-01-02 | Works {words} days a week. | owner");
    let proposal = "- 2030-01-07 | Call her on two days a week. | claude | proposed";
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[&line("four")], &[]))]);
    let five = page("Jane Doe", &[&line("five")], &[]);
    m.save("two", &[(JANE, &five)], &["--yes", JANE]).is(0);
    let empty = page("Jane Doe", &[], &[]);
    m.save("one", &[(JANE, &empty)], &["--yes", JANE]).is(3);
    let one = page("Jane Doe", &[], &[proposal]);
    m.save("one", &[(JANE, &one)], &[]).is(3);
    let asked = m.kuma("one", &["sync"]).is(1);
    assert_eq!(asked.keys().len(), 1, "{}", asked.out);
    m.kuma("one", &["sync", "--other", &asked.keys()[0]]).is(0);
    assert_eq!(lines_of(&m.read("one", JANE)), [&line("five"), proposal]);
}

#[test]
fn a_line_that_both_machines_took_away_does_not_come_back_in_another_section() {
    let old = page(
        "Jane Doe",
        &["- 2030-01-01 | Works four days a week. | owner"],
        &[],
    );
    let reworded = "- 2030-01-01 | Works four days a week from home. | owner";
    let moved = page("Jane Doe", &[], &[reworded]);
    let gone = page("Jane Doe", &[], &[]);
    for (two, one) in [(&gone, &moved), (&moved, &gone)] {
        let m = Machines::with(&[(JANE, &old)]);
        m.save("two", &[(JANE, two)], &["--yes", JANE]).is(0);
        m.save("one", &[(JANE, one)], &["--yes", JANE]).is(3);
        let asked = m.kuma("one", &["sync"]).is(1);
        assert!(
            asked
                .out
                .contains("both machines changed the section \"Entries\""),
            "{}",
            asked.out
        );
        m.kuma("one", &["sync", "--this", &asked.keys()[0]]).is(0);
        assert_eq!(lines_of(&m.read("one", JANE)), lines_of(one));
    }
}

#[test]
fn an_answer_settles_a_page_in_which_both_machines_forgot_something() {
    let lines = [
        "- 2030-01-05 | Is ill. | owner",
        "- 2030-01-04 | Moved to Aston. | owner",
        "- 2030-01-03 | Has a debt\n  at the bank. | owner",
        "- 2030-01-02 | Sold the car. | owner",
    ];
    let start = page("Jane Doe", &lines, &[]);
    // The page of John loses a line that the one of Jane keeps.
    let john = [&lines[1..2], &[]].map(|lines| page("John Roe", lines, &[]));
    let forget = |m: &Machines, name: &str, text: &str| {
        let erased = m.erased(name);
        let john = &john[usize::from(name == "two")];
        let files = [(JANE, text), (JOHN, john.as_str()), ("erased.md", &erased)];
        m.save(name, &files, &[])
    };
    // Machine two forgets the first and the last line, and machine one the third.
    let two = |entries: &[&str]| page("Jane Doe", &lines[1..3], entries);
    let one = |entries: &[&str]| page("Jane Doe", &[lines[0], lines[1], lines[3]], entries);
    // Without another change, nothing is left to choose.
    let m = Machines::with(&[(JANE, &start), (JOHN, &john[0])]);
    forget(&m, "two", &two(&[])).is(0);
    forget(&m, "one", &one(&[])).is(0);
    assert_eq!(m.read("one", JANE), page("Jane Doe", &lines[1..2], &[]));
    assert_eq!(m.head("one"), m.remote());

    for answer in ["--this", "--other"] {
        let m = Machines::with(&[(JANE, &start), (JOHN, &john[0])]);
        let entry = |name: &str| format!("- 2030-01-09 | A call of {name}. | owner");
        let entries = [entry("one"), entry("two")];
        forget(&m, "two", &two(&[&entries[1]])).is(0);
        forget(&m, "one", &one(&[&entries[0]])).is(3);
        let asked = m.kuma("one", &["sync"]).is(1);
        for words in ["Is ill", "Has a debt", "at the bank", "Sold the car"] {
            assert!(!asked.out.contains(words), "{}", asked.out);
        }
        m.kuma("one", &["sync", answer, &asked.keys()[0]]).is(0);
        let entry = &entries[usize::from(answer == "--other")];
        assert_eq!(
            m.read("one", JANE),
            page("Jane Doe", &lines[1..2], &[entry])
        );
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn nothing_is_left_to_ask_when_both_machines_only_forgot() {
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
            page("Jane Oak Doe", &[], &[]).replace("summary: ", "summary: Is ill. "),
            page("Jane Doe", &[], &[]).replace("summary: ", "summary: Is ill. "),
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
fn a_line_with_the_words_of_a_forgotten_one_does_not_go_without_a_question() {
    let rent = |day: u8| format!("- 2030-01-0{day} | Paid the rent. | owner");
    let (old, new) = (rent(3), rent(9));
    let (kept, debt) = (
        "- 2030-01-06 | Grew up in Aston. | owner",
        "- 2030-01-02 | Has a debt. | owner",
    );
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[kept, &old, debt], &[]))]);
    let erased = m.erased("two");
    let two = page("Jane Doe", &[kept, debt], &[]);
    m.save("two", &[(JANE, &two), ("erased.md", &erased)], &[])
        .is(0);
    let both = page("Jane Doe", &[&new, kept, &old, debt], &[]);
    m.save("one", &[(JANE, &both)], &[]).is(3);
    let erased = m.erased("one");
    let one = page("Jane Doe", &[&new, kept, &old], &[]);
    m.save("one", &[(JANE, &one), ("erased.md", &erased)], &[])
        .is(3);
    let asked = m.kuma("one", &["sync"]).is(1).prints(&new);
    m.kuma("one", &["sync", "--other", &asked.keys()[0]]).is(0);
    assert_eq!(lines_of(&m.read("one", JANE)), [kept]);
}

#[test]
fn the_final_answer_of_the_owner_is_on_the_merge() {
    let proposal = "- 2030-01-05 | Called. | claude | proposed";
    for (answer, trailer) in [
        ("--this", "Yes: people/jane-doe.md"),
        ("--other", "No: people/jane-doe.md"),
    ] {
        let m = Machines::with(&[(JANE, &page("Jane Doe", &[proposal], &[]))]);
        m.save(
            "two",
            &[(JANE, &page("Jane Doe", &[], &[]))],
            &["--no", JANE],
        )
        .is(0);
        let yes = page("Jane Doe", &["- 2030-01-05 | Called. | claude"], &[]);
        m.save("one", &[(JANE, &yes)], &["--yes", JANE]).is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        m.kuma("one", &["sync", answer, &keys[0]]).is(0);
        assert_eq!(
            m.git("one", &["log", "-1", "--format=%B"]),
            format!("Merge the saves of another machine\n\n{trailer}")
        );
    }
}

#[test]
fn a_version_with_hidden_characters_is_not_printed() {
    let m = Machines::with(&[]);
    m.commit("two", &[("hot.md", &m.core("Two.\u{202e}"))], "By hand");
    m.git("two", &["push", "-q"]);
    m.save("one", &[("hot.md", &m.core("One."))], &[]).is(3);
    let asked = m.kuma("one", &["sync"]).is(1);
    assert!(asked.out.contains("    One.\n"), "{}", asked.out);
    assert!(!asked.out.contains("Two."), "{}", asked.out);
    assert!(
        asked.out.contains(
            "(not printed, because this version of the file holds a secret or hidden characters)"
        ),
        "{}",
        asked.out
    );
}

#[test]
fn answers_go_when_the_result_breaks_a_rule() {
    // One machine deletes a page to which the version of the other one gets a link.
    let john = page("John Roe", &[], &[]);
    let m = Machines::with(&[(JOHN, &john), (JANE, &page("Jane Doe", &[], &[]))]);
    let jane = |field: &str, alias: &str| {
        let text = page("Jane Doe", &[], &[]).replace("rests_on: []", field);
        text.replace("aliases: []", &format!("aliases: [{alias}]"))
    };
    m.save(
        "two",
        &[
            (JOHN, ""),
            (JANE, &jane("rests_on: [people/jane-doe.md]", "Two")),
        ],
        &[],
    )
    .is(0);
    m.save(
        "one",
        &[(JANE, &jane("rests_on: [people/john-roe.md]", "One"))],
        &[],
    )
    .is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    assert_eq!(keys.len(), 2);
    m.kuma("one", &["sync", "--this", &keys[0]]).is(1);
    m.kuma("one", &["sync", "--this", &keys[1]])
        .is(1)
        .prints("people/jane-doe.md:9: [K006]");
    assert_eq!(m.kuma("one", &["sync"]).is(1).keys(), keys);
    m.kuma("one", &["sync", "--other", &keys[0], "--other", &keys[1]])
        .is(0);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn an_answer_can_bring_back_what_one_machine_took_away() {
    let fact = "- 2030-01-03 | Lives in Oslo. | owner";
    let renewed = fact.replace("2030-01-03", "2030-01-09");
    for (answer, lines) in [("--this", vec![renewed.as_str()]), ("--other", vec![])] {
        let m = Machines::with(&[(JANE, &sheds(&[], &[fact]))]);
        m.save("two", &[(JANE, &sheds(&[], &[]))], &["--yes", JANE])
            .is(0);
        m.save("one", &[(JANE, &sheds(&[&renewed], &[]))], &[])
            .is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        m.kuma("one", &["sync", answer, &keys[0]]).is(0);
        assert_eq!(m.read("one", JANE), sheds(&lines, &[]));
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn a_yes_that_moved_the_line_still_meets_the_no() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[SHED]))]);
    m.save(
        "two",
        &[(JANE, &page("Jane Doe", &[], &[]))],
        &["--no", JANE],
    )
    .is(0);
    let yes = page(
        "Jane Doe",
        &[],
        &["- 2030-01-03 | Builds the shed. | claude"],
    );
    m.save("one", &[(JANE, &yes)], &["--yes", JANE]).is(3);
    let yes = page(
        "Jane Doe",
        &["- 2030-01-03 | Builds the shed. | claude"],
        &[],
    );
    m.save("one", &[(JANE, &yes)], &[]).is(3);
    let asked = m.kuma("one", &["sync"]).is(1);
    assert!(
        asked.out.contains("both machines changed the file, and one of them saved the owner's yes for it and the other a no; "),
        "{}",
        asked.out
    );
    m.kuma("one", &["sync", "--this", &asked.keys()[0]]).is(0);
    assert_eq!(m.read("one", JANE), yes);
}

#[test]
fn two_raw_files_with_one_name_are_no_question() {
    let m = Machines::with(&[]);
    m.commit("two", &[("sources/note.txt", "Two.\n")], "By hand");
    m.git("two", &["push", "-q"]);
    m.commit("one", &[("sources/note.txt", "One.\n")], "By hand");
    let remote = m.remote();
    let run = m.kuma("one", &["sync"]).is(1);
    assert!(run.keys().is_empty(), "{}", run.out);
    assert!(
        run.err.contains("both machines have another file under the name sources/note.txt, and kuma cannot keep both; nothing was pushed"),
        "{}",
        run.err
    );
    assert_eq!(m.remote(), remote);
}

fn make_executable(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs `kuma sync` with the answers and checks that no output holds `text`.
fn sync_hides(m: &Machines, path: Option<&str>, args: &[&str], text: &str) -> Run {
    let args = [&["sync"], args].concat();
    let vars: Vec<(&str, &str)> = path.map(|path| ("PATH", path)).into_iter().collect();
    let run = m.kuma_with("one", &vars, &args);
    assert!(
        !run.out.contains(text) && !run.err.contains(text),
        "{}{}",
        run.out,
        run.err
    );
    assert!(
        run.out.contains("(not printed, because "),
        "{}{}",
        run.out,
        run.err
    );
    run
}

#[test]
fn no_way_prints_a_version_with_hidden_characters_or_a_secret() {
    let hidden = "Ann\u{202e}\u{202e}\u{202e} secretly";
    // Each side in turn, and the heading of a section.
    for (one, two) in [("One.", hidden), (hidden, "Two.")] {
        let m = Machines::with(&[]);
        m.commit("two", &[("hot.md", &m.core(two))], "By hand");
        m.git("two", &["push", "-q"]);
        m.commit("one", &[("hot.md", &m.core(one))], "By hand");
        let keys = sync_hides(&m, None, &[], "secretly").is(1).keys();
        assert_eq!(keys.len(), 1);
        // An answer to no question stops before the others are settled.
        sync_hides(&m, None, &["--this", "0000000000"], "secretly").is(1);
        // Neither version is printed when the check cannot run.
        let tools = m.path("tools");
        m.write(".", "tools/betterleaks", "#!/bin/sh\nexit 3\n");
        make_executable(&tools.join("betterleaks"));
        let path = format!("{}:{}", tools.display(), std::env::var("PATH").unwrap());
        let run = sync_hides(&m, Some(&path), &[], "secretly").is(1);
        assert_eq!(
            run.out.matches("the check for secrets did not run").count(),
            2
        );
    }

    let m = Machines::with(&[]);
    let section = |text: &str| format!("{}\n## {hidden}\n\n{text}\n", m.core("A.").trim_end());
    m.commit("two", &[("hot.md", &section("Two."))], "By hand");
    m.git("two", &["push", "-q"]);
    m.commit("one", &[("hot.md", &section("One."))], "By hand");
    sync_hides(&m, None, &[], "secretly").is(1);

    // The check reads hidden files in its own way, and other bytes when an attribute says so.
    for (attributes, file, text) in [
        ("", ".notes.md", format!("{hidden}\n")),
        ("", ".notes.md", "\0 password: secretly22\n".to_owned()),
        ("*.md ident\n", "hot.md", m.core("Said secretly. $Id$")),
    ] {
        let m = Machines::with(&[]);
        if !attributes.is_empty() {
            m.commit("one", &[(".gitattributes", attributes)], "By hand");
            m.git("one", &["push", "-q"]);
            m.git("two", &["pull", "-q"]);
        }
        m.commit("two", &[(file, &text)], "By hand");
        m.git("two", &["push", "-q"]);
        m.commit("one", &[(file, &m.core("One."))], "By hand");
        let run = sync_hides(&m, None, &[], "secretly").is(1);
        assert_eq!(run.keys().len(), 1, "{}", run.err);
    }
}

#[test]
fn an_answer_to_one_part_decides_no_other_part() {
    // The no of this machine for a proposal that the other one moved to the page of John.
    let john = page("John Roe", &[], &[]);
    let titled =
        |text: &str, alias: &str| text.replace("aliases: []", &format!("aliases: [{alias}]"));
    let m = Machines::with(&[(JANE, &sheds(&[], &[SHED])), (JOHN, &john)]);
    let moved = page("John Roe", &[], &[SHED]);
    m.save(
        "two",
        &[(JANE, &sheds(&[], &[])), (JOHN, &titled(&moved, "Two"))],
        &[],
    )
    .is(0);
    m.save(
        "one",
        &[(JANE, &sheds(&[], &[])), (JOHN, &titled(&john, "One"))],
        &["--no", JANE],
    )
    .is(3);
    let remote = m.remote();
    let mut run = m.kuma("one", &["sync"]).is(1);
    for _ in 0..3 {
        assert_eq!(m.remote(), remote);
        let key = run.keys().remove(0);
        run = m.kuma("one", &["sync", "--this", &key]);
        if run.code == Some(0) {
            break;
        }
    }
    assert_eq!(m.remote(), m.head("one"));
    let text = m.read("one", JOHN);
    assert!(
        text.contains("aliases: [One]") && !text.contains("proposed"),
        "{text}"
    );
}

#[test]
fn an_answer_stays_when_it_leads_to_another_question() {
    const KIM: &str = "people/kim-poe.md";
    let titled = |title: &str, lines: &[&str], alias: &str| {
        page(title, &[], lines).replace("aliases: []", &format!("aliases: [{alias}]"))
    };
    let jane = sheds(&[], &[]);
    // One answer for each command, and the two for one file in one command.
    for in_one in [false, true] {
        let m = Machines::with(&[
            (JANE, &sheds(&[], &[SHED])),
            (JOHN, &page("John Roe", &[], &[])),
            (KIM, &page("Kim Poe", &[], &[])),
        ]);
        let (john, kim) = (
            titled("John Roe", &[SHED], "Two"),
            titled("Kim Poe", &[], "Two"),
        );
        m.save("two", &[(JANE, &jane), (JOHN, &john), (KIM, &kim)], &[])
            .is(0);
        let (john, kim) = (
            titled("John Roe", &[], "One"),
            titled("Kim Poe", &[], "One"),
        );
        m.save(
            "one",
            &[(JANE, &jane), (JOHN, &john), (KIM, &kim)],
            &["--no", JANE],
        )
        .is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        m.kuma("one", &["sync", "--this", &keys[1]]).is(1);
        let whole = m.kuma("one", &["sync", "--this", &keys[0]]).is(1).keys();
        assert_eq!(whole.len(), 1);
        let mut answers = vec!["sync", "--this", &whole[0]];
        if in_one {
            answers.extend(["--this", &keys[0]]);
        }
        m.kuma("one", &answers).is(0);
        assert_eq!(m.remote(), m.head("one"));
        assert_eq!(m.read("one", JOHN), john);
        assert_eq!(m.read("one", KIM), kim);
    }
}

#[test]
fn an_edited_line_and_its_old_text_do_not_both_stay() {
    let oslo = "- 2030-01-03 | Lives in Oslo. | owner";
    let bergen = "- 2030-01-03 | Lives in Bergen. | owner";
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[oslo], &[]))]);
    m.save("two", &[(JANE, &page("Jane Doe", &[], &[oslo]))], &[])
        .is(0);
    m.save(
        "one",
        &[(JANE, &page("Jane Doe", &[bergen], &[]))],
        &["--yes", JANE],
    )
    .is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    let run = m.kuma("one", &["sync", "--this", &keys[0]]).is(1);
    m.kuma("one", &["sync", "--this", &run.keys()[0]]).is(0);
    assert_eq!(lines_of(&m.read("one", JANE)), [bergen]);
}

#[test]
fn a_merge_names_no_answer_that_nobody_chose() {
    let field =
        |text: String, alias: &str| text.replace("aliases: []", &format!("aliases: [{alias}]"));
    let (oak, ash) = (
        "- 2030-01-06 | Oak. | claude",
        "- 2030-01-05 | Ash. | claude",
    );
    let (oak_asked, ash_asked) = (format!("{oak} | proposed"), format!("{ash} | proposed"));
    let start = page("Jane Doe", &[&oak_asked, &ash_asked], &[]);

    // A yes to one line and a no to another.
    let m = Machines::with(&[(JANE, &start)]);
    let two = field(page("Jane Doe", &[&oak_asked], &[]), "Two");
    m.save("two", &[(JANE, &two)], &["--no", JANE]).is(0);
    let one = field(page("Jane Doe", &[oak, &ash_asked], &[]), "One");
    m.save("one", &[(JANE, &one)], &["--yes", JANE]).is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    assert_eq!(keys.len(), 1);
    m.kuma("one", &["sync", "--other", &keys[0]]).is(0);
    assert_eq!(
        m.git("one", &["log", "-1", "--format=%B"]),
        "Merge the saves of another machine"
    );
    assert_eq!(
        m.read("one", JANE),
        field(page("Jane Doe", &[oak], &[]), "Two")
    );

    // The no of this machine against the yes of the other one, about the same line.
    for (answer, trailer) in [("--this", "No"), ("--other", "Yes")] {
        let m = Machines::with(&[(JANE, &page("Jane Doe", &[&oak_asked], &[]))]);
        m.save(
            "two",
            &[(JANE, &page("Jane Doe", &[oak], &[]))],
            &["--yes", JANE],
        )
        .is(0);
        m.save(
            "one",
            &[(JANE, &page("Jane Doe", &[], &[]))],
            &["--no", JANE],
        )
        .is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        m.kuma("one", &["sync", answer, &keys[0]]).is(0);
        let message = m.git("one", &["log", "-1", "--format=%B"]);
        assert!(
            message.ends_with(&format!("\n\n{trailer}: people/jane-doe.md")),
            "{message}"
        );
    }

    // The answer to another question says nothing about the proposal.
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[&oak_asked], &[]))]);
    let no = field(page("Jane Doe", &[], &[]), "Two");
    m.save("two", &[(JANE, &no)], &["--no", JANE]).is(0);
    let yes = field(page("Jane Doe", &[oak], &[]), "One");
    m.save("one", &[(JANE, &yes)], &["--yes", JANE]).is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    m.kuma("one", &["sync", "--other", &keys[0], "--this", &keys[1]])
        .is(0);
    let message = m.git("one", &["log", "-1", "--format=%B"]);
    assert!(
        message.ends_with("\n\nYes: people/jane-doe.md"),
        "{message}"
    );

    // The status of an item and one of its lines, with an answer for each side.
    let proposed = start.replace("status: current", "status: proposed");
    let m = Machines::with(&[]);
    m.commit("one", &[(JANE, &proposed)], "By hand");
    m.git("one", &["push", "-q"]);
    m.git("two", &["pull", "-q"]);
    let no = page("Jane Doe", &[], &[]).replace("status: current", "status: rejected");
    m.save("two", &[(JANE, &no)], &["--no", JANE]).is(0);
    m.save(
        "one",
        &[(JANE, &page("Jane Doe", &[oak, ash], &[]))],
        &["--yes", JANE],
    )
    .is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    assert_eq!(keys.len(), 2);
    m.kuma("one", &["sync", "--this", &keys[0], "--other", &keys[1]])
        .is(0);
    assert_eq!(
        m.git("one", &["log", "-1", "--format=%B"]),
        "Merge the saves of another machine"
    );
}

#[test]
fn an_answer_counts_for_the_proposal_that_it_was_about() {
    let (oak, ash) = (
        "- 2030-01-06 | Oak. | claude",
        "- 2030-01-05 | Ash. | claude",
    );
    let (oak_asked, ash_asked) = (format!("{oak} | proposed"), format!("{ash} | proposed"));
    let start = page("Jane Doe", &[&oak_asked, &ash_asked], &[]);
    let (yes, no, taken_back) = ("--yes", "--no", "--withdraw");
    let both: &[&str] = &[oak, &ash_asked];
    let without_oak: &[&str] = &[&ash_asked];
    // Each step of a machine is its lines and its answer.
    let (yes_to_oak, no_to_ash) = ((both, yes), (&[oak][..], no));
    for (two, one, trailer) in [
        // A later answer to another proposal does not hide the yes against the no.
        (
            vec![(without_oak, no), (&[], no)],
            vec![yes_to_oak, no_to_ash],
            "\n\nYes: people/jane-doe.md",
        ),
        (
            vec![(without_oak, no), (&[ash], yes)],
            vec![yes_to_oak],
            "\n\nYes: people/jane-doe.md",
        ),
        // The yes for one proposal and the no for the other stay, so the merge names neither.
        (
            vec![(without_oak, no), (&[ash], yes)],
            vec![yes_to_oak, no_to_ash],
            "",
        ),
        // The other machine withdrew the proposal, and its no is for another one.
        (
            vec![(without_oak, taken_back), (&[], no)],
            vec![yes_to_oak],
            "",
        ),
    ] {
        let m = Machines::with(&[(JANE, &start)]);
        for (store, steps, code) in [("two", two, 0), ("one", one, 3)] {
            for (lines, answer) in steps {
                let text = page("Jane Doe", lines, &[]);
                m.save(store, &[(JANE, &text)], &[answer, JANE]).is(code);
            }
        }
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        assert_eq!(keys.len(), 1);
        m.kuma("one", &["sync", "--this", &keys[0]]).is(0);
        assert_eq!(
            m.git("one", &["log", "-1", "--format=%B"]),
            format!("Merge the saves of another machine{trailer}")
        );
        assert_eq!(m.read("one", JANE), page("Jane Doe", &[oak], &[]));
    }

    // A third machine that gave the answer that stayed meets the settled proposal.
    let (kept, gone) = (page("Jane Doe", &[oak], &[]), page("Jane Doe", &[], &[]));
    for (stays, text, answer) in [("--this", &kept, yes), ("--other", &gone, no)] {
        let m = Machines::with(&[(JANE, &page("Jane Doe", &[&oak_asked], &[]))]);
        m.git(".", &["clone", "-q", "remote.git", "three"]);
        m.save("two", &[(JANE, &gone)], &[no, JANE]).is(0);
        m.save("one", &[(JANE, &kept)], &[yes, JANE]).is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        m.kuma("one", &["sync", stays, &keys[0]]).is(0);
        let event = if answer == yes {
            "confirmed"
        } else {
            "rejected"
        };
        let log = m.kuma("one", &["log"]).is(0).out;
        assert_eq!(log.matches(event).count(), 2, "{log}");
        // Without a change of its own, this commit would be the same as that of the other machine.
        let text = text.replace("aliases: []", "aliases: [Three]");
        m.save("three", &[(JANE, &text)], &[answer, JANE]).is(0);
        assert_eq!(m.head("three"), m.remote());
        assert_eq!(m.read("three", JANE), text);
    }

    // A question about one of two proposals does not decide the other one, which moved.
    let m = Machines::with(&[(JANE, &start)]);
    m.save("two", &[(JANE, &gone)], &[no, JANE]).is(0);
    let one = page("Jane Doe", &[oak, ash], &[]);
    m.save("one", &[(JANE, &one)], &[yes, JANE]).is(3);
    let one = page("Jane Doe", &[oak], &[ash]);
    m.save("one", &[(JANE, &one)], &[]).is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    assert_eq!(keys.len(), 1);
    m.kuma("one", &["sync", "--other", &keys[0]]).is(0);
    assert_eq!(m.read("one", JANE), gone);

    // Both said yes to one proposal, and one of them no to another.
    let m = Machines::with(&[(JANE, &start)]);
    let last = page("Jane Doe", &[oak], &[]);
    m.save("two", &[(JANE, &page("Jane Doe", both, &[]))], &[yes, JANE])
        .is(0);
    m.save("two", &[(JANE, &last)], &[no, JANE]).is(0);
    let titled = |text: &str| text.replace("aliases: []", "aliases: [One]");
    let one = titled(&page("Jane Doe", both, &[]));
    m.save("one", &[(JANE, &one)], &[yes, JANE]).is(0);
    assert_eq!(m.read("one", JANE), titled(&last));
}

const OAK: &str = "- 2030-01-06 | Oak. | claude";
const OAK_ASKED: &str = "- 2030-01-06 | Oak. | claude | proposed";
const ASH: &str = "- 2030-01-05 | Ash. | claude";
const ASH_ASKED: &str = "- 2030-01-05 | Ash. | claude | proposed";

/// A save with its exit code, or a sync that keeps one side.
enum Step {
    Save(
        &'static str,
        i32,
        &'static [&'static str],
        Option<&'static str>,
    ),
    Sync(&'static str, &'static str),
}

/// Takes the steps, then saves these lines and their answer on a third machine that has seen none of
/// them. It meets a question exactly when its merge gets a trailer, and keeps its own version.
fn meets_late(
    steps: &[Step],
    (lines, answer): (&[&str], &str),
    trailer: Option<&str>,
    last: &[&str],
) {
    use Step::{Save, Sync};
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[OAK_ASKED, ASH_ASKED], &[]))]);
    m.git(".", &["clone", "-q", "remote.git", "three"]);
    let sync = |store: &str, stays: &str| {
        let keys = m.kuma(store, &["sync"]).keys();
        assert!(keys.len() < 2, "{keys:?}");
        for key in keys {
            m.kuma(store, &["sync", stays, &key]).is(0);
        }
    };
    for step in steps {
        match step {
            Save(store, code, lines, answer) => {
                let text = page("Jane Doe", lines, &[]);
                let options: Vec<&str> = answer.iter().flat_map(|it| [*it, JANE]).collect();
                m.save(store, &[(JANE, &text)], &options).is(*code);
            }
            Sync(store, stays) => sync(store, stays),
        }
    }
    let titled =
        |lines: &[&str]| page("Jane Doe", lines, &[]).replace("aliases: []", "aliases: [Three]");
    let code = if trailer.is_some() { 3 } else { 0 };
    m.save("three", &[(JANE, &titled(lines))], &[answer, JANE])
        .is(code);
    sync("three", "--this");
    assert_eq!(m.read("three", JANE), titled(last));
    assert_eq!(m.head("three"), m.remote());
    let trailer = trailer.map(|word| format!("\n\n{word}: people/jane-doe.md"));
    assert_eq!(
        m.git("three", &["log", "-1", "--format=%B"]),
        format!(
            "Merge the saves of another machine{}",
            trailer.unwrap_or_default()
        )
    );
}

#[test]
fn a_late_machine_meets_the_last_answer_to_each_proposal() {
    const YES: Option<&str> = Some("--yes");
    const NO: Option<&str> = Some("--no");
    use Step::{Save, Sync};
    let disputed = |stays| {
        vec![
            Save("two", 0, &[ASH_ASKED], NO),
            Save("one", 3, &[OAK, ASH_ASKED], YES),
            Sync("one", stays),
        ]
    };
    let mut two_merges = disputed("--this");
    two_merges.extend([
        Sync("two", ""),
        Save("two", 0, &[OAK, ASH], YES),
        Save("one", 3, &[OAK], NO),
        Sync("one", "--this"),
    ]);
    let mixed = || {
        vec![
            Save("two", 0, &[ASH_ASKED], NO),
            Save("two", 0, &[ASH], YES),
            Save("one", 3, &[OAK, ASH_ASKED], YES),
            Save("one", 3, &[OAK], NO),
            Sync("one", "--other"),
        ]
    };
    let mut again = disputed("--other");
    again.extend([
        Save("one", 0, &[OAK_ASKED, ASH_ASKED], None),
        Save("one", 0, &[OAK, ASH_ASKED], YES),
    ]);
    // The lines and the answer of the late machine, the trailer of its merge when it keeps its own
    // version, or none when it meets no question, and the lines at the end.
    let two_merges = &two_merges;
    for (steps, lines, answer, trailer, last) in [
        // The merge about the ash says nothing about the oak.
        (two_merges, &[OAK, ASH_ASKED][..], YES, None, &[OAK][..]),
        (two_merges, &[ASH_ASKED], NO, Some("No"), &[]),
        // A merge that keeps a yes and a no has no trailer. The question shows the ash too.
        (&mixed(), &[OAK, ASH_ASKED], YES, Some("Yes"), &[OAK]),
        (&mixed(), &[OAK_ASKED, ASH], YES, None, &[ASH]),
        // The proposal waits again, also after a merge with the machine that said no.
        (
            &vec![
                Save("two", 0, &[ASH_ASKED], NO),
                Sync("one", ""),
                Save("one", 0, &[OAK_ASKED, ASH_ASKED], None),
                Save("two", 0, &[ASH], YES),
            ],
            &[OAK, ASH_ASKED],
            YES,
            None,
            &[OAK, ASH],
        ),
        // The yes that stayed corrected the words, so only the trailer tells about it.
        (
            &vec![
                Save("two", 0, &[ASH_ASKED], NO),
                Save("one", 3, &["- 2030-01-06 | Elm. | claude", ASH_ASKED], YES),
                Sync("one", "--this"),
            ],
            &[ASH_ASKED],
            NO,
            Some("No"),
            &[ASH_ASKED],
        ),
        // A yes after the merge.
        (&again, &[OAK, ASH_ASKED], YES, None, &[OAK, ASH_ASKED]),
        // A no whose proposal waits again is no answer.
        (
            &vec![
                Save("two", 0, &[ASH_ASKED], NO),
                Save("two", 0, &[OAK_ASKED, ASH_ASKED], None),
            ],
            &[OAK, ASH_ASKED],
            YES,
            None,
            &[OAK, ASH_ASKED],
        ),
    ] {
        meets_late(steps, (lines, answer.unwrap()), trailer, last);
    }
}

#[test]
fn a_question_says_what_each_machine_did() {
    let yes_no = |this: &str, other: &str| {
        format!(
            "  This machine saved the owner's {this} to a proposal, and the other machine the owner's {other}.\n"
        )
    };
    let notes = |m: &Machines, store: &str| -> String {
        let out = m.kuma(store, &["sync"]).is(1).out;
        let notes = out.lines().filter(|line| {
            line.starts_with("  This machine") || line.starts_with("  The other machine")
        });
        notes.flat_map(|line| [line, "\n"]).collect()
    };
    let (start, gone) = (
        page("Jane Doe", &[OAK_ASKED], &[]),
        page("Jane Doe", &[], &[]),
    );
    let kept = page("Jane Doe", &[OAK], &[]);
    let (yes, no) = ((&kept, "--yes"), (&gone, "--no"));
    for (this, other, note) in [
        (yes, no, yes_no("yes", "no")),
        (no, yes, yes_no("no", "yes")),
    ] {
        let m = Machines::with(&[(JANE, &start)]);
        m.save("two", &[(JANE, other.0)], &[other.1, JANE]).is(0);
        m.save("one", &[(JANE, this.0)], &[this.1, JANE]).is(3);
        assert_eq!(notes(&m, "one"), note);
    }

    // The question about the page as a whole says it too, and one about something else does not.
    let titled =
        |text: &str, alias: &str| text.replace("aliases: []", &format!("aliases: [{alias}]"));
    let m = Machines::with(&[(JANE, &start)]);
    m.save("two", &[(JANE, &gone)], &["--no", JANE]).is(0);
    m.save("one", &[(JANE, &kept)], &["--yes", JANE]).is(3);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[OAK]))], &[])
        .is(3);
    assert_eq!(notes(&m, "one"), yes_no("yes", "no"));
    let m = Machines::with(&[(JANE, &start)]);
    m.save("two", &[(JANE, &titled(&gone, "Two"))], &["--no", JANE])
        .is(0);
    m.save("one", &[(JANE, &titled(&kept, "One"))], &["--yes", JANE])
        .is(3);
    let run = m.kuma("one", &["sync"]).is(1);
    assert_eq!(run.keys().len(), 2);
    assert_eq!(notes(&m, "one"), yes_no("yes", "no"));

    // A deletion, with and without a "forget this", seen from both machines.
    let entry = page("Jane Doe", &[], &["- 2030-01-08 | Called. | owner"]);
    for (forgets, this, other) in [
        (
            false,
            "  This machine deleted the file in a save without a \"forget this\".\n",
            "  The other machine deleted the file in a save without a \"forget this\".\n",
        ),
        (
            true,
            "  This machine forgot something in a save that changed this file.\n",
            "  The other machine forgot something in a save that changed this file.\n",
        ),
    ] {
        for deletes_first in [false, true] {
            let m = Machines::with(&[(JANE, &gone)]);
            let erased = m.erased("one");
            let delete = |store: &str| {
                let mut files = vec![(JANE, "")];
                if forgets {
                    files.push(("erased.md", erased.as_str()));
                }
                m.save(store, &files, &[])
            };
            if deletes_first {
                delete("two").is(0);
                m.save("one", &[(JANE, &entry)], &[]).is(3);
                assert_eq!(notes(&m, "one"), other);
            } else {
                m.save("two", &[(JANE, &entry)], &[]).is(0);
                delete("one").is(3);
                assert_eq!(notes(&m, "one"), this);
            }
        }
    }
}

#[test]
fn a_question_names_every_reason_and_no_false_one() {
    const FORGOT: &str = "forgot something in a save that changed this file.";
    const DELETED: &str = "deleted the file in a save without a \"forget this\".";
    const YES_NO: &str = "  This machine saved the owner's yes to a proposal, and the other machine the owner's no.\n";
    const NO_YES: &str = "  This machine saved the owner's no to a proposal, and the other machine the owner's yes.\n";
    let both = page("Jane Doe", &[OAK_ASKED, ASH_ASKED], &[]);
    let jane = |lines: &[&str]| page("Jane Doe", lines, &[]);
    // The notes stand between the question and the two versions.
    let asks = |m: &Machines, notes: &str| {
        let run = m.kuma("one", &["sync"]).is(1);
        let (_, question) = run.out.split_once(" sync --other ").unwrap();
        let (_, rest) = question.split_once('\n').unwrap();
        assert!(
            rest.starts_with(&format!("{notes}  The version of this machine:\n")),
            "{notes:?} in {}",
            run.out
        );
    };

    // Two proposals with opposite answers, on a page that both machines moved lines in.
    let m = Machines::with(&[(JANE, &both)]);
    m.save("two", &[(JANE, &jane(&[ASH_ASKED]))], &["--no", JANE])
        .is(0);
    m.save("two", &[(JANE, &jane(&[ASH]))], &["--yes", JANE])
        .is(0);
    m.save("one", &[(JANE, &jane(&[OAK, ASH_ASKED]))], &["--yes", JANE])
        .is(3);
    m.save("one", &[(JANE, &jane(&[OAK]))], &["--no", JANE])
        .is(3);
    asks(&m, &format!("{NO_YES}{YES_NO}"));

    // Both machines forgot something, and one also said no where the other said yes.
    let m = Machines::with(&[(JANE, &both)]);
    let erased = m.erased("one");
    m.save("two", &[(JANE, &jane(&[ASH_ASKED]))], &["--no", JANE])
        .is(0);
    m.save("two", &[(JANE, &jane(&[])), ("erased.md", &erased)], &[])
        .is(0);
    m.save("one", &[(JANE, &jane(&[OAK, ASH_ASKED]))], &["--yes", JANE])
        .is(3);
    m.save("one", &[(JANE, &jane(&[OAK])), ("erased.md", &erased)], &[])
        .is(3);
    asks(
        &m,
        &format!("  This machine {FORGOT}\n  The other machine {FORGOT}\n{YES_NO}"),
    );

    // One machine deleted the page, and the other one forgot a line in it.
    let m = Machines::with(&[(JANE, &jane(&["- 2030-01-04 | Owes money. | owner"]))]);
    let erased = m.erased("one");
    m.save("two", &[(JANE, &jane(&[])), ("erased.md", &erased)], &[])
        .is(0);
    m.save("one", &[(JANE, "")], &["--yes", JANE]).is(3);
    asks(
        &m,
        &format!("  This machine {DELETED}\n  The other machine {FORGOT}\n"),
    );

    // A save with a "forget this" deleted the page, which the other machine did not change.
    let debt = "- 2030-01-04 | Owes money. | owner";
    let john = |lines: &[&str]| page("John Roe", lines, &[]);
    let m = Machines::with(&[(JANE, &jane(&[debt])), (JOHN, &john(&[debt]))]);
    let erased = m.erased("one");
    m.save("two", &[(JOHN, &john(&[]))], &["--yes", JOHN]).is(0);
    m.save("one", &[(JANE, ""), ("erased.md", &erased)], &[])
        .is(3);
    asks(&m, &format!("  This machine {FORGOT}\n"));

    // A machine that never had the page did not delete it.
    let m = Machines::with(&[(JANE, &jane(&[OAK_ASKED]))]);
    let john = john(&[OAK_ASKED]);
    m.save("two", &[(JANE, &jane(&[])), (JOHN, &john)], &[])
        .is(0);
    m.save("one", &[(JANE, &jane(&[]))], &["--no", JANE]).is(3);
    asks(&m, "");
}

#[test]
fn a_yes_is_recorded_when_another_question_is_open() {
    // The role and the proposal share only the word "a", so they look like versions of one line.
    let text = |role: &str, entries: &[&str]| {
        page("Jane Doe", &[], entries).replace(
            "## Role\n",
            &format!("## Role\n\n- 2030-01-02 | {role} | owner\n"),
        )
    };
    let line = "- 2030-01-03 | Prefers a call to a mail. | claude";
    let asked = format!("{line} | proposed");
    let m = Machines::with(&[(JANE, &text("Carpenter.", &[&asked]))]);
    m.save("two", &[(JANE, &text("Carpenter.", &[]))], &["--no", JANE])
        .is(0);
    m.save(
        "two",
        &[(JANE, &text("Carpenter from Oslo.", &[]))],
        &["--yes", JANE],
    )
    .is(0);
    m.save(
        "one",
        &[(JANE, &text("Carpenter.", &[line]))],
        &["--yes", JANE],
    )
    .is(3);
    m.save(
        "one",
        &[(JANE, &text("A carpenter.", &[line]))],
        &["--yes", JANE],
    )
    .is(3);
    let run = m.kuma("one", &["sync"]).is(1);
    let keys = run.keys();
    // Only the question that shows the proposal names the yes and the no.
    let (_, entries) = run.out.split_once("the section \"Entries\"").unwrap();
    assert_eq!(run.out.matches("the owner's yes to a proposal").count(), 1);
    assert!(entries.contains("the owner's yes to a proposal"));
    m.kuma("one", &["sync", "--other", &keys[0], "--this", &keys[1]])
        .is(0);
    assert_eq!(m.read("one", JANE), text("Carpenter from Oslo.", &[line]));
    assert_eq!(
        m.git("one", &["log", "-1", "--format=%B"]),
        "Merge the saves of another machine\n\nYes: people/jane-doe.md"
    );
}

#[test]
fn the_question_that_shows_a_moved_yes_decides_the_answer() {
    let text = |agreed: &[&str], topics: &str| {
        page("Jane Doe", agreed, &[]).replace("## Topics\n", &format!("## Topics\n\n{topics}\n"))
    };
    let cash = "- 2030-01-06 | Pays in cash. | owner";
    for (agreed, topics, trailer) in [
        ("--this", "--this", "Yes"),
        ("--other", "--this", "Yes"),
        ("--this", "--other", "No"),
        ("--other", "--other", "No"),
    ] {
        let m = Machines::with(&[(JANE, &text(&[OAK_ASKED], "Some text."))]);
        m.save("two", &[(JANE, &text(&[], "Some text."))], &["--no", JANE])
            .is(0);
        m.save(
            "two",
            &[(JANE, &text(&[cash], "Some text two."))],
            &["--yes", JANE],
        )
        .is(0);
        m.save(
            "one",
            &[(JANE, &text(&[OAK], "Some text."))],
            &["--yes", JANE],
        )
        .is(3);
        let moved = format!("Some text one.\n\n{OAK}");
        m.save("one", &[(JANE, &text(&[], &moved))], &["--yes", JANE])
            .is(3);
        let run = m.kuma("one", &["sync"]).is(1);
        assert_eq!(run.out.matches("the owner's yes to a proposal").count(), 1);
        let keys = run.keys();
        m.kuma("one", &["sync", agreed, &keys[0], topics, &keys[1]])
            .is(0);
        assert_eq!(
            m.git("one", &["log", "-1", "--format=%B"]),
            format!("Merge the saves of another machine\n\n{trailer}: people/jane-doe.md"),
            "{agreed} {topics}"
        );
    }
}

#[test]
fn an_older_fact_in_the_same_words_does_not_decide_an_answer() {
    const OLD: &str = "- 2029-12-01 | Oak. | claude";
    let text = |agreed: &[&str], topics: &str| {
        page("Jane Doe", agreed, &[])
            .replace("## Topics\n", &format!("## Topics\n\n{topics}\n\n{OLD}\n"))
    };
    let yes = ["--yes", JANE];
    let cash = "- 2030-01-06 | Pays in cash. | owner";
    let table = "- 2030-01-06 | Oak table. | claude";
    // The machine with the no keeps the older fact, or takes it away too.
    for (confirmed, kept) in [(OAK, OLD), (table, OLD), (OAK, ""), (table, "")] {
        for (agreed, topics, trailer) in [("--this", "--other", "Yes"), ("--other", "--this", "No")]
        {
            let m = Machines::with(&[]);
            m.save("two", &[(JANE, &text(&[OAK_ASKED], "Some text."))], &yes)
                .is(0);
            m.kuma("one", &["sync"]).is(0);
            m.save("two", &[(JANE, &text(&[], "Some text."))], &["--no", JANE])
                .is(0);
            m.save(
                "two",
                &[(JANE, &text(&[cash], "Some text two.").replace(OLD, kept))],
                &yes,
            )
            .is(0);
            m.save("one", &[(JANE, &text(&[confirmed], "Some text."))], &yes)
                .is(3);
            m.save(
                "one",
                &[(JANE, &text(&[confirmed], "Some text one."))],
                &yes,
            )
            .is(3);
            let run = m.kuma("one", &["sync"]).is(1);
            let (first, last) = run.out.split_once("the section \"Topics\"").unwrap();
            assert!(first.contains("the owner's yes to a proposal"));
            assert!(!last.contains("the owner's yes to a proposal"));
            let keys = run.keys();
            m.kuma("one", &["sync", agreed, &keys[0], topics, &keys[1]])
                .is(0);
            assert_eq!(
                m.git("one", &["log", "-1", "--format=%B"]),
                format!("Merge the saves of another machine\n\n{trailer}: people/jane-doe.md"),
                "{confirmed} {kept:?} {agreed} {topics}"
            );
        }
    }
}

#[test]
fn a_proposal_in_the_same_words_does_not_decide_an_answer() {
    let both = |oak: &[&str], old: &[&str]| page("Jane Doe", oak, old);
    let (asked, old) = (
        "- 2030-01-05 | Oak. | claude | proposed",
        "- 2030-01-05 | Oak. | claude",
    );
    for (answer, trailer) in [("--this", "Yes"), ("--other", "No")] {
        let m = Machines::with(&[(JANE, &both(&[OAK_ASKED], &[asked]))]);
        m.save("two", &[(JANE, &both(&[], &[asked]))], &["--no", JANE])
            .is(0);
        m.save("one", &[(JANE, &both(&[OAK], &[old]))], &["--yes", JANE])
            .is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        assert_eq!(keys.len(), 1);
        m.kuma("one", &["sync", answer, &keys[0]]).is(0);
        assert_eq!(
            m.git("one", &["log", "-1", "--format=%B"]),
            format!("Merge the saves of another machine\n\n{trailer}: people/jane-doe.md")
        );
    }
}

#[test]
fn a_later_fact_in_the_same_words_does_not_decide_an_answer() {
    let later = "- 2030-01-08 | Oak. | claude";
    let jane = |agreed: &[&str], entries: &[&str]| page("Jane Doe", agreed, entries);
    let yes = ["--yes", JANE];
    for (answer, trailer) in [("--this", "Yes"), ("--other", "No")] {
        let m = Machines::with(&[(JANE, &jane(&[OAK_ASKED], &[]))]);
        m.save("two", &[(JANE, &jane(&[], &[]))], &["--no", JANE])
            .is(0);
        m.save("one", &[(JANE, &jane(&[OAK], &[]))], &yes).is(3);
        m.save("one", &[(JANE, &jane(&[OAK], &[later]))], &yes)
            .is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        assert_eq!(keys.len(), 1);
        m.kuma("one", &["sync", answer, &keys[0]]).is(0);
        assert_eq!(
            m.git("one", &["log", "-1", "--format=%B"]),
            format!("Merge the saves of another machine\n\n{trailer}: people/jane-doe.md")
        );
    }
}

#[test]
fn a_yes_stays_with_its_line_when_no_question_shows_it() {
    let yes = ["--yes", JANE];
    let cash = "- 2030-01-06 | Pays in cash. | owner";
    let card = "- 2030-01-06 | Pays by card. | owner";
    for answer in ["--this", "--other"] {
        let m = Machines::with(&[(JANE, &page("Jane Doe", &[OAK_ASKED], &[]))]);
        m.save(
            "two",
            &[(JANE, &page("Jane Doe", &[], &[]))],
            &["--no", JANE],
        )
        .is(0);
        m.save("two", &[(JANE, &page("Jane Doe", &[cash], &[]))], &[])
            .is(0);
        m.save("one", &[(JANE, &page("Jane Doe", &[OAK], &[]))], &yes)
            .is(3);
        m.save("one", &[(JANE, &page("Jane Doe", &[card], &[OAK]))], &[])
            .is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        m.kuma("one", &["sync", answer, &keys[0]]).is(0);
        assert!(m.read("one", JANE).contains(OAK));
        assert_eq!(
            m.git("one", &["log", "-1", "--format=%B"]),
            "Merge the saves of another machine\n\nYes: people/jane-doe.md"
        );
    }
}

#[test]
fn an_answer_does_not_outlive_its_join() {
    let (m, _) = disputed();
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    m.kuma("one", &["sync", "--this", &keys[0]]).is(1);
    // Someone joins the two by hand, and the same two values meet again.
    m.git("one", &["reset", "-q", "--hard", "@{upstream}"]);
    let text = |m: &Machines, alias: &str| {
        let text = m.read("two", JANE);
        let line = text
            .lines()
            .find(|line| line.starts_with("aliases: "))
            .unwrap()
            .to_owned();
        text.replace(&line, &format!("aliases: [{alias}]"))
    };
    m.save("two", &[(JANE, &text(&m, "none"))], &[]).is(0);
    m.kuma("one", &["sync"]).is(0);
    m.save("two", &[(JANE, &text(&m, "twice"))], &[]).is(0);
    m.save("one", &[(JANE, &text(&m, "once"))], &[]).is(3);
    assert_eq!(m.kuma("one", &["sync"]).is(1).keys()[0], keys[0]);
}

#[test]
fn a_rejected_push_keeps_the_answers_and_a_new_answer_replaces_an_old_one() {
    let (m, _) = disputed();
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    m.kuma("one", &["sync", "--other", &keys[0]]).is(1);
    // A command with an answer to no question keeps none of its answers.
    m.kuma("one", &["sync", "--this", &keys[1], "--this", "0000000000"])
        .is(1)
        .says("no question has the key 0000000000, so no answer was taken");
    assert_eq!(m.kuma("one", &["sync"]).is(1).keys(), [keys[1].clone()]);
    m.write(".", "remote.git/hooks/pre-receive", "#!/bin/sh\nexit 1\n");
    make_executable(&m.path("remote.git/hooks/pre-receive"));
    m.kuma("one", &["sync", "--this", &keys[0], "--this", &keys[1]])
        .is(3);
    fs::remove_file(m.path("remote.git/hooks/pre-receive")).unwrap();
    m.kuma("one", &["sync"]).is(0);
    let text = m.read("one", JANE);
    assert!(
        text.contains("aliases: [once]") && text.contains("Called once."),
        "{text}"
    );

    m.kuma("one", &["sync", "--this", &keys[0]])
        .is(1)
        .says("no question has the key ");
}

#[test]
fn each_file_and_each_section_has_a_key_of_its_own() {
    let sections = |state: &str| {
        let line = format!("- 2030-01-05 | Called {state}. | owner");
        page("Jane Doe", &[&line], &[&line])
    };
    let john = |state: &str| sections(state).replace("title: Jane Doe", "title: John Roe");
    let m = Machines::with(&[(JANE, &sections("late")), (JOHN, &john("late"))]);
    let yes = ["--yes", JANE, "--yes", JOHN];
    m.save(
        "two",
        &[(JANE, &sections("twice")), (JOHN, &john("twice"))],
        &yes,
    )
    .is(0);
    m.save(
        "one",
        &[(JANE, &sections("once")), (JOHN, &john("once"))],
        &yes,
    )
    .is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    let different: BTreeSet<&String> = keys.iter().collect();
    assert_eq!((keys.len(), different.len()), (4, 4));
}

#[test]
fn an_edit_meets_a_deletion_also_when_git_joins_them() {
    let old = "- 2030-01-03 | Lives in Oslo. | owner";
    let new = "- 2030-01-09 | Lives in Oslo, near the harbor. | owner";
    for (answer, first) in [("--this", vec![new]), ("--other", vec![])] {
        let m = Machines::with(&[(JANE, &sheds(&[], &[old]))]);
        let yes = ["--yes", JANE];
        m.save("two", &[(JANE, &sheds(&[], &[]))], &yes).is(0);
        m.save("one", &[(JANE, &sheds(&[new], &[]))], &yes).is(3);
        let keys = m.kuma("one", &["sync"]).is(1).keys();
        m.kuma("one", &["sync", answer, &keys[0]]).is(0);
        assert_eq!(m.read("one", JANE), sheds(&first, &[]));
    }
}

#[test]
fn an_answer_to_a_file_of_another_type_holds_only_for_its_bytes() {
    let m = Machines::with(&[(".gitattributes", "# old\n")]);
    let push = |text: &str| {
        m.commit("two", &[(".gitattributes", text)], "By hand");
        m.git("two", &["push", "-q"]);
    };
    push("# two 1\n");
    m.commit("one", &[(".gitattributes", "# one\n")], "By hand");
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    push("# two 2\n");
    let run = m.kuma("one", &["sync", "--other", &keys[0]]).is(1);
    assert_ne!(run.keys(), keys);
}

// Two new files with one name.

/// Machines that both saved a new page of Jane Doe, the second one first. The page of the first
/// machine ends in `line`.
fn two_janes(m: &Machines, line: &str) -> (String, String) {
    let one = page("Jane Doe", &[], &[line]);
    let two = page("Jane Doe", &[], &["- 2030-01-08 | Fixed the roof. | owner"]);
    m.save("two", &[(JANE, &two)], &[]).is(0);
    (one, two)
}

#[test]
fn a_new_item_gets_the_next_name_when_another_machine_took_it() {
    let m = Machines::with(&[]);
    let kim = page("Kim Poe", &[], &[]).replace(
        "## Topics\n",
        "## Topics\n\nA friend of [Jane](jane-doe.md).\n",
    );
    let (jane, other_jane) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
    m.save("two", &[("people/kim-poe.md", &kim)], &[]).is(0);
    let john = page(
        "John Roe",
        &["- 2030-01-06 | Wrote `people/jane-doe.md` and people/jane-doe.md. | people/jane-doe.md"],
        &[],
    )
    .replace("rests_on: []", "rests_on: [people/jane-doe.md]")
    .replace(
        "## Topics\n",
        "## Topics\n\nKnows [jane-doe.md](jane-doe.md#role), [her](../people/jane-doe.md \"Jane\") and [Jane][1].\n\n[1]: jane-doe.md\n",
    );
    let core = m.core("Ask [Jane Doe](people/jane-doe.md).");
    m.save(
        "one",
        &[(JANE, &jane), (JOHN, &john), ("hot.md", &core)],
        &["--yes", JOHN],
    )
    .is(0)
    .prints("people/jane-doe.md: another machine saved another file under this name, so the one of this machine gets the name people/jane-doe-2.md; ");

    assert_eq!(m.head("one"), m.remote());
    assert_eq!(m.status("one"), "");
    assert_eq!(m.read("one", JANE), other_jane);
    assert_eq!(m.read("one", "people/jane-doe-2.md"), jane);
    assert_eq!(m.read("one", "people/kim-poe.md"), kim);
    assert_eq!(
        m.read("one", "hot.md"),
        m.core("Ask [Jane Doe](people/jane-doe-2.md).")
    );
    let john = m.read("one", JOHN);
    for text in [
        "rests_on: [people/jane-doe-2.md]",
        "Knows [jane-doe.md](jane-doe-2.md#role), [her](../people/jane-doe-2.md \"Jane\") and [Jane][1].",
        "[1]: jane-doe-2.md\n",
        "- 2030-01-06 | Wrote `people/jane-doe.md` and people/jane-doe.md. | people/jane-doe-2.md\n",
    ] {
        assert!(john.contains(text), "no {text:?} in {john}");
    }
    m.kuma("one", &["check"]).is(0);
    m.kuma("two", &["sync"]).is(0);
    assert_eq!(m.head("two"), m.remote());
}

#[test]
fn a_new_name_is_one_that_nobody_holds() {
    let second = "people/jane-doe-2.md";
    let another = page("Jane Doe", &[], &["- 2030-01-05 | Another one. | owner"]);
    for holder in ["both", "two", "nobody saved"] {
        let files = [(second, another.as_str())];
        let m = Machines::with(if holder == "both" { &files } else { &[] });
        let (jane, _) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
        if holder == "two" {
            m.save("two", &files, &[]).is(0);
        } else if holder == "nobody saved" {
            m.write("one", second, &another);
        }
        m.save("one", &[(JANE, &jane)], &[]).is(0);
        assert_eq!(m.read("one", second), another, "{holder}");
        assert_eq!(m.read("one", "people/jane-doe-3.md"), jane, "{holder}");
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn a_new_name_is_not_one_that_both_machines_deleted() {
    let second = "people/jane-doe-2.md";
    let m = Machines::with(&[(second, &page("Jane Doe", &[], &[]))]);
    let (jane, _) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
    m.save("two", &[(second, "")], &[]).is(0);
    m.save("one", &[(second, ""), (JANE, &jane)], &[]).is(0);
    assert_eq!(m.read("one", "people/jane-doe-3.md"), jane);
    assert!(!m.path("one").join(second).exists());
}

/// Machine one lost its page of the name to machine two, and its folder did not move after the push.
fn behind_the_new_name(m: &Machines) -> [String; 2] {
    let pages = [
        "- 2030-01-06 | Likes oak. | owner",
        "- 2030-01-05 | Likes ash. | owner",
    ]
    .map(|line| page("Jane Doe", &[line], &[]));
    m.save("two", &[(JANE, &pages[1])], &[]).is(0);
    m.save("one", &[(JANE, &pages[0])], &[]).is(0);
    // The commit before the join, as after a crash between the push and the move.
    m.git("one", &["reset", "--quiet", "--hard", "HEAD^1^1"]);
    pages
}

/// `text` with a line at the top of "Agreed".
fn agreed(text: &str, line: &str) -> String {
    text.replace("## Agreed\n\n", &format!("## Agreed\n\n{line}\n"))
}

const SECOND_JANE: &str = "people/jane-doe-2.md";

#[test]
fn an_edit_follows_the_new_name_that_the_remote_holds() {
    for takes_the_name in [false, true] {
        let m = Machines::with(&[]);
        let [first, other] = behind_the_new_name(&m);
        let edited = agreed(&first, "- 2030-01-08 | Moved to Oslo. | owner");
        let link = "- 2030-01-08 | [Jane](jane-doe.md) called. | owner";
        let john = page("John Roe", &[link], &[]);
        let third = page("Jane Doe", &["- 2030-01-07 | Is a third one. | owner"], &[]);
        let older = |page: &str, what: &str| history(what).replace(JANE, page);
        let (of_jane, of_third) = (older(JANE, "Jane"), older(SECOND_JANE, "the third"));
        let mut files = vec![
            (JANE, edited.as_str()),
            (JOHN, john.as_str()),
            ("history/people-jane-doe-1.md", &of_jane),
        ];
        if takes_the_name {
            files.push((SECOND_JANE, &third));
            files.push(("history/people-jane-doe-2-1.md", &of_third));
        }
        m.save("one", &files, &[])
            .is(0)
            .prints("people/jane-doe.md: another machine saved another file under this name, so the one of this machine gets the name people/jane-doe-2.md");
        assert_eq!(m.read("one", JANE), other);
        assert_eq!(m.read("one", SECOND_JANE), edited);
        assert_eq!(
            m.read("one", JOHN),
            john.replace("jane-doe.md", "jane-doe-2.md")
        );
        let histories: Vec<String> = fs::read_dir(m.path("one/history"))
            .unwrap()
            .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
            .collect();
        let has = |what: &str, page: &str| {
            let mut texts = histories.iter();
            texts.any(|text| text.contains(what) && text.contains(&format!("page: {page}\n")))
        };
        assert!(has("Jane", SECOND_JANE), "{histories:?}");
        if takes_the_name {
            assert_eq!(m.read("one", "people/jane-doe-2-2.md"), third);
            assert!(has("the third", "people/jane-doe-2-2.md"), "{histories:?}");
        }
        assert_eq!(m.head("one"), m.remote());
        assert_eq!(m.status("one"), "");
    }
}

#[test]
fn forgetting_a_line_of_a_page_with_a_new_name_leaves_the_other_page_alone() {
    let m = Machines::with(&[]);
    let [_, other] = behind_the_new_name(&m);
    let erased = m.erased("one");
    let empty = page("Jane Doe", &[], &[]);
    m.save("one", &[(JANE, &empty), ("erased.md", &erased)], &[])
        .is(0);
    assert_eq!(m.read("one", JANE), other);
    assert_eq!(m.read("one", SECOND_JANE), empty);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_forgotten_line_of_a_page_with_a_new_name_is_a_question_only_there() {
    let forgets = "The other machine forgot something in a save that changed this file.";
    for (path, asks) in [(JANE, false), (SECOND_JANE, true)] {
        let m = Machines::with(&[]);
        behind_the_new_name(&m);
        m.kuma("two", &["sync"]).is(0);
        let erased = m.erased("one");
        let empty = page("Jane Doe", &[], &[]);
        m.save("one", &[(JANE, &empty), ("erased.md", &erased)], &[])
            .is(0);
        let line = "- 2030-01-09 | Oak is what Jane likes. | owner";
        let edited = agreed(&m.read("two", path), line);
        m.save("two", &[(path, &edited)], &[])
            .is(if asks { 3 } else { 0 });
        let asked = m.kuma("two", &["sync"]).is(i32::from(asks));
        assert_eq!(asked.out.contains(forgets), asks, "{path}: {}", asked.out);
    }
}

#[test]
fn a_new_name_can_be_that_of_a_page_that_was_deleted() {
    let senior = "- 2030-01-01 | Bakes bread. | owner";
    let start = "- 2030-01-02 | Is ill. | owner";
    let text = |line: &str| page("Jane Doe", &[line], &[]);
    let old = page("Jane Doe", &[start, senior], &[]);
    let m = Machines::with(&[(JANE, &old), (SECOND_JANE, &text(senior))]);
    m.git(".", &["clone", "-q", "remote.git", "three"]);
    let erased = m.erased("one");
    m.save("one", &[(JANE, &text(senior)), ("erased.md", &erased)], &[])
        .is(0);
    let yes = ["--yes", JANE, "--yes", SECOND_JANE];
    m.save("one", &[(JANE, ""), (SECOND_JANE, "")], &yes).is(0);
    m.kuma("two", &["sync"]).is(0);
    m.save(
        "two",
        &[(JANE, &text("- 2030-01-05 | Flies. | owner"))],
        &[],
    )
    .is(0);
    m.save(
        "one",
        &[(JANE, &text("- 2030-01-06 | Nurses. | owner"))],
        &[],
    )
    .is(0);
    assert!(m.read("one", SECOND_JANE).contains("Nurses"));

    // Machine three still holds both old pages.
    let debt = page(
        "Jane Doe",
        &["- 2030-01-08 | Has a debt. | owner", senior],
        &[],
    );
    let more = page(
        "Jane Doe",
        &["- 2030-01-08 | Moved to Oslo. | owner", start, senior],
        &[],
    );
    m.save("three", &[(SECOND_JANE, &debt), (JANE, &more)], &[])
        .is(3);
    let asked = m.kuma("three", &["sync"]).is(1);
    assert_eq!(asked.keys().len(), 2, "{}", asked.out);
    let made = "The other machine deleted the file and made another one under its name.";
    assert_eq!(asked.out.matches(made).count(), 2, "{}", asked.out);
    let forgets = "The other machine forgot something in a save that changed this file.";
    let old_page = asked.out.find(&format!("{JANE}: both machines")).unwrap();
    let found: Vec<usize> = asked.out.match_indices(forgets).map(|(at, _)| at).collect();
    assert!(found.len() == 1 && found[0] > old_page, "{}", asked.out);
}

#[test]
fn any_number_of_files_can_get_another_name() {
    let m = Machines::with(&[]);
    // Their names together are longer than Linux takes in one argument.
    let name = |number: u16| format!("people/{}-of-person-{number}.md", "long-name".repeat(23));
    for store in ["two", "one"] {
        for number in 0..300 {
            let line = format!("- 2030-01-05 | Is number {number} of {store}. | owner");
            let title = format!("Person {number}");
            m.write(store, &name(number), &page(&title, &[&line], &[]));
        }
        m.git(store, &["add", "people"]);
        m.git(store, &["commit", "-q", "--no-verify", "-m", "People"]);
        m.kuma(store, &["sync"]).is(0);
    }
    let new = name(299).replace(".md", "-2.md");
    assert!(m.read("one", &name(299)).contains("Is number 299 of two."));
    assert!(m.read("one", &new).contains("Is number 299 of one."));
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_page_that_is_deleted_behind_its_new_name_gets_no_message() {
    let m = Machines::with(&[]);
    let [_, other] = behind_the_new_name(&m);
    let saved = m.save("one", &[(JANE, "")], &["--yes", JANE]).is(0);
    assert!(!saved.out.contains(SECOND_JANE), "{}", saved.out);
    assert_eq!(m.read("one", JANE), other);
    assert!(!m.path("one").join(SECOND_JANE).exists());
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_commit_with_the_message_of_a_new_name_is_joined_like_any_other() {
    let start = "- 2030-01-05 | Likes ash. | owner";
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[start], &[]))]);
    let two = "- 2030-01-07 | Has a dog. | owner";
    fs::write(
        m.path("two").join(JANE),
        page("Jane Doe", &[two, start], &[]),
    )
    .unwrap();
    let message = "Give a file another name, because another machine took it first";
    m.git("two", &["commit", "--quiet", "--all", "-m", message]);
    m.git("two", &["push", "--quiet"]);
    let one = "- 2030-01-08 | Moved to Oslo. | owner";
    m.save("one", &[(JANE, &page("Jane Doe", &[one, start], &[]))], &[])
        .is(0);
    assert_eq!(lines_of(&m.read("one", JANE)), [one, two, start]);
}

#[test]
fn a_page_that_a_new_name_changes_a_lot_is_followed_too() {
    let john = page("John Roe", &[], &[]);
    let lines = |number: u8, file: &str| -> Vec<String> {
        let line = |day| format!("- 2030-01-0{day} | {number}{day} | people/{file}.md");
        (1..=9).rev().map(line).collect()
    };
    let jane = |lines: &[String]| {
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        page("Jane Doe", &lines, &[])
    };
    let m = Machines::with(&[]);
    let two = page("Jane Doe", &["- 2030-01-05 | Likes ash. | owner"], &[]);
    let other_john = john.replace(
        "## Entries\n",
        "## Entries\n\n- 2030-01-01 | By two. | owner\n",
    );
    m.save("two", &[(JANE, &two), (JOHN, &other_john)], &[])
        .is(0);
    let first = jane(&lines(1, "john-roe"));
    m.save("one", &[(JANE, &first), (JOHN, &john)], &["--yes", JANE])
        .is(0);
    // Git calls a page a new one when most of its lines changed.
    let options = ["diff-tree", "--find-renames", "--name-status", "-r"];
    let changes = m.git("one", &[&options[..], &["HEAD^1^1", "HEAD^1"]].concat());
    assert!(changes.contains(&format!("A\t{SECOND_JANE}")), "{changes}");
    m.git("one", &["reset", "--quiet", "--hard", "HEAD^1^1"]);
    let line = "- 2030-01-09 | Moved to Oslo. | owner";
    m.save("one", &[(JANE, &agreed(&first, line))], &[]).is(0);
    assert_eq!(m.read("one", JANE), two);
    assert_eq!(
        m.read("one", SECOND_JANE),
        agreed(&jane(&lines(1, "john-roe-2")), line)
    );
}

#[test]
fn a_folder_that_stays_behind_twice_follows_the_new_name_again() {
    let m = Machines::with(&[]);
    let [first, other] = behind_the_new_name(&m);
    let oslo = agreed(&first, "- 2030-01-08 | Moved to Oslo. | owner");
    m.save("one", &[(JANE, &oslo)], &[]).is(0);
    m.git("one", &["reset", "--quiet", "--hard", "HEAD^1^1"]);
    let hamar = agreed(&first, "- 2030-01-08 | Moved to Hamar instead. | owner");
    m.save("one", &[(JANE, &hamar)], &["--yes", JANE]).is(0);
    assert_eq!(m.read("one", JANE), other);
    assert_eq!(m.read("one", SECOND_JANE), hamar);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_new_name_is_no_deletion_of_the_old_one() {
    let m = Machines::with(&[]);
    m.save(
        "two",
        &[(
            JANE,
            &page("Jane Doe", &["- 2030-01-05 | Likes ash. | owner"], &[]),
        )],
        &[],
    )
    .is(0);
    m.save(
        "one",
        &[(
            JANE,
            &page("Jane Doe", &["- 2030-01-06 | Likes oak. | owner"], &[]),
        )],
        &[],
    )
    .is(0);
    for (name, line) in [
        ("one", "- 2030-01-08 | Moved to Oslo. | owner"),
        ("two", "- 2030-01-09 | Has a dog. | owner"),
    ] {
        let text = agreed(&m.read(name, JANE), line);
        m.save(name, &[(JANE, &text)], &[]).is(0);
    }
    assert_eq!(
        lines_of(&m.read("two", JANE)),
        [
            "- 2030-01-09 | Has a dog. | owner",
            "- 2030-01-08 | Moved to Oslo. | owner",
            "- 2030-01-05 | Likes ash. | owner"
        ]
    );
}

#[test]
fn a_new_name_is_announced_before_the_file_has_it() {
    let (m, _) = broken();
    let kim = "people/kim-poe.md";
    let line = |name: &str| {
        page(
            "Kim Poe",
            &[],
            &[&format!("- 2030-01-07 | By {name}. | owner")],
        )
    };
    m.save("two", &[(kim, &line("two"))], &[]).is(0);
    let name = "gets the name people/kim-poe-2.md; ";
    let later = format!("{name}it has that name once the changes of both machines are joined\n");
    m.save("one", &[(kim, &line("one"))], &[])
        .is(3)
        .prints(&later);
    assert_eq!(m.read("one", kim), line("one"));
    m.kuma("one", &["sync", "--correct"])
        .is(1)
        .prints(&format!("{name}read both, "));
    assert_eq!(m.read("one", "people/kim-poe-2.md"), line("one"));
}

#[test]
fn three_machines_keep_their_items_of_one_name() {
    let m = Machines::with(&[]);
    m.git(".", &["clone", "-q", "remote.git", "three"]);
    let names = ["one", "two", "three"];
    let text = |name: &str| {
        let line = format!("- 2030-01-07 | Saved by {name}. | owner");
        page("Jane Doe", &[], &[&line])
    };
    for name in names {
        m.save(name, &[(JANE, &text(name))], &[]).is(0);
    }
    m.kuma("one", &["sync"]).is(0);
    let files = [JANE, "people/jane-doe-2.md", "people/jane-doe-3.md"];
    for (name, file) in names.into_iter().zip(files) {
        assert_eq!(m.read("one", file), text(name));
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
            let args = [&args[..], &["--summary", &summary, "--file", file]].concat();
            m.kuma(name, &args).is(0);
            let files = ["sources/2030-01-10-note.md", "sources/2030-01-10-note.txt"];
            m.kuma(name, &["save", files[0], files[1]]).is(0);
        }
        assert_eq!(m.head("one"), m.remote());
        assert_eq!(m.read("one", "sources/2030-01-10-note.txt"), texts[1]);
        assert_eq!(m.read("one", "sources/2030-01-10-note-2.txt"), texts[0]);
        let item = m.read("one", "sources/2030-01-10-note-2.md");
        assert!(
            item.contains("\nfile: sources/2030-01-10-note-2.txt\n")
                && item.contains("Kept by one."),
            "{item}"
        );
        m.kuma("one", &["check"]).is(0);
    }
}

#[test]
fn history_items_keep_their_order_under_a_new_name() {
    let m = Machines::with(&[]);
    let (jane, _) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
    let name = |number: usize| format!("history/people-jane-doe-{number}.md");
    let items: Vec<_> = (1..=10)
        .map(|number| (name(number), history(&format!("number {number}"))))
        .collect();
    let mut files: Vec<(&str, &str)> = items.iter().map(|(a, b)| (&**a, &**b)).collect();
    files.push((JANE, &jane));
    m.save("one", &files, &[]).is(0);
    for number in [1, 2, 10] {
        let text = m.read("one", &format!("history/people-jane-doe-2-{number}.md"));
        assert!(text.contains(&format!("by number {number}.")), "{text}");
    }
}

#[test]
fn the_command_that_joins_names_an_answer_that_led_to_another_question() {
    let shed = "- 2030-01-05 | Likes oak. | owner | proposed";
    let kim = "people/kim-poe.md";
    let m = Machines::with(&[
        (JANE, &page("Jane Doe", &[], &[shed])),
        (JOHN, &page("John Roe", &[], &[])),
        (kim, &page("Kim Poe", &[], &[])),
    ]);
    let jane = page("Jane Doe", &[], &[]);
    let john = |lines: &[&str], alias: &str| {
        page("John Roe", &[], lines).replace("aliases: []", &format!("aliases: [{alias}]"))
    };
    m.save(
        "two",
        &[(JANE, &jane), (JOHN, &john(&[shed], "Two")), (kim, "")],
        &[],
    )
    .is(0);
    let john = john(&[], "One").replace("rests_on: []", "rests_on: [people/kim-poe.md]");
    m.save("one", &[(JANE, &jane), (JOHN, &john)], &["--no", JANE])
        .is(3);
    let first = m.kuma("one", &["sync"]).is(1).keys();
    let second = m.kuma("one", &["sync", "--this", &first[0]]).is(1).keys();
    assert_ne!(first, second);
    let run = m.kuma("one", &["sync", "--this", &second[0]]).is(1);
    let (_, command) = run.err.split_once("run kuma ").unwrap();
    let (command, _) = command.split_once(" to correct").unwrap();
    let args: Vec<&str> = command.split(' ').collect();
    for key in [&first[0], &second[0]] {
        assert_eq!(command.matches(key.as_str()).count(), 1, "{command}");
    }
    m.kuma("one", &args)
        .is(1)
        .prints("people/john-roe.md:9: [K006]")
        .says(HELD);
}

#[test]
fn a_raw_file_gets_another_name_also_when_its_item_keeps_its_own() {
    let m = Machines::with(&[]);
    let raw = "sources/2030-01-10-note.txt";
    for (name, item) in [("two", "two"), ("one", "mine")] {
        let file = m.path(&format!("{name}.txt"));
        fs::write(&file, name).unwrap();
        let args = ["new", "source", "--title", "Note", "--origin", "owner"];
        let file = ["--summary", "A note.", "--file", file.to_str().unwrap()];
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
        item.contains("\nfile: sources/2030-01-10-note-2.txt\n"),
        "{item}"
    );
    assert_eq!(m.head("one"), m.remote());
}

/// A history item of Jane Doe.
fn history(name: &str) -> String {
    format!(
        "---\ntype: history\ntitle: Jane Doe, older\nsummary: Older lines.\ncreated: 2030-01-10\nupdated: 2030-01-10\norigin: owner\npage: {JANE}\n---\n\n## Entries\n\n- 2029-01-07 | Saved by {name}. | owner\n"
    )
}

#[test]
fn a_history_item_gets_the_next_number() {
    let m = Machines::with(&[(JANE, &page("Jane Doe", &[], &[]))]);
    let first = "history/people-jane-doe-1.md";
    m.save("two", &[(first, &history("two"))], &[]).is(0);
    m.save("one", &[(first, &history("one"))], &[]).is(0);
    assert_eq!(m.read("one", first), history("two"));
    assert_eq!(
        m.read("one", "history/people-jane-doe-2.md"),
        history("one")
    );
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn a_history_item_follows_its_page() {
    let first = "history/people-jane-doe-1.md";
    for both in [false, true] {
        let m = Machines::with(&[]);
        let (jane, _) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
        if both {
            m.save("two", &[(first, &history("two"))], &[]).is(0);
        }
        m.save("one", &[(JANE, &jane), (first, &history("one"))], &[])
            .is(0);
        assert_eq!(
            m.read("one", "history/people-jane-doe-2-1.md"),
            history("one").replace("jane-doe.md", "jane-doe-2.md")
        );
        assert_eq!(m.path("one").join(first).exists(), both);
        m.kuma("one", &["check"]).is(0);
    }
}

#[test]
fn a_link_to_another_item_and_a_raw_text_stay() {
    let fact = |name: &str| {
        format!(
            "---\ntype: fact\ntitle: {name}\nsummary: A fact.\ncreated: 2026-12-20\nupdated: 2026-12-20\norigin: owner\nrests_on: []\nstatus: current\nverified: 2026-12-20\nreplaces:\nreplaced_by:\n---\n\n{name}\n"
        )
    };
    let facts = [fact("First"), fact("Second")];
    let m = Machines::with(&[
        ("facts/jane-doe.md", &facts[0]),
        ("facts/jane-doe-2.md", &facts[1]),
    ]);
    let (jane, _) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
    let links = "[![Jane](../facts/jane-doe.md)][j]\n\n[j]: jane-doe.md\n";
    let john = page("John Roe", &[], &[]).replace("## Topics\n", &format!("## Topics\n\n{links}"));
    m.save("one", &[(JANE, &jane), (JOHN, &john)], &[]).is(0);
    let changed = john.replace("[j]: jane-doe.md", "[j]: jane-doe-2.md");
    assert_eq!(m.read("one", JOHN), changed);

    // The raw text of a source holds what somebody else wrote.
    let bill = |title: &str, replaced_by: &str, text: &str| {
        format!(
            "---\ntype: source\ntitle: {title}\nsummary: A bill.\ncreated: 2030-01-02\nupdated: 2030-01-02\norigin: owner\nreplaced_by:{replaced_by}\n---\n\n{text}\n"
        )
    };
    let new = "sources/2030-01-02-new.md";
    let line = format!("- 2030-01-02 | As written there. | {new}");
    let m = Machines::with(&[]);
    m.save("two", &[(new, &bill("Two", "", "Twenty euro."))], &[])
        .is(0);
    let old = "sources/2030-01-02-old.md";
    m.save(
        "one",
        &[
            (new, &bill("One", "", "Ten euro.")),
            (old, &bill("Old", &format!(" {new}"), &line)),
        ],
        &[],
    )
    .is(0);
    assert_eq!(
        m.read("one", old),
        bill("Old", " sources/2030-01-02-new-2.md", &line)
    );
}

#[test]
fn forgetting_something_in_a_new_file_asks_nothing_about_the_file_of_the_other_machine() {
    for whole in [false, true] {
        let m = Machines::with(&[]);
        let shed = "- 2030-01-07 | Built the shed. | owner";
        let ill = page("Jane Doe", &[], &[shed, "- 2030-01-06 | Is ill. | owner"]);
        let well = page("Jane Doe", &[], &[shed]);
        m.git("one", &["remote", "set-url", "origin", "nowhere"]);
        m.save("one", &[(JANE, &ill)], &[]).is(3);
        let erased = m.erased("one");
        let kept = if whole { "" } else { well.as_str() };
        m.save("one", &[(JANE, kept), ("erased.md", &erased)], &[])
            .is(3);
        if whole {
            m.save("one", &[(JANE, &well)], &[]).is(3);
        }
        m.git("one", &["remote", "set-url", "origin", "../remote.git"]);
        let (_, other_jane) = two_janes(&m, "");
        m.kuma("one", &["sync"]).is(0);
        assert_eq!(m.read("one", JANE), other_jane);
        assert_eq!(m.read("one", "people/jane-doe-2.md"), well);
        assert_eq!(m.head("one"), m.remote());
    }
}

#[test]
fn an_unsaved_link_to_a_file_without_its_name_yet_stops_the_pull() {
    let m = Machines::with(&[(JOHN, &page("John Roe", &[], &[]))]);
    let (jane, _) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
    let john = page("John Roe", &[], &[]).replace("rests_on: []", "rests_on: [people/jane-doe.md]");
    let remote = m.remote();
    // A link can write the name with coded letters.
    let coded =
        page("John Roe", &[], &[]).replace("## Topics\n", "## Topics\n\n[J](jane%2Ddoe.md)\n");
    for text in [&coded, &john] {
        m.write("one", JOHN, text);
        m.save("one", &[(JANE, &jane)], &[])
            .is(3)
            .says("save people/john-roe.md first");
    }
    assert_eq!(m.remote(), remote);
    // The last save of this file holds the link, and the edit takes it out.
    m.git("one", &["remote", "set-url", "origin", "nowhere"]);
    m.kuma("one", &["save", JOHN]).is(3);
    m.git("one", &["remote", "set-url", "origin", "../remote.git"]);
    m.write("one", JOHN, &page("John Roe", &[], &[]));
    m.kuma("one", &["sync"])
        .is(3)
        .says("save people/john-roe.md first");
    assert_eq!(m.remote(), remote);
    assert_eq!(m.read("one", JANE), jane);
    m.save("one", &[(JOHN, &john)], &[]).is(0);
    assert_eq!(
        m.read("one", JOHN),
        john.replace("jane-doe.md", "jane-doe-2.md")
    );
}

#[test]
fn a_link_that_cannot_follow_stops_the_pull() {
    let m = Machines::with(&[]);
    let (jane, _) = two_janes(&m, "- 2030-01-07 | Built the shed. | owner");
    let john = page("John Roe", &[], &[])
        .replace("## Topics\n", "## Topics\n\nKnows [Jane](jane%2Ddoe.md).\n");
    let remote = m.remote();
    m.save("one", &[(JANE, &jane), (JOHN, &john)], &[])
        .is(3)
        .says("kuma cannot change the link to it in people/john-roe.md");
    assert_eq!(m.remote(), remote);
    let plain = john.replace("%2D", "-");
    m.save("one", &[(JOHN, &plain)], &[]).is(0);
    assert_eq!(m.head("one"), m.remote());
}

// Joined files that break a rule.

const CAN_JOIN: &str = "; run kuma sync --correct to correct the joined files in the store";
const HELD: &str = "the store holds the joined files of two machines, which need the changes that the lines above name, so nothing was pushed; correct and save them";

/// Machines of which the first one deleted a page that the other one links to, and the page with
/// that link.
fn broken() -> (Machines, String) {
    let m = Machines::with(&[(JOHN, &page("John Roe", &[], &[]))]);
    let jane = page("Jane Doe", &[], &[])
        .replace("## Topics\n", "## Topics\n\nSee [John Roe](john-roe.md).\n");
    m.save("two", &[(JANE, &jane)], &[]).is(0);
    m.save("one", &[(JOHN, "")], &[]).is(3);
    (m, jane)
}

#[test]
fn a_file_of_the_other_machine_is_corrected_in_the_store() {
    let (m, jane) = broken();
    let remote = m.remote();
    m.kuma("one", &["sync"])
        .is(1)
        .prints("people/jane-doe.md:24:16: [MD057]")
        .says(CAN_JOIN);
    assert!(!m.path("one").join(JANE).exists());

    m.kuma("one", &["sync", "--correct"])
        .is(1)
        .prints("people/jane-doe.md:24:16: [MD057]")
        .says(HELD);
    assert_eq!(m.read("one", JANE), jane);
    assert_eq!(m.status("one"), "");
    let note = "The saves of two machines are joined here and not pushed.";
    m.kuma("one", &["start"]).is(0).prints(note);
    let edit = m.kuma_with("one", &[("EDITOR", "true")], &["edit"]).is(0);
    assert_eq!(edit.err, format!("kuma edit: {HELD}\n"));

    // Neither a sync nor the save of another file pushes the broken page.
    m.kuma("one", &["sync"]).is(1).says(HELD);
    m.save("one", &[("hot.md", &m.core("One."))], &[])
        .is(3)
        .says(HELD);
    assert_eq!(m.remote(), remote);

    let jane = jane.replace("[John Roe](john-roe.md)", "John Roe");
    m.save("one", &[(JANE, &jane)], &[]).is(0);
    assert_eq!(m.head("one"), m.remote());
    m.kuma("two", &["sync"]).is(0);
    assert_eq!(m.read("two", JANE), jane);
    assert!(!m.path("two").join(JOHN).exists());
}

#[test]
fn a_correction_waits_while_the_other_machine_saves_more() {
    let (m, jane) = broken();
    m.kuma("one", &["sync", "--correct"]).is(1);
    let kim = page("Kim Poe", &[], &[]);
    m.save("two", &[("people/kim-poe.md", &kim)], &[]).is(0);
    let remote = m.remote();
    m.kuma("one", &["sync"])
        .is(1)
        .prints("people/jane-doe.md:24:16: [MD057]");
    m.kuma("one", &["sync", "--correct"]).is(1).says(HELD);
    assert_eq!(m.read("one", "people/kim-poe.md"), kim);
    m.kuma("one", &["sync"]).is(1).says(HELD);
    assert_eq!(m.remote(), remote);
    let jane = jane.replace("[John Roe](john-roe.md)", "John Roe");
    m.save("one", &[(JANE, &jane)], &[]).is(0);
    assert_eq!(m.head("one"), m.remote());
}

#[test]
fn no_broken_page_is_pushed_from_joined_files_that_wait() {
    // The page of this machine links to one that the other machine deleted.
    let linked = page(
        "Jane Doe",
        &[],
        &["- 2030-01-07 | Met [John](john-roe.md). | owner"],
    );
    let m = Machines::with(&[(JOHN, &page("John Roe", &[], &[]))]);
    m.save("two", &[(JOHN, "")], &[]).is(0);
    m.save("one", &[(JANE, &linked)], &[]).is(3);
    let remote = m.remote();
    m.kuma("one", &["sync", "--correct"]).is(1).says(HELD);
    m.kuma("one", &["sync"]).is(1).says(HELD);
    assert_eq!(m.remote(), remote);

    // A second join brings back a link that the first side of the first join held too.
    let (kim, lee) = ("people/kim-poe.md", "people/lee-fox.md");
    let plain = linked.replace("[John](john-roe.md)", "John");
    let friend = page(
        "Kim Poe",
        &[],
        &["- 2030-01-07 | Met [Lee](lee-fox.md). | owner"],
    );
    let m = Machines::with(&[
        (JOHN, &page("John Roe", &[], &[])),
        (lee, &page("Lee Fox", &[], &[])),
        (JANE, &linked),
    ]);
    m.save("two", &[(JANE, &plain), (kim, &friend)], &[]).is(0);
    m.save("one", &[(lee, "")], &[]).is(3);
    m.kuma("one", &["sync", "--correct"]).is(1).says(HELD);
    m.save("two", &[(JANE, &linked)], &[]).is(0);
    let remote = m.remote();
    let friend = friend.replace("[Lee](lee-fox.md)", "Lee");
    m.save("one", &[(kim, &friend), (JOHN, "")], &[]).is(3);
    for args in [&["sync", "--correct"][..], &["sync"]] {
        m.kuma("one", args)
            .is(1)
            .prints("people/jane-doe.md:26:")
            .says(HELD);
        assert_eq!(m.remote(), remote);
    }
}

#[test]
fn only_a_rule_that_a_save_can_correct_brings_the_files_into_the_store() {
    // An open question comes first.
    let (m, _) = disputed();
    let head = m.head("one");
    let run = m.kuma("one", &["sync", "--correct"]).is(1);
    assert_eq!(run.keys().len(), 2);
    assert!(!run.err.contains("--correct"), "{}", run.err);
    assert_eq!(m.head("one"), head);

    // Without a broken rule, the join is pushed.
    let m = Machines::with(&[]);
    m.save("two", &[(JOHN, &page("John Roe", &[], &[]))], &[])
        .is(0);
    m.git("one", &["remote", "set-url", "origin", "nowhere"]);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(3);
    m.git("one", &["remote", "set-url", "origin", "../remote.git"]);
    m.kuma("one", &["sync", "--correct"]).is(0);
    assert_eq!(m.head("one"), m.remote());

    // A secret stays out.
    let m = Machines::with(&[]);
    let strict = m.read("one", ".kuma.toml");
    let warns = strict.replace("\"block\"", "\"warn\"");
    m.save("one", &[(".kuma.toml", &warns)], &["--loosen"])
        .is(0);
    m.git("two", &["pull", "-q"]);
    m.commit("two", &[("hot.md", &m.core(&fake_token()))], "By hand");
    m.git("two", &["push", "-q"]);
    m.save("one", &[(".kuma.toml", &strict)], &[]).is(3);
    let head = m.head("one");
    let run = m.kuma("one", &["sync", "--correct"]).is(1).prints("[K010]");
    assert!(!run.err.contains("--correct"), "{}", run.err);
    assert_eq!(m.head("one"), head);

    // So do hidden characters.
    let m = Machines::with(&[]);
    m.commit("two", &[("hot.md", &m.core("A\u{202e}B"))], "By hand");
    m.git("two", &["push", "-q"]);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(3);
    let head = m.head("one");
    let run = m.kuma("one", &["sync", "--correct"]).is(1).prints("[K026]");
    assert!(!run.err.contains("--correct"), "{}", run.err);
    assert_eq!(m.head("one"), head);

    // A secret that the owner's settings allow with a warning stops nothing.
    let m = Machines::with(&[(JOHN, &page("John Roe", &[], &[]))]);
    m.save("one", &[(".kuma.toml", &warns)], &["--loosen"])
        .is(0);
    m.kuma("two", &["sync"]).is(0);
    let jane = page(
        "Jane Doe",
        &[],
        &["- 2030-01-07 | Met [John](john-roe.md). | owner"],
    );
    let core = m.core(&fake_token());
    m.save("two", &[(JANE, &jane), ("hot.md", &core)], &[])
        .is(0);
    m.save("one", &[(JOHN, "")], &[]).is(3);
    m.kuma("one", &["sync", "--correct"])
        .is(1)
        .prints("[K010]")
        .says(HELD);
}

#[test]
fn a_forgotten_line_does_not_come_into_the_store_to_correct_it() {
    let line = "- 2030-01-03 | Is ill. | owner";
    let m = Machines::with(&[(JANE, &sheds(&[], &[line]))]);
    let renewed = sheds(&["- 2030-01-09 | Is ill. | owner"], &[]);
    m.save("two", &[(JANE, &renewed)], &[]).is(0);
    let erased = m.erased("one");
    m.save(
        "one",
        &[(JANE, &sheds(&[], &[])), ("erased.md", &erased)],
        &[],
    )
    .is(3);
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    let run = m
        .kuma("one", &["sync", "--other", &keys[0], "--correct"])
        .is(1);
    assert!(!run.err.contains("--correct"), "{}", run.err);
    assert_eq!(m.read("one", JANE), sheds(&[], &[]));
}

#[test]
fn answers_and_a_correction_settle_a_join_together() {
    let m = Machines::with(&[
        (JOHN, &page("John Roe", &[], &[])),
        (JANE, &page("Jane Doe", &[], &[])),
    ]);
    let jane = |path: &str| {
        page("Jane Doe", &[], &[]).replace("rests_on: []", &format!("rests_on: [{path}]"))
    };
    let kim = ("people/kim-poe.md", &*page("Kim Poe", &[], &[]));
    m.save("two", &[(JOHN, ""), (JANE, &jane(JANE)), kim], &[])
        .is(0);
    m.save("one", &[(JANE, &jane(JOHN))], &[]).is(3);
    let remote = m.remote();
    let keys = m.kuma("one", &["sync"]).is(1).keys();
    // The next command holds the answer, because kuma forgot it.
    m.kuma("one", &["sync", "--this", &keys[0]])
        .is(1)
        .prints("people/jane-doe.md:9: [K006]")
        .says(&format!(
            "; run kuma sync --this {} --correct to correct",
            keys[0]
        ));

    // An answer stays when the store folder cannot change.
    let people = m.path("one/people");
    fs::set_permissions(&people, fs::Permissions::from_mode(0o555)).unwrap();
    m.kuma("one", &["sync", "--this", &keys[0], "--correct"])
        .is(3);
    fs::set_permissions(&people, fs::Permissions::from_mode(0o755)).unwrap();
    m.kuma("one", &["sync", "--correct"])
        .is(1)
        .prints("people/jane-doe.md:9: [K006]")
        .says(HELD);
    assert_eq!(m.read("one", JANE), jane(JOHN));
    assert_eq!(m.remote(), remote);
    m.save("one", &[(JANE, &page("Jane Doe", &[], &[]))], &[])
        .is(0);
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
