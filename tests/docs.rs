//! The docs gate: every decision has a status from the fixed set and a row in the index, and
//! every decision ID, link and repository path that a doc cites resolves.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use regex::Regex;

const DECISIONS: &str = "docs/decisions.md";

/// The files whose citations the gate reads, as paths from the repository root.
fn sources(root: &Path) -> Vec<String> {
    let mut files = vec![
        "CHANGELOG.md".to_string(),
        "CLAUDE.md".to_string(),
        "CONTRIBUTING.md".to_string(),
        "README.md".to_string(),
        "SECURITY.md".to_string(),
        "kinds/README.md".to_string(),
    ];
    for dir in ["docs", "docs/plans", "src", "tests"] {
        let Ok(entries) = fs::read_dir(root.join(dir)) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            // This file holds broken examples on purpose.
            if path.is_file()
                && Path::new(&name)
                    .extension()
                    .is_some_and(|e| e == "md" || e == "rs")
                && name != "docs.rs"
            {
                files.push(format!("{dir}/{name}"));
            }
        }
    }
    files.sort();
    files
}

/// GitHub's anchor for a heading.
fn slug(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// The anchors of a markdown file, with GitHub's suffix for a repeated heading.
fn anchors(text: &str) -> BTreeSet<String> {
    let heading = Regex::new(r"^#{1,6} +(.+?) *$").unwrap();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = BTreeSet::new();
    let mut fence = false;
    for line in text.lines() {
        if line.starts_with("```") {
            fence = !fence;
        }
        if fence {
            continue;
        }
        if let Some(c) = heading.captures(line) {
            let base = slug(&c[1]);
            let n = seen.entry(base.clone()).or_insert(0);
            out.insert(if *n == 0 {
                base.clone()
            } else {
                format!("{base}-{n}")
            });
            *n += 1;
        }
    }
    out
}

/// Every break of the docs rules in the given files, one line each.
/// files maps a path from the repository root to its text; exists says whether a path exists.
/// fewer is the least number of decisions that the file must hold, because a gate that
/// reads nothing finds nothing.
fn check(
    files: &BTreeMap<String, String>,
    exists: &dyn Fn(&str) -> bool,
    fewer: usize,
) -> Vec<String> {
    let mut found = Vec::new();
    let Some(decisions) = files.get(DECISIONS) else {
        return vec![format!("{DECISIONS} is missing")];
    };

    // The decision entries: ID, title and status line.
    let entry = Regex::new(r"(?m)^### (D-\d{2}): (.+)$").unwrap();
    let status =
        Regex::new(r"^Status: (accepted|rejected|deprecated|superseded by (D-\d{2}))$").unwrap();
    let mut entries: BTreeMap<String, (String, String)> = BTreeMap::new();
    let heads: Vec<_> = entry.captures_iter(decisions).collect();
    for c in &heads {
        let id = c[1].to_string();
        let start = c.get(0).unwrap().end();
        let first = decisions[start..]
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        let state = if let Some(s) = status.captures(first) {
            s[0].trim_start_matches("Status: ").to_string()
        } else {
            found.push(format!(
                "{id}: the first line after the heading is not a status line: {first:?}"
            ));
            String::new()
        };
        if entries
            .insert(id.clone(), (c[2].to_string(), state))
            .is_some()
        {
            found.push(format!("{id}: two entries have this ID"));
        }
    }
    if entries.len() < fewer {
        found.push(format!(
            "{DECISIONS} holds {} decisions, fewer than {fewer}",
            entries.len()
        ));
    }
    // The index: one row per entry, with the same title and status.
    let row =
        Regex::new(r"(?m)^\| *(D-\d{2}) *\| *\[([^\]]+)\]\(#([^)]+)\) *\| *([^|]+?) *\|$").unwrap();
    let mut rows: BTreeMap<String, (String, String)> = BTreeMap::new();
    for c in row.captures_iter(decisions) {
        if !c[3].starts_with(&format!("{}-", c[1].to_lowercase())) {
            found.push(format!("{}: the index row links to #{}", &c[1], &c[3]));
        }
        if rows
            .insert(c[1].to_string(), (c[2].to_string(), c[4].to_string()))
            .is_some()
        {
            found.push(format!("{}: two index rows have this ID", &c[1]));
        }
    }
    for (id, entry) in &entries {
        match rows.get(id) {
            None => found.push(format!("{id}: no index row")),
            // An entry without a status line is reported above, so only its title is compared.
            Some(r) if r.0 != entry.0 || (!entry.1.is_empty() && r.1 != entry.1) => {
                found.push(format!(
                    "{id}: the index row {r:?} differs from the entry {entry:?}"
                ));
            }
            Some(_) => {}
        }
    }

    for (file, text) in files.iter().filter(|(file, _)| *file != DECISIONS) {
        for c in entry.captures_iter(text) {
            found.push(format!("{file}: holds the entry of {}", &c[1]));
        }
    }
    for (file, text) in files {
        cites(file, text, &entries, files, exists, &mut found);
    }
    found
}

/// Every decision ID, retired question ID, link and repository path in one file that does not resolve.
fn cites(
    file: &String,
    text: &str,
    entries: &BTreeMap<String, (String, String)>,
    files: &BTreeMap<String, String>,
    exists: &dyn Fn(&str) -> bool,
    found: &mut Vec<String>,
) {
    // Citations in every file: decision IDs, retired question IDs, links and repository paths.
    let cite = Regex::new(r"\bD-\d{2}\b").unwrap();
    let question = Regex::new(r"\bO-\d{2}\b").unwrap();
    // A link inside a code span is an example, not a link.
    let code = Regex::new(r"`[^`]*`").unwrap();
    let link = Regex::new(r"\]\(([^)\s]+)\)").unwrap();
    let path = Regex::new(r"`((?:src|tests|docs|\.github)/[^`<>*\s]+)`").unwrap();
    let mut fence = false;
    for (n, line) in text.lines().enumerate() {
        let at = format!("{file}:{}", n + 1);
        if line.starts_with("```") {
            fence = !fence;
        }
        for m in cite.find_iter(line) {
            if !entries.contains_key(m.as_str()) {
                found.push(format!("{at}: cites {}, which has no entry", m.as_str()));
            }
        }
        for m in question.find_iter(line) {
            found.push(format!(
                "{at}: cites {}, but open questions are issues",
                m.as_str()
            ));
        }
        // A link in a code block is an example, not a link.
        if fence || Path::new(file).extension().is_none_or(|e| e != "md") {
            continue;
        }
        for c in link.captures_iter(&code.replace_all(line, "")) {
            let target = &c[1];
            if target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            let (rel, frag) = target.split_once('#').unwrap_or((target, ""));
            let resolved = if rel.is_empty() {
                file.clone()
            } else {
                join(file, rel)
            };
            if !rel.is_empty() && !exists(&resolved) {
                found.push(format!("{at}: links to {target}, which does not exist"));
            } else if !frag.is_empty()
                && let Some(t) = files.get(&resolved)
                && !anchors(t).contains(frag)
            {
                found.push(format!(
                    "{at}: links to {target}, which has no such heading"
                ));
            }
        }
        for c in path.captures_iter(line) {
            if !exists(c[1].trim_end_matches('/')) {
                found.push(format!("{at}: names {}, which does not exist", &c[1]));
            }
        }
    }
}

/// A relative link resolved against the folder of the file that holds it.
fn join(file: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    for p in rel.split('/') {
        match p {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(p),
        }
    }
    parts.join("/")
}

fn read(root: &Path) -> BTreeMap<String, String> {
    sources(root)
        .into_iter()
        .map(|f| {
            let text = fs::read_to_string(root.join(&f)).unwrap();
            (f, text)
        })
        .collect()
}

#[test]
fn the_docs_of_this_repository_keep_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let found = check(&read(root), &|p| root.join(p).exists(), 34);
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn the_gate_reads_the_docs_and_the_code_and_skips_itself() {
    let root = tempfile::tempdir().unwrap();
    for f in [
        "CHANGELOG.md",
        "CLAUDE.md",
        "CONTRIBUTING.md",
        "README.md",
        "SECURITY.md",
        "kinds/README.md",
        "kinds/person.md",
        "docs/a.md",
        "docs/b.txt",
        "docs/plans/c.md",
        "docs/plans/done/d.md",
        "src/e.rs",
        "tests/f.rs",
        "tests/docs.rs",
        "notes.md",
    ] {
        let path = root.path().join(f);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    assert_eq!(
        sources(root.path()),
        [
            "CHANGELOG.md",
            "CLAUDE.md",
            "CONTRIBUTING.md",
            "README.md",
            "SECURITY.md",
            "docs/a.md",
            "docs/plans/c.md",
            "kinds/README.md",
            "src/e.rs",
            "tests/f.rs",
        ]
    );
}

const VALID: &str = "# Decisions

See [the plan](plans/p.md#later), [again](plans/p.md#later-1), [D-01](#d-01-one), [mail](mailto:a@example.com) and [web](https://example.com/x.md).
Paths: `src/lib.rs`, `docs/plans/`, `tests/t.rs`, `docs/plans/p.md`, `.github/w.yml`, `src/<x>.rs`, `src/*.rs` and `kinds/<kind>.toml`.
An example link: `[Jane](../people/jane.md)`.

```md
[Jane](../people/jane.md)
```

## Index

| ID | Decision | Status |
|---|---|---|
| D-01 | [One](#d-01-one) | accepted |
| D-02 | [Two](#d-02-two) | superseded by D-03 |
| D-03 | [Three](#d-03-three) | accepted |
| D-04 | [Four](#d-04-four) | rejected |
| D-05 | [Five](#d-05-five) | deprecated |

### D-01: One

Status: accepted

Text.

### D-02: Two

Status: superseded by D-03

### D-03: Three

Status: accepted

Supersedes D-02.

### D-04: Four

Status: rejected

### D-05: Five

Status: deprecated
";

const PLAN: &str = "# P

## Later

## Later

```md
# Fenced
```
";

fn run(decisions: &str, other: &str) -> Vec<String> {
    let files: BTreeMap<String, String> = [
        (DECISIONS.to_string(), decisions.to_string()),
        ("docs/plans/p.md".to_string(), PLAN.to_string()),
        ("src/lib.rs".to_string(), other.to_string()),
    ]
    .into();
    let exists = |p: &str| {
        [
            "docs/plans/p.md",
            "src/lib.rs",
            "docs/plans",
            "tests/t.rs",
            ".github/w.yml",
            DECISIONS,
        ]
        .contains(&p)
    };
    check(&files, &exists, 5)
}

/// Each case: the text of VALID to replace, its replacement, the other file, and the one finding.
const CASES: [(&str, &str, &str, &str); 21] = [
    (
        "Status: accepted\n\nText.",
        "Status: accepted extra\n\nText.",
        "",
        "D-01: the first line after the heading is not a status line",
    ),
    (
        "| D-01 | [One](#d-01-one) | accepted |",
        "| D-01 | [Uno](#d-01-one) | accepted |",
        "",
        "D-01: the index row",
    ),
    (
        "Text.",
        "Text (O-05).",
        "",
        "cites O-05, but open questions are issues",
    ),
    (
        "(plans/p.md#later-1)",
        "(plans/p.md#fenced)",
        "",
        "links to plans/p.md#fenced, which has no such heading",
    ),
    (
        "`tests/t.rs`",
        "`tests/u.rs`",
        "",
        "names tests/u.rs, which does not exist",
    ),
    (
        "`docs/plans/p.md`",
        "`docs/plans/q.md`",
        "",
        "names docs/plans/q.md, which does not exist",
    ),
    (
        "`.github/w.yml`",
        "`.github/v.yml`",
        "",
        "names .github/v.yml, which does not exist",
    ),
    (
        "Status: accepted\n\nText.",
        "Text.",
        "",
        "D-01: the first line after the heading is not a status line",
    ),
    (
        "Status: accepted\n\nText.",
        "Status: maybe\n\nText.",
        "",
        "D-01: the first line after the heading is not a status line",
    ),
    (
        "| D-03 | [Three](#d-03-three) | accepted |\n",
        "",
        "",
        "D-03: no index row",
    ),
    (
        "| D-01 | [One](#d-01-one) | accepted |",
        "| D-01 | [One](#d-01-one) | rejected |",
        "",
        "D-01: the index row",
    ),
    (
        "[One](#d-01-one) | accepted |",
        "[One](#d-01-on) | accepted |",
        "",
        "links to #d-01-on, which has no such heading",
    ),
    (
        "[One](#d-01-one) | accepted |",
        "[One](#d-04-four) | accepted |",
        "",
        "D-01: the index row links to #d-04-four",
    ),
    (
        "",
        "",
        "### D-01: One\n",
        "src/lib.rs: holds the entry of D-01",
    ),
    (
        "| D-03 |",
        "| D-01 | [One](#d-01-one) | accepted |\n| D-03 |",
        "",
        "D-01: two index rows have this ID",
    ),
    (
        "### D-03: Three",
        "### D-01: One\n\nStatus: accepted\n\n### D-03: Three",
        "",
        "D-01: two entries have this ID",
    ),
    (
        "",
        "",
        "// (D-07)\n",
        "src/lib.rs:1: cites D-07, which has no entry",
    ),
    (
        "",
        "",
        "// (O-24)\n",
        "src/lib.rs:1: cites O-24, but open questions are issues",
    ),
    (
        "(plans/p.md#later)",
        "(plans/q.md#later)",
        "",
        "links to plans/q.md#later, which does not exist",
    ),
    (
        "(plans/p.md#later)",
        "(plans/p.md#sooner)",
        "",
        "links to plans/p.md#sooner, which has no such heading",
    ),
    (
        "`src/lib.rs`",
        "`src/main.rs`",
        "",
        "names src/main.rs, which does not exist",
    ),
];

#[test]
fn the_gate_accepts_a_valid_doc_and_reports_each_break_once() {
    assert_eq!(run(VALID, "// (D-01)\n"), Vec::<String>::new());
    assert_eq!(
        check(&BTreeMap::new(), &|_| true, 0),
        ["docs/decisions.md is missing"]
    );
    let files = BTreeMap::from([(DECISIONS.to_string(), VALID.to_string())]);
    assert_eq!(
        check(&files, &|_| true, 6),
        ["docs/decisions.md holds 5 decisions, fewer than 6"]
    );
    for (from, to, other, expected) in CASES {
        let decisions = if from.is_empty() {
            VALID.to_string()
        } else {
            VALID.replacen(from, to, 1)
        };
        assert!(
            !(decisions == VALID && other.is_empty()),
            "the case for {expected:?} changes nothing"
        );
        let found = run(
            &decisions,
            if other.is_empty() {
                "// (D-01)\n"
            } else {
                other
            },
        );
        let hits = found.iter().filter(|f| f.contains(expected)).count();
        assert!(
            hits == 1 && found.len() == 1,
            "expected only {expected:?}, found {found:#?}"
        );
    }
}
