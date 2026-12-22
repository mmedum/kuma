//! One round of daily use through the command, on every system that kuma supports. The other test
//! files need Unix, because they make symlinks and shell scripts.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Runs kuma with a home of its own, and returns stdout and stderr of a run that succeeds.
fn kuma(home: &Path, args: &[&str]) -> (String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kuma"));
    command.current_dir(home).args(args);
    for name in ["KUMA_STORE", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "HOME"] {
        command.env_remove(name);
    }
    let output = command
        .env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }, home)
        .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Kuma Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Kuma Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .env("KUMA_TODAY", "2026-12-20")
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{args:?}: {stdout}{stderr}");
    (stdout, stderr)
}

#[test]
fn a_store_works_from_init_to_the_record() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    // Git for Windows can turn line ends into CRLF, which a store must survive.
    fs::write(home.join("gitconfig"), "[core]\n\tautocrlf = true\n").unwrap();
    kuma(home, &["init"]);
    let store = home.join(".local").join("share").join("kuma");
    assert!(store.join(".kuma.toml").is_file());

    let new = |args: &[&str]| {
        let common = ["--summary", "S.", "--origin", "owner"];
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
        "in\tproject\tdecisions/2026-12-20-use-larch.md\tdecision\tcurrent\tUse larch\n"
    );
    assert_eq!(
        kuma(home, &["list"]).0,
        "decisions/2026-12-20-use-larch.md\tdecision\tcurrent\tUse larch\n\
         projects/shed.md\tproject\tcurrent\tShed\n"
    );
    let (log, _) = kuma(home, &["log"]);
    assert!(log.contains("| confirmed | projects/shed.md\n"), "{log}");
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
