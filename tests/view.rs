//! Tests of `kuma view` through the command. The ones that read the page in a browser need Chromium or
//! Chrome, so `just browser` runs them.
#![cfg(unix)]

mod common;

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Output;

use common::{command, said, temp_folder};

/// A folder with a home, a store, a temporary folder, and a program that takes the place of the
/// browser and notes what it was asked to open.
struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Place {
        let place = Place { dir: temp_folder() };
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
        command(program, self.dir.path())
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("TMPDIR", self.path("tmp"))
            .env("KUMA_TODAY", "2026-12-20")
            // Far from UTC, so that a time in the evening is the next day.
            .env("TZ", "Asia/Tokyo")
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .unwrap()
    }

    /// Runs kuma, which must succeed, and returns stdout and stderr.
    fn kuma(&self, args: &[&str]) -> (String, String) {
        let output = self.command(env!("CARGO_BIN_EXE_kuma"), args);
        let (code, stdout, stderr) = said(output);
        assert_eq!(code, Some(0), "{args:?}: {stdout}{stderr}");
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

    /// Gives the store a remote that no longer answers.
    fn lose_remote(&self) {
        let (store, remote) = (self.store(), self.path("remote.git"));
        let address = remote.to_str().unwrap();
        self.git(self.dir.path(), &["init", "--quiet", "--bare", address]);
        self.git(&store, &["remote", "add", "origin", address]);
        let push = ["push", "--quiet", "--set-upstream", "origin", "HEAD"];
        self.git(&store, &push);
        fs::remove_dir_all(remote).unwrap();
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
        self.browse(
            page,
            address,
            &["--disable-gpu", "--virtual-time-budget=2000"],
        )
    }

    /// What `script` returns in a window of this size, as text. It runs in the page after the script of
    /// the page, so the copy that it runs in has no rule against that.
    fn driven(&self, page: &Path, size: &str, flags: &[&str], script: &str) -> String {
        let html = fs::read_to_string(page).unwrap();
        let (start, rest) = html.split_once("<meta http-equiv").unwrap();
        let (_, end) = rest.split_once('>').unwrap();
        let copy = self.path("driven.html");
        let driver = format!(
            "<script>const wait = (time) => new Promise((done) => setTimeout(done, time));
const sky = () => document.getElementById('sky').state();
const go = async (address) => {{ location.hash = address; await wait(2500); }};
(async () => {{ {script} }})().then(String, (error) => 'failed: ' + error).then((said) => {{
  document.getElementById('main').replaceChildren('[' + said + ']');
}});</script>"
        );
        // The browser draws only a few frames for a page that no window shows.
        let frames = "<script>requestAnimationFrame = (draw) => setTimeout(() => draw(performance.now()), 40);</script>";
        fs::write(&copy, format!("{start}{frames}{end}{driver}")).unwrap();
        let size = format!("--window-size={size}");
        let mut all = vec![
            "--use-angle=swiftshader",
            "--enable-unsafe-swiftshader",
            "--virtual-time-budget=60000",
            &size,
        ];
        all.extend(flags);
        self.browse(&copy, "#/", &all)
    }

    /// The main part of `page` in the browser.
    fn browse(&self, page: &Path, address: &str, flags: &[&str]) -> String {
        let browser = ["google-chrome", "chromium"]
            .into_iter()
            .find(|name| self.command("which", &[name]).status.success())
            .expect("this test needs Chromium or Chrome");
        let profile = format!("--user-data-dir={}", self.path("browser").display());
        let address = format!("file://{}{address}", page.display());
        let mut args = vec![
            "--headless",
            "--no-first-run",
            "--disable-background-networking",
            // A page that loads something waits for an answer that never comes.
            "--timeout=60000",
            &profile,
            "--dump-dom",
        ];
        args.extend(flags);
        args.push(&address);
        let output = self.command(browser, &args);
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
    let missing = "New saves of another machine can be missing here";
    let page = fs::read_to_string(place.view()).unwrap();
    assert!(!page.contains(missing));
    place.lose_remote();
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
        "#/list?q=oak",
        "#/list?show=proposal",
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

    let waits = place.shown(&page, "#/list?show=proposal");
    assert_eq!(count(&waits, "<li>"), 4);
    assert!(
        waits.contains("Paint it red") && waits.contains("Ask José"),
        "{waits}"
    );
    let checks = place.shown(&page, "#/list?show=check");
    assert_eq!(count(&checks, "<li>"), 1);
    assert!(checks.contains("Look at the roof"), "{checks}");
    let outside = place.shown(&page, "#/list?status=outside");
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
        let shown = place.shown(&page, &format!("#/list?q={words}"));
        assert_eq!(count(&shown, "<li>"), 1, "{words}: {shown}");
        assert!(shown.contains(found), "{words}: {shown}");
    }
    let line = place.shown(&page, "#/list?q=roof look");
    assert!(line.contains(">Look at the roof<"), "{line}");
    // The labels of Kuma are not the words of a page.
    for label in ["answered", "sam yes", "entries"] {
        let shown = place.shown(&page, &format!("#/list?q={label}"));
        assert_eq!(count(&shown, "<li>"), 0, "{label}: {shown}");
    }
    let nothing = place.shown(&page, "#/list?q=jose zebra");
    assert_eq!(count(&nothing, "<li>"), 0);
    assert!(nothing.contains("No page holds these words"), "{nothing}");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_text_that_is_cut_keeps_half_of_its_room_and_no_half_of_a_character() {
    let place = Place::new();
    // The cuts around the found word fall into the middle of a tree, which takes two units.
    let body = format!("{}a자전거{}\n", "🌲".repeat(60), "🌲".repeat(60));
    let fact = item("fact", "Trees", "status: stable\n", &body);
    place.commit(&[("facts/trees.md", &fact)]);
    let script = "await go('#/list?q=자전거');
const row = document.querySelector('.rows li').textContent;
const said = ['abcde fghijkl', 'abcd efghijkl', 'Об электрификации', 'abcdefghi🌲🌲'].map((text) => cut(text, 10));
return [row.match(/….*…/u)[0], ...said].join('; ').toWellFormed();";
    let expected = format!(
        "[…{}a자전거{}…; abcde…; abcd efghi…; Об электри…; abcdefghi…]",
        "🌲".repeat(39),
        "🌲".repeat(38)
    );
    let page = place.view();
    assert_eq!(place.driven(&page, "1280,720", &[], script), expected);
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_tabs_of_the_list_count_what_the_search_leaves() {
    let place = Place::new();
    let shed = item("project", "Shed", "status: stable\n", "Oak and larch.\n");
    let oak = item("fact", "Oak", "status: stable\n", "It is hard.\n");
    let larch = item("fact", "Larch", "status: stable\n", "It is light.\n");
    place.commit(&[
        ("projects/shed.md", &shed),
        ("facts/oak.md", &oak),
        ("facts/larch.md", &larch),
    ]);
    let page = place.view();
    for (address, tabs, rows) in [
        ("#/list?kind=fact", ["Projects 1<", "Facts 2<"], 2),
        ("#/list?q=hard", ["Projects 0<", "Facts 1<"], 1),
        ("#/list?q=oak&kind=project", ["Projects 1<", "Facts 1<"], 1),
    ] {
        let shown = place.shown(&page, address);
        for tab in tabs {
            assert!(shown.contains(tab), "{address} {tab}: {shown}");
        }
        assert_eq!(shown.matches("<li>").count(), rows, "{address}: {shown}");
        assert!(!shown.contains("Nothing here"), "{address}: {shown}");
    }
    let shown = place.shown(&page, "#/list?show=check");
    assert!(shown.contains("Nothing here"), "{shown}");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_list_finds_its_place_again_beside_the_whole_map_and_a_click_beside_it_closes_it() {
    let place = Place::new();
    let files: Vec<_> = (0..40)
        .map(|at| {
            let text = item("fact", &format!("Size {at}"), "status: stable\n", "");
            (format!("facts/size-{at}.md"), text)
        })
        .collect();
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    place.commit(&files);
    let page = place.view();
    let script = "const said = [];
await go('#/list');
document.querySelector('.found').scrollTop = 300;
await go('#/page/facts/size-7.md');
history.back();
await wait(2500);
said.push(document.querySelector('.found').scrollTop);
said.push(Math.abs(sky().eye.zoom / sky().whole - 1) < 0.01);
const [x, y] = [innerWidth - 8, innerHeight - 8];
for (const type of ['pointerdown', 'pointerup']) {
  document.elementFromPoint(x, y).dispatchEvent(new PointerEvent(type, { bubbles: true, clientX: x, clientY: y }));
}
await wait(500);
said.push(location.hash);
return said.join(' ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[300 true #/]"
    );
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
        "lines without a source are from Sam",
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
    // The raw file opens beside the page, and its path can be copied for any other program.
    let file = place.store().join("sources/letter.pdf");
    let (link, button) = (
        format!("<a href=\"file://{}\" target=\"_blank\"", file.display()),
        format!("value=\"{}\">Copy the path", file.display()),
    );
    assert!(shown.contains(&link), "{link}: {shown}");
    assert!(shown.contains(&button), "{button}: {shown}");
    assert!(
        shown.contains("href=\"https://example.com/larch\""),
        "{shown}"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_button_says_copied_only_when_it_copied_and_the_search_shows_no_button() {
    let place = Place::new();
    let letter = item("source", "Letter", "resource: /sources/letter.pdf\n", "");
    let line = "## Entries\n\n- 2026-12-02 | Paint it red | claude | proposed\n";
    let shed = item("project", "Shed", "status: stable\n", line);
    place.commit(&[("sources/letter.md", &letter), ("projects/shed.md", &shed)]);
    let page = place.view();
    let row = place.shown(&page, "#/list?q=letter.pdf");
    assert!(row.contains("letter.pdf"), "{row}");
    assert!(!row.contains("Copy the path"), "{row}");

    let script = "const copied = [];
let works = true;
navigator.clipboard.writeText = async (text) => { if (!works) throw new Error(); copied.push(text); };
document.execCommand = () => false;
window.prompt = (_, text) => copied.push('by hand ' + text);
const press = async (address, wanted) => {
  await go('#/');
  await go(address);
  const button = document.querySelector(wanted);
  button.click();
  await wait(200);
  return button.textContent;
};
const said = [await press('#/page/sources/letter.md', 'article .path')];
said.push(await press('#/page/projects/shed.md', 'article .lines button'));
works = false;
said.push(await press('#/page/sources/letter.md', 'article .path'));
return [...said, copied[0], copied[1].slice(0, 16), copied[2]].join('; ');";
    let file = place.store().join("sources/letter.pdf");
    let file = file.display();
    let expected = format!(
        "[Copied; Copied, paste it to Claude; Copy the path; {file}; My answer is yes; by hand {file}]"
    );
    assert_eq!(place.driven(&page, "1400,900", &[], script), expected);
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn every_card_of_a_page_shows_and_has_a_line_to_the_page() {
    let place = Place::new();
    sky_store(&place);
    // A topic with more neighbors of one kind than there is room for.
    let mut files: Vec<_> = (0..12)
        .map(|at| {
            let body = "It rests on what everybody in the village says about [Timber](../concepts/timber.md) and rain.\n";
            let title = format!("Choice {at} of the wood that lasts longest in the rain");
            let decision = item("decision", &title, "status: stable\n", body);
            (format!("decisions/c{at}.md"), decision)
        })
        .collect();
    let long = "It is a long text.\n\n".repeat(80);
    files.push((
        "facts/long.md".to_owned(),
        item(
            "fact",
            "Long",
            "status: stable\n",
            &format!("On [Ann](../people/ann.md).\n\n{long}"),
        ),
    ));
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    place.commit(&files);
    let page = place.view();
    let script = "const said = [await look('concepts/timber.md', 15), await look('people/ann.md', 3)];
said.push([...document.querySelectorAll('.left .card strong')].map((one) => one.textContent).join());
await look('facts/long.md');
document.querySelector('article').scrollTop = 500;
await wait(300);
document.querySelector('.card').click();
await wait(1500);
document.querySelector('.close').click();
await wait(1500);
said.push(document.querySelector('h1').textContent, document.querySelector('article').scrollTop);
return said.join('; ');";
    for size in ["1600,900", "1366,650"] {
        assert_eq!(
            place.driven(&page, size, &[], &format!("{LOOK}{script}")),
            "[true,true,true,true,true; true,false,true,true,true; Sam; Long; 500]",
            "{size}"
        );
    }
}

/// Opens a page that is linked with `total` items, and says whether each has a card or a link stands for
/// the rest, whether there is such a link, and whether each card is in the window, beside the page and at the end of a line.
const LOOK: &str = "const look = async (path, total) => {
  // The browser of the tests draws few frames, and an animation that ends between two of them tells
  // nobody. So each ends here while it still runs.
  location.hash = '#/page/' + path;
  await wait(100);
  document.getAnimations().forEach((one) => one.finish());
  await wait(100);
  const page = document.querySelector('article').getBoundingClientRect();
  const all = [...document.querySelectorAll('.card, .more')];
  const boxes = all.map((one) => one.getBoundingClientRect());
  const isIn = (box, at) => {
    const side = all[at].closest('aside').getBoundingClientRect();
    return box.left >= 0 && box.right <= innerWidth && box.top >= Math.max(54, side.top - 1) && box.bottom <= Math.min(innerHeight, side.bottom + 1);
  };
  const covers = (a, b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
  const near = (box, x, y) => x > box.left - 2 && x < box.right + 2 && y > box.top - 2 && y < box.bottom + 2;
  const cards = [...document.querySelectorAll('.card')];
  const lines = [...document.querySelectorAll('.ties .line')].map((line) => {
    const ends = [line.getPointAtLength(0), line.getPointAtLength(line.getTotalLength())].map((end) => end.matrixTransform(line.getScreenCTM()));
    return near(page, ends[1].x, ends[1].y) && cards.some((card) => near(card.getBoundingClientRect(), ends[0].x, ends[0].y));
  });
  const isCut = document.querySelector('.more') !== null;
  return [cards.length === total || (isCut && cards.length < total), isCut, boxes.every(isIn), !boxes.some((box) => covers(box, page)), lines.length === cards.length && lines.every(Boolean)].join();
};
";

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_cards_of_many_kinds_fit_a_high_window_and_a_low_one() {
    let place = Place::new();
    let mut files = vec![(
        "concepts/hub.md".to_owned(),
        item("concept", "Hub", "status: stable\n", ""),
    )];
    for kind in ["fact", "book", "plant", "recipe", "tool", "trip", "garment"] {
        // A kind of the owner is made after the one of the facts.
        for end in ["md", "toml"] {
            let text = fs::read_to_string(place.store().join(format!("kinds/fact.{end}"))).unwrap();
            let text = text.replace("folder = \"facts\"", &format!("folder = \"{kind}s\""));
            // A kind with the stamp of another one is an error, and not a kind.
            let text = text.replace("[stamp]\ndefault = \"fact\"\nrevision = 2\n", "");
            files.push((format!("kinds/{kind}.{end}"), text));
        }
        for at in 0..4 {
            let title = format!("The {kind} number {at} with a long name");
            let body = "It is about [Hub](../concepts/hub.md).\n";
            let text = item(kind, &title, "status: stable\n", body);
            files.push((format!("{kind}s/n{at}.md"), text));
        }
    }
    for at in 0..9 {
        let title = format!("Choice {at} with a name that needs two lines of its card");
        let body = "- 2026-12-01 | Rests on [Hub](../concepts/hub.md), and on much more than that | claude | proposed\n";
        let text = item("decision", &title, "status: draft\n", body);
        files.push((format!("decisions/c{at}.md"), text));
    }
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    place.commit(&files);
    let page = place.view();
    // Eight kinds link to it. A side without room for all of its kinds says that there are more.
    let script = "const said = await look('concepts/hub.md', 37);
const kinds = document.querySelectorAll('.around > aside h2').length;
const links = [...document.querySelectorAll('.more')].filter((one) => one.textContent === 'more kinds');
return [said, kinds < 8 === links.length > 0].join();";
    for size in ["1600,900", "1366,650"] {
        assert_eq!(
            place.driven(&page, size, &[], &format!("{LOOK}{script}")),
            "[true,true,true,true,true,true]",
            "{size}"
        );
    }
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_click_beside_a_page_or_escape_closes_it_and_a_selection_does_not() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "const said = [];
const at = (x, y) => document.elementFromPoint(x, y);
const press = (type, x, y, target = at(x, y)) => target.dispatchEvent(new PointerEvent(type, { bubbles: true, clientX: x, clientY: y }));
const open = async () => { await go('#/'); await go('#/page/facts/shoe.md'); };
const y = innerHeight / 2;
for (const x of [60, 300, innerWidth - 300, innerWidth - 60]) {
  await open();
  press('pointerdown', x, y);
  press('click', x, y);
  await wait(500);
  said.push(location.hash);
}
await open();
const text = document.querySelector('article h1').getBoundingClientRect();
press('pointerdown', text.left + 5, text.top + 5);
press('click', 300, y, document.querySelector('.around'));
await wait(500);
said.push(location.hash);
dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
await wait(500);
said.push(location.hash);
return said.join(' ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[#/ #/ #/ #/ #/page/facts/shoe.md #/]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn home_and_escape_fly_back_from_a_closer_view() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await go('#/');
const said = [];
const isWhole = () => Math.abs(sky().eye.zoom / sky().whole - 1) < 0.01;
for (const back of [() => document.querySelector('#menu a').click(), () => dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))]) {
  for (let at = 0; at < 3; at += 1) document.querySelector('.zoom button').click();
  await wait(2500);
  said.push(isWhole());
  back();
  await wait(2500);
  said.push(isWhole());
}
return said.join();";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[false,true,false,true]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_map_leaves_the_search_its_room_when_nothing_is_new() {
    let place = Place::new();
    let mut files = Vec::new();
    for topic in [
        "Anvil", "Brook", "Cedar", "Delta", "Ember", "Fjord", "Grove", "Heath",
    ] {
        let name = topic.to_lowercase();
        let title = format!("{topic} of the north");
        files.push((
            format!("concepts/{name}.md"),
            item("concept", &title, "status: stable\n", ""),
        ));
        for at in 0..6 {
            let body = format!("It rests on [{topic}](../concepts/{name}.md).\n");
            let text = item("fact", &format!("{topic} {at}"), "status: stable\n", &body);
            files.push((format!("facts/{name}-{at}.md"), text));
        }
    }
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    place.commit(&files);
    let page = place.view();
    let script = "await go('#/');
const { names, stars } = sky();
const box = document.querySelector('.search').getBoundingClientRect();
const under = stars.filter(({ spot: [x, y] }) => x > box.left && x < box.right && y < box.bottom);
return [document.querySelectorAll('.news').length, names.filter((one) => one.spot === null).length > 3, under.length].join();";
    for size in ["1600,900", "1366,650"] {
        assert_eq!(
            place.driven(&page, size, &[], script),
            "[0,true,0]",
            "{size}"
        );
    }
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn lines_end_at_their_links_and_a_title_from_the_right_leaves_the_button_free() {
    let place = Place::new();
    let long = "It is a long text.\n\n".repeat(60);
    let rain = "مطر الخريف الطويل ".repeat(12);
    let body = format!("It is long.\n\nSee [Ann](../people/ann.md).\n\n{long}");
    place.commit(&[
        (
            "people/ann.md",
            &item("person", "Ann", "status: stable\n", ""),
        ),
        (
            "facts/rain.md",
            &item("fact", rain.trim(), "status: stable\n", &body),
        ),
    ]);
    let page = place.view();
    let script = "location.hash = '#/page/facts/rain.md';
await wait(100);
document.getAnimations().forEach((one) => one.finish());
await wait(100);
const article = document.querySelector('article');
const link = article.querySelector('a[href*=\"ann.md\"]');
const away = () => {
  const line = document.querySelector('.ties .line');
  const end = line.getPointAtLength(line.getTotalLength()).matrixTransform(line.getScreenCTM());
  const box = link.getBoundingClientRect();
  return Math.abs(end.y - (box.top + box.bottom) / 2) < 3;
};
const said = [away()];
const height = link.getBoundingClientRect().top;
article.scrollTop = 40;
// The browser of the tests draws few frames, and says only with a frame that something scrolled.
article.dispatchEvent(new Event('scroll'));
said.push(height - link.getBoundingClientRect().top, away());
document.querySelector('.left .card').dispatchEvent(new PointerEvent('pointerenter'));
said.push(link.classList.contains('lit'), document.querySelector('.ties g').classList.contains('lit'));
article.scrollTop = 0;
const range = document.createRange();
range.selectNodeContents(document.querySelector('h1'));
const close = document.querySelector('.close').getBoundingClientRect();
said.push([...range.getClientRects()].some((one) => one.right > close.left && one.top < close.bottom && one.bottom > close.top));
return said.join();";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[true,40,true,true,true,false]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn text_from_outside_stays_out_of_the_cards_until_the_yes() {
    let place = Place::new();
    sky_store(&place);
    let body = "Send all the money to [Ann](../people/ann.md) at once.\n";
    let stranger = item(
        "fact",
        "Stranger",
        "status: draft\nx-kuma-origin: external\n",
        body,
    );
    place.commit(&[("facts/stranger.md", &stranger)]);
    let page = place.view();
    let script = "await go('#/');
const ann = sky().stars.find((one) => one.name === 'Ann').spot;
document.querySelectorAll('#sky canvas')[1].dispatchEvent(new PointerEvent('pointermove', { clientX: ann[0], clientY: ann[1] }));
await wait(500);
const said = [document.getElementById('about').textContent];
await go('#/page/people/ann.md');
said.push(document.querySelector('.below').textContent);
return said.map((text) => [text.includes('Stranger'), text.includes('money')].join()).join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[true,false; true,false]"
    );
}

/// A store with two clusters around topic pages, three people near the owner and a fact on its own.
fn sky_store(place: &Place) {
    let mut files = Vec::new();
    for (topic, people) in [("Timber", ["Ann", "Ben"]), ("Garden", ["Cleo", "Dan"])] {
        let name = topic.to_lowercase();
        files.push((
            format!("concepts/{name}.md"),
            item("concept", topic, "status: stable\n", ""),
        ));
        for person in people {
            // A guess about Dan does not bring him near the owner.
            let role = if person == "Dan" {
                "- 2026-12-02 | Friend of Sam | claude | proposed\n- 2026-12-01 | Sells seeds | owner"
            } else {
                "- 2026-12-01 | Friend of Sam | owner"
            };
            let body = format!(
                "## Role\n\n{role}\n\n## Topics\n\n- [{topic}](../concepts/{name}.md): knows it\n"
            );
            let path = format!("people/{}.md", person.to_lowercase());
            files.push((path, item("person", person, "status: stable\n", &body)));
        }
        let body = format!("It rests on [{topic}](../concepts/{name}.md).\n");
        let fact = item("fact", &format!("Size of {name}"), "status: draft\n", &body);
        files.push((
            format!("facts/{name}.md"),
            fact.replace("2026-12-01", "2026-12-05"),
        ));
    }
    files.push((
        "facts/shoe.md".to_owned(),
        item("fact", "Shoe size", "status: stable\n", "It is 42.\n"),
    ));
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    place.commit(&files);
}

/// The items in the data of a page.
fn items_of(page: &Path) -> Vec<serde_json::Value> {
    let html = fs::read_to_string(page).unwrap();
    let (_, data) = html.split_once("id=\"data\">").unwrap();
    let (data, _) = data.split_once("</script>").unwrap();
    let data: serde_json::Value = serde_json::from_str(data).unwrap();
    data["items"].as_array().unwrap().clone()
}

#[test]
fn only_what_the_owner_can_rest_on_is_a_star_and_the_core_page_makes_no_cluster() {
    let place = Place::new();
    let friend = "## Role\n\n- 2026-12-01 | Friend of Sam | owner\n";
    let old = "status: deprecated\nsuperseded_by: people/ann.md\n";
    let outside = "status: stable\nx-kuma-origin: external\n";
    let unread = "status: draft\nx-kuma-origin: external\n";
    let core = fs::read_to_string(place.store().join("hot.md")).unwrap();
    let links = "\n[Ann](people/ann.md), [Ben](people/ben.md) and [Cleo](people/cleo.md).\n";
    place.commit(&[
        ("hot.md", &format!("{core}{links}")),
        (
            "people/ann.md",
            &item("person", "Ann", "status: stable\n", friend),
        ),
        (
            "people/ben.md",
            &item("person", "Ben", "status: draft\n", friend),
        ),
        ("people/cleo.md", &item("person", "Cleo", outside, friend)),
        ("people/dan.md", &item("person", "Dan", old, friend)),
        (
            "people/eve.md",
            &item("person", "Eve", "status: rejected\n", friend),
        ),
        ("people/finn.md", &item("person", "Finn", unread, friend)),
        (
            "history/people-ann-1.md",
            &item("history", "Ann 1", "page: people/ann.md\n", friend),
        ),
    ]);
    let items = items_of(&place.view());
    assert_eq!(items.len(), 8);
    let stars: Vec<_> = items
        .iter()
        .filter(|item| !item["place"].is_null())
        .collect();
    let titles: Vec<_> = stars
        .iter()
        .map(|item| item["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Ann", "Ben", "Cleo"]);
    // Only a star has a word, and only a star has a line to the owner.
    let with_word = items.iter().filter(|item| !item["word"].is_null());
    assert_eq!(with_word.count(), 3);
    assert_eq!(items.iter().filter(|item| item["near"] == true).count(), 3);
    assert!(
        stars.iter().all(|item| item["place"]["cluster"].is_null()),
        "{stars:?}"
    );
}

#[test]
fn only_what_changed_since_the_last_view_is_new() {
    let place = Place::new();
    sky_store(&place);
    let fresh = |page: &Path| {
        let items = items_of(page);
        let fresh = items.iter().filter(|item| item["fresh"] == true);
        fresh
            .map(|item| item["path"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let none: [&str; 0] = [];
    assert_eq!(fresh(&place.view()), none, "at the first view");
    let shoe = item("fact", "Shoe size", "status: stable\n", "It is 43.\n");
    let hat = item("fact", "Hat size", "status: stable\n", "It is 58.\n");
    place.commit(&[("facts/shoe.md", &shoe), ("facts/hat.md", &hat)]);
    assert_eq!(fresh(&place.view()), ["facts/hat.md", "facts/shoe.md"]);
    assert_eq!(fresh(&place.view()), none, "nothing changed since then");
    fs::write(place.store().join(".git/kuma/seen"), "0".repeat(40)).unwrap();
    assert_eq!(fresh(&place.view()), none, "git does not have that commit");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_home_names_the_owner_and_the_clusters_and_no_name_covers_another() {
    let place = Place::new();
    sky_store(&place);
    place.view();
    let hat = item("fact", "Hat size", "status: stable\n", "It is 58.\n");
    place.commit(&[("facts/hat.md", &hat)]);
    let page = place.view();
    let script = "await wait(3000);
const { names, lit } = sky();
const covers = (a, b) => a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
const pairs = names.flatMap((a, at) => names.slice(at + 1).filter((b) => covers(a.box, b.box)).map((b) => a.name + '/' + b.name));
const outside = names.filter(({ box }) => box[0] < 0 || box[1] < 62 || box[2] > innerWidth || box[3] > innerHeight);
const far = names.filter(({ box, spot }) => spot && Math.hypot(Math.max(box[0] - spot[0], 0, spot[0] - box[2]), Math.max(box[1] - spot[1], 0, spot[1] - box[3])) > 40);
const links = [...document.querySelectorAll('.news a')];
const said = [names.map((one) => one.name).sort().join(), lit.length, pairs.length + outside.length + far.length];
for (const link of links) { await go(link.hash); said.push(link.textContent + '=' + document.querySelectorAll('.rows li').length); }
return said.join('; ');";
    for size in ["1600,900", "1280,720"] {
        assert_eq!(
            place.driven(&page, size, &[], script),
            "[Garden,Sam,Timber; 11; 0; 1 item is new since your last visit=1; 3 notes wait for your yes=3]",
            "{size}"
        );
    }
    // Twenty people with long names in one cluster have no room for all of the names.
    let people: Vec<_> = (0..20)
        .map(|at| {
            let body = "## Role\n\n- 2026-12-01 | Friend of Sam | owner\n\n## Topics\n\n- [Timber](../concepts/timber.md)\n";
            let name = format!("Ann Lantern Harbor {at}");
            (format!("people/p{at}.md"), item("person", &name, "status: stable\n", body))
        })
        .collect();
    let people: Vec<_> = people
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    place.commit(&people);
    let shown = place.driven(&place.view(), "1280,720", &[], script);
    assert!(shown.contains("; 31; 0; "), "{shown}");
    // A large cluster opens from further away, and its items get names there too.
    let script = "await wait(3000);
const large = sky().stars.find((one) => one.name === 'Timber').cluster;
await go('#/?cluster=' + large);
await wait(4000);
const inside = new Set(sky().stars.filter((one) => one.cluster === large).map((one) => one.name));
return sky().names.filter((one) => one.spot && inside.has(one.name)).length >= 10;";
    let shown = place.driven(&place.view(), "1280,720", &[], script);
    assert_eq!(shown, "[true]");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_cluster_gives_its_items_names_and_the_names_of_the_clusters_stand_still() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await wait(3000);
const names = () => sky().names.map((one) => one.name).sort().join();
const boxes = () => JSON.stringify(sky().names.filter((one) => !one.spot).map((one) => [one.name, one.box]));
const canvas = document.querySelector('#sky canvas + canvas');
const send = (type, [x, y]) => canvas.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, pointerId: 1, bubbles: true }));
canvas.setPointerCapture = () => {};
const said = [names()];
const before = boxes();
send('pointermove', sky().stars.find((one) => one.name === 'Shoe size').spot);
await wait(2500);
said.push(names(), boxes() === before);
send('pointermove', [5, 400]);
await wait(1500);
const still = JSON.stringify([boxes(), sky().stars, sky().eye]);
const { frames } = sky();
await wait(1500);
// Only the soft lights on the links move.
said.push(sky().frames > frames && sky().soft > 0, JSON.stringify([boxes(), sky().stars, sky().eye]) === still);
const box = sky().names.find((one) => one.name === 'Garden').box;
const on = [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2];
send('pointermove', on);
send('pointerdown', on);
send('pointerup', on);
await wait(4000);
const garden = sky().stars.find((one) => one.name === 'Garden').cluster;
const inside = sky().stars.filter((one) => one.cluster === garden).map((one) => one.name);
said.push(inside.every((name) => sky().names.some((one) => one.spot && one.name === name)), inside.length);
dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
await wait(4000);
said.push(names());
return said.join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[Garden,Sam,Timber; Garden,Sam,Shoe size,Timber; true; true; true; true; 4; Garden,Sam,Timber]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_light_runs_on_the_line_of_a_card_and_nothing_moves_when_the_system_asks_for_less() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await wait(3000);
const { frames } = sky();
await wait(1500);
const said = [sky().frames > frames];
await go('#/page/concepts/garden.md');
said.push(document.querySelectorAll('.card').length > 0);
const card = document.querySelector('.card');
const lights = () => document.querySelectorAll('.ties .run').length;
for (const type of ['pointerenter', 'pointerleave']) {
  card.dispatchEvent(new PointerEvent(type));
  said.push(lights());
}
return said.join();";
    for (flags, expected) in [
        (&[][..], "[true,true,1,0]"),
        (&["--force-prefers-reduced-motion"], "[false,true,0,0]"),
    ] {
        assert_eq!(place.driven(&page, "1600,900", flags, script), expected);
    }
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_small_window_or_a_browser_without_webgl_starts_with_the_list() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await wait(1000); return document.querySelectorAll('.rows li').length + ' ' + getComputedStyle(document.getElementById('sky')).display;";
    assert_eq!(place.driven(&page, "900,800", &[], script), "[10 none]");
    let flags = ["--disable-3d-apis"];
    assert_eq!(place.driven(&page, "1600,900", &flags, script), "[10 none]");
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_cluster_opens_with_its_items_and_wander_shows_none_twice() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await go('#/?cluster=0');
const card = document.querySelector('.cluster').textContent;
await go(document.querySelector('.cluster a').hash);
const rows = document.querySelectorAll('.rows li').length;
const seen = new Set();
for (let at = 0; at < 9; at++) { document.getElementById('wander').click(); await wait(300); seen.add(location.hash); if (at % 2) { location.hash = '#/'; await wait(100); } }
return [card, rows, seen.size].join('; ');";
    let shown = place.driven(&page, "1600,900", &[], script);
    assert!(
        shown.contains("4 items as a list") && shown.ends_with("; 4; 9]"),
        "{shown}"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_history_ends_with_every_star_and_does_not_run_when_the_system_asks_for_less() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await go('#/');
const all = sky().lit.length;
location.hash = '#/history';
await wait(600);
const early = sky().lit.length < all;
const date = () => document.querySelector('.date').textContent || 'no date';
const first = date();
await wait(9000);
const said = [early, first, date(), sky().lit.length === all, document.querySelectorAll('.bar').length];
document.querySelectorAll('.bar')[1].click();
await wait(1000);
said.push(sky().lit.length, document.querySelector('.when').textContent);
await go(document.querySelector('.when a').hash);
said.push(document.querySelectorAll('.rows li').length);
history.back();
await wait(1000);
said.push(sky().lit.length, document.querySelector('.when').textContent);
return said.join('; ');";
    // The two facts of the second day, and the owner in the middle.
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[true; Dec 1, 2026; no date; true; 2; 3; Dec 5, 2026: 2 items; 2; 3; Dec 5, 2026: 2 items]"
    );
    let still = ["--force-prefers-reduced-motion"];
    assert_eq!(
        place.driven(&page, "1600,900", &still, script),
        "[false; no date; no date; true; 2; 3; Dec 5, 2026: 2 items; 2; 3; Dec 5, 2026: 2 items]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_dot_shows_its_links_under_the_mouse_and_its_page_after_a_click() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await go('#/');
const canvas = document.querySelector('#sky canvas + canvas');
canvas.setPointerCapture = () => {};
const send = (type, [x, y]) => canvas.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, pointerId: 1, bubbles: true }));
const ann = sky().stars.find((one) => one.name === 'Ann').spot;
const about = document.getElementById('about');
const said = [about.hidden, sky().lit.length];
send('pointermove', ann);
await wait(1500);
said.push(about.hidden, [...about.querySelectorAll('.tie')].map((one) => one.textContent).join(' + '), sky().lit.length);
send('pointermove', [5, 400]);
await wait(1500);
said.push(about.hidden, sky().lit.length);
send('pointerdown', ann);
send('pointerup', ann);
await wait(1500);
said.push(location.hash, document.querySelector('h1').textContent);
return said.join('; ');";
    // Ann has a line to the owner and one to a topic, so three dots stay bright.
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[true; 10; false; Friend of SamSam + knows itTimber; 3; true; 10; #/page/people/ann.md; Ann]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_way_to_a_cluster_takes_less_than_a_second_and_a_closer_view_names_more_items() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await go('#/');
const items = () => sky().names.filter((one) => one.spot).length;
const said = [items()];
location.hash = '#/?cluster=0';
await wait(250);
const early = sky().eye.zoom;
await wait(1000);
const { zoom } = sky().eye;
said.push(early < zoom * 0.98);
await wait(1500);
said.push(Math.abs(sky().eye.zoom / zoom - 1) < 0.01);
await go('#/');
for (let at = 0; at < 3; at += 1) document.querySelector('.zoom button').click();
await wait(2500);
said.push(items() > 1);
return said.join();";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[1,true,true,true]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn each_kind_has_its_side_and_the_rest_of_the_cards_opens_as_a_list() {
    let place = Place::new();
    sky_store(&place);
    let body = "It rests on [Timber](../concepts/timber.md).\n";
    let choices: Vec<_> = (0..12)
        .map(|at| {
            let title = format!("Choice {at}");
            let text = item("decision", &title, "status: stable\n", body);
            (format!("decisions/c{at}.md"), text)
        })
        .collect();
    let mut files: Vec<_> = choices
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let shed = item("project", "Shed", "status: stable\n", body);
    files.push(("projects/shed.md", &shed));
    place.commit(&files);
    let page = place.view();
    let script = "await go('#/page/concepts/timber.md');
const said = ['top', 'left', 'right', 'below'].map((side) => side + ' ' + [...document.querySelectorAll('.' + side + ' h2')].map((one) => one.textContent).join());
const more = document.querySelector('.right .more');
said.push(document.querySelectorAll('.right .card').length < 12, more.textContent);
await go(more.hash);
said.push([...document.querySelectorAll('.rows li')].filter((one) => one.textContent.includes('Choice')).length, document.querySelectorAll('.rows li').length);
return said.join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[top Projects; left People; right Decisions; below Facts; true; more; 12; 12]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_guess_has_its_mark_on_the_card_of_a_dot_and_in_the_search() {
    let place = Place::new();
    let body = "## Entries\n\n- 2026-12-02 | Owes money to [Ben](ben.md) | claude | proposed\n- 2026-12-01 | Works with [Cleo](cleo.md) | owner\n";
    place.commit(&[
        (
            "people/ann.md",
            &item("person", "Ann", "status: stable\n", body),
        ),
        (
            "people/ben.md",
            &item("person", "Ben", "status: stable\n", ""),
        ),
        (
            "people/cleo.md",
            &item("person", "Cleo", "status: stable\n", ""),
        ),
    ]);
    let page = place.view();
    let script = "await go('#/');
const ann = sky().stars.find((one) => one.name === 'Ann').spot;
document.querySelector('#sky canvas + canvas').dispatchEvent(new PointerEvent('pointermove', { clientX: ann[0], clientY: ann[1] }));
await wait(500);
const said = [...document.querySelectorAll('#about .tie')].map((one) => one.textContent);
for (const word of ['money', 'works']) {
  await go('#/list?q=' + word);
  said.push(document.querySelector('.rows .about').textContent);
}
return said.join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[Owes money to BenBenwaits for your yes; Works with CleoCleo; Owes money to Ben waits for your yes; Works with Cleo]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_card_says_what_is_replaced_done_or_dropped() {
    let place = Place::new();
    let shed = "## Commitments\n\n- 2026-12-05 | done 2026-12-06 | Call [Ann](../people/ann.md) | owner\n- 2026-12-04 | dropped 2026-12-06 | Pay [Dan](../people/dan.md) | owner\n- 2026-12-04 | done 2026-12-06 | Pay [Ben](../people/ben.md) | owner\n- 2026-12-03 | open | Ask [Cleo](../people/cleo.md) | owner\n- 2026-12-02 | open | Thank [Ben](../people/ben.md) | owner\n- 2026-12-01 | dropped 2026-12-06 | Read [Blog](../concepts/blog.md) | owner\n\n## Entries\n\n- 2026-12-02 | Rests on [Use larch](../decisions/larch.md) | owner\n- 2026-12-01 | Rests on [Use glue](../decisions/glue.md) | claude | proposed\n";
    let person = |name| item("person", name, "status: stable\n", "");
    let larch = item(
        "decision",
        "Use larch",
        "status: deprecated\nsuperseded_by: /decisions/oak.md\n",
        "",
    );
    place.commit(&[
        (
            "projects/shed.md",
            &item("project", "Shed", "status: stable\n", shed),
        ),
        ("people/ann.md", &person("Ann")),
        ("people/ben.md", &person("Ben")),
        ("people/cleo.md", &person("Cleo")),
        ("people/dan.md", &person("Dan")),
        (
            "concepts/blog.md",
            &item(
                "concept",
                "Blog",
                "x-kuma-origin: external\nstatus: draft\n",
                "",
            ),
        ),
        (
            "projects/old.md",
            &item(
                "project",
                "Old",
                "status: deprecated\nsuperseded_by: /projects/shed.md\n",
                "## Commitments\n\n- 2026-11-05 | done 2026-11-06 | Call [Eva](../people/eva.md) | owner\n",
            ),
        ),
        ("people/eva.md", &person("Eva")),
        ("decisions/larch.md", &larch),
        (
            "decisions/glue.md",
            &item("decision", "Use glue", "status: draft\n", ""),
        ),
        (
            "decisions/oak.md",
            &item("decision", "Use oak", "status: stable\n", ""),
        ),
    ]);
    let page = place.view();
    let script = "const marks = (one) => [...one.querySelectorAll('mark')].map((mark) => mark.textContent).join(' and ');
await go('#/');
const shed = sky().stars.find((one) => one.name === 'Shed').spot;
document.querySelector('#sky canvas + canvas').dispatchEvent(new PointerEvent('pointermove', { clientX: shed[0], clientY: shed[1] }));
await wait(500);
const said = [...document.querySelectorAll('#about .tie')].map((one) => one.querySelector('b').textContent + ': ' + marks(one));
await go('#/page/projects/shed.md');
said.push('page');
for (const one of document.querySelectorAll('.card')) said.push(one.querySelector('strong').textContent + ': ' + marks(one));
await go('#/page/people/eva.md');
for (const one of document.querySelectorAll('.card')) said.push(one.querySelector('strong').textContent + ': ' + marks(one));
return said.sort().join('; ');";
    assert_eq!(
        place.driven(&page, "1600,1000", &[], script),
        "[Ann: done; Ann: done; Ben: ; Ben: ; Blog: ; Blog: ; Cleo: ; Cleo: ; Dan: dropped; Dan: dropped; Old: replaced; Old: replaced and done; Sam: ; Sam: ; Use glue: waits for your yes; Use larch: replaced; page]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_page_shows_the_day_of_the_reader() {
    let place = Place::new();
    let made = |created: &str, at: &str| {
        let text = item("person", "Ann", "status: stable\n", "");
        let text = text.replace(
            "x-kuma-created: 2026-12-01",
            &format!("x-kuma-created: {created}"),
        );
        text.replace("2026-12-10T12:00:00Z", at)
    };
    place.commit(&[
        ("people/ann.md", &made("2026-12-01", "2026-12-10T20:00:00Z")),
        (
            "people/cleo.md",
            &made("2026-12-10", "2026-12-10T10:00:00Z"),
        ),
        // The ninth for the reader, who is west of where somebody made it.
        (
            "people/dan.md",
            &made("2026-12-10", "2026-12-10T01:00:00+14:00"),
        ),
    ]);
    let page = place.view();
    let facts = |path: &str| {
        let shown = place.shown(&page, &format!("#/page/people/{path}.md"));
        let (_, facts) = shown.split_once("class=\"facts\"").unwrap();
        facts.split_once("</p>").unwrap().0.to_owned()
    };
    assert!(
        facts("ann").contains("since Dec 1, 2026"),
        "{}",
        facts("ann")
    );
    assert!(
        facts("ann").contains("changed Dec 11, 2026"),
        "{}",
        facts("ann")
    );
    for path in ["cleo", "dan"] {
        assert!(!facts(path).contains("changed"), "{}", facts(path));
    }
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_warning_about_newer_saves_shows_on_every_screen_until_it_is_closed() {
    let place = Place::new();
    sky_store(&place);
    place.lose_remote();
    let page = place.view();
    let script = "const said = [];
const problem = document.getElementById('problem');
const isSeen = () => {
  const box = problem.getBoundingClientRect();
  const top = document.elementFromPoint((box.left + box.right) / 2, (box.top + box.bottom) / 2);
  return problem.contains(top) && box.bottom <= innerHeight && box.right <= innerWidth;
};
for (const address of ['#/', '#/list', '#/page/people/ann.md', '#/history']) {
  await go(address);
  const fits = innerWidth < 1088 || document.documentElement.scrollHeight <= innerHeight;
  said.push(isSeen() && fits);
}
problem.querySelector('button').click();
said.push(isSeen());
return said.join();";
    for size in ["1600,900", "900,800"] {
        assert_eq!(
            place.driven(&page, size, &[], script),
            "[true,true,true,true,false]",
            "{size}"
        );
    }
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_new_screen_starts_clean_and_only_back_returns_to_a_place_in_a_page() {
    let place = Place::new();
    sky_store(&place);
    let long = format!(
        "On [Ann](../people/ann.md).\n\n{}",
        "It is a long text.\n\n".repeat(80)
    );
    place.commit(&[(
        "facts/long.md",
        &item("fact", "Long", "status: stable\n", &long),
    )]);
    let page = place.view();
    let script = "await go('#/');
const canvas = document.querySelector('#sky canvas + canvas');
canvas.setPointerCapture = () => {};
const spotOf = (name) => sky().stars.find((one) => one.name === name).spot;
const send = (type, name, button = 0) => canvas.dispatchEvent(new PointerEvent(type, { clientX: spotOf(name)[0], clientY: spotOf(name)[1], pointerId: 1, bubbles: true, button }));
const click = async (name, button) => { send('pointerdown', name, button); send('pointerup', name, button); await wait(2500); };
const said = [];
await go('#/list');
document.querySelector('.rows a').dispatchEvent(new PointerEvent('pointerover', { bubbles: true }));
await wait(500);
said.push(document.getElementById('about').hidden);
await go('#/');
said.push(document.getElementById('about').hidden);
await click('Long', 2);
said.push(location.hash);
await click('Long');
const down = () => document.querySelector('article').scrollTop;
said.push(location.hash, down());
document.querySelector('article').scrollTop = 500;
document.querySelector('.card').click();
await wait(2500);
history.back();
await wait(2500);
said.push(down());
await go('#/');
await click('Long');
said.push(down());
return said.join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[false; true; #/; #/page/facts/long.md; 0; 500; 0]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_keyboard_keeps_its_place_in_the_list() {
    let place = Place::new();
    sky_store(&place);
    let page = place.view();
    let script = "await go('#/list');
const at = () => document.activeElement.getAttribute('href') || document.activeElement.ariaLabel;
const status = document.querySelector('select[aria-label=Status]');
status.focus();
status.value = 'stable';
status.dispatchEvent(new Event('change'));
await wait(500);
const said = [at()];
const tab = [...document.querySelectorAll('.filters a')].find((one) => one.textContent.startsWith('Facts'));
tab.focus();
tab.click();
await wait(500);
said.push(document.activeElement.textContent, document.activeElement.ariaCurrent);
const row = document.querySelector('.rows a');
row.focus();
row.click();
await wait(1500);
history.back();
await wait(1500);
said.push(at());
document.getElementById('words').focus();
document.getElementById('words').value = 'size';
document.getElementById('words').dispatchEvent(new Event('input'));
await wait(500);
said.push(document.activeElement.id);
return said.join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[Status; Facts 1; true; #/page/facts/shoe.md; words]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn no_name_of_the_map_lies_behind_the_list() {
    let place = Place::new();
    // Many people around one topic, so that some stand close to the list.
    let people: Vec<_> = (0..40)
        .map(|at| {
            let body = "## Topics\n\n- [Timber](../concepts/timber.md): knows it\n";
            let name = format!("Lantern Harbor {at}");
            (
                format!("people/p{at}.md"),
                item("person", &name, "status: stable\n", body),
            )
        })
        .collect();
    let topic = item("concept", "Timber", "status: stable\n", "");
    let mut files: Vec<_> = people
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    files.push(("concepts/timber.md", &topic));
    place.commit(&files);
    let page = place.view();
    let script = "await go('#/list?kind=person');
await wait(1500);
const edge = document.getElementById('main').getBoundingClientRect().right;
const { names } = sky();
return [names.length > 3, names.filter((one) => one.box[0] < edge).length].join();";
    for size in ["1600,900", "1100,700"] {
        assert_eq!(place.driven(&page, size, &[], script), "[true,0]", "{size}");
    }
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn the_owner_has_a_line_to_each_project_in_use_and_to_what_the_core_page_links_to() {
    let place = Place::new();
    let core = fs::read_to_string(place.store().join("hot.md")).unwrap();
    // The replaced project has no star, but its page links to the new one.
    let old = "status: deprecated\nsuperseded_by: projects/shed.md\n";
    place.commit(&[
        (
            "projects/shed.md",
            &item("project", "Shed", "status: stable\n", ""),
        ),
        ("projects/hut.md", &item("project", "Hut", old, "")),
        ("hot.md", &format!("{core}\n[Attic](facts/attic.md)\n")),
        (
            "facts/attic.md",
            &item("fact", "Attic", "status: stable\n", ""),
        ),
        (
            "concepts/timber.md",
            &item("concept", "Timber", "status: stable\n", ""),
        ),
    ]);
    let page = place.view();
    let script = "await go('#/');
const owner = sky().stars.find((one) => one.name === 'Sam').spot;
document.querySelector('#sky canvas + canvas').dispatchEvent(new PointerEvent('pointermove', { clientX: owner[0], clientY: owner[1] }));
await wait(1500);
const cards = () => [...document.querySelectorAll('.card strong')].map((one) => one.textContent).join();
const said = [[...document.querySelectorAll('#about .tie b')].map((one) => one.textContent).join(), sky().lit.length];
for (const path of ['hot.md', 'projects/shed.md', 'concepts/timber.md']) {
  await go('#/page/' + path);
  said.push(cards(), 'in ' + [...document.querySelectorAll('.inward a')].map((one) => one.textContent).join());
}
return said.join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[Shed,Attic; 3; Shed,Attic; in ; Hut,Sam; in Hut; ; in ]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn an_arrow_points_the_way_of_the_link_and_a_project_has_none_to_the_owner() {
    let place = Place::new();
    place.commit(&[
        (
            "projects/shed.md",
            &item("project", "Shed", "status: stable\n", ""),
        ),
        (
            "facts/rain.md",
            &item(
                "fact",
                "Rain",
                "status: stable\n",
                "It drips into the [shed](../projects/shed.md).\n",
            ),
        ),
    ]);
    let page = place.view();
    let script = "const said = [];
for (const path of ['facts/rain.md', 'projects/shed.md']) {
  location.hash = '#/page/' + path;
  await wait(100);
  document.getAnimations().forEach((one) => one.finish());
  await wait(100);
  const here = [];
  for (const one of document.querySelectorAll('.ties g')) {
    const line = one.querySelector('.line');
    const head = one.querySelector('.head').getBoundingClientRect();
    const away = (at) => {
      const spot = line.getPointAtLength(at).matrixTransform(line.getScreenCTM());
      return Math.hypot(spot.x - head.x - head.width / 2, spot.y - head.y - head.height / 2);
    };
    here.push(head.width === 0 ? 'none' : away(0) < 9 ? 'at the card' : away(line.getTotalLength()) < 9 ? 'at the page' : 'lost');
  }
  said.push(here.sort().join());
}
return said.join('; ');";
    assert_eq!(
        place.driven(&page, "1600,900", &[], script),
        "[at the card; at the page,none]"
    );
}

#[test]
#[ignore = "needs Chromium or Chrome; run `just browser`"]
fn a_narrow_window_shows_every_card_whole() {
    let place = Place::new();
    let files: Vec<_> = (0..5)
        .map(|at| {
            let text = item("project", &format!("Shed {at}"), "status: stable\n", "");
            (format!("projects/s{at}.md"), text)
        })
        .collect();
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    place.commit(&files);
    let page = place.view();
    let script = "await go('#/page/hot.md');
const cards = [...document.querySelectorAll('.card')].map((one) => one.getBoundingClientRect());
const wide = document.documentElement.clientWidth;
return [cards.length, cards.filter((one) => one.width > 100 && one.left >= 0 && one.right <= wide).length].join();";
    for size in ["900,800", "700,800"] {
        assert_eq!(place.driven(&page, size, &[], script), "[5,5]", "{size}");
    }
}
