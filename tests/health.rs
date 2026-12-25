//! Tests of `kuma health`, of the record of a finished check, and of the reminder at the start of a
//! session.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A store made by `kuma init` in an empty home, on 2026-01-01.
struct Fixture {
    home: tempfile::TempDir,
}

const TOPIC: &str = "concepts/heating.md";
const JANE: &str = "people/jane-doe.md";

/// An item with only the fields and the text that a test is about.
fn item(kind: &str, title: &str, fields: &str, body: &str) -> String {
    let status = if fields.contains("status:") {
        ""
    } else {
        "status: current\n"
    };
    format!(
        "---\ntype: {kind}\ntitle: {title}\nsummary: About {title}\naliases: []\ncreated: 2026-01-01\nupdated: 2026-01-01\norigin: owner\n{status}{fields}---\n\n{body}"
    )
}

fn topic(text: &str) -> String {
    item(
        "concept",
        "Heating",
        "",
        &format!("## What is known\n\n{text}\n"),
    )
    .replace("origin: owner", "origin: claude")
}

fn decision(title: &str, fields: &str) -> String {
    let fields = format!("rests_on: []\ndecided: 2026-01-01\n{fields}");
    item("decision", title, &fields, "## Decision\n\nWe do it.\n")
}

fn person(title: &str, fields: &str, lines: &str) -> String {
    item("person", title, fields, &format!("## Entries\n\n{lines}"))
}

/// A source whose text stands in its body.
fn source(title: &str, fields: &str, text: &str) -> String {
    let fields = format!("author:\npublished:\nlocation:\nfile:\nsha256:\n{fields}");
    item("source", title, &fields, &format!("{text}\n")).replace("status: current\n", "")
}

impl Fixture {
    fn new() -> Fixture {
        let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
        let fixture = Fixture {
            home: tempfile::tempdir_in(temp).unwrap(),
        };
        fixture.ok("2026-01-01", &["init"]);
        fixture
    }

    fn store(&self) -> PathBuf {
        self.home.path().join(".local/share/kuma")
    }

    fn run(&self, program: &str, today: &str, args: &[&str]) -> Output {
        Command::new(program)
            .current_dir(self.home.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.home.path())
            .env("TZ", "UTC")
            .env("GIT_AUTHOR_NAME", "Kuma Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Kuma Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .env("GIT_AUTHOR_DATE", format!("{today}T12:00:00Z"))
            .env("GIT_COMMITTER_DATE", format!("{today}T12:00:00Z"))
            .env("KUMA_TODAY", today)
            .args(args)
            .output()
            .unwrap()
    }

    /// The output of a `kuma` command that must succeed.
    fn ok(&self, today: &str, args: &[&str]) -> (String, String) {
        let output = self.run(env!("CARGO_BIN_EXE_kuma"), today, args);
        let (stdout, stderr) = (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}\n{stdout}\n{stderr}"
        );
        (stdout, stderr)
    }

    fn git(&self, today: &str, args: &[&str]) {
        let store = self.store();
        let args = [&["-C", store.to_str().unwrap()], args].concat();
        let output = self.run("git", today, &args);
        assert!(output.status.success(), "{args:?}: {output:?}");
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.store().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    /// Commits every file as it is. A plain commit needs no answer of the owner.
    fn commit(&self, today: &str) {
        self.git(today, &["add", "--all"]);
        self.git(
            today,
            &[
                "commit",
                "--quiet",
                "--no-verify",
                "--allow-empty",
                "-m",
                "x",
            ],
        );
    }

    fn check(&self, today: &str) {
        self.ok(today, &["save", "--checked"]);
    }

    /// The lines of `kuma health` that name something to look at, without the items to read.
    fn found(&self, today: &str) -> Vec<String> {
        let (stdout, _) = self.ok(today, &["health"]);
        let read = |line: &&str| {
            !line.ends_with(": not checked yet") && !line.contains(": changed since the check of ")
        };
        stdout.lines().filter(read).map(str::to_owned).collect()
    }

    /// The line about the health check at the start of a session.
    fn reminder(&self, today: &str) -> Option<String> {
        let (stdout, _) = self.ok(today, &["start", "core"]);
        stdout
            .lines()
            .find(|line| line.contains("health check"))
            .map(str::to_owned)
    }
}

#[test]
fn a_store_that_was_checked_and_did_not_change_gives_an_empty_list() {
    let fixture = Fixture::new();
    fixture.write(JANE, &person("Jane Doe", "", ""));
    fixture.commit("2026-02-01");
    let (stdout, _) = fixture.ok("2026-02-01", &["health"]);
    assert_eq!(stdout, format!("{JANE}: not checked yet\n"));
    fixture.check("2026-02-01");
    for day in ["2026-02-01", "2026-06-01"] {
        assert_eq!(fixture.ok(day, &["health"]).0, "", "{day}");
    }
}

#[test]
fn a_finished_check_is_an_event_of_the_record_also_without_a_change() {
    let fixture = Fixture::new();
    fixture.check("2026-02-01");
    fixture.write(JANE, &person("Jane Doe", "", ""));
    fixture.ok("2026-02-09", &["save", JANE, "--checked"]);
    let (stdout, _) = fixture.ok("2026-02-09", &["log", "--days", "10"]);
    assert_eq!(
        stdout,
        format!(
            "- 2026-02-09 | added | {JANE}\n- 2026-02-09 | checked | .\n- 2026-02-01 | checked | .\n"
        )
    );
}

#[test]
fn health_lists_the_items_that_changed_since_the_last_check() {
    let fixture = Fixture::new();
    for name in ["old", "edited", "gone"] {
        fixture.write(&format!("people/{name}.md"), &person(name, "", ""));
    }
    fixture.commit("2026-02-01");
    // Another machine saves before the check, and its commit arrives after it.
    fixture.git("2026-02-02", &["switch", "--quiet", "-c", "other"]);
    fixture.write("people/other.md", &person("other", "", ""));
    fixture.commit("2026-02-02");
    fixture.git("2026-02-03", &["switch", "--quiet", "main"]);
    fixture.check("2026-02-03");
    fixture.git(
        "2026-02-04",
        &["merge", "--quiet", "--no-verify", "-m", "m", "other"],
    );
    fixture.write("people/new.md", &person("new", "", ""));
    fixture.write(
        "people/edited.md",
        &person("edited", "", "- 2026-02-05 | Moved | owner\n"),
    );
    fs::remove_file(fixture.store().join("people/gone.md")).unwrap();
    fixture.commit("2026-02-05");
    // Another session can still be at work on an edit that nobody saved.
    fixture.write(
        "people/old.md",
        &person("old", "", "- 2026-02-06 | Moved | owner\n"),
    );
    fixture.write("people/unsaved.md", &person("new", "", ""));
    assert_eq!(
        fixture.ok("2026-02-06", &["health"]).0,
        "people/edited.md: changed since the check of 2026-02-03\n\
         people/new.md: changed since the check of 2026-02-03\n\
         people/other.md: changed since the check of 2026-02-03\n"
    );
}

#[test]
fn health_names_linked_text_that_rests_on_a_replaced_item() {
    let fixture = Fixture::new();
    fixture.write(
        "decisions/2026-01-01-gas.md",
        &decision(
            "Gas",
            "status: replaced\nreplaced_by: decisions/2026-01-01-pump.md\n",
        ),
    );
    fixture.write("decisions/2026-01-01-pump.md", &decision("Pump", ""));
    fixture.write(
        "facts/size.md",
        &item(
            "fact",
            "Size",
            "rests_on: []\nstatus: replaced\n",
            "## Fact\n\nBig.\n",
        ),
    );
    fixture.write(
        "sources/2026-01-01-price.md",
        &source(
            "Price",
            "replaced_by: sources/2026-01-02-price.md\n",
            "Cheap.",
        ),
    );
    fixture.write(
        "sources/2026-01-02-price.md",
        &source("Price 2", "", "Dear."),
    );
    let gas = "[gas](../decisions/2026-01-01-gas.md)";
    let pump = "[the pump](../decisions/2026-01-01-pump.md)";
    let look = "; look whether the text still holds";
    for (text, message) in [
        (
            format!("We heat with {gas}."),
            format!(
                "links to decisions/2026-01-01-gas.md, which decisions/2026-01-01-pump.md replaces{look}"
            ),
        ),
        (format!("After {gas} comes {pump}."), String::new()),
        (format!("We get {pump}."), String::new()),
        (
            "The house is [big](../facts/size.md).".to_owned(),
            format!("links to facts/size.md, which is replaced{look}"),
        ),
        (
            "Heat is [cheap](../sources/2026-01-01-price.md).".to_owned(),
            format!(
                "links to sources/2026-01-01-price.md, which sources/2026-01-02-price.md replaces{look}"
            ),
        ),
        // A dated line says what was true on its day.
        (
            format!(
                "No source: heat is warm.\n\n## What follows from it\n\n- 2026-01-02 | We chose {gas} | owner"
            ),
            String::new(),
        ),
    ] {
        fixture.write(TOPIC, &topic(&text));
        fixture.commit("2026-02-01");
        let expected: Vec<String> = Some(message)
            .filter(|message| !message.is_empty())
            .map(|message| format!("{TOPIC}:14: {message}"))
            .into_iter()
            .collect();
        assert_eq!(fixture.found("2026-02-01"), expected, "{text}");
    }
}

#[test]
fn health_names_a_proposal_that_waited_for_thirty_days() {
    let fixture = Fixture::new();
    let line = "- 2020-01-01 | Moved to Aston | claude | proposed\n";
    fixture.write(JANE, &person("Jane Doe", "", line));
    fixture.write("people/max.md", &person("Max", "status: proposed\n", ""));
    fixture.write("people/out.md", &person("Out", "status: replaced\n", line));
    fixture.commit("2026-02-01");
    // A later line above it moves the proposal down and makes it no younger.
    let younger = format!("- 2026-02-20 | Has a dog | claude | proposed\n{line}");
    fixture.write(JANE, &person("Jane Doe", "", &younger));
    fixture.commit("2026-02-20");
    // The date of the line is older, and it is not the day of the proposal.
    assert_eq!(fixture.found("2026-03-02"), Vec::<String>::new());
    assert_eq!(
        fixture.found("2026-03-03"),
        [
            format!("{JANE}:15: a proposal waits for the owner since 2026-02-01"),
            "people/max.md:9: a proposal waits for the owner since 2026-02-01".to_owned(),
        ]
    );
}

#[test]
fn health_names_the_pages_of_one_kind_that_share_a_name() {
    let fixture = Fixture::new();
    fixture.write(JANE, &person("Jane Doe", "", ""));
    fixture.write(
        "people/jd.md",
        &person("JD", "", "").replace("aliases: []", "aliases: [jane  DOE]"),
    );
    fixture.write(
        "people/old.md",
        &person("Jane Doe", "status: replaced\n", ""),
    );
    fixture.write(
        "projects/jane.md",
        &item("project", "Jane Doe", "state: active\n", ""),
    );
    fixture.commit("2026-02-01");
    assert_eq!(
        fixture.found("2026-02-01"),
        [
            "people/jane-doe.md and people/jd.md: the same title or alias; join them when they are about the same"
        ]
    );
}

#[test]
fn health_compares_every_text_with_its_source() {
    let fixture = Fixture::new();
    fixture.write(
        "sources/2026-01-01-price.md",
        &source("Price", "", "A pump costs 90,000 kr."),
    );
    fixture.write("sources/2026-01-01-photo.png", "\u{0}");
    fixture.write(
        "sources/2026-01-01-photo.md",
        &source("Photo", "", "").replace("file:\n", "file: sources/2026-01-01-photo.png\n"),
    );
    let claim = |price: &str, name: &str| {
        format!("- A pump costs {price} kr., says [it](../sources/2026-01-01-{name}.md).")
    };
    let text = [
        claim("90,000", "price"),
        claim("80,000", "price"),
        claim("7", "photo"),
    ];
    // A number can come from another item that the same text links to.
    let more = |year: &str| {
        let price = claim("90,000", "price");
        format!("{price} The house is from {year}, see [the year](../facts/year.md).")
    };
    let year = item(
        "fact",
        "Year",
        "rests_on: []\n",
        "## Fact\n\nBuilt in 1952.\n",
    );
    fixture.write("facts/year.md", &year);
    let text = [&text[..], &[more("1952"), more("1938")]].concat();
    fixture.write(TOPIC, &topic(&text.join("\n")));
    fixture.commit("2026-02-01");
    assert_eq!(
        fixture.found("2026-02-01"),
        [
            "15: the source does not hold 80,000 kr",
            "18: the source does not hold 1938"
        ]
        .map(|found| format!("{TOPIC}:{found}; look whether it was copied wrong"))
    );
    let (_, stderr) = fixture.ok("2026-02-01", &["health"]);
    assert!(
        stderr.contains("texts whose source kuma cannot read: 1"),
        "{stderr}"
    );
}

#[test]
fn health_counts_the_sources_that_no_other_item_uses() {
    let fixture = Fixture::new();
    let path = |name: &str| format!("sources/2026-01-01-{name}.md");
    for name in ["linked", "named", "unused", "between"] {
        fixture.write(&path(name), &source(name, "", "Text."));
    }
    // One source that points to another is no use of it.
    let note = source("note", "body: notes\n", "See [it](2026-01-01-between.md).");
    fixture.write(&path("note"), &note);
    fixture.write(
        TOPIC,
        &topic("It is so, says [it](../sources/2026-01-01-linked.md)."),
    );
    let line = format!("- 2026-01-01 | It is so | {} | claimed\n", path("named"));
    fixture.write(JANE, &person("Jane Doe", "", &line));
    fixture.commit("2026-02-01");
    let (_, stderr) = fixture.ok("2026-02-01", &["health"]);
    assert!(
        stderr.contains("; sources that no other item uses: 3;"),
        "{stderr}"
    );
}

#[test]
fn a_session_starts_with_a_reminder_only_when_a_check_is_due() {
    let fixture = Fixture::new();
    let add = |from: usize, to: usize, day: &str| {
        for number in from..to {
            let name = format!("person-{number}");
            fixture.write(&format!("people/{name}.md"), &person(&name, "", ""));
        }
        fixture.commit(day);
    };
    add(0, 9, "2026-01-02");
    assert_eq!(fixture.reminder("2026-01-30"), None);
    // Thirty days after the first commit, nine new items are enough.
    assert!(fixture.reminder("2026-01-31").is_some());
    add(9, 10, "2026-01-03");
    assert_eq!(
        fixture.reminder("2026-01-03").unwrap(),
        "- A health check of the store is due: there was none yet, and the store holds 10 items. Offer it once at a pause; see the skill."
    );
    fixture.check("2026-02-01");
    // A store that did not change needs no check, however long ago the last one was.
    assert_eq!(fixture.reminder("2026-06-01"), None);
    add(10, 20, "2026-02-02");
    assert_eq!(fixture.reminder("2026-02-07"), None);
    let due = fixture.reminder("2026-02-08").unwrap();
    assert!(
        due.contains("since the last one on 2026-02-01, 10 items changed, 10 of them new"),
        "{due}"
    );
    fixture.check("2026-03-01");
    fixture.write("people/person-1.md", &person("Another", "", ""));
    fixture.commit("2026-03-02");
    assert_eq!(fixture.reminder("2026-03-30"), None);
    assert!(fixture.reminder("2026-03-31").is_some());
}
