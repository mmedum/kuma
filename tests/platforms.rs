//! One round of daily use through the command, on every system that kuma supports. The other test
//! files need Unix, because they make symlinks and shell scripts.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The SHA-256 of `one` and `two` on a line each, with CRLF and with LF.
const CRLF_SHA: &str = "6f4792b265fe72790b344fd3ef5294701d9d087bed9fce815c0f4bbad6d2ed87";
const LF_SHA: &str = "c3f9c8c283a2b1f2f1896f27a01cbe3cddc0c9d93f752e4639035a0f5b36f6e8";

/// Runs kuma with a home of its own, and returns stdout and stderr of a run that succeeds.
fn kuma(home: &Path, args: &[&str]) -> (String, String) {
    let output = run(home, &[], args);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{args:?}: {stdout}{stderr}");
    (stdout, stderr)
}

fn run(home: &Path, vars: &[(&str, &str)], args: &[&str]) -> Output {
    command(home, vars, args).output().unwrap()
}

fn command(home: &Path, vars: &[(&str, &str)], args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kuma"));
    command.current_dir(home).args(args);
    for name in [
        "KUMA_STORE",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "HOME",
        "VISUAL",
    ] {
        command.env_remove(name);
    }
    command
        .env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }, home)
        .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ALLOW_PROTOCOL", "file:ssh")
        .env("GIT_AUTHOR_NAME", "Kuma Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Kuma Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .env("KUMA_TODAY", "2026-12-20")
        .envs(vars.iter().copied());
    command
}

#[test]
fn a_store_works_from_init_to_an_answer() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    // Git for Windows can turn line ends into CRLF, which a store must survive.
    fs::write(home.join("gitconfig"), "[core]\n\tautocrlf = true\n").unwrap();
    kuma(home, &["init"]);
    let store = home.join(".local").join("share").join("kuma");
    assert!(store.join(".kuma.toml").is_file());

    let new = |args: &[&str]| {
        let common = ["--description", "S.", "--origin", "owner"];
        let (stdout, _) = kuma(home, &[&["new"], args, &common].concat());
        stdout.lines().next().unwrap().to_owned()
    };
    assert_eq!(new(&["project", "--title", "Shed"]), "projects/shed.md");
    let decision = "decisions/2026-12-20-use-larch.md";
    assert_eq!(
        new(&[
            "decision",
            "--title",
            "Use larch",
            "--field",
            "decided=2026-12-20",
            "--field",
            "project=projects/shed.md",
        ]),
        decision
    );
    let shed = store.join("projects").join("shed.md");
    let text = fs::read_to_string(&shed).unwrap();
    let proposed = "## Current state\n\n- 2026-12-20 | Started | claude | proposed\n";
    fs::write(&shed, text.replace("## Current state\n", proposed)).unwrap();
    kuma(home, &["save", "projects/shed.md", decision]);

    let text = fs::read_to_string(&shed).unwrap();
    fs::write(&shed, text.replace(" | proposed", "")).unwrap();
    kuma(
        home,
        &["save", "projects/shed.md", "--yes", "projects/shed.md"],
    );

    let (_, stderr) = kuma(home, &["check"]);
    assert!(stderr.contains("0 errors, 0 warnings"), "{stderr}");
    assert_eq!(
        kuma(home, &["links", "projects/shed.md"]).0,
        "in\t## Project\tdecisions/2026-12-20-use-larch.md\tdecision\tstable\tUse larch\tShed\n"
    );
    assert_eq!(
        kuma(home, &["list"]).0,
        "decisions/2026-12-20-use-larch.md\tdecision\tstable\tUse larch\tS.\n\
         projects/shed.md\tproject\tstable\tShed\tS.\n"
    );
    let (start, _) = kuma(home, &["start"]);
    assert!(
        start.ends_with("## Pages\n\n- Shed (project, projects/shed.md): S.\n"),
        "{start}"
    );
    assert!(!start.contains("not saved"), "{start}");
    let message = Command::new("git")
        .current_dir(&store)
        .args(["log", "-1", "--format=%B"])
        .output()
        .unwrap();
    let message = String::from_utf8(message.stdout).unwrap();
    assert!(message.contains("Yes: projects/shed.md\n"), "{message}");

    // The store's hook runs the same checks on a plain commit.
    fs::write(store.join("hot.md"), "no field block\n").unwrap();
    let commit = Command::new("git")
        .current_dir(&store)
        .env("GIT_AUTHOR_NAME", "Kuma Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Kuma Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .args(["commit", "--quiet", "-am", "x"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&commit.stderr);
    assert!(!commit.status.success(), "the hook let it through");
    assert!(stderr.contains("Kuma's rules"), "{stderr}");
}

fn git(folder: &Path, home: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new("git")
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    output.stdout
}

/// The store of a new home, and a second clone of its remote.
fn two_machines(home: &Path) -> (PathBuf, PathBuf) {
    fs::write(home.join("gitconfig"), "[core]\n\tautocrlf = true\n").unwrap();
    kuma(home, &["init"]);
    let one = home.join(".local").join("share").join("kuma");
    let remote = home.join("remote.git");
    let remote = remote.to_str().unwrap();
    git(home, home, &["init", "--bare", "-q", "-b", "main", remote]);
    git(&one, home, &["remote", "add", "origin", remote]);
    git(&one, home, &["push", "-q", "-u", "origin", "main"]);
    git(home, home, &["clone", "-q", remote, "two"]);
    (one, home.join("two"))
}

/// Writes a line below the title of a page such as `hot.md`, and saves it.
fn save_line(home: &Path, store: &Path, file: &str, line: &str) -> Output {
    let text = fs::read_to_string(store.join(file)).unwrap();
    fs::write(store.join(file), format!("{}\n\n{line}\n", text.trim_end())).unwrap();
    run(
        home,
        &[],
        &["--store", store.to_str().unwrap(), "save", file],
    )
}

#[test]
fn the_saves_of_two_machines_are_joined() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (one, two) = two_machines(home);
    let head = |store: &Path| git(store, home, &["rev-parse", "HEAD"]);

    let topic = "- 2026-12-20 | A topic. | owner";
    let saved = save_line(home, &two, "erased.md", topic);
    assert!(saved.status.success(), "{saved:?}");
    let saved = save_line(home, &one, "hot.md", "From one.");
    assert!(saved.status.success(), "{saved:?}");
    assert_eq!(
        head(&one),
        git(home, home, &["-C", "remote.git", "rev-parse", "main"])
    );
    assert_eq!(
        String::from_utf8(git(&one, home, &["log", "-1", "--format=%s"])).unwrap(),
        "Merge the saves of another machine\n"
    );
    assert!(
        fs::read_to_string(one.join("erased.md"))
            .unwrap()
            .contains(topic)
    );
    assert_eq!(git(&one, home, &["status", "--porcelain"]), b"");

    // The second machine does not have the merge, and changes the same place.
    let saved = save_line(home, &two, "hot.md", "From two.");
    assert!(saved.status.success(), "{saved:?}");
    let text = |file: &str| fs::read_to_string(two.join(file)).unwrap();
    for line in ["From one.", "From two."] {
        assert_eq!(
            text("hot.md").matches(line).count(),
            1,
            "{}",
            text("hot.md")
        );
    }
    assert_eq!(
        head(&two),
        git(home, home, &["-C", "remote.git", "rev-parse", "main"])
    );
}

#[test]
fn a_session_starts_with_the_saves_of_another_machine() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (one, two) = two_machines(home);
    let saved = save_line(home, &two, "hot.md", "Two.");
    assert!(saved.status.success(), "{saved:?}");
    let one = one.to_str().unwrap();
    let (text, _) = kuma(home, &["--store", one, "start", "core"]);
    assert!(
        text.contains("\n- Another machine changed 1 file. "),
        "{text}"
    );
    assert!(text.ends_with("Two.\n"), "{text}");
}

#[test]
fn a_move_that_stopped_halfway_is_undone() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (one, two) = two_machines(home);
    fs::create_dir(two.join(".notes")).unwrap();
    fs::write(two.join(".notes").join("new.txt"), "Two.\n").unwrap();
    git(&two, home, &["add", ".notes"]);
    git(
        &two,
        home,
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-qm",
            "Two",
        ],
    );
    let saved = save_line(home, &two, "hot.md", "From two.");
    assert!(saved.status.success(), "{saved:?}");
    git(&one, home, &["fetch", "-q"]);

    let id = |name: &str| String::from_utf8(git(&one, home, &["rev-parse", name])).unwrap();
    let (this, target) = (id("HEAD"), id("@{upstream}"));
    fs::write(
        one.join(".git").join("kuma-move"),
        format!("{this}{target}"),
    )
    .unwrap();
    git(&one, home, &["read-tree", target.trim()]);
    fs::create_dir(one.join(".notes")).unwrap();
    fs::write(one.join(".notes").join("new.txt"), "Tw").unwrap();

    let saved = run(
        home,
        &[],
        &["--store", one.to_str().unwrap(), "save", "hot.md"],
    );
    assert!(saved.status.success(), "{saved:?}");
    assert!(!one.join(".git").join("kuma-move").exists());
    let aside = one.join(".git").join("kuma").join("aside");
    assert_eq!(
        fs::read(aside.join(".notes").join("new.txt")).unwrap(),
        b"Tw"
    );
    assert_eq!(id("HEAD"), target);
    assert_eq!(git(&one, home, &["status", "--porcelain"]), b"");
}

#[test]
fn a_raw_file_keeps_its_bytes_between_machines_with_other_line_ends() {
    for (saves, clones) in [("true", "false"), ("false", "true")] {
        for raw in ["one\r\ntwo\r\n", "one\ntwo\n"] {
            let case = format!("autocrlf {saves} to {clones}: {raw:?}");
            let home = tempfile::tempdir().unwrap();
            let home = home.path();
            let settings = |value: &str| {
                fs::write(
                    home.join("gitconfig"),
                    format!("[core]\n\tautocrlf = {value}\n"),
                )
                .unwrap();
            };
            settings(saves);
            kuma(home, &["init"]);
            let store = home.join(".local").join("share").join("kuma");
            fs::create_dir_all(store.join("sources")).unwrap();
            let file = "sources/2026-12-20-note.txt";
            fs::write(store.join(file), raw).unwrap();
            let digest = if raw.contains('\r') { CRLF_SHA } else { LF_SHA };
            kuma(
                home,
                &[
                    "new",
                    "source",
                    "--title",
                    "Note",
                    "--description",
                    "S.",
                    "--origin",
                    "owner",
                    "--field",
                    &format!("resource=/{file}"),
                    "--field",
                    &format!("sha256={digest}"),
                ],
            );
            kuma(home, &["save", file, "sources/2026-12-20-note.md"]);
            assert_eq!(
                git(&store, home, &["cat-file", "blob", &format!("HEAD:{file}")]),
                raw.as_bytes(),
                "{case}"
            );
            settings(clones);
            git(
                home,
                home,
                &["clone", "--quiet", store.to_str().unwrap(), "clone"],
            );
            let clone = home.join("clone");
            assert_eq!(
                fs::read(clone.join(file)).unwrap(),
                raw.as_bytes(),
                "{case}"
            );
            let item = fs::read(clone.join("hot.md")).unwrap();
            assert!(!item.contains(&b'\r'), "{case}");
            kuma(home, &["--store", clone.to_str().unwrap(), "check"]);
        }
    }
}

#[test]
fn a_backslash_separates_no_folders_in_an_item() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    kuma(home, &["init"]);
    let common = ["--description", "S.", "--origin", "owner"];
    kuma(
        home,
        &[&["new", "project", "--title", "Shed"][..], &common].concat(),
    );
    let output = run(
        home,
        &[],
        &[
            &[
                "new",
                "decision",
                "--title",
                "D",
                "--field",
                "decided=2026-12-20",
            ][..],
            &["--field", "project=projects\\shed.md"],
            &common,
        ]
        .concat(),
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("takes paths from the store root"));
}

#[test]
fn links_print_a_missing_file_with_the_same_path_on_every_system() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    kuma(home, &["init"]);
    let folder = home.join(".local/share/kuma/decisions");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("2026-12-20-d.md"),
        "---\ntype: decision\n---\n\n## Notes\n\n\
         [Gone](../people/gone.md) and [Windows only](..\\hot.md)\n\n\
         ## Project\n\n- [Shed](../projects/gone.md): its roof\n",
    )
    .unwrap();
    assert_eq!(
        kuma(home, &["links", "decisions/2026-12-20-d.md"]).0,
        "out\t## Notes\tpeople/gone.md\t-\tmissing\t\tGone and Windows only\n\
         out\t## Project\tprojects/gone.md\t-\tmissing\t\tShed: its roof\n"
    );
}

#[test]
fn the_home_folder_has_its_own_variable_on_windows_only() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    kuma(home, &["init"]);
    let other = home.join("other");
    let other = other.to_str().unwrap();
    // The variable that this system uses first wins over the other one.
    let output = run(
        home,
        &[("HOME", other), ("USERPROFILE", home.to_str().unwrap())],
        &["path"],
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("other"),
        "{output:?}"
    );
    let output = run(
        home,
        &[("HOME", ""), ("USERPROFILE", home.to_str().unwrap())],
        &["path"],
    );
    assert_eq!(output.status.success(), cfg!(windows), "{output:?}");
}

#[test]
fn the_plugin_runs_commands_that_exist() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    kuma(home, &["init"]);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
    let json = |path: &str| serde_json::from_str::<serde_json::Value>(&read(path)).unwrap();

    let market = json(".claude-plugin/marketplace.json");
    assert_eq!(market["plugins"][0]["source"], "./plugin");
    let manifest = json("plugin/.claude-plugin/plugin.json");
    assert_eq!(manifest["name"], market["plugins"][0]["name"]);
    // Claude Code takes each commit as an update only when no version is set.
    assert_eq!(manifest.get("version"), None);

    let hook = |part: &str| {
        serde_json::json!({
            "type": "command", "command": "kuma", "args": ["start", part], "timeout": 10
        })
    };
    // One rule names one tool.
    let note = |tool: &str| {
        serde_json::json!({
            "type": "command",
            "if": format!("{tool}(//**/.claude/projects/*/memory/**)"),
            "command": "kuma",
            "args": ["hook", "own-note"],
            "timeout": 10
        })
    };
    // The start has no matcher, so that it also runs after a compaction. No hook saves.
    assert_eq!(
        json("plugin/hooks/hooks.json")["hooks"],
        serde_json::json!({
            "SessionStart": [{ "hooks": [hook("core"), hook("index")] }],
            "PostToolUse": [{ "matcher": "Edit|Write", "hooks": [note("Edit"), note("Write")] }]
        })
    );
    let title = |part: &str| {
        let (text, _) = kuma(home, &["start", part]);
        text.lines().next().unwrap().to_owned()
    };
    assert_eq!(title("core"), "# Kuma, the owner's memory");
    assert_eq!(title("index"), "# What Kuma holds");

    let mut skill = read("plugin/skills/memory/SKILL.md");
    for file in fs::read_dir(root.join("plugin/skills/memory/references")).unwrap() {
        skill.push_str(&fs::read_to_string(file.unwrap().path()).unwrap());
    }
    let found = |pattern: &str| {
        let pattern = regex::Regex::new(pattern).unwrap();
        let found = pattern.captures_iter(&skill);
        found
            .map(|found| found[1].to_owned())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let mut help = String::new();
    let commands = found("`kuma ([a-z]+)");
    // One command that only the skill itself names, and one that only a file beside it names.
    assert!(commands.contains("list"), "{commands:?}");
    assert!(commands.contains("health"), "{commands:?}");
    for command in commands {
        help.push_str(&kuma(home, &[&command, "--help"]).0);
    }
    let options = found("(--[a-z]+(?:-[a-z]+)*)");
    assert!(options.contains("--yes"), "{options:?}");
    for option in options {
        assert!(
            help.contains(&format!("{option} ")) || help.contains(&format!("{option}\n")),
            "{option}"
        );
    }
}

#[test]
fn only_a_note_of_the_main_session_gets_a_reminder() {
    let with_store = tempfile::tempdir().unwrap();
    kuma(with_store.path(), &["init"]);
    let without_store = tempfile::tempdir().unwrap();
    let after = |home: &Path, call: &str| {
        let mut child = command(home, &[], &["hook", "own-note"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // Without a store, kuma can end before it reads the call.
        let _ = child.stdin.take().unwrap().write_all(call.as_bytes());
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{call}: {output:?}");
        assert!(output.stderr.is_empty(), "{call}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let wrote = |path: &str| {
        serde_json::json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Write",
            "tool_input": { "file_path": path, "content": "No lamp in the shed." }
        })
    };
    let note = wrote("/home/sam/.claude/projects/-home-sam-shed/memory/no-lamp.md");

    let output = after(with_store.path(), &note.to_string());
    let output: serde_json::Value = serde_json::from_str(&output).unwrap();
    let output = &output["hookSpecificOutput"];
    assert_eq!(output["hookEventName"], "PostToolUse");
    let text = output["additionalContext"].as_str().unwrap();
    assert!(text.contains("kuma:memory"), "{text}");

    let mut by_subagent = note.clone();
    by_subagent["agent_id"] = "a1".into();
    for call in [
        wrote("/home/sam/.claude/projects/-home-sam-shed/memory/MEMORY.md").to_string(),
        wrote(r"C:\Users\Sam\.claude\projects\C--shed\memory\MEMORY.md").to_string(),
        by_subagent.to_string(),
        "not a call".to_owned(),
    ] {
        assert_eq!(after(with_store.path(), &call), "", "{call}");
    }
    assert_eq!(after(without_store.path(), &note.to_string()), "");
}

#[test]
fn a_handed_over_file_keeps_its_bytes_through_a_save() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    fs::write(home.join("gitconfig"), "[core]\n\tautocrlf = true\n").unwrap();
    kuma(home, &["init"]);
    fs::create_dir(home.join("in box")).unwrap();
    let letter = home.join("in box").join("letter.txt");
    fs::write(&letter, "one\r\ntwo\r\n").unwrap();
    let (stdout, _) = kuma(
        home,
        &[
            "new",
            "source",
            "--title",
            "Letter",
            "--description",
            "S.",
            "--origin",
            "external",
            "--file",
            letter.to_str().unwrap(),
        ],
    );
    let paths: Vec<&str> = stdout.lines().take(2).collect();
    assert_eq!(
        paths,
        [
            "sources/2026-12-20-letter.md",
            "sources/2026-12-20-letter.txt"
        ]
    );
    let store = home.join(".local").join("share").join("kuma");
    let item = fs::read_to_string(store.join("sources").join("2026-12-20-letter.md")).unwrap();
    assert!(
        item.contains("\nresource: /sources/2026-12-20-letter.txt\n"),
        "{item}"
    );
    assert!(item.contains(CRLF_SHA), "{item}");
    kuma(home, &["save", paths[0], paths[1]]);
    let (_, stderr) = kuma(home, &["check"]);
    assert!(stderr.contains("0 errors, 0 warnings"), "{stderr}");
}

#[test]
fn one_save_runs_at_a_time_and_a_killed_one_blocks_nothing() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    kuma(home, &["init"]);
    let git = home.join(".local").join("share").join("kuma").join(".git");
    let lock = git.join("kuma-save.lock");
    let held = fs::File::create(&lock).unwrap();
    held.lock().unwrap();
    let output = run(home, &[], &["save", "hot.md"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("another kuma command"), "{stderr}");
    drop(held);
    fs::write(&lock, "process 1").unwrap();
    kuma(home, &["save", "hot.md"]);
}
