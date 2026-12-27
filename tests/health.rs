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
            .env("GIT_ALLOW_PROTOCOL", "file:ssh")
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

    fn head(&self) -> String {
        let store = self.store();
        let args = ["-C", store.to_str().unwrap(), "rev-parse", "HEAD"];
        let output = self.run("git", "2026-01-01", &args);
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// Commits a file with a message of its own.
    fn commit_with(&self, today: &str, path: &str, message: &str) {
        self.write(path, &person(path, "", ""));
        self.git(today, &["add", "--all"]);
        self.git(today, &["commit", "--quiet", "--no-verify", "-m", message]);
    }

    /// Records a check that read the last commit.
    fn check(&self, today: &str) {
        self.ok(today, &["save", "--health-done", "HEAD"]);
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
    // A trailer by hand can go on in a second line, which records no check either.
    let message = format!("x\n\nChecked: x\n y\t{}", fixture.head());
    fixture.commit_with("2026-02-01", JANE, &message);
    let (stdout, _) = fixture.ok("2026-02-01", &["health"]);
    assert_eq!(
        stdout,
        format!("hot.md: not checked yet\n{JANE}: not checked yet\n")
    );
    fixture.check("2026-02-01");
    for day in ["2026-02-01", "2026-06-01"] {
        assert_eq!(fixture.ok(day, &["health"]).0, "", "{day}");
    }
}

#[test]
fn a_finished_check_is_an_event_of_the_record_also_without_a_change() {
    let fixture = Fixture::new();
    let read = fixture.head();
    fixture.check("2026-02-01");
    fixture.write(JANE, &person("Jane Doe", "", ""));
    fixture.ok("2026-02-09", &["save", JANE, "--health-done", &read[..12]]);
    let (stdout, _) = fixture.ok("2026-02-09", &["log", "--days", "10"]);
    assert_eq!(
        stdout,
        format!(
            "- 2026-02-09 | added | {JANE}\n- 2026-02-09 | checked | {read}\n- 2026-02-01 | checked | {read}\n"
        )
    );
}

#[test]
fn a_check_in_the_history_of_a_store_counts_by_its_trailer() {
    let fixture = Fixture::new();
    let read = fixture.head();
    fixture.commit_with("2026-02-01", JANE, &format!("x\n\nChecked: {read}"));
    assert_eq!(
        fixture.ok("2026-02-01", &["health"]).0,
        format!("{JANE}: changed since the check of 2026-02-01\n")
    );
    let (record, _) = fixture.ok("2026-02-01", &["log"]);
    let line = format!("- 2026-02-01 | checked | {read}");
    assert!(record.lines().any(|found| found == line), "{record}");
}

#[test]
fn a_finished_check_covers_only_the_commit_that_it_read() {
    let fixture = Fixture::new();
    fixture.commit_with("2026-02-01", JANE, "x");
    let read = fixture.head();
    let (_, stderr) = fixture.ok("2026-02-01", &["health"]);
    assert!(
        stderr.contains(&format!("`kuma save --health-done {read}`")),
        "{stderr}"
    );
    // Another session saves while this one still reads.
    fixture.commit_with("2026-02-01", "people/late.md", "x");
    fixture.ok("2026-02-01", &["save", "--health-done", &read]);
    // Nobody finished the checks that these messages name.
    fixture.commit_with("2026-02-01", "people/by-hand.md", "x\n\nChecked: HEAD");
    let gone = format!("x\n\nChecked: {}", "0".repeat(40));
    fixture.commit_with("2026-02-01", "people/gone.md", &gone);
    assert_eq!(
        fixture.ok("2026-02-01", &["health"]).0,
        "people/by-hand.md: changed since the check of 2026-02-01\n\
         people/gone.md: changed since the check of 2026-02-01\n\
         people/late.md: changed since the check of 2026-02-01\n"
    );
}

#[test]
fn a_finished_check_names_a_commit_that_the_store_descends_from() {
    let fixture = Fixture::new();
    fixture.git("2026-02-01", &["switch", "--quiet", "-c", "other"]);
    fixture.commit_with("2026-02-01", JANE, "x");
    let other = fixture.head();
    fixture.git("2026-02-01", &["switch", "--quiet", "main"]);
    let before = fixture.head();
    for name in ["nothing", "HEAD:hot.md", "--all", &other] {
        let args = ["save", &format!("--health-done={name}")];
        let output = fixture.run(env!("CARGO_BIN_EXE_kuma"), "2026-02-01", &args);
        assert_eq!(output.status.code(), Some(2), "{name}: {output:?}");
    }
    assert_eq!(fixture.head(), before);
}

#[test]
fn health_lists_the_text_that_a_merge_of_two_checked_machines_wrote() {
    let fixture = Fixture::new();
    fixture.commit_with("2026-02-01", JANE, "x");
    fixture.git("2026-02-01", &["branch", "other"]);
    fixture.commit_with("2026-02-02", "people/here.md", "x");
    fixture.write(
        JANE,
        &person("Jane Doe", "", "- 2026-02-02 | Moved | owner\n"),
    );
    fixture.commit("2026-02-02");
    fixture.check("2026-02-02");
    fixture.git("2026-02-03", &["switch", "--quiet", "other"]);
    fixture.commit_with("2026-02-03", "people/there.md", "x");
    fixture.check("2026-02-03");
    let merge = ["merge", "--quiet", "--no-commit", "main"];
    fixture.git("2026-02-04", &merge);
    let both = "- 2026-02-04 | Moved back | owner\n";
    fixture.write(JANE, &person("Jane Doe", "", both));
    fixture.commit("2026-02-04");
    assert_eq!(
        fixture.ok("2026-02-04", &["health"]).0,
        format!("{JANE}: changed since the check of 2026-02-03\n")
    );
}

#[test]
fn health_names_the_files_that_it_cannot_read() {
    let fixture = Fixture::new();
    fixture.write(JANE, "No fields.\n");
    fixture.write("kinds/project.toml", "broken\n");
    fixture.commit("2026-02-01");
    assert_eq!(
        fixture.found("2026-02-01"),
        [
            "kinds/project.toml: cannot be read, and neither can the items of the kind; repair it and start again".to_owned(),
            format!("{JANE}: cannot be read; run `kuma check`"),
        ]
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
    // Git separates the names with the same bytes that this one could be taken for.
    fixture.write(" ", "A file that is no item.\n");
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
            "rests_on: []\nstatus: replaced\nreplaced_by: no path\n",
            "## Fact\n\nBig.\n",
        ),
    );
    fixture.write(
        "sources/2026-01-01-price.md",
        &source("Price", "replaced_by: sources/2026-01-02-price.md\n", "")
            .replace("file:\n", "file: sources/2026-01-01-price.txt\n"),
    );
    fixture.write("sources/2026-01-01-price.txt", "Cheap.\n");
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
        (
            "Heat is [cheap](../sources/2026-01-01-price.txt).".to_owned(),
            format!(
                "links to sources/2026-01-01-price.txt, which sources/2026-01-02-price.md replaces{look}"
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
    // A source proposes nothing, whatever its text looks like.
    fixture.write("sources/2026-01-01-mail.md", &source("Mail", "", line));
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
        "people/no.md",
        &person("Jane Doe", "status: rejected\n", ""),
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
    // The page itself is no proof of its own numbers.
    let own = format!("{} See [above](heating.md).", claim("70,000", "price"));
    let text = [&text[..], &[more("1952"), more("1938"), own]].concat();
    let core = "---\ntype: core\ntitle: Core\nupdated: 2026-01-01\n---\n\n";
    let hot = claim("60,000", "price").replace("../", "");
    fixture.write("hot.md", &format!("{core}{hot}\n"));
    fixture.write(TOPIC, &topic(&text.join("\n")));
    fixture.commit("2026-02-01");
    assert_eq!(
        fixture.found("2026-02-01"),
        ["hot.md:7", "concepts/heating.md:15", "concepts/heating.md:18", "concepts/heating.md:19"].map(
            // The text can hold a secret, so the line names only its place.
            |place| format!(
                "{place}: the source does not hold a quote or a number; look whether it was copied wrong"
            )
        )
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
    for name in ["linked", "named", "unused", "between", "raw"] {
        fixture.write(&path(name), &source(name, "", "Text."));
    }
    // A link to the raw file uses the source too.
    let raw = source("raw", "", "").replace("file:\n", "file: sources/2026-01-01-raw.txt\n");
    fixture.write(&path("raw"), &raw);
    fixture.write("sources/2026-01-01-raw.txt", "Text.\n");
    let old = format!("replaced_by: {}\n", path("linked"));
    fixture.write(&path("old"), &source("old", &old, "Text."));
    // One source that points to another is no use of it.
    let note = source("note", "body: notes\n", "See [it](2026-01-01-between.md).");
    fixture.write(&path("note"), &note);
    fixture.write(
        TOPIC,
        &topic("It is so, say [it](../sources/2026-01-01-linked.md) and [it](../sources/2026-01-01-raw.txt)."),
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

#[test]
fn a_reminder_counts_no_item_that_is_gone_and_no_day_of_a_wrong_clock() {
    let fixture = Fixture::new();
    let names = (0..20).map(|number| format!("people/person-{number}.md"));
    let names: Vec<String> = names.collect();
    for name in &names[..10] {
        fixture.write(name, &person(name, "", ""));
    }
    fixture.commit("2026-01-02");
    fs::remove_file(fixture.store().join(&names[0])).unwrap();
    fixture.commit("2026-01-02");
    assert_eq!(fixture.reminder("2026-01-02"), None);
    // The clock of one machine is years ahead, and that of another one is behind.
    fixture.check("2030-01-01");
    fixture.check("2026-02-01");
    fixture.check("2026-01-05");
    for name in &names[10..] {
        fixture.write(name, &person(name, "", ""));
    }
    fixture.commit("2026-02-02");
    assert_eq!(fixture.reminder("2026-02-07"), None);
    assert!(fixture.reminder("2026-02-08").is_some());
}

#[test]
fn a_session_starts_and_says_when_it_cannot_tell_whether_a_check_is_due() {
    let fixture = Fixture::new();
    let first = fixture.head();
    fixture.commit_with("2026-01-02", JANE, "x");
    let object = format!(".git/objects/{}/{}", &first[..2], &first[2..]);
    fs::remove_file(fixture.store().join(object)).unwrap();
    let reminder = fixture.reminder("2026-01-02").unwrap();
    assert!(
        reminder.starts_with("- Kuma cannot tell whether a health check is due: "),
        "{reminder}"
    );
}

#[test]
fn the_git_settings_of_the_owner_change_no_result() {
    let fixture = Fixture::new();
    let read = fixture.head();
    let line = "- 2026-01-01 | Moved to Aston | claude | proposed\n";
    fixture.write(JANE, &person("Jane Doe", "", line));
    fixture.git("2026-01-02", &["add", "--all"]);
    let message = format!("x\n\nChecked: {read}");
    fixture.git(
        "2026-01-02",
        &["commit", "--quiet", "--no-verify", "-m", &message],
    );
    let unchecked = Fixture::new();
    let results = || {
        let day = "2026-03-01";
        (
            fixture.ok(day, &["health"]).0,
            fixture.ok(day, &["log"]).0,
            unchecked.ok(day, &["health"]).0,
        )
    };
    let before = results();
    assert!(
        before
            .0
            .contains("a proposal waits for the owner since 2026-01-02"),
        "{}",
        before.0
    );
    assert!(
        before.1.contains(&format!("checked | {read}")),
        "{}",
        before.1
    );
    assert_eq!(before.2, "hot.md: not checked yet\n");
    for settings in [
        "[blame]\n\tignoreRevsFile = .git-blame-ignore-revs\n",
        "[trailer]\n\tseparators = \"=\"\n",
        "[log]\n\tshowRoot = false\n",
    ] {
        for home in [&fixture.home, &unchecked.home] {
            fs::write(home.path().join(".gitconfig"), settings).unwrap();
        }
        assert_eq!(results(), before, "{settings}");
    }
}
