//! Tests of finding, creating and opening a store: `kuma init`, `use` and `path`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kuma::store::location::{self, Env, Error, Source};

use common::{command, said, temp_folder};

/// A home folder with no settings, and the commands run against it with a clean environment.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        Home { dir: temp_folder() }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn default_store(&self) -> PathBuf {
        self.path().join(".local/share/kuma")
    }

    fn settings(&self) -> PathBuf {
        self.path().join(".config/kuma/config.toml")
    }

    /// Runs kuma in `cwd` with only PATH, HOME and `vars` set.
    fn kuma_with(
        &self,
        cwd: &Path,
        vars: &[(&str, &str)],
        args: &[&str],
    ) -> (Option<i32>, String, String) {
        said(
            command(env!("CARGO_BIN_EXE_kuma"), self.path())
                .current_dir(cwd)
                .envs(vars.iter().copied())
                .args(args)
                .output()
                .unwrap(),
        )
    }

    fn kuma(&self, args: &[&str]) -> (Option<i32>, String, String) {
        self.kuma_with(self.path(), &[], args)
    }

    fn env(&self) -> Env {
        Env {
            cwd: self.path().to_path_buf(),
            home: Some(self.path().to_path_buf()),
            ..Env::default()
        }
    }
}

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn init_creates_a_checked_git_store_at_the_default_place() {
    let home = Home::new();
    let store = home.default_store();
    let (code, stdout, stderr) = home.kuma(&["init"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(
        stdout,
        format!(
            "Created the Kuma store at {}\nClaude calls you \"the owner\" on its pages. To change that later, tell Claude.\n",
            store.display()
        )
    );
    assert_eq!(
        text(&store.join(".kuma.toml")),
        "store_format = 2\n\n# The never rules: the level of secrets is \"block\", \"warn\" or \"off\".\n[never]\nsecrets = \"block\"\n# The SHA-256 of each matched text that the owner allowed as a false alarm.\nallowed = []\n"
    );
    assert!(store.join(".git").is_dir());
    assert!(store.join(".rumdl.toml").is_file());
    assert_eq!(text(&store.join("hot.md")), "---\ntitle: Core\n---\n");
    assert_eq!(text(&store.join("erased.md")), "---\ntitle: Erased\n---\n");
    // The default needs no settings file.
    assert!(!home.settings().exists());
    let (code, stdout, stderr) = home.kuma(&["check"]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "stderr: {stderr}");
    let (code, stdout, _) = home.kuma(&["path"]);
    assert_eq!((code, stdout), (Some(0), format!("{}\n", store.display())));
}

#[test]
fn a_new_store_takes_a_first_forgotten_topic_and_ignores_what_other_programs_write() {
    let home = Home::new();
    let store = home.default_store();
    assert_eq!(home.kuma(&["init"]).0, Some(0));
    fs::create_dir(store.join(".obsidian")).unwrap();
    for path in [".obsidian/app.json", ".DS_Store"] {
        fs::write(store.join(path), "{}").unwrap();
    }
    let erased = text(&store.join("erased.md"));
    fs::write(
        store.join("erased.md"),
        erased.clone() + "- 2026-12-20 | The boat | owner\n",
    )
    .unwrap();
    let status = || {
        let mut git = command("git", &store);
        said(git.args(["status", "--short"]).output().unwrap()).1
    };
    assert_eq!(status(), " M erased.md\n");
    let (code, stdout, stderr) = home.kuma(&["save", "erased.md"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(
        text(&store.join("erased.md")),
        erased + "\n- 2026-12-20 | The boat | owner\n"
    );
    assert_eq!(status(), "");
}

#[test]
fn init_writes_the_name_of_the_owner_into_the_core() {
    let home = Home::new();
    let store = home.default_store();
    for name in ["", "  ", "Sam\nReed"] {
        let (code, _, stderr) = home.kuma(&["init", "--name", name]);
        assert_eq!(code, Some(2), "{name:?}: {stderr}");
        assert!(!store.exists(), "{name:?}");
    }
    // A missing folder and an empty one are filled in two ways.
    let empty = home.path().join("empty");
    fs::create_dir(&empty).unwrap();
    for store in [store, empty] {
        let folder = store.to_str().unwrap();
        let (code, stdout, stderr) = home.kuma(&["init", "--name", " Zoë ", folder]);
        assert_eq!(code, Some(0), "{folder}: {stderr}");
        assert!(stdout.contains("Claude calls you \"Zoë\" "), "{stdout}");
        assert_eq!(
            text(&store.join("hot.md")),
            "---\ntitle: Core\n---\n\nThe owner is Zoë.\n",
            "{folder}"
        );
        let (code, stdout, stderr) = home.kuma(&["check"]);
        assert_eq!((code, stdout.as_str()), (Some(0), ""), "stderr: {stderr}");
        let (_, stdout, _) = home.kuma(&["start", "core"]);
        assert!(
            stdout.ends_with("\n## Core\n\nThe owner is Zoë.\n"),
            "{stdout}"
        );
    }
}

#[test]
fn init_that_finishes_a_stopped_one_prints_the_name_in_the_store() {
    for (first, then, printed) in [
        (&["init"][..], &["init", "--name", "Sam"][..], "the owner"),
        (&["init", "--name", "Sam"], &["init"], "Sam"),
        (
            &["init", "--name", "Sma"],
            &["init", "--name", "Sam"],
            "Sma",
        ),
    ] {
        let home = Home::new();
        let path = path_that_kills(&home, "commit-tree");
        let (code, _, _) = home.kuma_with(home.path(), &[("PATH", &path)], first);
        assert_eq!(code, None, "{first:?}");
        let (code, stdout, stderr) = home.kuma(then);
        assert_eq!(code, Some(0), "{then:?}: {stderr}");
        let line = format!("Claude calls you \"{printed}\" ");
        assert!(stdout.contains(&line), "{first:?}, {then:?}: {stdout}");
    }
}

#[test]
fn init_elsewhere_writes_the_absolute_path_into_the_settings() {
    let home = Home::new();
    let store = home.path().join("notes/brain");
    // A relative path is read from the current folder and stored as an absolute one.
    let (code, stdout, stderr) = home.kuma(&["init", "notes/./brain"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(stdout.contains(&format!(
        "The settings in {} name it.",
        home.settings().display()
    )));
    assert_eq!(
        text(&home.settings()),
        format!("store = \"{}\"\n", store.display())
    );
    let (code, stdout, _) = home.kuma(&["path"]);
    assert_eq!((code, stdout), (Some(0), format!("{}\n", store.display())));
}

#[test]
fn init_refuses_a_folder_that_is_already_a_store_every_time() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init"]).0, Some(0));
    let before = text(&home.default_store().join(".kuma.toml"));
    for _ in 0..2 {
        let (code, stdout, stderr) = home.kuma(&["init"]);
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "stderr: {stderr}");
        assert!(
            stderr.contains("is already a Kuma store; run `kuma use"),
            "stderr: {stderr}"
        );
    }
    assert_eq!(text(&home.default_store().join(".kuma.toml")), before);
}

#[test]
fn init_refuses_a_folder_that_holds_files_and_leaves_it_alone() {
    let home = Home::new();
    let folder = home.path().join("full");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notes.txt"), "mine").unwrap();
    let (code, _, stderr) = home.kuma(&["init", "full"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert!(stderr.contains("is not empty"), "stderr: {stderr}");
    let names: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["notes.txt"]);
    assert!(!home.settings().exists());
}

#[test]
fn init_accepts_an_empty_folder() {
    let home = Home::new();
    fs::create_dir_all(home.path().join("empty")).unwrap();
    let (code, _, stderr) = home.kuma(&["init", "empty"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(home.path().join("empty/.kuma.toml").is_file());
}

#[test]
fn use_points_the_settings_at_an_existing_store() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "first"]).0, Some(0));
    assert_eq!(home.kuma(&["init", "second"]).0, Some(0));
    let (code, stdout, stderr) = home.kuma(&["use", "first"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    let first = home.path().join("first");
    assert!(stdout.starts_with(&format!("Kuma now uses the store at {}\n", first.display())));
    assert_eq!(home.kuma(&["path"]).1, format!("{}\n", first.display()));
}

#[test]
fn use_refuses_a_folder_that_is_no_store_and_a_missing_one() {
    let home = Home::new();
    fs::create_dir_all(home.path().join("plain")).unwrap();
    let (code, _, stderr) = home.kuma(&["use", "plain"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("is not a Kuma store: it holds no .kuma.toml"),
        "stderr: {stderr}"
    );
    let (code, _, stderr) = home.kuma(&["use", "missing"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("missing"), "stderr: {stderr}");
    assert!(!home.settings().exists());
}

#[test]
fn the_store_comes_from_the_flag_then_the_variable_then_the_settings_then_the_default() {
    let home = Home::new();
    let mut env = home.env();
    let default = home.default_store();
    assert_eq!(
        location::locate(None, &env).unwrap(),
        location::Located {
            path: default,
            source: Source::Default
        }
    );
    location::write_store_setting(&home.settings(), Path::new("/stores/settings")).unwrap();
    assert_eq!(
        location::locate(None, &env).unwrap(),
        location::Located {
            path: PathBuf::from("/stores/settings"),
            source: Source::Settings(home.settings())
        }
    );
    env.kuma_store = Some(PathBuf::from("/stores/variable"));
    assert_eq!(
        location::locate(None, &env).unwrap().path,
        Path::new("/stores/variable")
    );
    assert_eq!(
        location::locate(Some(Path::new("flag")), &env).unwrap(),
        location::Located {
            path: home.path().join("flag"),
            source: Source::Flag
        }
    );
}

#[test]
fn xdg_variables_move_the_defaults_and_a_relative_one_is_ignored() {
    let home = Home::new();
    let mut env = home.env();
    env.xdg_data_home = Some(PathBuf::from("/data"));
    env.xdg_config_home = Some(PathBuf::from("/config"));
    assert_eq!(env.default_store().unwrap(), Path::new("/data/kuma"));
    assert_eq!(
        env.settings_file().unwrap(),
        Path::new("/config/kuma/config.toml")
    );
    env.xdg_data_home = Some(PathBuf::from("data"));
    env.xdg_config_home = Some(PathBuf::from("config"));
    assert_eq!(env.default_store().unwrap(), home.default_store());
    assert_eq!(env.settings_file().unwrap(), home.settings());
    env.home = None;
    assert!(matches!(env.default_store(), Err(Error::NoHome)));
}

#[test]
fn a_missing_variable_store_is_an_error_that_names_the_variable() {
    let home = Home::new();
    let missing = home.path().join("gone");
    let (code, _, stderr) = home.kuma_with(
        home.path(),
        &[("KUMA_STORE", missing.to_str().unwrap())],
        &["path"],
    );
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains(&format!(
            "no store at {} (from KUMA_STORE)",
            missing.display()
        )),
        "stderr: {stderr}"
    );
    assert!(!missing.exists());
}

#[test]
fn settings_with_a_relative_path_or_an_unknown_key_are_refused() {
    let home = Home::new();
    fs::create_dir_all(home.settings().parent().unwrap()).unwrap();
    for (settings, expected) in [
        ("store = \"brain\"\n", "must be an absolute path"),
        ("store = 1\n", "must be a string"),
        ("look_for_releases = \"no\"\n", "must be true or false"),
        ("machine = \"laptop\"\n", "unknown key `machine`"),
        ("store = \n", "line 1"),
    ] {
        fs::write(home.settings(), settings).unwrap();
        let (code, _, stderr) = home.kuma(&["path"]);
        assert_eq!(code, Some(2), "{settings}");
        assert!(stderr.contains(expected), "{settings}: {stderr}");
    }
}

#[test]
fn a_store_file_of_another_format_or_a_broken_one_is_refused() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init"]).0, Some(0));
    let file = home.default_store().join(".kuma.toml");
    for (content, expected) in [
        (
            "store_format = 3\n",
            "has format 3, and this kuma reads format 2; install a newer kuma",
        ),
        (
            "store_format = 1\n",
            "has format 1, which is older than format 2",
        ),
        // Another format may have keys that this one lacks, so the format is read first.
        (
            "store_format = 3\nextra = true\n",
            "has format 3, and this kuma reads format 2; install a newer kuma",
        ),
        (
            "store_format = 1\nextra = true\n",
            "has format 1, which is older than format 2",
        ),
        ("\n", "`store_format` is missing"),
        ("store_format = \"1\"\n", "must be a whole number"),
        ("store_format = 2\nextra = true\n", "unknown key `extra`"),
        ("store_format = 2\n[never\n", "line 2"),
    ] {
        fs::write(&file, content).unwrap();
        for command in ["check", "path"] {
            let (code, stdout, stderr) = home.kuma(&[command]);
            assert_eq!((code, stdout.as_str()), (Some(2), ""), "{content:?}");
            assert!(stderr.contains(expected), "{content:?}: {stderr}");
        }
    }
}

#[test]
fn a_store_file_that_is_a_symlink_is_refused_without_its_text() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "brain"]).0, Some(0));
    let store = home.path().join("brain");
    fs::create_dir(home.path().join("outside")).unwrap();
    let broken = "store_format = 2\nThe shed key hangs behind the door.\n";
    fs::write(home.path().join("outside/secret.txt"), broken).unwrap();
    fs::rename(store.join(".kuma.toml"), store.join("real.toml")).unwrap();
    let link = store.join(".kuma.toml");
    let message = format!(
        "cannot read {}: it is a symlink, which kuma does not follow; put the file itself there\n",
        link.display()
    );
    // The link to a valid file inside the store shows that no symlink is followed at all.
    for target in ["../outside/secret.txt", "real.toml", "../missing"] {
        std::os::unix::fs::symlink(target, &link).unwrap();
        let (code, stdout, stderr) = home.kuma(&["--store", "brain", "start", "core"]);
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{target}");
        assert_eq!(
            stdout,
            format!(
                "Kuma, the owner's memory, cannot be read: {message}Tell the owner once, and go on without it.\n"
            ),
            "{target}"
        );
        for (name, args) in [
            ("check", ["--store", "brain", "check"].as_slice()),
            ("save", &["--store", "brain", "save", "hot.md"]),
            ("use", &["use", "brain"]),
        ] {
            let (code, stdout, stderr) = home.kuma(args);
            assert_eq!((code, stdout.as_str()), (Some(2), ""), "{name} {target}");
            assert_eq!(stderr, format!("kuma {name}: {message}"), "{target}");
        }
        fs::remove_file(&link).unwrap();
    }
}

#[test]
fn a_folder_in_the_place_of_the_store_file_is_refused() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init"]).0, Some(0));
    let file = home.default_store().join(".kuma.toml");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    let (code, stdout, stderr) = home.kuma(&["check"]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert_eq!(
        stderr,
        format!(
            "kuma check: cannot read {}: it is not a regular file\n",
            file.display()
        )
    );
}

#[test]
fn the_help_shows_the_commands_in_groups_and_examples() {
    let home = Home::new();
    for args in [&["--help"][..], &["-h"], &["help"]] {
        let (code, stdout, stderr) = home.kuma(args);
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{args:?}");
        let lines: Vec<&str> = stdout.lines().collect();
        let mut from = 0;
        for start in [
            "Set up and look",
            "  init ",
            "Find",
            "  list ",
            "Write",
            "  save ",
            "Keep in order",
            "  sync ",
            "Options:",
            "Examples:",
            "  kuma save people/jane-doe.md",
        ] {
            let found = lines[from..]
                .iter()
                .position(|line| line.starts_with(start));
            from += found.unwrap_or_else(|| panic!("{args:?}: no {start:?} in\n{stdout}"));
            if start.ends_with(' ') {
                let about = lines[from][start.len()..].trim();
                assert!(!about.is_empty(), "{args:?}: {start:?} says nothing");
            }
        }
    }
}

#[test]
fn both_forms_of_the_help_of_a_command_show_its_options_and_an_example() {
    let home = Home::new();
    for args in [["help", "save"], ["save", "--help"]] {
        let (code, stdout, _) = home.kuma(&args);
        assert_eq!(code, Some(0), "{args:?}");
        for part in ["--loosen", "\n  kuma save people/jane-doe.md\n"] {
            assert!(stdout.contains(part), "{args:?}: no {part:?} in\n{stdout}");
        }
    }
}

#[test]
fn an_option_with_an_earlier_name_is_refused() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init"]).0, Some(0));
    for args in [
        &["save", "--confirm", "hot.md"][..],
        &["save", "--checked", "HEAD"],
        &["sync", "--join"],
    ] {
        let (code, stdout, stderr) = home.kuma(args);
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{args:?}");
        assert!(stderr.contains("unexpected argument"), "{args:?}: {stderr}");
    }
}

#[test]
fn the_store_option_stands_before_or_after_the_command() {
    let home = Home::new();
    assert_eq!(home.kuma(&["--store", "other", "init"]).0, Some(0));
    let expected = format!("{}\n", home.path().join("other").display());
    for args in [["--store", "other", "path"], ["path", "--store", "other"]] {
        let (code, stdout, stderr) = home.kuma(&args);
        assert_eq!(code, Some(0), "{args:?}: {stderr}");
        assert_eq!(stdout, expected, "{args:?}");
    }
}

#[test]
fn check_reads_a_relative_path_in_a_store_reached_through_a_symlink() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "real"]).0, Some(0));
    let link = home.path().join("link");
    std::os::unix::fs::symlink(home.path().join("real"), &link).unwrap();
    let page = home.path().join("real/hot.md");
    fs::write(&page, text(&page) + "\nSee [[Jane Doe]].\n").unwrap();
    let (code, stdout, stderr) = home.kuma_with(
        &link,
        &[],
        &["--store", link.to_str().unwrap(), "check", "hot.md"],
    );
    assert_eq!(code, Some(1), "stderr: {stderr}");
    assert!(stdout.starts_with("hot.md:5: "), "{stdout}");
}

#[test]
fn init_checks_the_settings_and_git_before_it_creates_anything() {
    let home = Home::new();
    fs::create_dir_all(home.settings().parent().unwrap()).unwrap();
    fs::write(home.settings(), "store = 5\n").unwrap();
    let (code, _, stderr) = home.kuma(&["init", "brain"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert!(!home.path().join("brain").exists());
    fs::remove_file(home.settings()).unwrap();
    // A PATH without git.
    let (code, _, stderr) = home.kuma_with(
        home.path(),
        &[("PATH", "/nonexistent")],
        &["init", "deep/a/b"],
    );
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert!(stderr.contains("git"), "stderr: {stderr}");
    assert!(!home.path().join("deep").exists());
}

#[test]
fn init_removes_what_it_created_when_a_late_step_fails() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let config = home.path().join("locked");
    fs::create_dir_all(&config).unwrap();
    fs::set_permissions(&config, fs::Permissions::from_mode(0o555)).unwrap();
    let (code, _, stderr) = home.kuma_with(
        home.path(),
        &[("XDG_CONFIG_HOME", config.to_str().unwrap())],
        &["init", "new/brain"],
    );
    fs::set_permissions(&config, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert!(
        !home.path().join("new").exists(),
        "the created folders stay"
    );
    // An empty folder that existed before stays, empty.
    fs::create_dir_all(home.path().join("empty")).unwrap();
    fs::set_permissions(&config, fs::Permissions::from_mode(0o555)).unwrap();
    let (code, _, _) = home.kuma_with(
        home.path(),
        &[("XDG_CONFIG_HOME", config.to_str().unwrap())],
        &["init", "empty"],
    );
    fs::set_permissions(&config, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(code, Some(2));
    assert_eq!(fs::read_dir(home.path().join("empty")).unwrap().count(), 0);
}

#[test]
fn init_with_the_variable_or_the_flag_writes_no_settings() {
    let home = Home::new();
    let store = home.path().join("for-now");
    let (code, _, stderr) = home.kuma_with(
        home.path(),
        &[("KUMA_STORE", store.to_str().unwrap())],
        &["init"],
    );
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(store.join(".kuma.toml").is_file());
    assert!(!home.settings().exists());
    let (code, _, stderr) = home.kuma(&["--store", "a", "init", "b"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("not to both"), "stderr: {stderr}");
}

#[test]
fn use_names_its_argument_and_refuses_a_file() {
    let home = Home::new();
    let (code, _, stderr) = home.kuma(&["use", "nope"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("(from the argument)"), "stderr: {stderr}");
    fs::write(home.path().join("plain.txt"), "x").unwrap();
    let (code, _, stderr) = home.kuma(&["use", "plain.txt"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("is a file, not a folder"),
        "stderr: {stderr}"
    );
    let (code, _, stderr) = home.kuma(&["--store", "plain.txt", "path"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("is a file, not a folder"),
        "stderr: {stderr}"
    );
}

#[test]
fn use_keeps_the_comments_in_the_settings() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "brain"]).0, Some(0));
    fs::write(home.settings(), "# my laptop\nstore = \"/old\"\n").unwrap();
    assert_eq!(home.kuma(&["use", "brain"]).0, Some(0));
    assert_eq!(
        text(&home.settings()),
        format!(
            "# my laptop\nstore = \"{}\"\n",
            home.path().join("brain").display()
        )
    );
}

#[test]
fn init_at_the_default_place_repoints_settings_that_name_another_store() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "other"]).0, Some(0));
    let default = home.default_store();
    let (code, _, stderr) = home.kuma(&["init", default.to_str().unwrap()]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(home.kuma(&["path"]).1, format!("{}\n", default.display()));
}

#[test]
fn init_without_a_path_uses_the_store_named_in_the_settings_or_the_flag() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "named"]).0, Some(0));
    // The settings name an existing store, so a plain init refuses it rather than create another.
    let (code, _, stderr) = home.kuma(&["init"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("is already a Kuma store"),
        "stderr: {stderr}"
    );
    let (code, _, stderr) = home.kuma(&["--store", "flagged", "init"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(home.path().join("flagged/.kuma.toml").is_file());
    assert_eq!(
        home.kuma(&["path"]).1,
        format!("{}\n", home.path().join("named").display())
    );
}

#[test]
fn a_relative_variable_is_read_from_the_current_folder_and_an_empty_one_is_unset() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "brain"]).0, Some(0));
    assert_eq!(home.kuma(&["init", "second"]).0, Some(0));
    let (code, stdout, _) = home.kuma_with(home.path(), &[("KUMA_STORE", "brain")], &["path"]);
    assert_eq!(
        (code, stdout),
        (
            Some(0),
            format!("{}\n", home.path().join("brain").display())
        )
    );
    let (code, stdout, _) = home.kuma_with(home.path(), &[("KUMA_STORE", "")], &["path"]);
    assert_eq!(
        (code, stdout),
        (
            Some(0),
            format!("{}\n", home.path().join("second").display())
        )
    );
}

#[test]
fn a_relative_home_or_none_is_an_error() {
    let home = Home::new();
    for value in ["relative/home", ""] {
        let (code, _, stderr) = home.kuma_with(home.path(), &[("HOME", value)], &["path"]);
        assert_eq!(code, Some(2), "{value:?}");
        assert!(
            stderr.contains("HOME is not set to an absolute folder"),
            "{value:?}: {stderr}"
        );
    }
}

#[test]
fn check_refuses_a_nested_hidden_path_and_an_existing_file_outside_the_store() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init"]).0, Some(0));
    let store = home.default_store();
    fs::create_dir_all(store.join("people")).unwrap();
    fs::write(store.join("people/.gitkeep"), "").unwrap();
    fs::write(home.path().join("outside.md"), "---\ntitle: x\n---\n").unwrap();
    for path in [
        ".kuma.toml",
        "people/.gitkeep",
        ".git/config",
        "../../../outside.md",
    ] {
        let (code, _, stderr) = home.kuma_with(&store, &[], &["check", path]);
        assert_eq!(code, Some(2), "{path}: {stderr}");
        assert!(
            stderr.contains("is not a file in the store"),
            "{path}: {stderr}"
        );
    }
}

#[test]
fn a_store_format_of_another_type_is_refused() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init"]).0, Some(0));
    for content in ["store_format = 2.0\n", "store_format = true\n"] {
        fs::write(home.default_store().join(".kuma.toml"), content).unwrap();
        let (code, _, stderr) = home.kuma(&["path"]);
        assert_eq!(code, Some(2), "{content}");
        assert!(
            stderr.contains("must be a whole number"),
            "{content}: {stderr}"
        );
    }
}

#[test]
fn use_warns_when_the_variable_names_another_store() {
    let home = Home::new();
    assert_eq!(home.kuma(&["init", "brain"]).0, Some(0));
    let (code, _, stderr) = home.kuma_with(
        home.path(),
        &[("KUMA_STORE", "/elsewhere")],
        &["use", "brain"],
    );
    assert_eq!(code, Some(0));
    assert!(
        stderr.contains("KUMA_STORE names /elsewhere"),
        "stderr: {stderr}"
    );
}

#[test]
fn init_refuses_a_path_that_is_not_utf8_before_creating_it() {
    use std::os::unix::ffi::OsStrExt;
    let home = Home::new();
    let name = std::ffi::OsStr::from_bytes(b"brain-\xff");
    let output = command(env!("CARGO_BIN_EXE_kuma"), home.path())
        .arg("init")
        .arg(name)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(!home.path().join(name).exists());
}

#[test]
fn init_refuses_a_folder_that_holds_only_a_hidden_entry() {
    let home = Home::new();
    fs::create_dir_all(home.path().join("brain/.git")).unwrap();
    let (code, _, stderr) = home.kuma(&["init", "brain"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("is not empty"), "stderr: {stderr}");
}

/// A PATH whose `git` kills the kuma that calls it with the argument `step`.
fn path_that_kills(home: &Home, step: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|folder| folder.join("git"))
        .find(|file| file.is_file())
        .unwrap();
    let bin = home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\nfor word; do if [ \"$word\" = {step} ]; then kill -9 $PPID; exit 1; fi; done\nexec '{}' \"$@\"\n",
        real.display()
    );
    fs::write(bin.join("git"), script).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{path}", bin.display())
}

#[test]
fn init_starts_over_after_one_that_was_killed() {
    for step in ["init", "add", "commit-tree", "update-ref"] {
        let home = Home::new();
        let store = home.default_store();
        let path = path_that_kills(&home, step);
        let (code, _, _) = home.kuma_with(home.path(), &[("PATH", &path)], &["init"]);
        assert_eq!(code, None, "{step}");
        // The files are in place before the first commit.
        assert_eq!(store.exists(), step.contains('-'), "{step}");
        let (code, _, stderr) = home.kuma(&["init"]);
        assert_eq!(code, Some(0), "{step}: {stderr}");
        assert!(store.join(".git/refs/heads/main").is_file(), "{step}");
        let (code, stdout, stderr) = home.kuma(&["check"]);
        assert_eq!((code, stdout.as_str()), (Some(0), ""), "{step}: {stderr}");
        // A finished store is refused as before.
        assert_eq!(home.kuma(&["init"]).0, Some(2), "{step}");
    }
}

#[test]
fn use_refuses_a_folder_without_a_repository_of_its_own() {
    let home = Home::new();
    let git = |args: &[&str]| {
        let output = command("git", home.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8(output.stdout).unwrap(),
        )
    };
    assert_eq!(home.kuma(&["init", "brain"]).0, Some(0));
    let settings = text(&home.settings());

    // A copy without `.git`, or with an empty one, inside the repository of another project.
    assert!(git(&["init", "--quiet", "project"]).0);
    fs::create_dir(home.path().join("project/copy")).unwrap();
    fs::copy(
        home.path().join("brain/.kuma.toml"),
        home.path().join("project/copy/.kuma.toml"),
    )
    .unwrap();
    for name in ["", "project/copy/.git"] {
        fs::create_dir_all(home.path().join(name)).unwrap();
        let (code, _, stderr) = home.kuma(&["use", "project/copy"]);
        assert_eq!(code, Some(2), "{name}: {stderr}");
    }
    assert_eq!(
        git(&["-C", "project", "config", "--local", "core.hooksPath"]),
        (false, String::new())
    );

    // Another working folder shares the settings of the store, the one for the hook included.
    let hooks = git(&["-C", "brain", "config", "core.hooksPath"]);
    assert!(
        git(&[
            "-C", "brain", "worktree", "add", "--quiet", "../tree", "-b", "tree"
        ])
        .0
    );
    let (code, _, stderr) = home.kuma(&["use", "tree"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(git(&["-C", "brain", "config", "core.hooksPath"]), hooks);
    assert_eq!(text(&home.settings()), settings);
}

#[test]
fn the_first_commit_has_the_identity_that_git_chooses_for_the_folder() {
    let home = Home::new();
    let store = home.default_store();
    fs::write(
        home.path().join(".gitconfig"),
        format!("[user]\n\tname = Work\n\temail = work@example.invalid\n[includeIf \"gitdir:{}/\"]\n\tpath = private\n", store.display()),
    )
    .unwrap();
    fs::write(home.path().join("private"), "[user]\n\tname = Private\n").unwrap();
    let run = |program: &str, args: &[&str]| {
        let output = Command::new(program)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", home.path())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    run(env!("CARGO_BIN_EXE_kuma"), &["init"]);
    let log = [
        "-C",
        store.to_str().unwrap(),
        "log",
        "--format=%an, %cn, %s",
    ];
    assert_eq!(
        run("git", &log),
        "Private, Private, Create the Kuma store\n"
    );
}

#[test]
fn a_first_commit_that_fails_deletes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let store = home.default_store();
    // While the first run waits for its key, another one finishes the store.
    let signer = home.path().join("signer");
    let script = format!(
        "#!/bin/sh\nif mkdir '{}' 2>/dev/null; then export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=commit.gpgSign GIT_CONFIG_VALUE_0=false; '{}' init >&2 && echo Mine > '{}'; fi\nexit 1\n",
        home.path().join("once").display(),
        env!("CARGO_BIN_EXE_kuma"),
        store.join("notes.md").display()
    );
    fs::write(&signer, script).unwrap();
    fs::set_permissions(&signer, fs::Permissions::from_mode(0o755)).unwrap();
    let settings = |signs: &str| {
        let text = format!(
            "[commit]\n\tgpgSign = {signs}\n[gpg]\n\tprogram = {}\n",
            signer.display()
        );
        fs::write(home.path().join(".gitconfig"), text).unwrap();
    };
    settings("true");
    let (code, _, stderr) = home.kuma(&["init"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(text(&store.join("notes.md")), "Mine\n");
    assert!(store.join(".git/refs/heads/main").is_file());

    // Without another run, the store waits, and the next run commits only what it made.
    let (code, _, stderr) = home.kuma(&["init", "brain"]);
    assert_eq!(code, Some(2), "{stderr}");
    let brain = home.path().join("brain");
    fs::write(brain.join("junk.txt"), "Mine\n").unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&brain)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", home.path())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["add", "junk.txt"]);
    settings("false");
    let (code, _, stderr) = home.kuma(&["init", "brain"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(git(&["status", "--porcelain"]), "A  junk.txt\n");
    assert_eq!(home.kuma(&["path"]).1, format!("{}\n", brain.display()));
}

#[test]
fn a_store_that_is_itself_a_git_folder_is_refused() {
    let home = Home::new();
    let store = home.path().join("inner");
    let (code, _, stderr) = home.kuma(&["init", "inner"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(home.kuma(&["--store", "inner", "sync"]).0, Some(0));
    // A clone never holds a folder `.git`, and it can hold the files of one, whose settings can
    // start a program.
    for entry in fs::read_dir(store.join(".git")).unwrap() {
        let entry = entry.unwrap();
        fs::rename(entry.path(), store.join(entry.file_name())).unwrap();
    }
    fs::remove_dir(store.join(".git")).unwrap();
    let (code, _, stderr) = home.kuma(&["--store", "inner", "sync"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
}

#[test]
fn a_store_that_is_itself_a_git_folder_starts_no_program_when_git_allows_such_folders() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::new();
    let store = home.path().join("inner");
    let (code, _, stderr) = home.kuma(&["init", "inner"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    for entry in fs::read_dir(store.join(".git")).unwrap() {
        let entry = entry.unwrap();
        fs::rename(entry.path(), store.join(entry.file_name())).unwrap();
    }
    fs::remove_dir(store.join(".git")).unwrap();
    // The folder names a program that git starts when it looks for changed files.
    let marker = home.path().join("marker");
    let program = home.path().join("program");
    let script = format!("#!/bin/sh\necho ran > '{}'\nexit 1\n", marker.display());
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let planted = format!(
        "[core]\n\trepositoryformatversion = 0\n\tworktree = {}\n\tfsmonitor = {}\n",
        store.display(),
        program.display()
    );
    fs::write(store.join("config"), planted).unwrap();
    fs::write(
        home.path().join(".gitconfig"),
        "[safe]\n\tbareRepository = all\n",
    )
    .unwrap();
    // Git itself works in the folder and starts the program.
    let (code, _, stderr) = said(
        command("git", home.path())
            .current_dir(&store)
            .args(["status", "--porcelain"])
            .output()
            .unwrap(),
    );
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(text(&marker), "ran\n");
    fs::remove_file(&marker).unwrap();

    fs::write(store.join("hot.md"), "---\ntitle: Core\n---\n\nTea.\n").unwrap();
    let (code, stdout, stderr) = home.kuma(&["--store", "inner", "save", "hot.md"]);
    assert_eq!(
        (code, marker.exists()),
        (Some(2), false),
        "the exit code, and whether the program ran\nstdout: {stdout}\nstderr: {stderr}"
    );
}
