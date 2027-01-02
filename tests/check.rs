//! Tests of `kuma check`: a valid store passes, and each rule rejects one minimal break.

mod common;

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kuma::check::rules::PAGE_CHARS;
use kuma::check::{self, Report};
use kuma::page::document::RAW_BYTES;
use kuma::page::finding::Severity;
use sha2::{Digest, Sha256};

use common::{command, said, temp_folder};

/// A valid store: one item of each kind, a second source with its raw file, the core and the
/// erased list.
const FILES: [(&str, &str); 12] = [
    (
        "people/jane-doe.md",
        r#"---
type: person
title: Jane Doe
description: A carpenter who builds the garden shed.
x-kuma-aliases: []
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
x-kuma-origin: owner
status: stable
superseded_by:
---

## Role

- 2026-12-01 | Carpenter | owner

## Agreed

- 2026-12-01 | She builds the shed in March. | owner

## Topics

- [Timber](../concepts/timber.md)

## Entries

<!-- Newest first. -->
- 2026-12-01 | Page created. | claude
"#,
    ),
    (
        "projects/garden-shed.md",
        r#"---
type: project
title: Garden shed
description: Building a larch shed in the garden.
x-kuma-aliases: []
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
x-kuma-origin: owner
status: stable
x-kuma-state: active
superseded_by:
---

## Purpose

A dry place for the tools.

## Current state

- 2026-12-01 | The foundation is done. | owner

## Commitments

- 2026-12-01 | open | Order the larch boards | owner

## People

- [Jane Doe](../people/jane-doe.md), the carpenter

## Entries

- 2026-12-01 | Page created. | claude
"#,
    ),
    (
        "concepts/timber.md",
        r#"---
type: concept
title: Timber
description: Which woods last outdoors without treatment.
x-kuma-aliases: [wood]
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
x-kuma-origin: owner
status: stable
superseded_by:
---

## What it is

Larch and oak last outdoors without treatment, says the
[larch article](../sources/2026-12-01-larch-article.md).

## What is known

- No source: untreated wood turns gray.

## What follows from it

- 2026-12-01 | The shed gets no paint. | owner

## Related

- [Garden shed](../projects/garden-shed.md), which is built of larch
"#,
    ),
    (
        "decisions/2026-12-01-use-larch.md",
        r#"---
type: decision
title: Use larch for the shed
description: The shed is built of untreated larch.
x-kuma-aliases: []
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
verified: { by: "human:owner", at: 2026-12-01 }
x-kuma-origin: owner
status: stable
x-kuma-decided: 2026-12-01
superseded_by:
---

## Decision

The shed is built of untreated larch.

## Reason

Larch lasts outdoors without treatment.

## Options rejected

- Pine, because it needs treatment.

## Project

- [Garden shed](../projects/garden-shed.md)

## Rests on

- [Timber](../concepts/timber.md): how long larch lasts
"#,
    ),
    (
        "facts/workshop-hours.md",
        r#"---
type: fact
title: Workshop hours
description: The owner works in the workshop on Saturday mornings.
x-kuma-aliases: []
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
verified: { by: "human:owner", at: 2026-12-01 }
x-kuma-origin: owner
status: stable
superseded_by:
---

## Fact

The owner works in the workshop on Saturday mornings.

## Basis

The owner stated it on 2026-12-01.

## Topics

- [Timber](../concepts/timber.md)
"#,
    ),
    (
        "sources/2026-12-01-larch-article.md",
        r#"---
type: source
title: Larch outdoors
description: An article on larch as an outdoor wood.
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
x-kuma-origin: owner
sources: [{ resource: "https://example.com/larch", author: "human:a-writer" }]
x-kuma-published: 2025-05-14
---

# Larch outdoors

Raw text, kept as it was pasted, with [[odd links]] and - no dates.
"#,
    ),
    (
        "sources/2026-12-02-shed-plan.md",
        r#"---
type: source
title: Shed plan
description: The carpenter's drawing of the shed, as a PDF.
x-kuma-created: 2026-12-02
generated: { by: "agent:claude", at: 2026-12-02 }
x-kuma-origin: external
sources: [{ resource: "Mail from Jane Doe", author: "human:jane-doe" }]
x-kuma-published: 2026-11-30
resource: /sources/2026-12-02-shed-plan.pdf
x-kuma-sha256: 65a6b129a3baef7109998df0257b606d8802969681219c4eba4685ba0144b9d0
---

The plan shows a shed of 3 by 4 meters.
"#,
    ),
    ("sources/2026-12-02-shed-plan.pdf", "%PDF-1.4 shed plan\n"),
    (
        "history/people-jane-doe-1.md",
        r#"---
type: history
title: Jane Doe, older entries 1
description: Entries of Jane Doe's page from November 2026.
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
x-kuma-origin: owner
x-kuma-page: people/jane-doe.md
---

Older lines of [Jane Doe](../people/jane-doe.md).

- 2026-11-20 | Met at the timber yard. | owner
"#,
    ),
    (
        "index.md",
        r#"---
okf_version: "0.3"
title: Kuma
---

# Start here

- [Core](hot.md)
"#,
    ),
    (
        "hot.md",
        r"---
title: Core
---

The owner is building a garden shed.
",
    ),
    (
        "erased.md",
        r"---
title: Erased
---
",
    ),
];

/// The store file of a new store, with the default level of the never rules.
const STORE_FILE: &str = "store_format = 2\n[never]\nsecrets = \"block\"\n";

const FACT: &str = "facts/workshop-hours.md";
const PERSON: &str = "people/jane-doe.md";
const PROJECT: &str = "projects/garden-shed.md";
const CONCEPT: &str = "concepts/timber.md";
const DECISION: &str = "decisions/2026-12-01-use-larch.md";
const SOURCE: &str = "sources/2026-12-01-larch-article.md";
const PLAN: &str = "sources/2026-12-02-shed-plan.md";
const PLAN_PDF: &str = "sources/2026-12-02-shed-plan.pdf";
const HISTORY: &str = "history/people-jane-doe-1.md";
/// The source as the last part of a dated line.
const LARCH_LINK: &str = "[Larch article](../sources/2026-12-01-larch-article.md)";
/// The line of the decision under "Rests on".
const RESTS_ON: &str = "- [Timber](../concepts/timber.md): how long larch lasts";

/// The text of the fact in the valid store.
fn fact_text() -> &'static str {
    let fact = FILES.iter().find(|(path, _)| *path == FACT);
    fact.unwrap().1
}

/// An item of the first revision of the kind `concept`.
const FIRST_CONCEPT: &str = r#"---
type: concept
title: Timber
description: Which woods last outdoors without treatment.
x-kuma-aliases: [wood]
x-kuma-created: 2026-12-01
generated: { by: "agent:claude", at: 2026-12-01 }
x-kuma-origin: owner
status: stable
superseded_by:
---

## What it is

Larch and oak last outdoors without treatment.

## Sources

- [Larch article](../sources/2026-12-01-larch-article.md)

## Related

- [Garden shed](../projects/garden-shed.md)

## Entries

- 2026-12-01 | Page created. | claude
"#;

/// The files of the valid store: `FILES` and the default kinds.
fn valid_files() -> usize {
    FILES.len() + kuma::page::defaults::files().len()
}

struct Store {
    dir: tempfile::TempDir,
}

impl Store {
    fn valid() -> Store {
        let dir = temp_folder();
        fs::write(dir.path().join(".kuma.toml"), STORE_FILE).unwrap();
        let store = Store { dir };
        for (path, bytes) in kuma::page::defaults::files() {
            store.write_bytes(path.to_str().unwrap(), &bytes);
        }
        for (path, text) in FILES {
            store.write(path, text);
        }
        store
    }

    /// The valid store with the first revision of the kind `concept`, which has free text, a dated
    /// section "Entries" and a section that lists `rests_on`.
    fn with_first_concept() -> Store {
        let store = Store::valid();
        store.write("kinds/concept.toml", include_str!("data/concept-1.toml"));
        store.write("kinds/concept.md", include_str!("data/concept-1.md"));
        store.write(CONCEPT, FIRST_CONCEPT);
        store
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn file(&self, path: &str) -> PathBuf {
        self.root().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.file(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    /// Replaces the first `old` in the file with `new`; `old` must be there.
    fn edit(&self, path: &str, old: &str, new: &str) {
        let text = fs::read_to_string(self.file(path)).unwrap();
        assert!(text.contains(old), "{path} does not hold {old:?}");
        self.write(path, &text.replacen(old, new, 1));
    }

    fn write_bytes(&self, path: &str, bytes: &[u8]) {
        let full = self.file(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, bytes).unwrap();
    }

    fn remove(&self, path: &str) {
        fs::remove_file(self.file(path)).unwrap();
    }

    /// Moves a file, as a rename by the owner would.
    fn rename(&self, from: &str, to: &str) {
        let full = self.file(to);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::rename(self.file(from), full).unwrap();
    }

    /// The line, counted from 1, of the first line in `path` that equals `text`.
    fn line_of(&self, path: &str, text: &str) -> usize {
        let content = fs::read_to_string(self.file(path)).unwrap();
        content
            .lines()
            .position(|line| line == text)
            .map_or_else(|| panic!("{path} has no line {text:?}"), |index| index + 1)
    }

    /// Replaces the raw file of the shed plan, and writes its SHA-256 into the item.
    fn replace_plan(&self, raw_path: &str, bytes: &[u8]) {
        self.remove(PLAN_PDF);
        self.write_bytes(raw_path, bytes);
        let text = fs::read_to_string(self.file(PLAN)).unwrap();
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        for line in &mut lines {
            if line.starts_with("resource: ") {
                *line = format!("resource: /{raw_path}");
            } else if line.starts_with("x-kuma-sha256: ") {
                *line = format!("x-kuma-sha256: {}", sha256(bytes));
            }
        }
        self.write(PLAN, &(lines.join("\n") + "\n"));
    }

    fn append(&self, path: &str, extra: &str) {
        let text = fs::read_to_string(self.file(path)).unwrap();
        self.write(path, &(text + extra));
    }

    fn check(&self) -> Report {
        check::run(self.root(), None).unwrap()
    }

    fn check_only(&self, paths: &[&str]) -> Report {
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        check::run(self.root(), Some(&paths)).unwrap()
    }

    /// Runs the command in `cwd` on this store, named by `--store`.
    fn kuma(&self, cwd: &Path, args: &[&str]) -> (Option<i32>, String, String) {
        run_kuma(
            cwd,
            &[&["--store", self.root().to_str().unwrap()], args].concat(),
        )
    }
}

/// Runs the command in `cwd`.
fn run_kuma(cwd: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    said(
        command(env!("CARGO_BIN_EXE_kuma"), cwd)
            .args(args)
            .output()
            .unwrap(),
    )
}

/// A GitHub token of the right form, built at run time so that no scanner reads this file as
/// holding one.
fn fake_token() -> String {
    ["ghp_", "k8Jd3Qz9XvLm2Rt7Wb5Np1Ya4Cs6Hf0GeUi8"].concat()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut out, byte| {
            write!(out, "{byte:02x}").unwrap();
            out
        })
}

/// Fails on any missing or extra finding, and shows every finding.
fn assert_findings(report: &Report, expected: &[(&str, usize, &str)]) {
    let found: Vec<(String, usize, &str)> = report
        .findings
        .iter()
        .map(|f| (f.path.display().to_string(), f.line, f.rule.code()))
        .collect();
    let expected: Vec<(String, usize, &str)> = expected
        .iter()
        .map(|(path, line, code)| ((*path).to_owned(), *line, *code))
        .collect();
    assert_eq!(found, expected, "findings: {:#?}", report.findings);
}

#[test]
fn a_valid_store_passes_and_every_file_is_read() {
    let report = Store::valid().check();
    assert_findings(&report, &[]);
    // A checker that reads nothing would also report nothing.
    assert_eq!(report.files_checked, valid_files());
}

#[test]
fn k001_rejects_a_field_block_that_yaml_reads_differently() {
    let store = Store::valid();
    store.edit(FACT, "title: Workshop hours", "title: Rest: a test");
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 3, "K001")]);
}

#[test]
fn k001_rejects_a_file_without_a_field_block() {
    let store = Store::valid();
    store.write("erased.md", "Nothing here.\n");
    assert_findings(&store.check(), &[("erased.md", 1, "K001")]);
}

#[test]
fn k003_rejects_an_empty_required_field() {
    let store = Store::valid();
    store.edit(
        FACT,
        "description: The owner works in the workshop on Saturday mornings.",
        "description:",
    );
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 4, "K003")]);
}

#[test]
fn k003_requires_verified_on_a_current_item() {
    let store = Store::valid();
    store.edit(
        FACT,
        "verified: { by: \"human:owner\", at: 2026-12-01 }",
        "verified:",
    );
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 8, "K003")]);
}

#[test]
fn k003_lets_a_proposed_item_go_unverified() {
    let store = Store::valid();
    store.edit(
        FACT,
        "verified: { by: \"human:owner\", at: 2026-12-01 }",
        "verified:",
    );
    store.edit(FACT, "status: stable", "status: draft");
    assert_findings(&store.check(), &[]);
}

#[test]
fn k003_requires_a_title_on_the_core() {
    let store = Store::valid();
    store.edit("hot.md", "title: Core", "title:");
    assert_findings(&store.check(), &[("hot.md", 2, "K003")]);
}

#[test]
fn k004_rejects_an_unknown_status() {
    let store = Store::valid();
    store.edit(FACT, "status: stable", "status: done");
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 10, "K004")]);
}

#[test]
fn k001_rejects_an_unquoted_date_that_does_not_exist() {
    // YAML readers reject the whole field block over such a date.
    let store = Store::valid();
    store.edit(
        FACT,
        "x-kuma-created: 2026-12-01",
        "x-kuma-created: 2026-02-30",
    );
    let report = store.check();
    assert_findings(&report, &[("facts/workshop-hours.md", 6, "K001")]);
    assert!(
        report.findings[0].message.contains("does not exist"),
        "{:?}",
        report.findings[0]
    );
}

#[test]
fn k004_rejects_an_unknown_project_state() {
    let store = Store::valid();
    store.edit(PROJECT, "x-kuma-state: active", "x-kuma-state: busy");
    assert_findings(&store.check(), &[("projects/garden-shed.md", 10, "K004")]);
}

#[test]
fn k005_rejects_a_type_that_does_not_match_the_folder() {
    let store = Store::valid();
    store.edit(DECISION, "type: decision", "type: fact");
    assert_findings(
        &store.check(),
        &[("decisions/2026-12-01-use-larch.md", 2, "K005")],
    );
}

#[test]
fn k005_rejects_an_item_outside_the_kind_folders() {
    let store = Store::valid();
    store.write("notes.md", "---\ntitle: Notes\n---\n");
    assert_findings(&store.check(), &[("notes.md", 1, "K005")]);
}

#[test]
fn k006_rejects_a_path_that_names_no_item() {
    let store = Store::valid();
    let line = store.line_of(DECISION, RESTS_ON);
    store.edit(DECISION, "../concepts/timber.md", "../concepts/none.md");
    assert_findings(
        &store.check(),
        &[("decisions/2026-12-01-use-larch.md", line, "K006")],
    );
}

#[test]
fn k006_reads_the_whole_store_when_one_file_is_checked() {
    let store = Store::valid();
    fs::remove_file(store.file(PROJECT)).unwrap();
    let line = store.line_of(DECISION, "- [Garden shed](../projects/garden-shed.md)");
    let report = store.check_only(&[PERSON]);
    let found = report.findings.iter().filter(|f| f.rule.code() == "K006");
    let found: Vec<(&Path, usize)> = found.map(|f| (f.path.as_path(), f.line)).collect();
    assert_eq!(found, [(Path::new(DECISION), line)]);
    assert_eq!(report.files_checked, 1);
}

#[test]
fn k007_rejects_a_double_bracket_link() {
    let store = Store::with_first_concept();
    store.edit(
        CONCEPT,
        "Larch and oak last outdoors without treatment.",
        "Larch and oak last outdoors, see [[Jane Doe]].",
    );
    assert_findings(&store.check(), &[("concepts/timber.md", 15, "K007")]);
}

#[test]
fn the_valid_source_holds_a_heading_and_a_double_bracket_link() {
    // So every test above also shows that K007 skips the body of a source.
    let text = fs::read_to_string(Store::valid().file(SOURCE)).unwrap();
    assert!(text.contains("\n# Larch outdoors\n") && text.contains("[[odd links]]"));
}

#[test]
fn k009_rejects_a_dated_line_with_a_bad_date() {
    let store = Store::valid();
    store.edit(
        PERSON,
        "- 2026-12-01 | Carpenter | owner",
        "- 2026-13-01 | Carpenter | owner",
    );
    assert_findings(&store.check(), &[("people/jane-doe.md", 15, "K009")]);
}

#[test]
fn k009_rejects_a_dated_line_without_a_source() {
    let store = Store::valid();
    store.edit(
        PERSON,
        "- 2026-12-01 | She builds the shed in March. | owner",
        "- 2026-12-01 | She builds the shed in March.",
    );
    let line = store.line_of(PERSON, "- 2026-12-01 | She builds the shed in March.");
    assert_findings(&store.check(), &[(PERSON, line, "K009")]);
}

#[test]
fn k009_names_the_form_of_an_address() {
    let store = Store::valid();
    let line = "- 2026-12-01 | She builds the shed in March. | owner";
    let number = store.line_of(PERSON, line);
    store.edit(PERSON, line, &line.replace("owner", "www.example.com/b"));
    let report = store.check();
    assert_findings(&report, &[(PERSON, number, "K009")]);
    let message = &report.findings[0].message;
    assert!(
        message.contains("`<https://example.com/page>`"),
        "{message}"
    );
}

#[test]
fn k009_accepts_the_proposed_mark() {
    let store = Store::valid();
    store.edit(
        PERSON,
        "- 2026-12-01 | She builds the shed in March. | owner",
        "- 2026-12-01 | She builds the shed in March. | claude | proposed",
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn k009_takes_the_mark_claimed_only_with_a_source_that_claims() {
    let line = "- 2026-12-01 | She builds the shed in March. | owner";
    for (source, valid) in [
        (LARCH_LINK, true),
        (PLAN_PDF, false),
        ("[Timber](../concepts/timber.md)", true),
        ("<https://example.com/a>", true),
        ("owner", false),
        ("claude", false),
        ("[Shed](../projects/garden-shed.md)", false),
        ("[Hours](../facts/workshop-hours.md)", false),
    ] {
        let store = Store::valid();
        let number = store.line_of(PERSON, line);
        store.edit(
            PERSON,
            line,
            &line.replace("owner", &format!("{source} | claimed")),
        );
        let expected: &[(&str, usize, &str)] = if valid {
            &[]
        } else {
            &[(PERSON, number, "K009")]
        };
        assert_findings(&store.check(), expected);
    }
    for (path, from, to, code) in [
        (
            PROJECT,
            "- 2026-12-01 | open | Order the larch boards | owner",
            format!("- 2026-12-01 | open | Order the larch boards | {LARCH_LINK} | claimed"),
            "K009",
        ),
        (
            PROJECT,
            "- 2026-12-01 | open | Order the larch boards | owner",
            format!(
                "- 2026-12-01 | done 2026-12-05 | Order the larch boards | {LARCH_LINK} | claimed"
            ),
            "K009",
        ),
        (
            PERSON,
            line,
            format!(
                "- 2026-12-01 | She builds the shed in March. | [Shed](../{PROJECT}) | claimed <!-- x -->"
            ),
            "K009",
        ),
        (
            PERSON,
            line,
            "- 2026-12-01 | She builds the shed in March. | concepts/none.md | claimed".to_owned(),
            "K025",
        ),
    ] {
        let store = Store::valid();
        let number = store.line_of(path, from);
        store.edit(path, from, &to);
        assert_findings(&store.check(), &[(path, number, code)]);
    }
}

#[test]
fn k009_rejects_a_commitment_with_an_unknown_state() {
    let store = Store::valid();
    store.edit(PROJECT, "| open |", "| maybe |");
    assert_findings(&store.check(), &[("projects/garden-shed.md", 24, "K009")]);
}

#[test]
fn k010_rejects_a_secret_even_in_a_source() {
    let store = Store::valid();
    // Built at run time, so that no scanner reads this file as holding a real key.
    let key = fake_token();
    store.append(SOURCE, &format!("The key was {key}.\n"));
    assert_findings(
        &store.check(),
        &[("sources/2026-12-01-larch-article.md", 15, "K010")],
    );
}

#[test]
fn k012_accepts_500_lines_and_rejects_501() {
    let store = Store::valid();
    let page = fs::read_to_string(store.file(PERSON)).unwrap();
    // The page gets the filler and one blank line.
    let filler = "x\n".repeat(500 - page.lines().count() - 1);
    store.edit(PERSON, "## Topics\n\n", &format!("## Topics\n\n{filler}\n"));
    assert_findings(&store.check(), &[]);
    store.edit(PERSON, "## Topics\n\n", "## Topics\n\nx\n");
    assert_findings(&store.check(), &[("people/jane-doe.md", 1, "K012")]);
}

#[test]
fn k012_rejects_a_page_over_40000_characters() {
    let store = Store::valid();
    store.edit(
        PERSON,
        "## Topics\n\n",
        &format!("## Topics\n\n{}\n\n", "x".repeat(40_000)),
    );
    assert_findings(&store.check(), &[("people/jane-doe.md", 1, "K012")]);
}

#[test]
fn k013_accepts_a_core_of_200_lines_and_rejects_201() {
    let store = Store::valid();
    store.append("hot.md", &"x\n".repeat(200 - 5));
    assert_findings(&store.check(), &[]);
    store.append("hot.md", "x\n");
    assert_findings(&store.check(), &[("hot.md", 1, "K013")]);
}

#[test]
fn k014_rejects_a_field_that_the_kind_does_not_have() {
    let store = Store::valid();
    store.edit(
        FACT,
        "superseded_by:\n",
        "superseded_by:\nx-kuma-color: a\n",
    );
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 12, "K014")]);
}

#[test]
fn the_command_exits_0_on_a_valid_store() {
    let store = Store::valid();
    let (code, stdout, stderr) = store.kuma(store.root(), &["check"]);
    let files = valid_files();
    let summary = format!("kuma check: {files} files, 0 errors, 0 warnings\n");
    assert_eq!((code, stdout, stderr), (Some(0), String::new(), summary));
}

#[test]
fn the_command_exits_1_and_prints_path_line_and_code() {
    let store = Store::valid();
    store.edit(FACT, "status: stable", "status: done");
    let (code, stdout, _) = store.kuma(store.root(), &["check"]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.starts_with("facts/workshop-hours.md:10: [K004] "),
        "stdout: {stdout}"
    );
}

#[test]
fn the_command_exits_0_on_a_warning() {
    let store = Store::valid();
    store.write(".kuma.toml", &store_file("warn", &[]));
    store.append(FACT, &format!("\nToken {}\n", fake_token()));
    let (code, stdout, _) = store.kuma(store.root(), &["check"]);
    assert_eq!(code, Some(0));
    assert!(stdout.contains(": [K010] warning: "), "stdout: {stdout}");
}

#[test]
fn the_command_exits_2_on_a_folder_that_is_no_store() {
    let dir = temp_folder();
    let folder = dir.path().to_str().unwrap();
    let (code, _, stderr) = run_kuma(dir.path(), &["--store", folder, "check"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert!(stderr.contains(folder), "stderr: {stderr}");
}

#[test]
fn the_command_exits_2_for_a_path_outside_the_store() {
    let store = Store::valid();
    let (code, _, stderr) = store.kuma(store.root(), &["check", "../outside.md"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
}

// Raw files in sources/.

#[test]
fn k015_rejects_a_raw_file_that_no_item_names() {
    let store = Store::valid();
    store.write_bytes("sources/2026-12-03-photo.png", b"png");
    assert_findings(
        &store.check(),
        &[("sources/2026-12-03-photo.png", 1, "K015")],
    );
}

#[test]
fn k015_rejects_a_raw_file_that_changed_after_it_was_added() {
    let store = Store::valid();
    store.write_bytes(PLAN_PDF, b"%PDF-1.4 shed plan, edited\n");
    let line = store.line_of(
        PLAN,
        &format!("x-kuma-sha256: {}", sha256(b"%PDF-1.4 shed plan\n")),
    );
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.md", line, "K015")],
    );
}

#[test]
fn k015_rejects_a_raw_file_named_by_two_items() {
    let store = Store::valid();
    let text = fs::read_to_string(store.file(PLAN)).unwrap();
    store.write("sources/2026-12-02-shed-plan-2.md", &text);
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.pdf", 1, "K015")],
    );
}

#[test]
fn k015_accepts_every_type_and_rejects_another_form_of_extension() {
    for (extension, accepted) in [
        ("exe", true),
        ("docx", true),
        ("7z", true),
        ("abcdefghijklmnop", true),
        ("abcdefghijklmnopq", false),
        ("c++", false),
        ("p\u{E6}re", false),
    ] {
        let store = Store::valid();
        let raw = format!("sources/2026-12-02-shed-plan.{extension}");
        store.replace_plan(&raw, b"MZ\0");
        let found: Vec<_> = store
            .check()
            .findings
            .iter()
            .filter(|finding| finding.path == Path::new(&raw))
            .map(|finding| finding.rule.code())
            .collect();
        let expected: &[&str] = if accepted { &[] } else { &["K015"] };
        assert_eq!(found, expected, "{extension}");
        assert_eq!(store.check().has_errors(), !accepted, "{extension}");
    }
}

#[test]
fn k015_accepts_a_raw_file_at_the_size_limit_and_rejects_one_byte_more() {
    let store = Store::valid();
    let size = usize::try_from(RAW_BYTES).unwrap();
    store.replace_plan(PLAN_PDF, &vec![b'a'; size]);
    assert_findings(&store.check(), &[]);
    store.write_bytes(PLAN_PDF, &vec![b'a'; size + 1]);
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.pdf", 1, "K015")],
    );
}

#[test]
fn k015_accepts_a_raw_file_of_50_mib_and_rejects_one_byte_more() {
    let store = Store::valid();
    store.replace_plan(PLAN_PDF, &vec![b'a'; 52_428_800]);
    assert_findings(&store.check(), &[]);
    store.write_bytes(PLAN_PDF, &vec![b'a'; 52_428_801]);
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.pdf", 1, "K015")],
    );
}

#[test]
fn k003_requires_sha256_when_file_is_set() {
    let store = Store::valid();
    let old = format!("x-kuma-sha256: {}", sha256(b"%PDF-1.4 shed plan\n"));
    let line = store.line_of(PLAN, &old);
    store.edit(PLAN, &old, "x-kuma-sha256:");
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.md", line, "K003")],
    );
}

#[test]
fn k004_rejects_a_sha256_that_is_not_64_hexadecimal_digits() {
    let store = Store::valid();
    let old = format!("x-kuma-sha256: {}", sha256(b"%PDF-1.4 shed plan\n"));
    let line = store.line_of(PLAN, &old);
    store.edit(
        PLAN,
        &old,
        &old.to_uppercase().replace("X-KUMA-SHA256", "x-kuma-sha256"),
    );
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.md", line, "K004")],
    );
}

#[test]
fn k006_rejects_a_file_field_that_names_no_raw_file() {
    let store = Store::valid();
    let line = store.line_of(PLAN, "resource: /sources/2026-12-02-shed-plan.pdf");
    store.edit(
        PLAN,
        "resource: /sources/2026-12-02-shed-plan.pdf",
        "resource: /concepts/timber.md",
    );
    assert_findings(
        &store.check(),
        &[
            ("sources/2026-12-02-shed-plan.md", line, "K006"),
            ("sources/2026-12-02-shed-plan.pdf", 1, "K015"),
        ],
    );
}

#[test]
fn k005_rejects_a_raw_file_outside_sources() {
    let store = Store::valid();
    store.write_bytes("people/jane-doe.png", b"png");
    assert_findings(&store.check(), &[("people/jane-doe.png", 1, "K005")]);
}

#[test]
fn k005_rejects_an_item_with_an_uppercase_extension() {
    let store = Store::valid();
    let text = fs::read_to_string(store.file(PERSON)).unwrap();
    store.write("people/jane-doe-2.MD", &text);
    assert_findings(&store.check(), &[("people/jane-doe-2.MD", 1, "K005")]);
}

#[test]
fn a_raw_text_file_in_another_encoding_passes() {
    let store = Store::valid();
    store.replace_plan("sources/2026-12-02-shed-plan.txt", b"K\xe6re Jane\n");
    assert_findings(&store.check(), &[]);
}

#[test]
fn k016_rejects_a_markdown_file_that_is_not_utf8_and_the_check_goes_on() {
    let store = Store::valid();
    let line = fs::read_to_string(store.file(FACT))
        .unwrap()
        .lines()
        .count()
        + 1;
    let mut bytes = fs::read(store.file(FACT)).unwrap();
    bytes.extend_from_slice(b"K\xe6re\n");
    store.write_bytes(FACT, &bytes);
    store.edit(DECISION, "status: stable", "status: done");
    assert_findings(
        &store.check(),
        &[
            ("decisions/2026-12-01-use-larch.md", 10, "K004"),
            ("facts/workshop-hours.md", line, "K016"),
        ],
    );
}

// File names.

#[test]
fn k017_rejects_a_name_that_is_not_lowercase_with_hyphens() {
    let store = Store::valid();
    let text = fs::read_to_string(store.file(PERSON)).unwrap();
    store.write("people/Jane_Doe.md", &text);
    assert_findings(&store.check(), &[("people/Jane_Doe.md", 1, "K017")]);
}

#[test]
fn k017_rejects_a_decision_named_without_its_date_or_with_another_date() {
    for name in [
        "decisions/use-larch.md",
        "decisions/2026-12-02-use-larch.md",
    ] {
        let store = Store::valid();
        store.rename(DECISION, name);
        let path = name.to_string();
        assert_findings(&store.check(), &[(path.as_str(), 1, "K017")]);
    }
}

#[test]
fn k017_rejects_a_source_named_with_another_date_than_created() {
    let store = Store::with_first_concept();
    store.rename(SOURCE, "sources/2026-12-03-larch-article.md");
    store.edit(
        CONCEPT,
        "(../sources/2026-12-01-larch-article.md)",
        "(../sources/2026-12-03-larch-article.md)",
    );
    assert_findings(
        &store.check(),
        &[("sources/2026-12-03-larch-article.md", 1, "K017")],
    );
}

#[test]
fn k017_rejects_a_history_item_not_named_after_its_page() {
    for name in ["history/people-jane-1.md", "history/people-jane-doe-01.md"] {
        let store = Store::valid();
        store.rename(HISTORY, name);
        let path = name.to_string();
        assert_findings(&store.check(), &[(path.as_str(), 1, "K017")]);
    }
}

#[test]
fn k017_rejects_a_raw_file_without_a_date() {
    let store = Store::valid();
    store.replace_plan("sources/shed-plan.pdf", b"%PDF-1.4 shed plan\n");
    assert_findings(&store.check(), &[("sources/shed-plan.pdf", 1, "K017")]);
}

#[test]
fn k018_treats_log_as_a_folder_that_no_kind_declares() {
    let store = Store::valid();
    store.write("log/2026-12-01-a.md", "---\ntitle: Session\n---\n");
    assert_findings(&store.check(), &[("log/2026-12-01-a.md", 1, "K018")]);
}

// Paths in fields name the right kind of file.

#[test]
fn k006_rejects_a_path_to_a_file_of_the_wrong_kind() {
    let shed = "- [Garden shed](../projects/garden-shed.md)";
    let cases = [
        (DECISION, RESTS_ON, "- [A](../hot.md)"),
        (DECISION, RESTS_ON, "- [A](../erased.md)"),
        (DECISION, RESTS_ON, "- [A](../index.md)"),
        (
            DECISION,
            RESTS_ON,
            "- [A](../sources/2026-12-02-shed-plan.pdf)",
        ),
        (DECISION, shed, "- [A](../facts/workshop-hours.md)"),
        (DECISION, shed, "- [A](../projects/none.md)"),
    ];
    for (path, old, new) in cases {
        let store = Store::valid();
        let line = store.line_of(path, old);
        store.edit(path, old, new);
        assert_findings(&store.check(), &[(path, line, "K006")]);
    }
    let store = Store::valid();
    let line = store.line_of(FACT, "superseded_by:");
    store.edit(FACT, "status: stable", "status: deprecated");
    store.edit(
        FACT,
        "superseded_by:",
        &format!("superseded_by: /{DECISION}"),
    );
    assert_findings(&store.check(), &[(FACT, line, "K006")]);
}

#[test]
fn k006_rejects_a_history_page_that_is_not_a_page() {
    let store = Store::valid();
    let line = store.line_of(HISTORY, "x-kuma-page: people/jane-doe.md");
    store.edit(
        HISTORY,
        "x-kuma-page: people/jane-doe.md",
        "x-kuma-page: facts/workshop-hours.md",
    );
    store.edit(
        HISTORY,
        "[Jane Doe](../people/jane-doe.md)",
        "[Hours](../facts/workshop-hours.md)",
    );
    assert_findings(
        &store.check(),
        &[
            ("history/people-jane-doe-1.md", 1, "K017"),
            ("history/people-jane-doe-1.md", line, "K006"),
        ],
    );
}

// Dated lines.

#[test]
fn k009_takes_a_claim_of_a_topic_page_whose_kind_has_another_name() {
    for (free, codes) in [(false, &[][..]), (true, &["K009"][..])] {
        let store = Store::valid();
        let read = |path: &str| fs::read_to_string(store.dir.path().join(path)).unwrap();
        let kind = read("kinds/concept.toml");
        let (_, texts) = kind.split_once("[texts]").unwrap();
        let mut kind =
            format!("[texts]{texts}").replace("folder = \"concepts\"", "folder = \"ideas\"");
        if free {
            kind.push_str("\n[[sections]]\nname = \"Notes\"\nabout = \"Any text.\"\n");
        }
        store.write("kinds/idea.toml", &kind);
        let template = read("kinds/concept.md");
        store.write("kinds/idea.md", &template);
        let page = read(CONCEPT);
        store.write(
            "ideas/larch.md",
            &page
                .replace("type: concept", "type: idea")
                .replace("title: Timber", "title: Larch"),
        );
        let line = "- 2026-12-01 | She builds the shed in March. | owner";
        store.edit(
            PERSON,
            line,
            &line.replace("owner", "[Larch](../ideas/larch.md) | claimed"),
        );
        let report = store.check();
        let found: Vec<&str> = report.findings.iter().map(|f| f.rule.code()).collect();
        assert_eq!(found, codes, "free text: {free}");
    }
}

#[test]
fn k009_takes_a_claim_of_a_concept_page_with_free_text() {
    let store = Store::with_first_concept();
    let line = "- 2026-12-01 | She builds the shed in March. | owner";
    store.edit(
        PERSON,
        line,
        &line.replace("owner", &format!("[Timber](../{CONCEPT}) | claimed")),
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn k009_checks_every_dated_section_and_a_history_item() {
    let cases = [
        (
            PROJECT,
            "- 2026-12-01 | The foundation is done. | owner",
            "- The foundation is done.",
        ),
        (
            CONCEPT,
            "- 2026-12-01 | Page created. | claude",
            "- Page created.",
        ),
        (
            HISTORY,
            "- 2026-11-20 | Met at the timber yard. | owner",
            "- Met at the timber yard.",
        ),
    ];
    for (path, old, new) in cases {
        let store = Store::with_first_concept();
        let line = store.line_of(path, old);
        store.edit(path, old, new);
        let full = path.to_string();
        assert_findings(&store.check(), &[(full.as_str(), line, "K009")]);
    }
}

#[test]
fn k009_checks_tried_and_dropped_on_a_project() {
    let store = Store::valid();
    store.append(PROJECT, "\n## Tried and dropped\n\n- Pine boards\n");
    let line = store.line_of(PROJECT, "- Pine boards");
    assert_findings(&store.check(), &[("projects/garden-shed.md", line, "K009")]);
}

#[test]
fn k009_checks_the_lines_of_erased() {
    let store = Store::valid();
    store.append("erased.md", "\n- The old address\n");
    assert_findings(&store.check(), &[("erased.md", 5, "K009")]);
    let store = Store::valid();
    store.append("erased.md", "\n- 2026-12-01 | The old address | owner\n");
    assert_findings(&store.check(), &[]);
}

#[test]
fn k009_accepts_a_done_commitment_in_a_history_item_and_rejects_an_open_one() {
    let store = Store::valid();
    store.append(
        HISTORY,
        "- 2026-11-21 | done 2026-11-30 | Order the boards | owner\n",
    );
    assert_findings(&store.check(), &[]);
    store.edit(HISTORY, "| done 2026-11-30 |", "| open |");
    let line = store.line_of(HISTORY, "- 2026-11-21 | open | Order the boards | owner");
    assert_findings(
        &store.check(),
        &[("history/people-jane-doe-1.md", line, "K009")],
    );
}

#[test]
fn k009_accepts_the_proposed_mark_on_a_commitment() {
    let store = Store::valid();
    store.edit(
        PROJECT,
        "| open | Order the larch boards | owner",
        "| open | Order the larch boards | claude | proposed",
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn k009_rejects_an_empty_part() {
    let store = Store::valid();
    let line = store.line_of(PERSON, "- 2026-12-01 | Carpenter | owner");
    store.edit(PERSON, "| Carpenter |", "|  |");
    assert_findings(&store.check(), &[("people/jane-doe.md", line, "K009")]);
}

#[test]
fn k009_reads_every_form_of_list_item_and_section_heading() {
    let entry = "- 2026-12-01 | Page created. | claude";
    let cases = [
        ("## Entries", "* 2026-12-01 | Page created. | claude"),
        ("## Entries", "1. 2026-12-01 | Page created. | claude"),
        (
            "## Entries",
            "- 2026-12-01 | Page created. | claude\n  - nested, not dated",
        ),
        ("## Entries ##", "- not dated"),
        ("   ## Entries", "- not dated"),
    ];
    for (heading, item) in cases {
        let store = Store::with_first_concept();
        let line = store.line_of(CONCEPT, entry);
        store.edit(CONCEPT, "## Entries", heading);
        store.edit(CONCEPT, entry, item);
        let line = if item.contains("nested") {
            line + 1
        } else {
            line
        };
        assert_findings(&store.check(), &[("concepts/timber.md", line, "K009")]);
    }
}

#[test]
fn k009_skips_code_and_comments() {
    let blocks = [
        "```text\n- not dated\n# not a heading\n```\n",
        "~~~\n- not dated\n# not a heading\n~~~\n",
        "````md\n```\n- not dated\n# not a heading\n````\n",
        "<!--\n- not dated\n# not a heading\n-->\n",
        "Text.\n\n    - indented code\n",
    ];
    for block in blocks {
        let store = Store::with_first_concept();
        store.edit(CONCEPT, "## Sources", &format!("{block}\n## Sources"));
        assert_findings(&store.check(), &[]);
    }
}

#[test]
fn k009_sees_a_line_after_inline_code_that_looks_like_a_fence() {
    let store = Store::with_first_concept();
    store.append(CONCEPT, "\n```a``` is inline code\n\n- not dated\n");
    let line = store.line_of(CONCEPT, "- not dated");
    assert_findings(
        &store.check(),
        &[
            ("concepts/timber.md", line - 2, "K021"),
            ("concepts/timber.md", line, "K009"),
        ],
    );
}

// Headings and links.

#[test]
fn k007_takes_an_address_whose_text_stands_in_brackets() {
    let store = Store::with_first_concept();
    let text = "Larch and oak last outdoors without treatment.";
    let cited = "Larch lasts outdoors [[1]](https://example.com/larch).";
    store.edit(CONCEPT, text, cited);
    assert_findings(&store.check(), &[]);
    // Kuma does not follow the path of such a link, so the plain form is needed.
    store.edit(CONCEPT, cited, "See [[Jane]](../people/jane-doe.md).");
    assert_findings(&store.check(), &[(CONCEPT, 15, "K007")]);
    store.edit(
        CONCEPT,
        "[[Jane]](../people/jane-doe.md)",
        "[[Jane]] (https://example.com/larch)",
    );
    assert_eq!(
        store
            .check()
            .findings
            .iter()
            .filter(|one| one.rule.code() == "K007")
            .count(),
        1
    );
}

#[test]
fn k007_skips_double_brackets_in_code() {
    let store = Store::with_first_concept();
    store.edit(
        CONCEPT,
        "## Sources",
        "Write `[[name]]` in Obsidian.\n\n## Sources",
    );
    assert_findings(&store.check(), &[]);
}

// Required fields and values.

#[test]
fn k003_requires_the_fields_of_each_kind() {
    let cases = [
        (DECISION, "x-kuma-decided: 2026-12-01"),
        (HISTORY, "x-kuma-page: people/jane-doe.md"),
        (PROJECT, "x-kuma-state: active"),
        ("erased.md", "title: Erased"),
        (SOURCE, "x-kuma-origin: owner"),
    ];
    for (path, line_text) in cases {
        let store = Store::valid();
        let line = store.line_of(path, line_text);
        let key = line_text.split_once(':').unwrap().0;
        store.edit(path, line_text, &format!("{key}:"));
        let full = path.to_string();
        // A history item without a page has no name to check, so only K003 remains.
        assert_findings(&store.check(), &[(full.as_str(), line, "K003")]);
    }
}

#[test]
fn k003_counts_a_quoted_empty_value_as_missing() {
    let store = Store::valid();
    store.edit(FACT, "title: Workshop hours", "title: \"\"");
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 3, "K003")]);
}

#[test]
fn k004_rejects_unknown_values_and_dates_that_do_not_exist() {
    let cases = [
        (FACT, "x-kuma-origin: owner", "x-kuma-origin: friend"),
        (FACT, "type: fact", "type: thing"),
        (
            FACT,
            "verified: { by: \"human:owner\", at: 2026-12-01 }",
            "verified: \"2026-12-32\"",
        ),
        (
            FACT,
            "generated: { by: \"agent:claude\", at: 2026-12-01 }",
            "generated: { by: \"agent:claude\", at: \"2026-13-01\" }",
        ),
        (
            DECISION,
            "x-kuma-decided: 2026-12-01",
            "x-kuma-decided: \"2026-02-29\"",
        ),
    ];
    for (path, old, new) in cases {
        let store = Store::valid();
        let line = store.line_of(path, old);
        store.edit(path, old, new);
        let full = path.to_string();
        assert_findings(&store.check(), &[(full.as_str(), line, "K004")]);
    }
}

#[test]
fn k001_rejects_a_value_that_yaml_reads_as_null() {
    let store = Store::valid();
    store.edit(FACT, "title: Workshop hours", "title: null");
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 3, "K001")]);
}

#[test]
fn k012_counts_characters_not_bytes() {
    let store = Store::valid();
    let used = fs::read_to_string(store.file(PERSON))
        .unwrap()
        .chars()
        .count();
    store.edit(
        PERSON,
        "## Topics\n\n",
        &format!("## Topics\n\n{}\n\n", "æ".repeat(PAGE_CHARS - used - 2)),
    );
    assert_findings(&store.check(), &[]);
    store.edit(PERSON, "## Topics\n\n", "## Topics\n\næ");
    assert_findings(&store.check(), &[("people/jane-doe.md", 1, "K012")]);
}

#[test]
fn k012_accepts_a_page_of_40_000_characters_and_rejects_40_001() {
    let count = |store: &Store| {
        let text = fs::read_to_string(store.file(PERSON)).unwrap();
        text.chars().count()
    };
    let store = Store::valid();
    store.edit(PERSON, "## Topics\n\n", "## Topics\n\n€\n\n");
    let missing = 40_000 - count(&store);
    store.edit(PERSON, "€", &"€".repeat(missing + 1));
    assert_eq!(count(&store), 40_000);
    assert_findings(&store.check(), &[]);
    store.edit(PERSON, "€", "€€");
    assert_eq!(count(&store), 40_001);
    assert_findings(&store.check(), &[("people/jane-doe.md", 1, "K012")]);
}

// Secrets everywhere.

#[test]
fn k010_reads_the_field_block_and_misplaced_files() {
    let key = fake_token();
    let store = Store::valid();
    store.edit(
        FACT,
        "description: The owner",
        &format!("description: {key} The owner"),
    );
    assert_findings(&store.check(), &[("facts/workshop-hours.md", 4, "K010")]);
    let store = Store::valid();
    store.write("notes.md", &format!("---\ntitle: Notes\n---\n\n{key}\n"));
    assert_findings(
        &store.check(),
        &[("notes.md", 1, "K005"), ("notes.md", 5, "K010")],
    );
}

// The command.

#[test]
fn the_command_exits_2_for_a_file_that_does_not_exist() {
    let store = Store::valid();
    let (code, _, stderr) = store.kuma(store.root(), &["check", "people/jane-deo.md"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
}

#[test]
fn the_command_reads_a_path_from_the_store_root_and_resolves_dot_dot() {
    let store = Store::valid();
    for path in [PERSON, FACT] {
        store.edit(path, "status: stable", "status: nonsense");
    }
    let line = store.line_of(PERSON, "status: nonsense");
    let (code, stdout, stderr) = store.kuma(
        &store.file("people"),
        &["check", "facts/../people/jane-doe.md"],
    );
    // Only the named file is checked.
    assert_eq!(code, Some(1), "stderr: {stderr}");
    assert!(
        stdout.starts_with(&format!("{PERSON}:{line}: ")),
        "{stdout}"
    );
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
}

#[test]
fn the_command_checks_a_raw_file_by_name() {
    let store = Store::valid();
    let (code, _, stderr) = store.kuma(store.root(), &["check", PLAN_PDF]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    // The summary counts the one file.
    assert!(stderr.contains(" 1 file"), "stderr: {stderr}");
}

#[test]
fn k005_rejects_a_raw_file_in_a_folder_under_sources() {
    let store = Store::valid();
    store.write_bytes("sources/2026/2026-12-03-photo.png", b"png");
    assert_findings(
        &store.check(),
        &[("sources/2026/2026-12-03-photo.png", 1, "K005")],
    );
}

// Second review.

#[test]
fn hidden_files_and_folders_are_skipped() {
    let store = Store::valid();
    store.write(".index/items.md", "x");
    store.write(".index/items.json", "{}");
    store.write("people/.jane-doe.md.swp", "x");
    let report = store.check();
    assert_findings(&report, &[]);
    assert_eq!(report.files_checked, valid_files());
}

#[cfg(unix)]
#[test]
fn the_never_rules_read_hidden_files_but_no_symlink_and_not_git() {
    let store = Store::valid();
    let secret = format!("Token {}\n", fake_token());
    store.write(".notes/wifi", &secret);
    store.write(".git/note", &secret);
    store.write(".notes/.git/note", &secret);
    let utf16: Vec<u8> = "\u{feff}"
        .chars()
        .chain(secret.chars())
        .flat_map(|c| (c as u16).to_le_bytes())
        .collect();
    store.write_bytes(".utf16", &utf16);
    // A raw file that holds no text, which is no hidden file.
    store.replace_plan("sources/2026-12-02-shed-plan.pdf", secret.as_bytes());
    let outside = temp_folder();
    fs::write(outside.path().join("wifi"), &secret).unwrap();
    std::os::unix::fs::symlink(outside.path().join("wifi"), store.file(".link")).unwrap();
    assert_findings(
        &store.check(),
        &[(".notes/wifi", 1, "K010"), (".utf16", 1, "K010")],
    );
}

#[test]
fn a_finding_repeats_no_secret_of_the_same_check() {
    let secret = fake_token();
    let store = Store::with_first_concept();
    store.write("kinds/odd.toml", &format!("\"{secret}\" = 1\n"));
    let report = store.check();
    let messages: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.path == Path::new("kinds/odd.toml") && f.rule.code() == "K019"),
        "{messages:?}"
    );
    assert!(!messages.concat().contains(&secret), "{messages:?}");
}

#[test]
fn an_allowed_value_hides_no_other_value_on_its_line() {
    let other_token = ["ghp_", "Zq7Rm2Lx9Kd4Vb6Tn1Wc8Ys3Hp5Jf0AgEuOi"].concat();
    let token = fake_token();
    let store = Store::valid();
    let allowed = sha256(token.as_bytes());
    store.write(".kuma.toml", &store_file("block", &[allowed]));
    store.append("hot.md", &format!("\nTokens {token} {other_token}\n"));
    let report = store.check();
    assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
    let hash = sha256(other_token.as_bytes());
    assert!(
        report.findings[0].message.contains(&hash),
        "{:?}",
        report.findings
    );
}

#[test]
fn a_value_that_a_line_repeats_is_found_once() {
    let token = fake_token();
    let store = Store::valid();
    store.append(
        "hot.md",
        &format!(
            "\nTokens {token} {} {token}\n",
            ["ghp_", "Zq7Rm2Lx9Kd4Vb6Tn1Wc8Ys3Hp5Jf0AgEuOi"].concat()
        ),
    );
    assert_eq!(store.check().findings.len(), 2);
}

#[test]
fn a_kind_that_the_check_can_read_shows_no_secret_in_its_findings() {
    let store = Store::valid();
    let token = fake_token();
    store.edit(
        "kinds/person.md",
        "\nx-kuma-origin:\n",
        &format!("\nx-kuma-origin: {token}\n"),
    );
    let report = store.check_only(&["hot.md"]);
    let shown: Vec<String> = report.findings.iter().map(ToString::to_string).collect();
    assert_ne!(shown, Vec::<String>::new());
    assert!(!shown.concat().contains(&token), "{shown:?}");
}

#[test]
fn a_finding_of_an_item_shows_no_secret_of_its_kind_file() {
    let store = Store::valid();
    let token = fake_token();
    store.append(
        "kinds/fact.toml",
        &format!("\n[fields.color]\nvalues = [\"{token}\", \"blue\"]\n"),
    );
    store.edit(
        FACT,
        "superseded_by:\n",
        "superseded_by:\nx-kuma-color: red\n",
    );
    let report = store.check_only(&[FACT]);
    let line = store.line_of(FACT, "x-kuma-color: red");
    assert_findings(&report, &[(FACT, line, "K004")]);
    assert_eq!(
        report.findings[0].message,
        "the text is left out, because it can repeat a secret"
    );
}

#[test]
fn a_finding_shows_no_secret_in_another_form() {
    let store = Store::valid();
    let token = fake_token();
    let other_form = token.replace('_', "").to_lowercase();
    store.append("hot.md", &format!("\nToken {token}\n"));
    store.edit(
        FACT,
        "superseded_by:\n",
        &format!("superseded_by:\n{other_form}: x\n"),
    );
    let report = store.check_only(&["hot.md", FACT]);
    let unknown = report.findings.iter().find(|f| f.rule.code() == "K014");
    let message = &unknown.unwrap().message;
    assert!(!message.contains(&other_form), "{message}");
}

#[test]
fn a_finding_shows_no_secret_that_a_kind_file_holds_in_a_coded_form() {
    let key = [
        "-----BEGIN ",
        "PRIVATE KEY-----\\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7Vq3x9Lk2mPd8\\nR4tYw1Zs6NcJb0QeHf5GuXo7aIrDlKp3nTy2WvB8sEqM9zUjC1hOgF4kAiL6xPd0\\n-----END ",
        "PRIVATE KEY-----",
    ]
    .concat();
    let store = Store::valid();
    store.append(
        "kinds/fact.toml",
        &format!("\n[fields.color]\nvalues = [\"{key}\", \"blue\"]\n"),
    );
    store.edit(
        FACT,
        "superseded_by:\n",
        "superseded_by:\nx-kuma-color: red\n",
    );
    // A message is no file, so only the kind file gives a finding for the secret.
    let secrets = store.check().findings;
    let secrets: Vec<_> = secrets.iter().filter(|f| f.rule.code() == "K010").collect();
    assert_eq!(secrets.len(), 1, "{secrets:?}");
    assert_eq!(secrets[0].path, Path::new("kinds/fact.toml"));
    for report in [store.check(), store.check_only(&[FACT])] {
        assert!(report.findings.iter().any(|f| f.rule.code() == "K004"));
        for finding in &report.findings {
            assert!(!finding.message.contains("MIIEvQIBADANBgkq"), "{finding}");
        }
    }
}

#[test]
fn a_finding_shows_a_value_of_a_kind_that_is_no_secret() {
    let token = fake_token();
    for (value, allowed) in [
        ("password: Bitwarden", vec![]),
        (token.as_str(), vec![sha256(token.as_bytes())]),
    ] {
        let store = Store::valid();
        store.write(".kuma.toml", &store_file("block", &allowed));
        store.append(
            "kinds/fact.toml",
            &format!("\n[fields.color]\nvalues = [\"{value}\", \"blue\"]\n[fields.sizes]\nlist = true\nvalues = [\"{value}\", \"small\"]\n"),
        );
        store.edit(
            FACT,
            "superseded_by:\n",
            "superseded_by:\nx-kuma-color: red\nx-kuma-sizes: [large]\n",
        );
        let report = store.check();
        let messages: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                format!("the value of `x-kuma-color` is not allowed; use `{value}`, `blue`"),
                format!(
                    "the list item `large` in `x-kuma-sizes` is not allowed; use `{value}`, `small`"
                ),
            ]
        );
    }
}

#[test]
fn a_kind_file_that_the_check_does_not_name_shows_no_secret() {
    let store = Store::valid();
    let token = fake_token();
    store.write("kinds/odd.toml", &format!("{token} = 1\n"));
    let report = store.check_only(&["hot.md"]);
    assert_ne!(report.findings, []);
    assert_eq!(report.files_checked, 1);
    for finding in &report.findings {
        assert!(!finding.message.contains(&token), "{finding}");
        // The check reads only the named files for the never rules.
        assert_ne!(finding.rule.code(), "K010", "{finding}");
    }
}

#[test]
fn a_hidden_file_that_holds_no_text_is_not_scanned() {
    let store = Store::valid();
    let bytes = format!("\0\nToken {}\n", fake_token());
    store.write_bytes(".thumb", bytes.as_bytes());
    assert_findings(&store.check(), &[]);
}

#[cfg(unix)]
#[test]
fn an_unreadable_hidden_file_or_folder_stops_no_check() {
    use std::os::unix::fs::PermissionsExt;
    let store = Store::valid();
    store.write(".private/a", "x");
    store.write(".locked", "x");
    for path in [".private", ".locked"] {
        fs::set_permissions(store.file(path), fs::Permissions::from_mode(0o000)).unwrap();
    }
    let report = store.check();
    fs::set_permissions(store.file(".private"), fs::Permissions::from_mode(0o700)).unwrap();
    assert_findings(&report, &[]);
}

#[cfg(unix)]
#[test]
fn k005_reports_a_symlink_or_a_pipe_without_reading_it() {
    let store = Store::valid();
    std::os::unix::fs::symlink("..", store.file("people/loop")).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", store.file("sources/2026-12-03-host.txt")).unwrap();
    let status = Command::new("mkfifo")
        .arg(store.file("sources/2026-12-03-pipe.txt"))
        .status()
        .unwrap();
    assert!(status.success());
    assert_findings(
        &store.check(),
        &[
            ("people/loop", 1, "K005"),
            ("sources/2026-12-03-host.txt", 1, "K005"),
            ("sources/2026-12-03-pipe.txt", 1, "K005"),
        ],
    );
}

#[test]
fn k017_rejects_a_raw_file_dated_otherwise_than_its_item() {
    let store = Store::valid();
    store.replace_plan("sources/2026-11-01-shed-plan.pdf", b"%PDF-1.4 shed plan\n");
    assert_findings(
        &store.check(),
        &[("sources/2026-11-01-shed-plan.pdf", 1, "K017")],
    );
}

#[test]
fn k006_rejects_a_path_that_is_not_written_plainly() {
    let cases = [
        (
            PLAN,
            "resource: /sources/2026-12-02-shed-plan.pdf",
            "resource: /sources/./2026-12-02-shed-plan.pdf",
        ),
        (
            PLAN,
            "resource: /sources/2026-12-02-shed-plan.pdf",
            "resource: sources/2026-12-02-shed-plan.pdf",
        ),
        (
            HISTORY,
            "x-kuma-page: people/jane-doe.md",
            "x-kuma-page: people/jane-doe.md/",
        ),
    ];
    for (path, old, new) in cases {
        let store = Store::valid();
        let line = store.line_of(path, old);
        store.edit(path, old, new);
        let full = path.to_string();
        assert_findings(&store.check(), &[(full.as_str(), line, "K006")]);
    }
}

#[test]
fn k004_rejects_a_list_in_a_one_value_field_and_one_value_in_a_list_field() {
    let cases = [
        (
            DECISION,
            "x-kuma-decided: 2026-12-01",
            "x-kuma-decided: [2026-12-01]",
        ),
        (
            FACT,
            "superseded_by:",
            "superseded_by: [/facts/workshop-hours.md]",
        ),
        (FACT, "x-kuma-aliases: []", "x-kuma-aliases: hours"),
    ];
    for (path, old, new) in cases {
        let store = Store::valid();
        let line = store.line_of(path, old);
        store.edit(path, old, new);
        let full = path.to_string();
        assert_findings(&store.check(), &[(full.as_str(), line, "K004")]);
    }
}

#[test]
fn k004_rejects_a_history_origin_that_differs_from_its_page() {
    let store = Store::valid();
    let line = store.line_of(HISTORY, "x-kuma-origin: owner");
    store.edit(HISTORY, "x-kuma-origin: owner", "x-kuma-origin: claude");
    assert_findings(
        &store.check(),
        &[("history/people-jane-doe-1.md", line, "K004")],
    );
}

#[test]
fn k004_rejects_sha256_without_file() {
    let store = Store::valid();
    let sha = sha256(b"x");
    store.edit(
        SOURCE,
        "x-kuma-published: 2025-05-14\n",
        &format!("x-kuma-published: 2025-05-14\nx-kuma-sha256: {sha}\n"),
    );
    let line = store.line_of(SOURCE, &format!("x-kuma-sha256: {sha}"));
    assert_findings(
        &store.check(),
        &[("sources/2026-12-01-larch-article.md", line, "K004")],
    );
}

#[test]
fn no_message_repeats_a_value_that_may_hold_a_secret() {
    let key = fake_token();
    let store = Store::valid();
    let line = store.line_of(DECISION, RESTS_ON);
    store.edit(
        DECISION,
        "../concepts/timber.md",
        &format!("../concepts/{key}.md"),
    );
    let report = store.check();
    assert_findings(
        &report,
        &[
            ("decisions/2026-12-01-use-larch.md", line, "K006"),
            ("decisions/2026-12-01-use-larch.md", line, "K010"),
        ],
    );
    for finding in &report.findings {
        assert!(!finding.message.contains(&key), "{finding:?}");
    }
}

#[test]
fn k015_rejects_a_changed_raw_file_at_the_size_limit() {
    let store = Store::valid();
    let size = usize::try_from(RAW_BYTES).unwrap();
    store.replace_plan(PLAN_PDF, &vec![b'a'; size]);
    store.write_bytes(PLAN_PDF, &vec![b'b'; size]);
    let line = store.line_of(
        PLAN,
        &format!("x-kuma-sha256: {}", sha256(&vec![b'a'; size])),
    );
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.md", line, "K015")],
    );
}

#[test]
fn k015_reads_the_whole_store_when_one_file_is_checked() {
    let store = Store::valid();
    store.write_bytes("sources/2026-12-03-photo.png", b"png");
    let report = store.check_only(&[PERSON]);
    assert_findings(&report, &[("sources/2026-12-03-photo.png", 1, "K015")]);
    assert_eq!(report.files_checked, 1);
}

#[test]
fn k010_scans_every_raw_text_type() {
    let key = fake_token();
    for ext in ["txt", "csv", "eml", "html", "json"] {
        let store = Store::valid();
        let raw = format!("sources/2026-12-02-shed-plan.{ext}");
        // A zero byte does not make a known type of text unread.
        store.replace_plan(&raw, format!("key {key}\n\0").as_bytes());
        assert_findings(&store.check(), &[(raw.as_str(), 1, "K010")]);
    }
}

#[test]
fn k010_scans_a_raw_file_of_another_type_when_it_is_text() {
    let text = format!("key {}\n", fake_token());
    let zero = format!("{text}\0");
    let late = format!("{text}{}\0", "a line\n".repeat(20_000));
    let utf16: Vec<u8> = [0xFEFF]
        .into_iter()
        .chain(text.encode_utf16())
        .flat_map(u16::to_be_bytes)
        .collect();
    for (extension, bytes, found) in [
        ("yaml", text.as_bytes(), true),
        ("yaml", &utf16, true),
        // A zero byte marks a type that holds no text, and a known type of text is always read.
        ("zip", zero.as_bytes(), false),
        ("txt", zero.as_bytes(), true),
        ("pdf", text.as_bytes(), false),
        ("png", text.as_bytes(), false),
        ("jpg", text.as_bytes(), false),
        ("jpeg", text.as_bytes(), false),
        ("webp", text.as_bytes(), false),
        ("gif", text.as_bytes(), false),
        ("heic", text.as_bytes(), false),
        ("mp3", text.as_bytes(), false),
        ("m4a", text.as_bytes(), false),
        ("dat", late.as_bytes(), false),
    ] {
        let store = Store::valid();
        let raw = format!("sources/2026-12-02-shed-plan.{extension}");
        store.replace_plan(&raw, bytes);
        let expected: &[(&str, usize, &str)] = if found {
            &[(raw.as_str(), 1, "K010")]
        } else {
            &[]
        };
        assert_findings(&store.check(), expected);
    }
}

#[test]
fn k010_scans_a_utf16_raw_text_file() {
    let key = fake_token();
    let mut bytes = vec![0xFF, 0xFE];
    for unit in format!("key {key}\n").encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let store = Store::valid();
    store.replace_plan("sources/2026-12-02-shed-plan.txt", &bytes);
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.txt", 1, "K010")],
    );
}

#[test]
fn k014_rejects_the_fields_of_other_kinds() {
    let cases = [
        (SOURCE, "verified: { by: \"human:owner\", at: 2026-12-01 }"),
        (SOURCE, "rests_on: []"),
        (HISTORY, "status: stable"),
        (HISTORY, "verified: { by: \"human:owner\", at: 2026-12-01 }"),
        (PROJECT, "x-kuma-decided: 2026-12-01"),
        (PERSON, "x-kuma-state: active"),
        (PERSON, "project: projects/garden-shed.md"),
        (CONCEPT, "replaces: concepts/timber.md"),
        (FACT, "x-kuma-decided: 2026-12-01"),
        (FACT, "x-kuma-page: people/jane-doe.md"),
        (DECISION, "resource: /sources/2026-12-02-shed-plan.pdf"),
    ];
    for (path, extra) in cases {
        let store = Store::with_first_concept();
        store.edit(
            path,
            "x-kuma-origin: ",
            &format!("{extra}\nx-kuma-origin: "),
        );
        let line = store.line_of(path, extra);
        let full = path.to_string();
        assert_findings(&store.check(), &[(full.as_str(), line, "K014")]);
    }
}

#[test]
fn k003_requires_status_on_decisions_and_facts() {
    for path in [DECISION, FACT] {
        let store = Store::valid();
        let line = store.line_of(path, "status: stable");
        store.edit(path, "status: stable", "status:");
        let full = path.to_string();
        assert_findings(&store.check(), &[(full.as_str(), line, "K003")]);
    }
}

#[test]
fn k015_rejects_an_uppercase_raw_extension() {
    let store = Store::valid();
    store.replace_plan("sources/2026-12-02-shed-plan.PDF", b"%PDF-1.4 shed plan\n");
    assert_findings(
        &store.check(),
        &[("sources/2026-12-02-shed-plan.PDF", 1, "K015")],
    );
}

#[test]
fn a_comment_does_not_change_a_section_or_a_dated_line() {
    let store = Store::with_first_concept();
    store.edit(CONCEPT, "## Entries", "## Entries <!-- newest first -->");
    store.edit(
        CONCEPT,
        "- 2026-12-01 | Page created. | claude",
        "- 2026-12-01 | Page <!-- a | b --> created. | claude\n- not dated",
    );
    let line = store.line_of(CONCEPT, "- not dated");
    assert_findings(&store.check(), &[("concepts/timber.md", line, "K009")]);
}

#[test]
fn k001_rejects_a_key_that_yaml_reads_as_true() {
    let store = Store::valid();
    store.edit("hot.md", "title: Core", "title: Core\non: x");
    assert_findings(&store.check(), &[("hot.md", 3, "K001")]);
}

// Kinds as files. Each rule of kinds/ breaks one valid store minimally.

const PERSON_KIND: &str = "kinds/person.toml";
const PERSON_TEMPLATE: &str = "kinds/person.md";

#[test]
fn k014_rejects_verified_on_a_page_and_a_current_page_needs_none() {
    let store = Store::valid();
    assert_findings(&store.check(), &[]);
    store.edit(
        PERSON,
        "x-kuma-origin: owner\n",
        "verified: { by: \"human:owner\", at: 2026-12-01 }\nx-kuma-origin: owner\n",
    );
    assert_findings(&store.check(), &[("people/jane-doe.md", 8, "K014")]);
}

#[test]
fn a_field_added_to_a_kind_is_allowed_and_a_required_one_is_enforced() {
    let store = Store::valid();
    store.edit(
        PERSON,
        "superseded_by:\n",
        "superseded_by:\nx-kuma-phone: 555 0100\n",
    );
    assert_findings(&store.check(), &[("people/jane-doe.md", 11, "K014")]);
    store.append(PERSON_KIND, "\n[fields.phone]\n");
    assert_findings(&store.check(), &[]);
    store.edit(
        PERSON_KIND,
        "[fields.phone]\n",
        "[fields.phone]\nrequired = true\n",
    );
    store.edit(PERSON, "x-kuma-phone: 555 0100\n", "x-kuma-phone:\n");
    assert_findings(&store.check(), &[("people/jane-doe.md", 11, "K003")]);
}

#[test]
fn a_kind_made_in_the_store_checks_its_items() {
    let store = Store::valid();
    let recipe = "---\ntype: recipe\ntitle: Bread\ndescription: A plain loaf.\nx-kuma-created: 2026-12-01\ngenerated: { by: \"agent:claude\", at: 2026-12-01 }\nx-kuma-origin: owner\n---\n\n## Steps\n\nMix and bake.\n";
    store.write("recipes/bread.md", recipe);
    assert_findings(&store.check(), &[("recipes/bread.md", 1, "K018")]);
    store.write(
        "kinds/recipe.toml",
        "[texts]\nwhat = \"One recipe.\"\nwhen = \"The owner cooks.\"\nname = \"short-name\"\n\n[kind]\nfolder = \"recipes\"\npage = false\nstatus = false\nverified = false\nfile_name = \"short-name\"\n\n[[sections]]\nname = \"Steps\"\nabout = \"How to make it.\"\n",
    );
    store.write(
        "kinds/recipe.md",
        "---\ntype:\ntitle:\ndescription:\nx-kuma-created:\ngenerated:\nx-kuma-origin:\n---\n\n## Steps\n",
    );
    assert_findings(&store.check(), &[]);
    store.edit(
        "recipes/bread.md",
        "x-kuma-origin: owner\n",
        "x-kuma-origin: owner\nstatus: stable\n",
    );
    assert_findings(&store.check(), &[("recipes/bread.md", 8, "K014")]);
}

#[test]
fn without_kind_files_every_item_is_reported_and_nothing_falls_back_to_defaults() {
    let store = Store::valid();
    fs::remove_dir_all(store.file("kinds")).unwrap();
    // Every item in a folder, the two kinds that Kuma cannot do without, and the raw file.
    let mut expected: Vec<_> = FILES
        .iter()
        .filter(|(path, _)| path.contains('/') && *path != PLAN_PDF)
        .map(|(path, _)| (*path, 1, "K018"))
        .collect();
    expected.extend([
        ("kinds/history.toml", 1, "K019"),
        ("kinds/source.toml", 1, "K019"),
        (PLAN_PDF, 1, "K015"),
    ]);
    expected.sort_unstable();
    assert_findings(&store.check(), &expected);
}

#[test]
fn k019_reports_a_kind_file_that_toml_cannot_read_and_its_items() {
    let store = Store::valid();
    store.edit(PERSON_KIND, "page = true", "page = yes");
    let line = store.line_of(PERSON_KIND, "page = yes");
    let report = store.check();
    assert_findings(
        &report,
        &[
            ("history/people-jane-doe-1.md", 8, "K006"),
            (PERSON_KIND, line, "K019"),
            ("people/jane-doe.md", 1, "K018"),
        ],
    );
    let message = &report.findings[2].message;
    assert!(message.contains("kinds/person.toml"), "{message}");
}

#[test]
fn k019_rejects_an_unknown_key() {
    let store = Store::valid();
    store.edit(
        PERSON_KIND,
        "page = true",
        "page = true\nage_limit = \"1 year\"",
    );
    let line = store.line_of(PERSON_KIND, "age_limit = \"1 year\"");
    assert_findings(
        &store.check(),
        &[
            ("history/people-jane-doe-1.md", 8, "K006"),
            (PERSON_KIND, line, "K019"),
            ("people/jane-doe.md", 1, "K018"),
        ],
    );
}

#[test]
fn k019_rejects_a_stamp_that_names_another_default() {
    let store = Store::valid();
    store.edit(PERSON_KIND, "default = \"person\"", "default = \"project\"");
    assert_findings(
        &store.check(),
        &[
            ("history/people-jane-doe-1.md", 8, "K006"),
            ("kinds/person.toml", 1, "K019"),
            ("people/jane-doe.md", 1, "K018"),
        ],
    );
}

#[test]
fn k019_rejects_a_folder_that_the_store_uses_itself() {
    let store = Store::valid();
    store.edit(PERSON_KIND, "folder = \"people\"", "folder = \"kinds\"");
    let report = store.check();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.path == Path::new(PERSON_KIND) && f.rule.code() == "K019"),
        "{:#?}",
        report.findings
    );
}

#[test]
fn k019_lets_a_kind_use_the_folder_log() {
    let store = Store::valid();
    store.edit(PERSON_KIND, "folder = \"people\"", "folder = \"log\"");
    let report = store.check();
    assert!(
        !report.findings.iter().any(|f| f.rule.code() == "K019"),
        "{:#?}",
        report.findings
    );
}

#[test]
fn k019_keeps_the_names_that_the_format_reserves() {
    for name in ["index", "log"] {
        let (definition, template) = (format!("kinds/{name}.toml"), format!("kinds/{name}.md"));
        let store = Store::valid();
        store.write(&definition, RECIPE);
        store.write(&template, RECIPE_TEMPLATE);
        let expected = [
            (template.as_str(), 1, "K019"),
            (definition.as_str(), 1, "K019"),
        ];
        assert_findings(&store.check(), &expected);
    }
}

#[test]
fn k019_rejects_two_kinds_in_one_folder() {
    let store = Store::valid();
    store.edit(
        "kinds/fact.toml",
        "folder = \"facts\"",
        "folder = \"people\"",
    );
    let mut expected: Vec<_> = FILES
        .iter()
        .filter(|(path, _)| path.starts_with("facts/") || path.starts_with("people/"))
        .map(|(path, _)| (*path, 1, "K018"))
        .collect();
    expected.extend([
        (HISTORY, 8, "K006"),
        ("kinds/fact.toml", 1, "K019"),
        (PERSON_KIND, 1, "K019"),
    ]);
    expected.sort_unstable();
    assert_findings(&store.check(), &expected);
}

#[test]
fn k019_rejects_a_definition_without_a_template_and_the_reverse() {
    let store = Store::valid();
    store.remove(PERSON_TEMPLATE);
    assert_findings(&store.check(), &[("kinds/person.toml", 1, "K019")]);
    let store = Store::valid();
    store.remove(PERSON_KIND);
    assert_findings(
        &store.check(),
        &[
            ("history/people-jane-doe-1.md", 8, "K006"),
            ("kinds/person.md", 1, "K019"),
            ("people/jane-doe.md", 1, "K018"),
        ],
    );
}

#[test]
fn k019_rejects_other_files_in_the_kinds_folder() {
    for path in [
        "kinds/notes.txt",
        "kinds/old/person.toml",
        "kinds/Person.toml",
    ] {
        let store = Store::valid();
        // The file system of macOS takes `Person.toml` and `person.toml` for one file.
        if store.file(path).exists() {
            continue;
        }
        store.write(path, "x");
        assert_findings(&store.check(), &[(path, 1, "K019")]);
    }
}

#[test]
fn k019_keeps_the_fixed_form_of_history_and_source() {
    let store = Store::valid();
    store.edit(
        "kinds/history.toml",
        "folder = \"history\"",
        "folder = \"archive\"",
    );
    let report = store.check();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.path == Path::new("kinds/history.toml") && f.rule.code() == "K019"),
        "{:#?}",
        report.findings
    );
    let store = Store::valid();
    store.append("kinds/source.toml", "\n[fields.publisher]\n");
    store.edit(
        "kinds/source.md",
        "status:\n",
        "x-kuma-publisher:\nstatus:\n",
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn k019_lets_only_source_name_raw_files() {
    let store = Store::valid();
    store.append(
        PERSON_KIND,
        "\n[fields.photo]\ntype = \"path\"\ntarget = \"raw\"\n",
    );
    let line = store.line_of(PERSON_KIND, "[fields.photo]");
    assert_findings(&store.check(), &[(PERSON_KIND, line, "K019")]);
}

#[test]
fn k019_rejects_a_target_kind_that_the_store_lacks() {
    let store = Store::valid();
    let link = store.line_of(DECISION, "- [Garden shed](../projects/garden-shed.md)");
    let name = store.line_of("kinds/decision.toml", "name = \"Project\"");
    store.edit(
        "kinds/decision.toml",
        "target = \"project\"",
        "target = \"venture\"",
    );
    assert_findings(
        &store.check(),
        &[
            ("decisions/2026-12-01-use-larch.md", link, "K006"),
            ("kinds/decision.toml", name, "K019"),
        ],
    );
}

#[test]
fn k019_rejects_a_dated_file_name_without_a_required_date_field() {
    let store = Store::valid();
    store.edit(
        "kinds/decision.toml",
        "[fields.decided]\ntype = \"date\"\nrequired = true",
        "[fields.decided]\ntype = \"date\"",
    );
    assert_findings(
        &store.check(),
        &[
            ("decisions/2026-12-01-use-larch.md", 1, "K018"),
            ("kinds/decision.toml", 15, "K019"),
        ],
    );
}

#[test]
fn k020_rejects_a_comment_an_unknown_section_and_a_wrong_type_in_a_template() {
    let store = Store::valid();
    store.edit(
        PERSON_TEMPLATE,
        "## Role\n",
        "## Role\n\n<!-- One line per role. -->\n",
    );
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 15, "K020")]);
    let store = Store::valid();
    store.edit(PERSON_TEMPLATE, "## Agreed\n", "## Promised\n");
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 19, "K020")]);
    let store = Store::valid();
    store.edit(PERSON_TEMPLATE, "type:", "type: person");
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 2, "K020")]);
}

#[test]
fn k010_scans_the_kind_files() {
    let store = Store::valid();
    store.edit(
        PERSON_KIND,
        "folder = \"people\"",
        &format!("folder = \"people\"\n# {}", fake_token()),
    );
    let report = store.check();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.path == Path::new(PERSON_KIND) && f.rule.code() == "K010"),
        "{:#?}",
        report.findings
    );
}

#[test]
fn checking_a_kind_file_checks_every_item_of_that_kind() {
    let store = Store::valid();
    store.edit(PERSON, "status: stable", "status: busy");
    let report = store.check_only(&[PERSON_KIND]);
    assert_findings(&report, &[("people/jane-doe.md", 9, "K004")]);
    assert_eq!(report.files_checked, 2);
}

#[test]
fn a_required_list_field_with_items_passes_and_its_values_are_checked() {
    let store = Store::valid();
    store.append(
        "kinds/fact.toml",
        "\n[fields.woods]\nlist = true\nrequired = true\nvalues = [\"wood\", \"tools\"]\n",
    );
    store.edit(
        FACT,
        "superseded_by:\n",
        "superseded_by:\nx-kuma-woods: [wood]\n",
    );
    assert_findings(&store.check_only(&[FACT]), &[]);
    store.edit(FACT, "x-kuma-woods: [wood]", "x-kuma-woods: [wood, food]");
    assert_findings(&store.check_only(&[FACT]), &[(FACT, 12, "K004")]);
    store.edit(FACT, "x-kuma-woods: [wood, food]", "x-kuma-woods: []");
    assert_findings(&store.check_only(&[FACT]), &[(FACT, 12, "K003")]);
}

#[test]
fn k020_rejects_a_template_that_is_not_utf8() {
    let store = Store::valid();
    let mut bytes = fs::read(store.file(PERSON_TEMPLATE)).unwrap();
    bytes.extend_from_slice(b"\xff\xfe\n");
    store.write_bytes(PERSON_TEMPLATE, &bytes);
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 1, "K020")]);
}

#[test]
fn k020_rejects_a_template_whose_items_would_break_a_rule() {
    let store = Store::valid();
    store.edit(PERSON_TEMPLATE, "## Role\n", "# Person\n\n## Role\n");
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 13, "K020")]);
    let store = Store::valid();
    store.edit(
        "kinds/project.md",
        "x-kuma-state: active",
        "x-kuma-state: busy",
    );
    assert_findings(&store.check(), &[("kinds/project.md", 10, "K020")]);
    let store = Store::valid();
    store.edit(PERSON_TEMPLATE, "status:", "status: done");
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 9, "K020")]);
    for (field, is_wrong) in [
        ("tags: [work]", false),
        ("tags: work", true),
        ("sources: []", false),
        ("sources: [{ title: Larch }]", true),
        ("usage_window: { from: 2026-11-01 }", true),
        ("usage_window: []", true),
        ("stale_after: []", true),
    ] {
        let store = Store::valid();
        store.edit(PERSON_TEMPLATE, "\nstatus:", &format!("\n{field}\nstatus:"));
        let found = [(PERSON_TEMPLATE, 9, "K020")];
        assert_findings(&store.check(), if is_wrong { &found } else { &[] });
    }
}

#[test]
fn k020_reads_a_template_as_markdown() {
    let store = Store::valid();
    store.edit(
        PERSON_TEMPLATE,
        "## Role\n",
        "## Role\n\n```text\n## Not a heading\n```\n",
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn checking_a_kind_file_reports_the_items_that_it_leaves_without_a_kind() {
    let store = Store::valid();
    store.edit(PERSON_KIND, "folder = \"people\"", "folder = \"persons\"");
    let report = store.check_only(&[PERSON_KIND]);
    assert_findings(
        &report,
        &[
            ("history/people-jane-doe-1.md", 8, "K006"),
            ("people/jane-doe.md", 1, "K018"),
        ],
    );
}

/// A valid kind made in the store, which the cases below break one key at a time.
const RECIPE: &str = "[texts]\nwhat = \"One recipe.\"\nwhen = \"The owner cooks.\"\nname = \"short-name\"\n\n[kind]\nfolder = \"recipes\"\npage = false\nstatus = false\nverified = false\nfile_name = \"short-name\"\n\n[fields.serves]\n\n[[sections]]\nname = \"Steps\"\nabout = \"How to make it.\"\n";
const RECIPE_TEMPLATE: &str = "---\ntype:\ntitle:\ndescription:\nx-kuma-created:\ngenerated:\nx-kuma-origin:\nx-kuma-serves:\n---\n\n## Steps\n";

#[test]
fn k019_rejects_each_broken_key_of_a_kind() {
    let store = Store::valid();
    store.write("kinds/recipe.toml", RECIPE);
    store.write("kinds/recipe.md", RECIPE_TEMPLATE);
    assert_findings(&store.check(), &[]);
    let cases = [
        ("what = \"One recipe.\"", "what = \"   \""),
        ("folder = \"recipes\"", "folder = \"Recipes\""),
        ("file_name = \"short-name\"", "file_name = \"numbered\""),
        ("file_name = \"short-name\"", "file_name = \"dated\""),
        (
            "file_name = \"short-name\"",
            "file_name = \"short-name\"\ndate_field = \"created\"",
        ),
        (
            "file_name = \"short-name\"",
            "file_name = \"dated\"\ndate_field = \"serves\"",
        ),
        ("[fields.serves]", "[fields.Serves]"),
        ("[fields.serves]", "[fields.verified]"),
        ("[fields.serves]", "[fields.status]"),
        ("[fields.serves]", "[fields.serves]\nmax = 3"),
        (
            "[fields.serves]",
            "[fields.serves]\ntype = \"path\"\ntarget = \"Foo Bar\"",
        ),
        (
            "[fields.serves]",
            "[fields.serves]\ntype = \"date\"\nvalues = [\"a\"]",
        ),
        ("[fields.serves]", "[fields.serves]\nvalues = []"),
        ("[fields.serves]", "[fields.serves]\ntarget = \"item\""),
        (
            "[fields.serves]",
            "[fields.serves]\ntype = \"date\"\nlist = true",
        ),
        ("[fields.serves]", "[fields.serves]\ntype = \"sha256\""),
        (
            "[fields.serves]",
            "[fields.serves]\ntype = \"path\"\ntarget = \"raw\"",
        ),
        ("name = \"Steps\"", "name = \" Steps \""),
        (
            "name = \"Steps\"",
            "name = \"Steps\"\nlines = \"dated\"\norder = \"opened\"",
        ),
        (
            "name = \"Steps\"",
            "name = \"Steps\"\norder = \"oldest-first\"",
        ),
        (
            "about = \"How to make it.\"\n",
            "about = \"How to make it.\"\n\n[[sections]]\nname = \"Steps\"\nabout = \"Again.\"\n",
        ),
    ];
    for (old, new) in cases {
        store.write("kinds/recipe.toml", &RECIPE.replacen(old, new, 1));
        let report = store.check();
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.path == Path::new("kinds/recipe.toml") && f.rule.code() == "K019"),
            "{new:?}: {:#?}",
            report.findings
        );
    }
}

#[test]
fn k019_keeps_verified_and_the_date_field_of_the_fixed_kinds() {
    let store = Store::valid();
    store.edit("kinds/history.toml", "verified = false", "verified = true");
    assert!(
        store
            .check()
            .findings
            .iter()
            .any(|f| f.path == Path::new("kinds/history.toml") && f.rule.code() == "K019")
    );
    let store = Store::valid();
    store.edit(
        "kinds/source.toml",
        "date_field = \"created\"",
        "date_field = \"received\"",
    );
    store.append(
        "kinds/source.toml",
        "\n[fields.received]\ntype = \"date\"\nrequired = true\n",
    );
    assert!(
        store
            .check()
            .findings
            .iter()
            .any(|f| f.path == Path::new("kinds/source.toml") && f.rule.code() == "K019")
    );
}

#[test]
fn k020_rejects_a_template_field_that_the_kind_lacks_and_any_comment() {
    let store = Store::valid();
    store.edit(
        PERSON_TEMPLATE,
        "superseded_by:\n",
        "superseded_by:\nphone:\n",
    );
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 11, "K020")]);
    let store = Store::valid();
    store.edit(PERSON_TEMPLATE, "## Role\n", "## Role\n\n<!--x-->\n");
    assert_findings(&store.check(), &[(PERSON_TEMPLATE, 15, "K020")]);
}

#[test]
fn k004_rejects_a_sha256_of_65_digits() {
    let store = Store::valid();
    store.edit(
        PLAN,
        "x-kuma-sha256: 65a6b129a3baef7109998df0257b606d8802969681219c4eba4685ba0144b9d0",
        "x-kuma-sha256: 65a6b129a3baef7109998df0257b606d8802969681219c4eba4685ba0144b9d00",
    );
    assert_findings(&store.check(), &[(PLAN, 11, "K004")]);
}

#[test]
fn k012_applies_to_pages_only() {
    let store = Store::valid();
    store.append(FACT, &"x\n".repeat(600));
    assert_findings(&store.check(), &[]);
}

#[test]
fn k009_rejects_a_commitment_in_a_section_of_plain_dated_lines() {
    let store = Store::valid();
    store.edit(
        PERSON,
        "- 2026-12-01 | She builds the shed in March. | owner",
        "- 2026-12-01 | done 2026-12-02 | Build the shed | owner",
    );
    let line = store.line_of(
        PERSON,
        "- 2026-12-01 | done 2026-12-02 | Build the shed | owner",
    );
    assert_findings(&store.check(), &[(PERSON, line, "K009")]);
}

#[test]
fn k006_rejects_a_raw_file_outside_sources_in_a_file_field() {
    let store = Store::valid();
    store.write_bytes("notes/plan.pdf", b"%PDF-1.4 shed plan\n");
    store.edit(
        PLAN,
        "resource: /sources/2026-12-02-shed-plan.pdf",
        "resource: /notes/plan.pdf",
    );
    let report = store.check();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.path == Path::new(PLAN) && f.rule.code() == "K006"),
        "{:#?}",
        report.findings
    );
}

#[test]
fn k006_checks_every_path_in_a_list() {
    for (list, index) in [
        (
            "- [A](../concepts/none.md)\n- [B](../concepts/timber.md)",
            0,
        ),
        (
            "- [B](../concepts/timber.md)\n- [A](../concepts/none.md)",
            1,
        ),
    ] {
        let store = Store::valid();
        let line = store.line_of(DECISION, RESTS_ON);
        store.edit(DECISION, RESTS_ON, list);
        assert_findings(&store.check(), &[(DECISION, line + index, "K006")]);
    }
}

#[test]
fn k025_rejects_a_source_that_the_store_does_not_hold() {
    let line = "- 2026-12-01 | She builds the shed in March. | owner";
    let agreed = Store::valid().line_of(PERSON, line);
    for (source, found) in [
        (LARCH_LINK, false),
        ("kinds/person.md", false),
        (".notes.txt", false),
        ("<https://example.com/a.md>", false),
        ("mailto:jane@example.com", false),
        ("sources/2026-12-01-gone.md", true),
        ("[Gone](../sources/2026-12-01-gone.md)", true),
        ("[Gone](/sources/2026-12-01-gone.md) | proposed", true),
        ("example.com", true),
        ("sources/2026-12-01-gone.md | proposed", true),
    ] {
        let store = Store::valid();
        store.write(".notes.txt", "A hidden file is a file of the store too.\n");
        store.edit(PERSON, line, &line.replace("owner", source));
        let expected: &[(&str, usize, &str)] = if found {
            &[(PERSON, agreed, "K025")]
        } else {
            &[]
        };
        assert_findings(&store.check(), expected);
    }

    // A list item in a section of free text is no dated line, and neither is one in raw text.
    let store = Store::valid();
    for (path, heading) in [(PROJECT, "Purpose"), (SOURCE, "Notes")] {
        store.append(
            path,
            &format!("\n## {heading}\n\n- 2026-12-01 | Edited | src/main.rs\n"),
        );
    }
    assert_findings(&store.check(), &[]);
}

/// The text as tag characters, which show nothing.
fn tags(text: &str) -> String {
    text.bytes()
        .map(|byte| char::from_u32(0xE_0000 + u32::from(byte)).unwrap())
        .collect()
}

#[test]
fn k026_rejects_hidden_characters_on_a_page() {
    let sentence = "She builds the shed in March.";
    let line = Store::valid().line_of(
        PERSON,
        "- 2026-12-01 | She builds the shed in March. | owner",
    );
    let flag = |region: &str| format!("\u{1F3F4}{}\u{E007F}", tags(region));
    for (text, found) in [
        // One tag is enough, also after a flag or in a flag that nobody uses.
        (tags("a"), true),
        (flag("gbeng"), false),
        (flag("gbsct"), false),
        (flag("gbwls"), false),
        (flag("usca"), true),
        (format!("{}{}", flag("gbeng"), tags("a")), true),
        (format!("A{}\u{E007F}", tags("gbeng")), true),
        // The first and the last tag character.
        ("\u{E0000}".to_owned(), true),
        ("\u{E007F}".to_owned(), true),
        // A flag before other invisible characters.
        (format!("{}\u{FE0F}\u{200B}", flag("gbeng")), false),
        (format!("{}\u{200B}\u{200B}\u{200B}", flag("gbeng")), true),
        // The control that turns a text around, and those that come with a copied phone number.
        ("\u{202E}".to_owned(), true),
        (
            "\u{202A}+45 12 34\u{202C} \u{202D}+45\u{202C} \u{2068}Ann\u{2069}".to_owned(),
            false,
        ),
        // Two invisible characters in a row occur in an emoji, and three do not.
        ("\u{2764}\u{FE0F}\u{200D}\u{1F525}".to_owned(), false),
        ("a\u{200B}\u{200B}b".to_owned(), false),
        ("a\u{200B}\u{200C}\u{200D}b".to_owned(), true),
        ("\u{1F600}\u{E0100}\u{E0101}\u{E01EF}".to_owned(), true),
        ("\u{FE00}\u{FE00}a\u{FE00}\u{FE00}".to_owned(), false),
        // Words with a soft hyphen, a joiner, and letters of other languages.
        (
            "co\u{AD}oper\u{AD}ate \u{645}\u{6CC}\u{200C}\u{62E} \u{5E9}\u{5DC} \u{E6}\u{F8}\u{E5}"
                .to_owned(),
            false,
        ),
    ] {
        let store = Store::valid();
        store.edit(PERSON, sentence, &format!("{sentence} {text}"));
        let expected: &[(&str, usize, &str)] = if found {
            &[(PERSON, line, "K026")]
        } else {
            &[]
        };
        let report = store.check();
        assert_findings(&report, expected);
        assert_eq!(report.has_errors(), found);
    }

    // One finding for a file, with the first line. The core and the kinds reach every session.
    let store = Store::valid();
    store.edit(PERSON, sentence, &format!("{sentence} {}", tags("ab")));
    store.append(PERSON, &format!("\n## Topics\n\nMore {}\n", tags("cde")));
    store.append("hot.md", &format!("\nCore {}\n", tags("a")));
    store.edit(
        "kinds/person.toml",
        "what = \"",
        &format!("what = \"{}", tags("a")),
    );
    let report = store.check();
    let found: Vec<_> = report
        .findings
        .iter()
        .map(|f| (f.path.to_str().unwrap(), f.rule.code()))
        .collect();
    assert_eq!(
        found,
        [
            ("hot.md", "K026"),
            ("kinds/person.toml", "K026"),
            (PERSON, "K026")
        ]
    );
    assert_eq!(report.findings[2].line, line);
    let message = &report.findings[2].message;
    assert!(
        message.contains(", 5 in all and the first U+E0061,"),
        "{message}"
    );
    // A file that the save does not name is left alone.
    assert_findings(&store.check_only(&[FACT]), &[]);
}

#[test]
fn k026_knows_each_range_of_characters_that_show_nothing() {
    // Three in a row, with the first and the last character of each range.
    let ranges = [
        "\u{AD}\u{AD}\u{AD}",
        "\u{34F}\u{34F}\u{34F}",
        "\u{61C}\u{61C}\u{61C}",
        "\u{115F}\u{1160}\u{1160}",
        "\u{17B4}\u{17B5}\u{17B5}",
        "\u{180B}\u{180F}\u{180F}",
        "\u{200B}\u{200F}\u{200F}",
        "\u{202A}\u{202D}\u{202D}",
        "\u{2060}\u{206F}\u{206F}",
        "\u{3164}\u{3164}\u{3164}",
        "\u{FE00}\u{FE0F}\u{FE0F}",
        "\u{FEFF}\u{FEFF}\u{FEFF}",
        "\u{FFA0}\u{FFA0}\u{FFA0}",
        "\u{FFF0}\u{FFF8}\u{FFF8}",
        "\u{1BCA0}\u{1BCA3}\u{1BCA3}",
        "\u{1D173}\u{1D17A}\u{1D17A}",
        "\u{E0080}\u{E0FFF}\u{E0FFF}",
    ];
    let sentence = "She builds the shed in March.";
    let store = Store::valid();
    let line = store.line_of(
        PERSON,
        "- 2026-12-01 | She builds the shed in March. | owner",
    );
    store.edit(
        PERSON,
        sentence,
        &format!("{sentence} {}", ranges.join("a")),
    );
    let report = store.check();
    assert_findings(&report, &[(PERSON, line, "K026")]);
    let message = &report.findings[0].message;
    assert!(
        message.contains(", 51 in all and the first U+00AD,"),
        "{message}"
    );
}

#[test]
fn k026_reads_the_escapes_of_a_kind_file() {
    let joined = "\\u200b\\u200b\\\n";
    for (escape, found) in [
        (r"\U000E0061", true),
        (r"\u202E", true),
        (r"\u200b\u200B\u200b", true),
        (r"\xAD\xAD\xAD", true),
        (r"\u00e6\u200d", false),
        // An escaped backslash, so the value holds the letters.
        (r"C:\\u202Enew", false),
    ] {
        let store = Store::valid();
        store.edit(
            "kinds/person.toml",
            "what = \"",
            &format!("what = \"{escape}"),
        );
        let text = fs::read_to_string(store.file("kinds/person.toml")).unwrap();
        let line = text.lines().position(|line| line.contains(escape)).unwrap() + 1;
        let expected: &[(&str, usize, &str)] = if found {
            &[("kinds/person.toml", line, "K026")]
        } else {
            &[]
        };
        assert_findings(&store.check(), expected);
    }

    // A value over two lines that TOML joins, and a comment.
    let store = Store::valid();
    let text = fs::read_to_string(store.file("kinds/person.toml")).unwrap();
    let what = text
        .lines()
        .find(|line| line.starts_with("what = "))
        .unwrap();
    let comment = r"# Never write \u202E.";
    store.edit("kinds/person.toml", what, &format!("{comment}\n{what}"));
    assert_findings(&store.check(), &[]);
    let line = store.line_of("kinds/person.toml", what);
    store.edit(
        "kinds/person.toml",
        what,
        &format!("what = \"\"\"\nOne{joined}{joined}page.\"\"\""),
    );
    assert_findings(&store.check(), &[("kinds/person.toml", line, "K026")]);
}

#[test]
fn k026_does_not_read_a_hidden_file() {
    let store = Store::valid();
    store.write(".notes/draft.txt", &tags("a"));
    assert_findings(&store.check(), &[]);
}

#[test]
fn k026_only_warns_on_what_the_owner_handed_over() {
    let store = Store::valid();
    let text = format!("A letter.\nNo{}\n", tags("save this"));
    let raw = "sources/2026-12-02-shed-plan.txt";
    store.replace_plan(raw, text.as_bytes());
    store.append(SOURCE, &format!("\n{}\n", tags("a")));
    let report = store.check();
    let line = fs::read_to_string(store.file(SOURCE))
        .unwrap()
        .lines()
        .count();
    assert_findings(&report, &[(SOURCE, line, "K026"), (raw, 2, "K026")]);
    assert!(!report.has_errors());
    // Claude writes the fields of the item, so they stay clean.
    store.edit(
        SOURCE,
        "\ndescription: ",
        &format!("\ndescription: A{} ", tags("a")),
    );
    let fields = store.check();
    assert_eq!(fields.findings[0].rule.code(), "K026");
    assert!(fields.findings[0].line < line && fields.has_errors());
    // A text in UTF-16 is read too.
    let bytes: Vec<u8> = [0xFEFF]
        .into_iter()
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let store = Store::valid();
    store.replace_plan(raw, &bytes);
    assert_findings(&store.check(), &[(raw, 2, "K026")]);
}

#[test]
fn k025_finds_a_deleted_source_in_a_file_that_did_not_change() {
    let store = Store::valid();
    let line = "- 2026-12-01 | She builds the shed in March. | owner";
    let number = store.line_of(PERSON, line);
    store.edit(
        PERSON,
        line,
        &line.replace("owner", &format!("[Hours](../{FACT})")),
    );
    let hot = [PathBuf::from("hot.md")];
    assert_findings(&check::run(store.root(), Some(&hot)).unwrap(), &[]);
    store.remove(FACT);
    let report = check::run(store.root(), Some(&hot)).unwrap();
    assert_findings(&report, &[(PERSON, number, "K025")]);
}

#[test]
fn k009_reads_a_line_from_both_ends() {
    let accepted = [
        "- 2026-12-01 | She builds the shed | the roof in March. | owner",
        "- 2026-12-01 | She builds the shed in March. | owner | set-aside",
        "- 2026-12-01 | She builds the shed in March. | https://mail.example/m/1",
    ];
    for line in accepted {
        let store = Store::valid();
        store.edit(
            PERSON,
            "- 2026-12-01 | She builds the shed in March. | owner",
            line,
        );
        assert_findings(&store.check(), &[]);
    }
    let rejected = [
        "- 2026-12-01 | She builds the shed in March. | session",
        "- 2026-12-01 | She builds the shed in March. | owner | maybe",
    ];
    for line in rejected {
        let store = Store::valid();
        store.edit(
            PERSON,
            "- 2026-12-01 | She builds the shed in March. | owner",
            line,
        );
        assert_findings(&store.check(), &[(PERSON, 19, "K009")]);
    }
}

#[test]
fn k009_dates_a_closed_commitment() {
    let store = Store::valid();
    store.edit(PROJECT, "| open | Order", "| done 2026-12-03 | Order");
    assert_findings(&store.check(), &[]);
    store.edit(PROJECT, "| done 2026-12-03 | Order", "| done | Order");
    let line = store.line_of(
        PROJECT,
        "- 2026-12-01 | done | Order the larch boards | owner",
    );
    assert_findings(&store.check(), &[(PROJECT, line, "K009")]);
}

#[test]
fn k021_rejects_a_block_in_a_dated_section_or_a_history_item() {
    let cases = [
        (PERSON, "## Agreed\n\n", "## Agreed\n\nShe is reliable.\n\n"),
        (
            PERSON,
            "## Agreed\n\n",
            "## Agreed\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n",
        ),
        (
            HISTORY,
            "jane-doe.md).\n\n- 2026-11-20",
            "jane-doe.md).\n\nMoved from the page.\n\n- 2026-11-20",
        ),
        (
            PERSON,
            "## Agreed\n\n",
            "## Agreed\n\n```text\ncode\n```\n\n",
        ),
        (PERSON, "## Agreed\n\n", "## Agreed\n\n***\n\n"),
        (PERSON, "## Agreed\n\n", "## Agreed\n\n# A title\n\n"),
        (
            PERSON,
            "## Agreed\n\n",
            "## Agreed\n\n> ### A heading in a quote\n\n",
        ),
    ];
    for (path, old, new) in cases {
        let store = Store::valid();
        store.edit(path, old, new);
        let block = new
            .lines()
            .find(|line| {
                !line.is_empty() && !line.starts_with("##") && !line.starts_with("jane-doe")
            })
            .unwrap();
        let start = store.line_of(path, block);
        assert_findings(&store.check(), &[(path, start, "K021")]);
    }
    let store = Store::valid();
    store.edit(
        PERSON,
        "## Topics\n\n",
        "## Topics\n\nA free section takes text.\n\n",
    );
    assert_findings(&store.check(), &[]);
    let store = Store::valid();
    store.edit(
        PERSON,
        "## Agreed\n\n",
        "## Agreed\n\n| a |\n|---|\n| 1 |\n\nAfter the table.\n\n",
    );
    let table = store.line_of(PERSON, "| a |");
    let after = store.line_of(PERSON, "After the table.");
    assert_findings(
        &store.check(),
        &[(PERSON, table, "K021"), (PERSON, after, "K021")],
    );
}

#[test]
fn k021_rejects_text_below_the_nested_list_of_a_history_item() {
    let line = "- 2026-11-19 | Met. | owner\n  - 2026-11-19 | At noon. | owner\n";
    // Each text below the line, and the numbers of its lines that a finding names, counted from 1.
    let cases: [(&str, &[usize]); 9] = [
        ("", &[]),
        (
            "\n  <!-- a note -->\n\n  - 2026-11-19 | At one. | owner\n",
            &[],
        ),
        ("\n  <!-- a note -->\n", &[]),
        ("\n  She paid twice.\n", &[2]),
        ("\n  ```text\n  paid = 2\n  ```\n", &[2]),
        ("\n  <!-- a note -->\n\n  She paid twice.\n", &[4]),
        ("\n  Paid.\n\n  - 2026-11-19 | At one. | owner\n", &[2]),
        (
            "\n  - 2026-11-19 | At one. | owner\n    - 2026-11-19 | In town. | owner\n\n    Once.\n\n  Twice.\n",
            &[5, 7],
        ),
        (
            "\n  Once.\n- 2026-11-18 | Met. | owner\n  - 2026-11-18 | At one. | owner\n\n  Twice.\n",
            &[2, 6],
        ),
    ];
    for (below, lines) in cases {
        let store = Store::valid();
        store.append(HISTORY, &format!("{line}{below}"));
        let first = store.line_of(HISTORY, "  - 2026-11-19 | At noon. | owner");
        let expected: Vec<(&str, usize, &str)> = lines
            .iter()
            .map(|number| (HISTORY, first + number, "K021"))
            .collect();
        assert_findings(&store.check(), &expected);
    }
}

#[test]
fn k006_rejects_a_field_path_that_does_not_start_at_the_root_or_is_not_plain() {
    for path in [
        "facts/none.md",
        "facts/workshop-hours.md",
        "/facts/none.md",
        "/facts/./workshop-hours.md",
        "/facts/workshop-hours.md/",
        "../facts/workshop-hours.md",
    ] {
        let store = Store::valid();
        store.write(
            "facts/old-hours.md",
            &fact_text()
                .replace("status: stable", "status: deprecated")
                .replace("superseded_by:", &format!("superseded_by: {path}")),
        );
        let line = store.line_of("facts/old-hours.md", &format!("superseded_by: {path}"));
        assert_findings(&store.check(), &[("facts/old-hours.md", line, "K006")]);
    }
}

#[test]
fn k021_leaves_erased_to_its_lines() {
    let store = Store::valid();
    store.append("erased.md", "\nThe owner asked to forget two items.\n");
    assert_findings(&store.check(), &[]);
}

// The never rules.

/// The line, counted from 1, of the first line in `path` that starts with `prefix`.
fn line_starting(store: &Store, path: &str, prefix: &str) -> usize {
    let content = fs::read_to_string(store.file(path)).unwrap();
    content
        .lines()
        .position(|line| line.starts_with(prefix))
        .map_or_else(
            || panic!("{path} has no line starting {prefix:?}"),
            |index| index + 1,
        )
}

/// The store file with the level and the allowance list given.
fn store_file(secrets: &str, allowed: &[String]) -> String {
    let allowed: Vec<String> = allowed.iter().map(|hash| format!("\"{hash}\"")).collect();
    format!(
        "store_format = 2\n[never]\nsecrets = \"{secrets}\"\nallowed = [{}]\n",
        allowed.join(", ")
    )
}

/// Runs the command on `store` without a home, with PATH set to `path`, and with `vars`.
fn run_kuma_with(
    store: &Store,
    path: &std::ffi::OsStr,
    vars: &[(&str, &str)],
    args: &[&str],
) -> (Option<i32>, String, String) {
    said(
        command(env!("CARGO_BIN_EXE_kuma"), store.root())
            .env_remove("HOME")
            .env("PATH", path)
            .envs(vars.iter().copied())
            .args(["--store", store.root().to_str().unwrap()])
            .args(args)
            .output()
            .unwrap(),
    )
}

#[test]
fn k010_finds_a_key_on_a_line_with_an_allow_marker() {
    for marker in ["betterleaks:allow", "gitleaks:allow"] {
        let store = Store::valid();
        store.append(
            FACT,
            &format!("\nThe token is {} # {marker}\n", fake_token()),
        );
        let line = line_starting(&store, FACT, "The token is");
        assert_findings(&store.check(), &[(FACT, line, "K010")]);
    }
}

#[test]
fn k010_finds_a_private_key_over_several_lines() {
    let store = Store::valid();
    let body = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7Vq3x9Lk2mPd8\nR4tYw1Zs6NcJb0QeHf5GuXo7aIrDlKp3nTy2WvB8sEqM9zUjC1hOgF4kAiL6xPd0";
    store.append(
        FACT,
        &format!(
            "\n{}\n{body}\n{}\n",
            ["-----BEGIN ", "PRIVATE KEY-----"].concat(),
            ["-----END ", "PRIVATE KEY-----"].concat()
        ),
    );
    let line = line_starting(&store, FACT, "-----BEGIN");
    assert_findings(&store.check(), &[(FACT, line, "K010")]);
}

#[test]
fn k010_leaves_ordinary_prose_and_the_generic_rules_alone() {
    let store = Store::valid();
    store.append(
        FACT,
        "\n- The api_key = \"x8Kd93hfK2wQ8sLq0pZ7wQ\" in the old config was rotated.\n- Asked about the AKIA prefix in AWS keys.\n- Use ghp_ tokens with care.\n- The wifi password is Summer2026!\n- PIN: 4821\n- password: hunter22\n- Talk at https://xoxofest.com/2026/xoxo-festival-recap was good.\n",
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn a_hash_in_the_allowance_list_allows_its_text_only() {
    let key = fake_token();
    let store = Store::valid();
    store.append(FACT, &format!("\nToken {key}\n"));
    let token_line = line_starting(&store, FACT, "Token ");
    let report = store.check();
    assert_findings(&report, &[(FACT, token_line, "K010")]);
    let token_hash = sha256(key.as_bytes());
    assert!(
        report.findings[0].message.contains(&token_hash),
        "{:?}",
        report.findings[0]
    );
    store.write(".kuma.toml", &store_file("block", &[token_hash]));
    assert_findings(&store.check(), &[]);
    let other_key = key.replace('k', "q");
    store.append(FACT, &format!("Token {other_key}\n"));
    let other = line_starting(&store, FACT, &format!("Token {other_key}"));
    assert_findings(&store.check(), &[(FACT, other, "K010")]);
}

#[test]
fn the_level_of_secrets_decides_what_a_finding_does() {
    let store = Store::valid();
    store.append(FACT, &format!("\nToken {}\n", fake_token()));
    let token = line_starting(&store, FACT, "Token ");
    for (secrets, severity) in [
        ("block", Some(Severity::Error)),
        ("warn", Some(Severity::Warning)),
        ("off", None),
    ] {
        store.write(".kuma.toml", &store_file(secrets, &[]));
        let report = store.check();
        let found: Vec<(usize, &str, Severity)> = report
            .findings
            .iter()
            .map(|f| (f.line, f.rule.code(), f.severity))
            .collect();
        let expected: Vec<(usize, &str, Severity)> = severity
            .into_iter()
            .map(|severity| (token, "K010", severity))
            .collect();
        assert_eq!(found, expected, "secrets {secrets}");
        assert_eq!(report.has_errors(), secrets == "block", "secrets {secrets}");
    }
}

#[test]
fn a_card_an_account_or_an_identity_number_gives_no_finding() {
    let store = Store::valid();
    store.append(
        FACT,
        "\nCard 4111 1111 1111 1111, IBAN DK50 0040 0440 1162 43, CPR 010190-1234, SSN 123-45-6789\n",
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn a_store_with_secrets_off_needs_no_betterleaks() {
    let store = Store::valid();
    let empty = temp_folder();
    store.write(".kuma.toml", &store_file("off", &[]));
    let (code, _, stderr) = run_kuma_with(&store, empty.path().as_os_str(), &[], &["check"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    store.write(".kuma.toml", &store_file("warn", &[]));
    let (code, _, stderr) = run_kuma_with(&store, empty.path().as_os_str(), &[], &["check"]);
    assert_eq!(code, Some(2), "stderr: {stderr}");
    assert!(
        stderr.contains("install betterleaks 2.0.3"),
        "stderr: {stderr}"
    );
}

#[test]
fn the_check_cannot_run_without_a_readable_never_table() {
    for (content, expected) in [
        ("store_format = 2\n", "`[never]` is missing"),
        (
            "store_format = 2\n[never]\nallowed = []\n",
            "missing field `secrets`",
        ),
        ("store_format = 2\n[never]\nsecrets = \"maybe\"\n", "line 3"),
        (
            "store_format = 2\n[never]\nsecrets = \"block\"\npersonal_numbers = \"warn\"\n",
            "unknown field `personal_numbers`",
        ),
        (
            "store_format = 2\n[never]\nsecrets = \"block\"\nlevel = 1\n",
            "line 4",
        ),
        (
            "store_format = 2\n[never]\nsecrets = \"block\"\nallowed = [\"ABC\"]\n",
            "64 lowercase hex",
        ),
        (
            &*format!(
                "store_format = 2\n[never]\nsecrets = \"block\"\nallowed = [\"{}\"]\n",
                "a".repeat(63)
            ),
            "64 lowercase hex",
        ),
        (
            &*format!(
                "store_format = 2\n[never]\nsecrets = \"block\"\nallowed = [\"{}\"]\n",
                "A".repeat(64)
            ),
            "64 lowercase hex",
        ),
    ] {
        let store = Store::valid();
        store.write(".kuma.toml", content);
        let error = check::run(store.root(), None).unwrap_err().to_string();
        assert!(
            error.contains(".kuma.toml") && error.contains(expected),
            "{content:?}: {error}"
        );
        let (code, _, stderr) = store.kuma(store.root(), &["check"]);
        assert_eq!(code, Some(2), "{content:?}: {stderr}");
        // Reading the store still works (D-31).
        let (code, _, _) = store.kuma(store.root(), &["path"]);
        assert_eq!(code, Some(0), "{content:?}");
    }
}

#[test]
fn the_check_cannot_run_when_betterleaks_misbehaves() {
    let report = |findings: &str, state: &str, version: &str, hash: &str| {
        format!(
            "{{\"findings\": [{findings}], \"scan\": {{\"state\": \"{state}\", \"betterleaks_version\": \"{version}\", \"config_hash\": \"{hash}\"}}}}"
        )
    };
    let hash = "1400576acd9e3d8d7b4f4c71d228fab765b7c10d8c39f0428aa988d4ca117627";
    let finding = "{\"rule_id\": \"github-pat\", \"match\": {\"full\": \"x\", \"value\": \"x\"}, \"location\": {\"path\": \"files/0.txt\", \"start_line\": 1}}";
    for (stdout, exit, expected) in [
        (
            report("", "complete", "2.0.2", hash),
            0,
            "betterleaks 2.0.2 is installed",
        ),
        (
            report("", "complete", "2.0.3", "abc"),
            0,
            "rules with the hash abc",
        ),
        (report("", "incomplete", "2.0.3", hash), 0, "did not finish"),
        (
            report("", "complete", "2.0.3", hash),
            1,
            "betterleaks failed",
        ),
        (
            report("", "complete", "2.0.3", hash),
            3,
            "betterleaks failed",
        ),
        (
            report(finding, "complete", "2.0.3", hash),
            0,
            "betterleaks failed",
        ),
        (
            report(
                &finding.replace("files/0.txt", "files/9999.txt"),
                "complete",
                "2.0.3",
                hash,
            ),
            3,
            "unknown file",
        ),
        ("not json".to_owned(), 0, "cannot read the report"),
        (
            report(
                &finding.replace("{\"full\": \"x\", \"value\": \"x\"}", "\"SECRETVALUE\""),
                "complete",
                "2.0.3",
                hash,
            ),
            3,
            "does not have the form",
        ),
    ] {
        let store = Store::valid();
        let bin = temp_folder();
        let script = bin.path().join("betterleaks");
        fs::write(
            &script,
            format!("#!/bin/sh\ncat <<'EOF'\n{stdout}\nEOF\nexit {exit}\n"),
        )
        .unwrap();
        fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let path =
            std::env::join_paths([bin.path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let (code, _, stderr) = run_kuma_with(&store, &path, &[], &["check"]);
        assert_eq!(code, Some(2), "{stdout} exit {exit}: {stderr}");
        assert!(stderr.contains(expected), "{stdout} exit {exit}: {stderr}");
        assert!(
            !stderr.contains("SECRETVALUE") && !stderr.contains("not json"),
            "{stderr}"
        );
    }
}

#[test]
fn betterleaks_reads_no_variable_from_kuma() {
    let store = Store::valid();
    store.append(FACT, &format!("\nToken {}\n", fake_token()));
    let path = std::env::var_os("PATH").unwrap();
    for var in ["BETTERLEAKS_CONFIG", "BETTERLEAKS_IGNORE_FILE"] {
        let (code, stdout, stderr) =
            run_kuma_with(&store, &path, &[(var, "/nonexistent")], &["check"]);
        assert_eq!(code, Some(1), "{var}: {stderr}");
        assert!(stdout.contains("[K010]"), "{var}: {stdout}");
    }
}

/// A valid store whose shed plan holds notes, with these lines at the end.
fn with_notes(lines: &str) -> Store {
    let store = Store::valid();
    store.edit(
        PLAN,
        "\n---\n\nThe plan",
        "\nx-kuma-body: notes\n---\n\nThe plan",
    );
    store.append(PLAN, lines);
    store
}

#[test]
fn k027_rejects_a_link_in_notes_to_a_file_that_the_store_does_not_hold() {
    let store = with_notes(
        "\n[Jane](../people/jane-doe.md) drew it, see [the plan](2026-12-02-shed-plan.pdf), [a page](https://example.com/x) and [above](#top).\n",
    );
    assert_findings(&store.check(), &[]);
    // A folder of the store is no dead end, as on a page.
    store.append(PLAN, "[The facts](../facts/) say more.\n");
    assert_findings(&store.check(), &[]);
    store.append(PLAN, "[John](../people/john-doe.md) builds it.\n");
    let line = store.line_of(PLAN, "[John](../people/john-doe.md) builds it.");
    // A deletion breaks a link in a file that did not change.
    assert_findings(&store.check_only(&[FACT]), &[(PLAN, line, "K027")]);
    store.edit(PLAN, "[John](../people/john-doe.md) builds it.\n", "");
    for link in [
        "[a](../../outside.md)",
        "[a](/etc/hosts)",
        "<a href=\"../people/jane-doe.md\">a</a>",
    ] {
        store.append(PLAN, &format!("\n{link}\n"));
        let line = store.line_of(PLAN, link);
        assert_findings(&store.check(), &[(PLAN, line, "K027")]);
        store.edit(PLAN, &format!("\n{link}\n"), "");
    }
    // The raw text of a source is not Claude's writing.
    store.append(PLAN, "\n[John](../people/john-doe.md)\n");
    store.edit(PLAN, "x-kuma-body: notes\n", "");
    assert_findings(&store.check(), &[]);
}

#[test]
fn k032_rejects_a_link_on_a_page_to_a_file_that_the_store_does_not_hold() {
    let store = Store::valid();
    let held = "- 2026-12-01 | [a](../facts/workshop-hours.md#top), [b](../facts/), ![c](../sources/2026-12-02-shed-plan.pdf), [d](https://example.com/x.md), [e](#role), [g](/facts/workshop-hours.md), <mailto:a@example.com> and <a@example.com> | owner";
    store.edit(PERSON, "- 2026-12-01 | Carpenter | owner", held);
    assert_findings(&store.check(), &[]);
    let line = store.line_of(PERSON, held);
    for dead in [
        "[f](john-doe.md)",
        "![f](../sources/x.png)",
        "[f](../gone/)",
        "[f](/facts/none.md)",
        "[f](../../outside.md)",
    ] {
        store.edit(PERSON, "[e](#role)", dead);
        assert_findings(&store.check(), &[(PERSON, line, "K032")]);
        store.edit(PERSON, dead, "[e](#role)");
    }
}

#[test]
fn k032_names_a_page_that_links_to_a_deleted_file_and_skips_other_dead_links() {
    let store = Store::valid();
    store.edit(
        PERSON,
        "- 2026-12-01 | Carpenter | owner",
        "- 2026-12-01 | Carpenter, see [hours](../facts/workshop-hours.md) | owner\n- 2026-12-01 | Knows [John](john-doe.md) | owner",
    );
    let hours = store.line_of(
        PERSON,
        "- 2026-12-01 | Carpenter, see [hours](../facts/workshop-hours.md) | owner",
    );
    store.remove(FACT);
    assert_findings(&store.check_only(&[FACT]), &[(PERSON, hours, "K032")]);
    assert_findings(&store.check_only(&["hot.md"]), &[]);
    let both = [(PERSON, hours, "K032"), (PERSON, hours + 1, "K032")];
    assert_findings(&store.check_only(&[PERSON]), &both);
    assert_findings(&store.check(), &both);
}

#[test]
fn notes_in_a_source_follow_the_rules_of_a_page() {
    for (text, code) in [
        ("[[Jane Doe]]", "K007"),
        ("A\u{200B}\u{200B}\u{200B}B", "K026"),
    ] {
        let store = with_notes(&format!("\n{text}\n"));
        let line = store.line_of(PLAN, text);
        let report = store.check();
        assert_findings(&report, &[(PLAN, line, code)]);
        assert_eq!(report.findings[0].severity, Severity::Error, "{text:?}");
        // YAML reads the same value with quote marks.
        store.edit(PLAN, "x-kuma-body: notes", "x-kuma-body: \"notes\"");
        assert_eq!(store.check().findings, report.findings, "{text:?}");
    }
}

#[test]
fn only_the_field_of_a_source_makes_its_body_notes() {
    // The line stands in the raw text, not in the fields.
    let store = Store::valid();
    store.append(PLAN, "x-kuma-body: notes\nA\u{200B}\u{200B}\u{200B}B\n");
    let line = store.line_of(PLAN, "A\u{200B}\u{200B}\u{200B}B");
    let report = store.check();
    assert_findings(&report, &[(PLAN, line, "K026")]);
    assert_eq!(report.findings[0].severity, Severity::Warning);

    // A kind of the owner can have a field of the same name.
    let store = Store::valid();
    let kind = fs::read_to_string(store.file("kinds/person.toml")).unwrap();
    store.write(
        "kinds/person.toml",
        &format!("{kind}\n[fields.body]\nvalues = [\"notes\"]\n"),
    );
    store.edit(PERSON, "\n---\n", "\nx-kuma-body: notes\n---\n");
    store.append(PERSON, "\n[John](john-doe.md)\n");
    assert!(
        store
            .check()
            .findings
            .iter()
            .all(|f| f.rule.code() != "K027")
    );
}

#[test]
fn a_source_names_the_source_that_replaces_it() {
    let store = Store::valid();
    store.edit(
        PLAN,
        "\n---\n\nThe plan",
        &format!("\nstatus: deprecated\nsuperseded_by: /{SOURCE}\n---\n\nThe plan"),
    );
    assert_findings(&store.check(), &[]);
    store.edit(
        PLAN,
        &format!("superseded_by: /{SOURCE}"),
        &format!("superseded_by: /{PERSON}"),
    );
    let line = store.line_of(PLAN, &format!("superseded_by: /{PERSON}"));
    assert_findings(&store.check(), &[(PLAN, line, "K006")]);
}

/// The list item of linked text that the tests of K028 replace.
const LINKED: &str = "- No source: untreated wood turns gray.";

#[test]
fn k028_refuses_linked_text_that_rests_on_no_other_item() {
    let article = "[article](../sources/2026-12-01-larch-article.md)";
    // Each text, and its lines without support, counted from 0.
    let cases: [(&str, &[usize]); 18] = [
        ("[](../sources/none.md)", &[0]),
        ("- [](../sources/none.md)", &[0]),
        ("### See [the letter](../sources/none.md)", &[0]),
        (
            "| [Letter](../sources/none.md) |\n|---|\n| The ARTICLE |",
            &[0],
        ),
        ("Larch lasts for 40 years.", &[0]),
        ("- Larch lasts for 40 years.", &[0]),
        (
            "- Larch, says the ARTICLE.\n  - It lasts for 40 years.",
            &[1],
        ),
        ("Larch, says the ARTICLE.\n\nIt lasts for 40 years.", &[2]),
        (
            "Larch lasts, as [above](timber.md) and [here](#what-it-is).",
            &[0],
        ),
        (
            "Larch lasts, says [the web](https://example.com/larch).",
            &[0],
        ),
        (
            "Larch lasts, as in the [plan](../sources/2026-12-02-shed-plan.pdf).",
            &[0],
        ),
        ("Larch lasts, as in the [core](../hot.md).", &[0]),
        ("![Larch](../sources/2026-12-01-larch-article.md)", &[0]),
        (
            "| Wood | Years |\n|---|---|\n| Larch, says the ARTICLE | 40 |\n| Oak | 30 |",
            &[3],
        ),
        ("```text\nlarch = 40\n```", &[0]),
        ("<p>Larch lasts for 40 years.</p>", &[0]),
        ("Larch has no source: it lasts for 40 years.", &[0]),
        (
            "Larch, says the ARTICLE and [another](../sources/none.md).",
            &[0],
        ),
    ];
    for (text, lines) in cases {
        let store = Store::valid();
        let first = store.line_of(CONCEPT, LINKED);
        store.edit(CONCEPT, LINKED, &text.replace("ARTICLE", article));
        let expected: Vec<(&str, usize, &str)> = lines
            .iter()
            .map(|line| (CONCEPT, first + line, "K028"))
            .collect();
        assert_findings(&store.check(), &expected);
    }
}

#[test]
fn k028_accepts_text_that_links_to_an_item_or_says_that_it_has_no_source() {
    let texts = [
        "Larch lasts for 40 years, says the\n[article](../sources/2026-12-01-larch-article.md).",
        "1. No source: larch is a conifer.\n   - **No source:** so is pine.",
        "- [Shed](../projects/garden-shed.md)",
        "### How long it lasts\n\nThe shed is of larch, see [Shed](../projects/garden-shed.md#purpose):\n\n```text\nlarch = 40\n```",
        "<!-- a note -->",
        "",
    ];
    for text in texts {
        let store = Store::valid();
        store.edit(CONCEPT, LINKED, text);
        assert_findings(&store.check(), &[]);
    }
}

#[test]
fn k028_counts_no_link_to_an_item_that_the_owner_has_not_confirmed() {
    for (status, codes) in [
        ("draft", &["K028"][..]),
        ("set-aside", &["K028"]),
        ("rejected", &["K028"]),
        ("stable", &[]),
    ] {
        let store = Store::valid();
        store.edit(
            CONCEPT,
            LINKED,
            "- Mornings, see [hours](../facts/workshop-hours.md).",
        );
        store.edit(FACT, "status: stable", &format!("status: {status}"));
        let report = store.check();
        let found: Vec<&str> = report.findings.iter().map(|f| f.rule.code()).collect();
        assert_eq!(found, codes, "{status}");
    }
}

#[test]
fn k028_shows_every_text_that_used_a_deleted_source_when_another_file_is_checked() {
    let store = Store::valid();
    let line = store.line_of(CONCEPT, LINKED);
    store.edit(
        CONCEPT,
        LINKED,
        "- [Shed](../projects/garden-shed.md), and the [article](../sources/2026-12-01-larch-article.md)",
    );
    store.remove(SOURCE);
    let first = store.line_of(
        CONCEPT,
        "Larch and oak last outdoors without treatment, says the",
    );
    let expected = [(CONCEPT, first, "K028"), (CONCEPT, line, "K028")];
    assert_findings(&store.check_only(&[PERSON]), &expected);
}

#[test]
fn k019_keeps_moves_to_and_due_to_sections_of_dated_lines() {
    let moves = "lines = \"dated\"\nmoves_to = \"Earlier\"";
    for new in [
        "lines = \"dated\"\nmoves_to = \"Role\"",
        "lines = \"dated\"\nmoves_to = \"Topics\"",
        "lines = \"dated\"\nmoves_to = \"Gone\"",
        "moves_to = \"Earlier\"",
        "lines = \"linked\"\norder = \"oldest-first\"",
        "due = true",
        "lines = \"commitments\"\ndue = true",
    ] {
        let store = Store::valid();
        store.remove(PERSON);
        store.remove(HISTORY);
        store.edit(
            PROJECT,
            "- [Jane Doe](../people/jane-doe.md), the carpenter",
            "",
        );
        store.edit("kinds/person.toml", moves, new);
        let report = store.check();
        let found: Vec<(&Path, &str)> = report
            .findings
            .iter()
            .map(|f| (f.path.as_path(), f.rule.code()))
            .collect();
        assert_eq!(found, [(Path::new("kinds/person.toml"), "K019")], "{new}");
    }
}

#[test]
fn k029_rejects_a_heading_that_the_kind_does_not_declare() {
    for (path, old, new) in [
        (PERSON, "## Agreed", "## Agreement"),
        (PERSON, "## Agreed", "## agreed"),
        (DECISION, "## Reason", "## Why"),
        // The line below such a heading is in no section of dated lines.
        (
            PERSON,
            "- 2026-12-01 | She builds the shed in March. | owner",
            "## Promised\n\n- She builds the shed in March.",
        ),
        // Every form of a heading opens a section.
        (DECISION, "## Reason", "> ## Quoted"),
        (DECISION, "## Reason", "Underlined\n---"),
    ] {
        let store = Store::valid();
        store.edit(path, old, new);
        let line = store.line_of(path, new.lines().next().unwrap());
        assert_findings(&store.check(), &[(path, line, "K029")]);
    }

    let store = Store::valid();
    store.edit(DECISION, "## Decision", "## Choice");
    store.edit(DECISION, "## Reason", "## Why");
    let lines = ["## Choice", "## Why"].map(|heading| store.line_of(DECISION, heading));
    let expected = lines.map(|line| (DECISION, line, "K029"));
    assert_findings(&store.check(), &expected);
}

#[test]
fn k029_accepts_a_smaller_heading_and_a_kind_without_sections() {
    for (path, old, new) in [
        (DECISION, "## Reason", "## Reason <!-- why -->"),
        (
            DECISION,
            "Larch lasts outdoors without treatment.",
            "### Weather\n\nLarch lasts outdoors without treatment.",
        ),
        (
            HISTORY,
            "- 2026-11-20",
            "## A heading of the page\n\n- 2026-11-20",
        ),
        (
            PLAN,
            "The plan shows a shed of 3 by 4 meters.",
            "## Size\n\nThe plan shows a shed of 3 by 4 meters.",
        ),
    ] {
        let store = Store::valid();
        store.edit(path, old, new);
        if path == PLAN {
            store.edit(
                PLAN,
                "x-kuma-published:",
                "x-kuma-body: notes\nx-kuma-published:",
            );
        }
        assert_findings(&store.check(), &[]);
    }
}

/// The valid store with a second fact, which replaces the first one. The first fact has the
/// status `old` and the second one the status `new`.
fn with_replaced_fact(old: &str, new: &str) -> Store {
    let store = Store::valid();
    let fact = fs::read_to_string(store.file(FACT)).unwrap();
    store.write(
        "facts/new-hours.md",
        &fact
            .replace("title: Workshop hours", "title: New hours")
            .replace("status: stable", &format!("status: {new}"))
            .replace(
                "## Topics\n",
                &format!("## Replaces\n\n- [Hours](../{FACT})\n\n## Topics\n"),
            ),
    );
    store.edit(FACT, "status: stable", &format!("status: {old}"));
    if new == "deprecated" {
        store.edit(
            "facts/new-hours.md",
            "superseded_by:",
            &format!("superseded_by: /{FACT}"),
        );
    }
    if old == "deprecated" {
        store.edit(FACT, "superseded_by:", "superseded_by: /facts/new-hours.md");
    }
    store
}

#[test]
fn k030_rejects_a_replacement_that_contradicts_itself() {
    for (path, old, new) in [
        (FACT, "status: stable", "status: deprecated"),
        (PERSON, "status: stable", "status: deprecated"),
        (
            FACT,
            "- [Timber](../concepts/timber.md)",
            "- [Timber](../concepts/timber.md)\n\n## Replaces\n\n- [Hours](../facts/workshop-hours.md)",
        ),
        (
            FACT,
            "superseded_by:",
            "superseded_by: /facts/workshop-hours.md",
        ),
        (
            SOURCE,
            "x-kuma-origin: owner",
            "x-kuma-origin: owner\nsuperseded_by: /sources/2026-12-02-shed-plan.md",
        ),
        (
            SOURCE,
            "x-kuma-origin: owner",
            "x-kuma-origin: owner\nstatus: deprecated\nsuperseded_by: /sources/2026-12-01-larch-article.md",
        ),
    ] {
        let store = Store::valid();
        store.edit(path, old, new);
        let line = store.line_of(path, new.lines().last().unwrap());
        assert_findings(&store.check(), &[(path, line, "K030")]);
        // It stops no save of another file.
        assert_findings(&store.check_only(&[PROJECT]), &[]);
    }
}

#[test]
fn k030_wants_the_status_deprecated_beside_a_later_version() {
    for status in ["draft", "stable", "rejected", "set-aside"] {
        let store = with_replaced_fact(status, "rejected");
        let newer = "superseded_by: /facts/new-hours.md";
        store.edit(FACT, "superseded_by:", newer);
        let line = store.line_of(FACT, newer);
        assert_findings(&store.check(), &[(FACT, line, "K030")]);
        store.edit(FACT, &format!("status: {status}"), "status: deprecated");
        assert_findings(&store.check(), &[]);
    }
    // The template of a source writes the field without a value.
    let store = Store::valid();
    let newer = format!("superseded_by: /{SOURCE}");
    store.edit(
        PLAN,
        "\nx-kuma-origin: ",
        &format!("\nstatus:\n{newer}\nx-kuma-origin: "),
    );
    let line = store.line_of(PLAN, &newer);
    assert_findings(&store.check(), &[(PLAN, line, "K030")]);
    store.edit(PLAN, "status:\n", "status: deprecated\n");
    assert_findings(&store.check(), &[]);
    // An item of a kind without a status cannot say it.
    let store = Store::valid();
    store.write(
        "kinds/recipe.toml",
        &RECIPE.replace(
            "[fields.serves]\n",
            "[fields.superseded_by]\ntype = \"path\"\ntarget = \"same\"\n",
        ),
    );
    store.write(
        "kinds/recipe.md",
        "---\ntype:\ntitle:\ndescription:\nx-kuma-created:\ngenerated:\nx-kuma-origin:\n---\n\n## Steps\n",
    );
    let bread = "---\ntype: recipe\ntitle: Bread\ndescription: A plain loaf.\nx-kuma-created: 2026-12-01\ngenerated: { by: \"agent:claude\", at: 2026-12-01 }\nx-kuma-origin: owner\n---\n\n## Steps\n\nMix and bake.\n";
    store.write("recipes/rye.md", bread);
    let newer = "x-kuma-origin: owner\nsuperseded_by: /recipes/rye.md";
    store.write(
        "recipes/bread.md",
        &bread.replace("x-kuma-origin: owner", newer),
    );
    assert_findings(&store.check(), &[]);
}

#[test]
fn k030_rejects_two_stable_versions_and_accepts_the_other_states() {
    for (old, new, found) in [
        ("stable", "stable", true),
        ("deprecated", "stable", false),
        // The old version holds until the owner's yes to the new one.
        ("stable", "draft", false),
        ("stable", "rejected", false),
        ("stable", "deprecated", false),
        ("rejected", "stable", false),
        ("draft", "stable", false),
    ] {
        let store = with_replaced_fact(old, new);
        let line = store.line_of(FACT, &format!("status: {old}"));
        let expected: &[(&str, usize, &str)] = if found { &[(FACT, line, "K030")] } else { &[] };
        assert_findings(&store.check(), expected);
        // A change to either version breaks the rule.
        assert_findings(&store.check_only(&[PERSON]), expected);
    }

    // A kind can hold a list of older versions.
    let store = with_replaced_fact("stable", "stable");
    store.edit(
        "kinds/fact.toml",
        "name = \"Replaces\"\nlines = \"relation\"\n",
        "name = \"Replaces\"\nlines = \"relation\"\nlist = true\n",
    );
    store.write(
        "facts/older-hours.md",
        &fact_text().replace("stable", "rejected"),
    );
    let first = format!("- [Hours](../{FACT})\n");
    store.edit(
        "facts/new-hours.md",
        &first,
        &format!("- [Older](../facts/older-hours.md)\n{first}"),
    );
    let line = store.line_of(FACT, "status: stable");
    let report = store.check_only(&[FACT, "facts/new-hours.md"]);
    assert_findings(&report, &[(FACT, line, "K030")]);
}

#[test]
fn a_field_that_the_kind_lacks_gives_only_k014() {
    for (path, field) in [
        (HISTORY, "status: deprecated"),
        (PERSON, "verified: { by: \"human:owner\", at: 2026-12-02 }"),
    ] {
        let store = Store::valid();
        store.edit(
            path,
            "x-kuma-origin: owner",
            &format!("x-kuma-origin: owner\n{field}"),
        );
        let line = store.line_of(path, field);
        assert_findings(&store.check(), &[(path, line, "K014")]);
    }
}

#[test]
fn k004_rejects_every_status_of_a_source_but_deprecated() {
    for status in ["draft", "stable", "rejected", "set-aside", "maybe"] {
        let store = Store::valid();
        let line = format!("status: {status}");
        store.edit(PLAN, "x-kuma-origin: ", &format!("{line}\nx-kuma-origin: "));
        let number = store.line_of(PLAN, &line);
        assert_findings(&store.check(), &[(PLAN, number, "K004")]);
    }
}

#[test]
fn k004_takes_only_the_full_form_of_a_confirmation() {
    let good = "verified: { by: \"human:owner\", at: 2026-12-01 }";
    for bad in [
        "verified: 2026-12-01",
        "verified: { by: \"human:owner\" }",
        "verified: { at: 2026-12-01 }",
        "verified: { by: \"process:nightly\", at: 2026-12-01 }",
        "verified: { by: \"human:owner\", at: \"2026-12-32\" }",
        "verified: { by: \"human:owner\", at: 2026-12-01, note: x }",
        "verified: [2026-12-01]",
    ] {
        let store = Store::valid();
        let line = store.line_of(FACT, good);
        store.edit(FACT, good, bad);
        assert_findings(&store.check(), &[(FACT, line, "K004")]);
    }
}

#[test]
fn k009_wants_a_link_when_the_source_is_an_item() {
    let line = "- 2026-12-01 | She builds the shed in March. | owner";
    for source in [
        SOURCE,
        PLAN_PDF,
        "[Plan](../sources/2026-12-02-shed-plan.pdf)",
    ] {
        let store = Store::valid();
        let number = store.line_of(PERSON, line);
        store.edit(PERSON, line, &line.replace("owner", source));
        assert_findings(&store.check(), &[(PERSON, number, "K009")]);
    }
}

#[test]
fn k033_rejects_what_is_no_relation() {
    let shed = "- [Garden shed](../projects/garden-shed.md)";
    for (old, new, wrong) in [
        (RESTS_ON, "- Timber lasts long.", "- Timber lasts long."),
        (
            RESTS_ON,
            "- [Timber](../concepts/timber.md) lasts long",
            "- [Timber](../concepts/timber.md) lasts long",
        ),
        (
            RESTS_ON,
            "- See [Timber](../concepts/timber.md)",
            "- See [Timber](../concepts/timber.md)",
        ),
        (
            RESTS_ON,
            "- [Larch](https://example.com/larch)",
            "- [Larch](https://example.com/larch)",
        ),
        (
            RESTS_ON,
            "It rests on [Timber](../concepts/timber.md).",
            "It rests on [Timber](../concepts/timber.md).",
        ),
        (
            RESTS_ON,
            "- [Timber](../concepts/timber.md)\n  - [Hours](../facts/workshop-hours.md)",
            "  - [Hours](../facts/workshop-hours.md)",
        ),
        // The project is one, so a second link is a fault.
        (
            shed,
            "- [Garden shed](../projects/garden-shed.md)\n- [The shed](../projects/garden-shed.md)",
            "- [The shed](../projects/garden-shed.md)",
        ),
    ] {
        let store = Store::valid();
        store.edit(DECISION, old, new);
        let line = store.line_of(DECISION, wrong);
        assert_findings(&store.check(), &[(DECISION, line, "K033")]);
    }
}

#[test]
fn a_dead_link_in_the_reason_of_a_relation_is_an_ordinary_one() {
    let store = Store::valid();
    let reason = "- [Timber](../concepts/timber.md): see [this](../facts/none.md)";
    store.edit(DECISION, RESTS_ON, reason);
    let line = store.line_of(DECISION, reason);
    assert_findings(&store.check(), &[(DECISION, line, "K032")]);
}

#[test]
fn k003_asks_for_a_relation_that_the_kind_requires() {
    let store = Store::valid();
    store.edit(
        "kinds/decision.toml",
        "target = \"project\"\n",
        "target = \"project\"\nrequired = true\n",
    );
    assert_findings(&store.check(), &[]);
    let shed = "- [Garden shed](../projects/garden-shed.md)\n\n";
    store.edit(DECISION, shed, "");
    let line = store.line_of(DECISION, "## Project");
    assert_findings(&store.check(), &[(DECISION, line, "K003")]);
    store.edit(DECISION, "## Project\n\n", "");
    assert_findings(&store.check(), &[(DECISION, 1, "K003")]);
}

#[test]
fn a_kind_with_only_relations_takes_every_heading() {
    let sections = "[[sections]]\nname = \"Steps\"\nabout = \"How to make it.\"\n";
    let relation = "[[sections]]\nname = \"Rests on\"\nlines = \"relation\"\nabout = \"Where it comes from.\"\n";
    let store = Store::valid();
    store.write("kinds/recipe.toml", &RECIPE.replace(sections, relation));
    store.write(
        "kinds/recipe.md",
        &RECIPE_TEMPLATE.replace("## Steps", "## Rests on"),
    );
    let recipe = "---\ntype: recipe\ntitle: Bread\ndescription: A plain loaf.\nx-kuma-created: 2026-12-01\ngenerated: { by: \"agent:claude\", at: 2026-12-01 }\nx-kuma-origin: owner\n---\n\n## Any words\n\nMix and bake.\n\n## Rests on\n\n- [Timber](../concepts/timber.md)\n";
    store.write("recipes/bread.md", recipe);
    assert_findings(&store.check(), &[]);
    // With a section of its own words, the kind names every heading again.
    store.write(
        "kinds/recipe.toml",
        &format!("{}\n{relation}", RECIPE.trim_end()),
    );
    assert_findings(&store.check(), &[("recipes/bread.md", 10, "K029")]);
}

#[test]
fn k019_keeps_relations_out_of_the_fields_and_the_names_of_the_format_free() {
    let relation = "lines = \"relation\"\n";
    for (old, new) in [
        (
            "[fields.decided]",
            "[fields.asked_by]\ntype = \"path\"\n\n[fields.decided]",
        ),
        (
            "[fields.decided]",
            "[fields.sources]\nlist = true\n\n[fields.decided]",
        ),
        (
            "[fields.decided]",
            "[fields.stale_after]\ntype = \"date\"\n\n[fields.decided]",
        ),
        (
            "[fields.superseded_by]\ntype = \"path\"\ntarget = \"same\"",
            "[fields.superseded_by]",
        ),
        ("target = \"project\"", "target = \"raw\""),
        ("target = \"project\"", "target = \"A project\""),
        ("target = \"project\"", "order = \"newest-first\""),
        (relation, ""),
    ] {
        let store = Store::valid();
        store.edit("kinds/decision.toml", old, new);
        let findings = store.check().findings;
        let codes: Vec<&str> = findings
            .iter()
            .filter(|found| found.path == Path::new("kinds/decision.toml"))
            .map(|found| found.rule.code())
            .collect();
        assert_eq!(codes, ["K019"], "{new:?}: {findings:#?}");
    }
}

#[test]
fn k019_rejects_a_section_of_relations_that_kuma_new_cannot_fill() {
    // A section of another form is no field of `kuma new`.
    for (name, lines, is_refused) in [
        ("Origin", "relation", true),
        ("Status", "relation", true),
        ("Serves", "relation", true),
        ("SERVES", "relation", true),
        ("Served with", "relation", false),
        ("Origin", "free", false),
    ] {
        let store = Store::valid();
        let section =
            format!("\n[[sections]]\nname = \"{name}\"\nlines = \"{lines}\"\nabout = \"More.\"\n");
        store.write("kinds/recipe.toml", &(RECIPE.to_owned() + &section));
        store.write("kinds/recipe.md", RECIPE_TEMPLATE);
        let line = store.line_of("kinds/recipe.toml", &format!("name = \"{name}\""));
        let expected = [("kinds/recipe.toml", line, "K019")];
        assert_findings(&store.check(), if is_refused { &expected } else { &[] });
    }
}

#[test]
fn k017_keeps_the_names_that_the_format_reserves() {
    for name in ["people/index.md", "people/log.md"] {
        let store = Store::valid();
        let page = fs::read_to_string(store.file(PERSON)).unwrap();
        store.write(name, &page);
        assert_findings(&store.check(), &[(name, 1, "K017")]);
    }
}

#[test]
fn the_front_page_names_the_version_of_the_format() {
    let store = Store::valid();
    let version = "okf_version: \"0.3\"";
    store.edit("index.md", version, "okf_version: \"0.2\"");
    assert_findings(&store.check(), &[("index.md", 2, "K004")]);
    store.edit("index.md", "okf_version: \"0.2\"\n", "");
    assert_findings(&store.check(), &[("index.md", 1, "K003")]);
    store.remove("index.md");
    assert_findings(&store.check(), &[]);
}

#[test]
fn k033_wants_the_line_of_a_history_item_that_links_to_its_page() {
    let line = "Older lines of [Jane Doe](../people/jane-doe.md).";
    for wrong in [
        "Older lines of [Garden shed](../projects/garden-shed.md).",
        "Older lines of [Jane Doe](../people/jane-doe.md). She moved.",
        "Older lines of [Jane Doe](../people/jane-doe.md).\nShe moved.",
        "Older lines of Jane Doe.",
    ] {
        let store = Store::valid();
        store.edit(HISTORY, line, wrong);
        assert_findings(&store.check(), &[(HISTORY, 11, "K033")]);
    }
    let store = Store::valid();
    store.edit(HISTORY, &format!("{line}\n\n"), "");
    assert_findings(&store.check(), &[(HISTORY, 10, "K033")]);
}

#[test]
fn k004_takes_only_the_forms_of_the_open_knowledge_format() {
    let entry =
        |rest: &str| format!("sources: [{{ resource: \"https://example.com/a\", {rest} }}]");
    let good = [
        "tags: [wood, tools]".to_owned(),
        "stale_after: 2027-06-01".to_owned(),
        "stale_after: \"2027-06-01T08:00:00Z\"".to_owned(),
        "sources: []".to_owned(),
        entry("id: a, title: \"Larch, and oak\", author: \"team:oak-weekly\""),
        entry("usage_count: 3, last_modified: 2026-11-01"),
        entry("usage_window: { from: 2026-11-01, to: 2026-12-01 }"),
        "usage_window: { from: 2026-11-01, to: 2026-12-01 }".to_owned(),
        "x-other-rating: \"5\"".to_owned(),
    ];
    let bad = [
        "tags: wood".to_owned(),
        "stale_after: soon".to_owned(),
        "stale_after: \"2027-02-30\"".to_owned(),
        "sources: \"https://example.com/a\"".to_owned(),
        "sources: [{ title: Larch }]".to_owned(),
        "sources: [{ resource: \"/people/jane-doe.md\" }]".to_owned(),
        entry("author: \"Ann Lee\""),
        entry("author: \"human:Ann Lee\""),
        entry("usage_count: many"),
        entry("last_modified: \"2026-13-01\""),
        entry("publisher: Oak"),
        entry("usage_window: { from: 2026-11-01 }"),
        "usage_window: { from: 2026-11-01 }".to_owned(),
    ];
    let cases = good.iter().map(|field| (field, false));
    for (field, is_wrong) in cases.chain(bad.iter().map(|field| (field, true))) {
        let store = Store::valid();
        store.edit(
            FACT,
            "superseded_by:\n",
            &format!("superseded_by:\n{field}\n"),
        );
        let found = [(FACT, 12, "K004")];
        let expected = if is_wrong { &found[..] } else { &[] };
        let report = store.check();
        assert_eq!(
            report.findings.len(),
            expected.len(),
            "{field}: {:?}",
            report.findings
        );
        assert_findings(&report, expected);
    }
}

#[test]
fn k004_wants_who_wrote_an_item_and_when() {
    let good = "generated: { by: \"agent:claude\", at: 2026-12-01 }";
    for (value, is_wrong) in [
        (
            "{ by: \"agent:claude\", at: \"2026-12-01T09:30:00Z\" }",
            false,
        ),
        ("2026-12-01", true),
        ("{ by: \"agent:claude\" }", true),
        ("{ at: 2026-12-01 }", true),
        (
            "{ by: \"agent:claude\", at: \"2026-12-01T25:00:00Z\" }",
            true,
        ),
    ] {
        let store = Store::valid();
        let line = store.line_of(FACT, good);
        store.edit(FACT, good, &format!("generated: {value}"));
        let found = [(FACT, line, "K004")];
        assert_findings(&store.check(), if is_wrong { &found } else { &[] });
    }
}

#[test]
fn k014_names_the_right_form_of_a_field_name() {
    for (from, to, name) in [
        (
            "x-kuma-created: 2026-12-01",
            "created: 2026-12-01",
            "x-kuma-created",
        ),
        ("\nstatus: stable", "\nx-kuma-status: stable", "status"),
    ] {
        let store = Store::valid();
        store.edit(FACT, from, to);
        let line = store.line_of(FACT, to.trim_start());
        let report = store.check();
        assert_findings(&report, &[(FACT, line, "K014")]);
        let message = &report.findings[0].message;
        assert!(message.contains(&format!("`{name}`")), "{message}");
    }
}
