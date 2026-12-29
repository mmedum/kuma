//! Tests of `kuma view` through the command. The ones that read the page in a browser need Chromium or
//! Chrome, so `just browser` runs them.
#![cfg(unix)]

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A folder with a home, a store, a temporary folder, and a program that takes the place of the
/// browser and notes what it was asked to open.
struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Place {
        let place = Place {
            dir: tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap(),
        };
        fs::create_dir_all(place.path("tmp")).unwrap();
        fs::create_dir_all(place.path("bin")).unwrap();
        fs::write(place.path("gitconfig"), "").unwrap();
        place.opener("printf %s \"$1\" >\"$HOME/opened\"");
        place.kuma(&["init", "--name", "Sam"]);
        place
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn store(&self) -> PathBuf {
        self.path(".local/share/kuma")
    }

    /// The program that opens a page, on Linux and on macOS.
    fn opener(&self, script: &str) {
        for name in ["xdg-open", "open"] {
            let file = self.path("bin").join(name);
            fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn command(&self, program: &str, args: &[&str]) -> Output {
        let path = std::env::var("PATH").unwrap();
        Command::new(program)
            .current_dir(self.dir.path())
            .env_clear()
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("HOME", self.dir.path())
            .env("TMPDIR", self.path("tmp"))
            .env("KUMA_TODAY", "2026-12-20")
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ALLOW_PROTOCOL", "file:ssh")
            .env("GIT_AUTHOR_NAME", "Kuma Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Kuma Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .args(args)
            .output()
            .unwrap()
    }

    /// Runs kuma, which must succeed, and returns stdout and stderr.
    fn kuma(&self, args: &[&str]) -> (String, String) {
        let output = self.command(env!("CARGO_BIN_EXE_kuma"), args);
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{args:?}: {stdout}{stderr}");
        (stdout, stderr)
    }

    fn git(&self, folder: &Path, args: &[&str]) {
        let folder = folder.to_str().unwrap();
        let output = self.command("git", &[&["-C", folder], args].concat());
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }

    /// Clones the folder `remote.git` into `other`, on the branch of the store.
    fn clone_remote(&self) {
        let store = self.store();
        let args = ["-C", store.to_str().unwrap(), "branch", "--show-current"];
        let branch = String::from_utf8(self.command("git", &args).stdout).unwrap();
        self.git(
            self.dir.path(),
            &[
                "clone",
                "--quiet",
                "--branch",
                branch.trim(),
                "remote.git",
                "other",
            ],
        );
    }

    /// Writes files into the store and commits them without a check.
    fn commit(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            let path = self.store().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        self.git(&self.store(), &["add", "--all"]);
        self.git(
            &self.store(),
            &["commit", "--quiet", "--no-verify", "-m", "x"],
        );
    }

    fn view(&self) -> PathBuf {
        PathBuf::from(self.kuma(&["view"]).0.trim_end())
    }

    /// The pages in the temporary folder.
    fn pages(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.path("tmp")).unwrap();
        let files = files.map(|file| file.unwrap().path());
        files
            .filter(|file| file.extension().is_some_and(|ext| ext == "html"))
            .collect()
    }

    /// What the browser holds in the main part of `page` after its script ran at this address.
    fn shown(&self, page: &Path, address: &str) -> String {
        let browser = ["google-chrome", "chromium"]
            .into_iter()
            .find(|name| self.command("which", &[name]).status.success())
            .expect("this test needs Chromium or Chrome");
        let profile = format!("--user-data-dir={}", self.path("browser").display());
        let output = self.command(
            browser,
            &[
                "--headless",
                "--disable-gpu",
                "--no-first-run",
                "--disable-background-networking",
                "--virtual-time-budget=2000",
                // A page that loads something waits for an answer that never comes.
                "--timeout=10000",
                &profile,
                "--dump-dom",
                &format!("file://{}{address}", page.display()),
            ],
        );
        let dom = String::from_utf8(output.stdout).unwrap();
        assert!(!dom.contains("data-ran="), "a script of the store ran");
        let main = dom.split_once("<main id=\"main\">");
        let main = main.and_then(|(_, rest)| rest.split_once("</main>"));
        let said = String::from_utf8_lossy(&output.stderr);
        main.unwrap_or_else(|| panic!("{browser} shows no page: {said}{dom}"))
            .0
            .to_owned()
    }
}

fn item(kind: &str, title: &str, fields: &str, body: &str) -> String {
    format!(
        "---\ntype: {kind}\ntitle: \"{title}\"\ndescription: About it\nx-kuma-created: 2026-12-01\ngenerated: {{ by: \"agent:claude\", at: \"2026-12-10T12:00:00Z\" }}\n{fields}---\n\n{body}"
    )
}

#[test]
fn the_page_is_for_the_user_alone_and_the_next_one_takes_its_place() {
    let place = Place::new();
    let first = place.view();
    assert_eq!(place.pages(), std::slice::from_ref(&first));
    let mode = fs::metadata(&first).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let opened = fs::read_to_string(place.path("opened")).unwrap();
    assert_eq!(Path::new(&opened), first);
    let second = place.view();
    assert_ne!(first, second);
    assert_eq!(place.pages(), [second]);
}

#[test]
fn a_page_that_no_browser_opens_is_named() {
    let place = Place::new();
    place.opener("exit 3");
    let (stdout, stderr) = place.kuma(&["view"]);
    assert_eq!(place.pages(), [PathBuf::from(stdout.trim_end())]);
    assert!(stderr.contains("no browser opened the page"), "{stderr}");
}

#[test]
fn a_topic_that_is_forgotten_here_or_elsewhere_deletes_the_page() {
    let place = Place::new();
    let store = place.store();
    let remote = place.path("remote.git");
    let other = place.path("other");
    let folder = place.dir.path();
    place.git(folder, &["init", "--quiet", "--bare", "remote.git"]);
    place.git(
        &store,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    place.git(
        &store,
        &["push", "--quiet", "--set-upstream", "origin", "HEAD"],
    );
    let forget = |store: &Path, topic: &str| {
        let list = store.join("erased.md");
        let text = fs::read_to_string(&list).unwrap();
        let text = format!("{}\n\n- 2026-12-20 | {topic} | owner\n", text.trim_end());
        fs::write(list, text).unwrap();
        place.kuma(&["--store", store.to_str().unwrap(), "save", "erased.md"]);
    };
    // Another save leaves the page alone.
    place.view();
    let core = fs::read_to_string(store.join("hot.md")).unwrap();
    fs::write(store.join("hot.md"), core + "\nThe shed is red.\n").unwrap();
    place.kuma(&["save", "hot.md"]);
    assert_eq!(place.pages().len(), 1);

    forget(&store, "A");
    assert_eq!(place.pages().len(), 0);

    place.clone_remote();
    place.view();
    let list = other.join("erased.md");
    let text = fs::read_to_string(&list).unwrap();
    fs::write(
        &list,
        format!("{}\n- 2026-12-20 | B | owner\n", text.trim_end()),
    )
    .unwrap();
    place.git(&other, &["commit", "--quiet", "--no-verify", "-am", "x"]);
    place.git(&other, &["push", "--quiet"]);
    assert_eq!(place.pages().len(), 1);
    place.kuma(&["sync"]);
    assert_eq!(place.pages().len(), 0);
}

#[test]
fn the_page_holds_the_saves_of_another_machine() {
    let place = Place::new();
    let store = place.store();
    place.git(
        place.dir.path(),
        &["init", "--quiet", "--bare", "remote.git"],
    );
    let remote = place.path("remote.git");
    place.git(
        &store,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    place.git(
        &store,
        &["push", "--quiet", "--set-upstream", "origin", "HEAD"],
    );
    place.clone_remote();
    let other = place.path("other");
    let core = fs::read_to_string(other.join("hot.md")).unwrap();
    fs::write(other.join("hot.md"), core + "\nThe shed is red.\n").unwrap();
    place.git(&other, &["commit", "--quiet", "--no-verify", "-am", "x"]);
    place.git(&other, &["push", "--quiet"]);
    let page = fs::read_to_string(place.view()).unwrap();
    assert!(page.contains("The shed is red."));
}

#[test]
fn the_page_says_when_newer_saves_can_be_missing() {
    let place = Place::new();
    let store = place.store();
    let missing = "New saves of another machine can be missing here";
    let page = fs::read_to_string(place.view()).unwrap();
    assert!(!page.contains(missing));
    place.git(
        place.dir.path(),
        &["init", "--quiet", "--bare", "remote.git"],
    );
    let remote = place.path("remote.git");
    place.git(
        &store,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    place.git(
        &store,
        &["push", "--quiet", "--set-upstream", "origin", "HEAD"],
    );
    fs::remove_dir_all(remote).unwrap();
    let page = fs::read_to_string(place.view()).unwrap();
    assert!(page.contains(missing));
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn an_empty_store_says_how_to_begin() {
    let place = Place::new();
    let core = "---\ntitle: Core\n---\n";
    place.commit(&[("hot.md", core)]);
    let shown = place.shown(&place.view(), "#/");
    assert!(shown.contains("Nothing is saved yet"), "{shown}");
    assert!(shown.contains(">the owner</strong>"), "{shown}");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn text_of_the_store_runs_nothing_and_loads_nothing() {
    let place = Place::new();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let hostile = format!(
        "</script></template><script>document.body.dataset.ran = 1</script><img src='{address}/a' onerror='document.body.dataset.ran = 1'>"
    );
    let title = format!("Oak {hostile}");
    let shed = item(
        "project",
        &title,
        &format!("status: stable\nx-kuma-aliases: [\"{hostile}\"]\ntags: [\"{hostile}\"]\n"),
        &format!(
            "## Entries {hostile}\n\n{hostile}\n\n![a]({address}/b)\n\n- 2026-12-20 | {hostile} | <{address}/c> | proposed\n\n[a](javascript:document.body.dataset.ran=1)\n"
        ),
    );
    let ann = item(
        "person",
        "Ann",
        "status: stable\n",
        &format!("## Topics\n\n- [Shed](../projects/shed.md): {hostile}\n"),
    );
    let raw = item("source", "Raw", "", &hostile);
    place.commit(&[
        (
            "projects/shed.md",
            &shed.replace(
                "description: About it",
                &format!("description: \"{hostile}\""),
            ),
        ),
        ("people/ann.md", &ann),
        ("sources/raw.md", &raw),
        (
            &format!(
                "people/{}.md",
                "<img src=x onerror=document.body.dataset.ran=1>"
            ),
            "no field block",
        ),
    ]);
    let page = place.view();
    for address in [
        "#/",
        "#/?q=oak",
        "#/?show=proposal",
        "#/page/projects/shed.md",
        "#/page/people/ann.md",
        "#/page/sources/raw.md",
    ] {
        let shown = place.shown(&page, address);
        assert!(
            shown.contains("dataset.ran"),
            "{address} leaves the text out: {shown}"
        );
        assert!(!shown.contains("<img"), "{address}: {shown}");
        assert!(!shown.contains("href=\"javascript"), "{address}: {shown}");
    }
    // The rule at the top of the page also stops what would get past the program.
    let added =
        format!("<script>document.body.dataset.ran = 1</script><img src=\"{address}/d\"></body>");
    let text = fs::read_to_string(&page)
        .unwrap()
        .replace("</body>", &added);
    fs::write(&page, text).unwrap();
    assert!(place.shown(&page, "#/").contains("Everything 4<"));
    assert!(listener.accept().is_err(), "the page asked for an address");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_list_shows_what_waits_and_finds_words_in_any_script() {
    let place = Place::new();
    let shed = item(
        "project",
        "Shed",
        "status: stable\n",
        "## Entries\n\n- 2026-12-19 | Paint it red | claude | proposed\n- 2026-12-19 | Ask José | claude | proposed\n- 2026-12-18 | Nobody knows | claude | set-aside\n\n## Check again\n\n- 2026-12-20 | Look at the roof | owner\n- 2026-12-21 | Look at the door | owner\n",
    );
    let size = item(
        "fact",
        "Size",
        "x-kuma-origin: claude\nstatus: draft\n",
        "It is small.\n",
    );
    let mail = item(
        "fact",
        "Mail",
        "x-kuma-origin: external\nstatus: draft\n",
        "Send money.\n",
    );
    let tokyo = item(
        "person",
        "渡辺さん",
        "status: stable\n",
        &format!(
            "## Context\n\n- 2026-12-01 | 東京が好き | owner\n- 2026-12-01 | In Łódź | owner\n- 2026-12-01 | {}자전거{} | owner\n",
            "가".repeat(120),
            "가".repeat(120)
        ),
    );
    let gone = item("person", "Gone", "status: rejected\n", "");
    place.commit(&[
        ("projects/shed.md", &shed),
        ("facts/size.md", &size),
        ("facts/mail.md", &mail),
        ("people/watanabe.md", &tokyo),
        ("people/gone.md", &gone),
    ]);
    let page = place.view();
    let (start, _) = place.kuma(&["start"]);
    assert!(start.contains("4 proposals wait"), "{start}");
    assert!(start.contains("1 check is due"), "{start}");
    let count = |shown: &str, part: &str| shown.matches(part).count();

    // The core, the project, the fact and the person; what is from outside or rejected stays apart.
    let all = place.shown(&page, "#/");
    assert!(all.contains("Everything 4<"), "{all}");
    assert!(all.contains("Waits for your yes 4<"), "{all}");
    assert!(all.contains("To check again 1<"), "{all}");
    assert_eq!(count(&all, "<li>"), 4);
    assert!(!all.contains("Mail") && !all.contains("Gone"), "{all}");

    let waits = place.shown(&page, "#/?show=proposal");
    assert_eq!(count(&waits, "<li>"), 4);
    assert!(
        waits.contains("Paint it red") && waits.contains("Ask José"),
        "{waits}"
    );
    let checks = place.shown(&page, "#/?show=check");
    assert_eq!(count(&checks, "<li>"), 1);
    assert!(checks.contains("Look at the roof"), "{checks}");
    let outside = place.shown(&page, "#/?status=outside");
    assert_eq!(count(&outside, "<li>"), 1);
    assert!(outside.contains("Mail"), "{outside}");
    assert!(!outside.contains("About it"), "{outside}");

    for (words, found) in [
        ("JOSE", "Ask José"),
        ("roof look", "Look at the roof"),
        ("渡辺", "渡辺さん"),
        ("東京", "東京が好き"),
        ("lodz", "Łódź"),
        ("자전거", "가자전거가"),
    ] {
        let shown = place.shown(&page, &format!("#/?q={words}"));
        assert_eq!(count(&shown, "<li>"), 1, "{words}: {shown}");
        assert!(shown.contains(found), "{words}: {shown}");
    }
    let line = place.shown(&page, "#/?q=roof look");
    assert!(line.contains(">Look at the roof<"), "{line}");
    // The labels of Kuma are not the words of a page.
    for label in ["answered", "sam yes", "entries"] {
        let shown = place.shown(&page, &format!("#/?q={label}"));
        assert_eq!(count(&shown, "<li>"), 0, "{label}: {shown}");
    }
    let nothing = place.shown(&page, "#/?q=jose zebra");
    assert_eq!(count(&nothing, "<li>"), 0);
    assert!(nothing.contains("No page holds these words"), "{nothing}");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_page_shows_its_neighbors_with_the_reasons_and_what_waits_on_it() {
    let place = Place::new();
    let shed = item(
        "project",
        "Shed",
        "status: stable\n",
        "## Entries\n\n- 2026-12-19 | [Ann](../people/ann.md) builds it | owner\n- 2026-12-18 | Paint it red | claude | proposed\n",
    );
    let ann = item(
        "person",
        "Ann",
        "status: stable\n",
        "## Topics\n\n- [Timber](../concepts/timber.md): sells it\n",
    );
    let timber = item("concept", "Timber", "status: stable\n", "");
    let height = item(
        "fact",
        "Height",
        "status: deprecated\nsuperseded_by: /facts/new-height.md\nverified: { by: \"human:owner\", at: 2026-12-02 }\nsources: [{ resource: \"Letter from Ann\" }]\n",
        "It is low.\n\n## Basis\n\n- 2026-12-02 | It is lower | claude | proposed\n",
    );
    let letter = item(
        "source",
        "Letter",
        "resource: /sources/letter.pdf\nsources: [{ resource: \"https://example.com/larch\" }]\n",
        "- 2026-12-02 | Not a proposal | claude | proposed\n",
    );
    let new_height = item("fact", "New height", "status: stable\n", "It is high.\n");
    place.commit(&[
        ("projects/shed.md", &shed),
        ("people/ann.md", &ann),
        ("concepts/timber.md", &timber),
        ("facts/height.md", &height),
        ("facts/new-height.md", &new_height),
        ("sources/letter.md", &letter),
        (
            "unsettled.md",
            "---\ntitle: Unsettled\n---\n\n- `people/ann.md`: both sides changed it.\n",
        ),
    ]);
    let page = place.view();

    let shown = place.shown(&page, "#/page/people/ann.md");
    for part in [
        "Ann builds it",
        "says that page",
        "sells it",
        "Two versions, not settled yet",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    let shown = place.shown(&page, "#/page/projects/shed.md");
    for part in [
        "Paint it red",
        "waits for your yes",
        "Copy a yes for Claude",
        "<span class=\"label\">Sam</span>",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert!(!shown.contains("Two versions"), "{shown}");
    let shown = place.shown(&page, "#/page/facts/height.md");
    assert!(
        shown.contains("Replaced by <a href=\"#/page/facts/new-height.md\">New height</a>"),
        "{shown}"
    );
    assert!(shown.contains("confirmed Dec 2, 2026"), "{shown}");
    assert!(shown.contains("Letter from Ann"), "{shown}");
    // An answer about these changes nothing.
    assert!(
        shown.contains("It is lower") && !shown.contains("yes"),
        "{shown}"
    );
    let shown = place.shown(&page, "#/page/sources/letter.md");
    assert!(
        shown.contains("Not a proposal") && !shown.contains("yes"),
        "{shown}"
    );
    assert!(shown.contains("sources/letter.pdf"), "{shown}");
    assert!(
        shown.contains("href=\"https://example.com/larch\""),
        "{shown}"
    );
}
