//! The rules of the join, each case in both directions.

use std::collections::BTreeSet;
use std::path::Path;

use super::{File, Tree, join};
use crate::page::defaults;

const JANE: &str = "people/jane.md";
const JOHN: &str = "people/john.md";
const OAK: &str = "- 2030-01-01 | Carpenter | owner";
const OAK_LATER: &str = "- 2030-01-09 | Carpenter | owner";
const SAME_DAY: &str = "- 2030-01-01 | Lives in Oslo | owner";
const FOREMAN: &str = "- 2030-01-05 | Foreman | owner";
const TEACHER: &str = "- 2030-01-06 | Teacher | owner";
const GUESS: &str = "- 2030-01-02 | Likes larch | claude | proposed";
const YES: &str = "- 2030-01-02 | Likes larch | claude";
const FORGET: &str = "- 2030-01-09 | A topic | owner";

/// Whether the page of Jane and `unsettled.md` are right.
type Right<'a> = &'a dyn Fn(&str, &str) -> bool;

/// What happens, the pages of Jane and John in the last shared version and on both sides, and
/// whether both pages and `unsettled.md` are right.
type Case<'a> = (
    &'a str,
    [&'a str; 2],
    [&'a str; 2],
    [&'a str; 2],
    &'a dyn Fn(&str, &str, &str) -> bool,
);

/// The parts of a person page that the cases change.
#[derive(Clone, Default)]
struct Text {
    description: &'static str,
    status: &'static str,
    verified: &'static str,
    context: &'static str,
    role: Vec<String>,
    entries: Vec<String>,
    earlier: Vec<String>,
}

/// The value of `verified` for this date.
fn confirmed(date: &str) -> String {
    if date.is_empty() {
        return String::new();
    }
    format!("{{ by: \"human:owner\", at: {date} }}")
}

impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let or = |value: &'static str, default| if value.is_empty() { default } else { value };
        write!(
            f,
            "---\ntype: person\ntitle: Jane\ndescription: {}\nstatus: {}\nverified: {}\n---\n",
            or(self.description, "A person"),
            or(self.status, "stable"),
            confirmed(self.verified)
        )?;
        write!(f, "\n## Context\n")?;
        if !self.context.is_empty() {
            write!(f, "\n{}\n", self.context)?;
        }
        for (name, lines) in [
            ("Role", &self.role),
            ("Entries", &self.entries),
            ("Earlier", &self.earlier),
        ] {
            write!(f, "\n## {name}\n")?;
            if !lines.is_empty() {
                write!(f, "\n{}\n", lines.join("\n"))?;
            }
        }
        Ok(())
    }
}

fn entries(lines: &[&str]) -> String {
    Text {
        entries: lines.iter().map(ToString::to_string).collect(),
        ..Text::default()
    }
    .to_string()
}

/// A store with the kinds `person` and `source` and these files. An empty text leaves a file out.
fn store(files: &[(&str, &str)]) -> Tree {
    let mut store = Tree::new();
    let is_needed = |path: &Path| {
        path.ends_with("person.toml")
            || path.ends_with("person.md")
            || path.ends_with("source.toml")
            || path.ends_with("source.md")
    };
    for (path, text) in defaults::files()
        .into_iter()
        .filter(|file| is_needed(&file.0))
    {
        store.insert(path, File::written(String::from_utf8(text).unwrap()));
    }
    store.insert("erased.md".into(), File::written(erased(&[])));
    for (path, text) in files.iter().filter(|file| !file.1.is_empty()) {
        store.insert(path.into(), File::written((*text).to_owned()));
    }
    store
}

fn erased(topics: &[&str]) -> String {
    let topics = topics.iter().map(|topic| format!("\n{topic}"));
    let topics: String = topics.collect();
    format!(
        "---\ntitle: Erased\n---\n{}",
        if topics.is_empty() {
            topics
        } else {
            topics + "\n"
        }
    )
}

fn text<'a>(files: &'a Tree, path: &str) -> &'a str {
    let file = files.get(Path::new(path));
    file.and_then(|file| file.text.as_deref())
        .unwrap_or_default()
}

/// Joins the versions in both directions, and checks each result with `is_right`, which gets the
/// page of Jane, that of John and `unsettled.md`.
fn check(
    what: &str,
    old: &[(&str, &str)],
    one: &[(&str, &str)],
    two: &[(&str, &str)],
    is_right: &dyn Fn(&str, &str, &str) -> bool,
) {
    let [old, one, two] = [old, one, two].map(store);
    for (this, other) in [(&one, &two), (&two, &one)] {
        let files = join(&old, this, other).files;
        let [jane, john, waits] = [JANE, JOHN, "unsettled.md"].map(|path| text(&files, path));
        assert!(
            is_right(jane, john, waits),
            "{what}\n{jane}\n{john}\n{waits}"
        );
    }
}

/// Checks cases about the page of Jane alone.
fn check_lines(cases: &[(&str, String, String, String, Right)]) {
    for (what, old, one, two, is_right) in cases {
        let [old, one, two] = [old, one, two].map(|text| [(JANE, text.as_str())]);
        check(what, &old, &one, &two, &|jane, _, waits| {
            is_right(jane, waits)
        });
    }
}

#[test]
fn what_each_side_did_to_the_lines_of_a_page_counts() {
    let role = |role: &str, earlier: &[&str]| {
        let role = vec![role.to_owned()];
        let earlier = earlier.iter().map(ToString::to_string).collect();
        Text {
            role,
            earlier,
            ..Text::default()
        }
        .to_string()
    };
    check_lines(&[
        (
            "both add a line",
            entries(&[OAK]),
            entries(&[FOREMAN, OAK]),
            entries(&[TEACHER, OAK]),
            &|jane, waits| jane.contains(&[TEACHER, FOREMAN, OAK].join("\n")) && waits.is_empty(),
        ),
        (
            "one takes a line away, the other adds one",
            entries(&[OAK]),
            entries(&[]),
            entries(&[GUESS, OAK]),
            &|jane, waits| !jane.contains(OAK) && jane.contains(GUESS) && waits.is_empty(),
        ),
        (
            "both replace the role",
            role(OAK, &[]),
            role(FOREMAN, &[OAK]),
            role(TEACHER, &[OAK]),
            &|jane, waits| {
                jane.contains(&format!("## Role\n\n{TEACHER}\n{FOREMAN}\n"))
                    && jane.matches(OAK).count() == 1
                    && waits.contains(JANE)
            },
        ),
        (
            "each takes another line away",
            entries(&[TEACHER, OAK]),
            entries(&[TEACHER]),
            entries(&[OAK]),
            &|jane, waits| jane.contains(TEACHER) && jane.contains(OAK) && waits.contains(JANE),
        ),
        (
            "one says that a line is over, the other gives it a date",
            entries(&[OAK]),
            entries(&[]),
            entries(&[OAK_LATER]),
            &|jane, waits| jane.contains(OAK_LATER) && waits.contains(JANE),
        ),
        (
            "each moves a line to another section",
            entries(&[OAK]),
            role(OAK, &[]),
            entries(&[]).replace("## Earlier\n", &format!("## Earlier\n\n{OAK}\n")),
            &|jane, waits| jane.matches(OAK).count() == 2 && waits.contains(JANE),
        ),
        (
            "each changes a list inside one line",
            entries(&["- Tools\n  - Saw"]),
            entries(&["- Tools\n  - Axe"]),
            entries(&["- Tools\n  - Plane"]),
            &|jane, waits| {
                jane.contains("- Tools\n  - Axe")
                    && jane.contains("- Tools\n  - Plane")
                    && waits.contains(JANE)
            },
        ),
    ]);
}

#[test]
fn two_deletions_and_a_new_order_need_no_answer() {
    check_lines(&[
        (
            "each takes another line away, and one stays",
            entries(&[TEACHER, FOREMAN, OAK]),
            entries(&[TEACHER, FOREMAN]),
            entries(&[FOREMAN, OAK]),
            &|jane, waits| {
                jane.contains(&format!("## Entries\n\n{FOREMAN}\n\n")) && waits.is_empty()
            },
        ),
        (
            "each takes another line away, and one adds a line",
            entries(&[TEACHER, OAK]),
            entries(&[TEACHER, FOREMAN]),
            entries(&[OAK]),
            &|jane, waits| {
                jane.contains(&format!("## Entries\n\n{FOREMAN}\n\n")) && waits.is_empty()
            },
        ),
        (
            "one gives the lines another order, the other changes nothing",
            entries(&[OAK, SAME_DAY]),
            entries(&[SAME_DAY, OAK]),
            entries(&[OAK, SAME_DAY]),
            &|jane, waits| jane.contains(&[SAME_DAY, OAK].join("\n")) && waits.is_empty(),
        ),
        (
            "one gives the lines another order, the other adds one",
            entries(&[OAK, SAME_DAY]),
            entries(&[SAME_DAY, OAK]),
            entries(&[FOREMAN, OAK, SAME_DAY]),
            &|jane, waits| jane.contains(&[FOREMAN, SAME_DAY, OAK].join("\n")) && waits.is_empty(),
        ),
    ]);
}

#[test]
fn a_yes_counts_only_for_what_the_owner_saw() {
    let yes_later = YES.replace("01-02", "01-09");
    let set_aside = GUESS.replace("proposed", "set-aside");
    let moved = GUESS.replace("01-02", "01-09");
    let other_guess = GUESS.replace("larch", "oak");
    let other_words = YES.replace("larch", "oak");
    check_lines(&[
        (
            "yes against no",
            entries(&[GUESS]),
            entries(&[YES]),
            entries(&[]),
            &|jane, waits| {
                jane.matches("larch").count() == 1 && jane.contains(GUESS) && waits.contains(JANE)
            },
        ),
        (
            "yes with a new date against no",
            entries(&[GUESS]),
            entries(&[&yes_later]),
            entries(&[]),
            &|jane, waits| {
                jane.matches("larch").count() == 1 && jane.contains(GUESS) && waits.contains(JANE)
            },
        ),
        (
            "yes against no to a line that was set aside",
            entries(&[&set_aside]),
            entries(&[YES]),
            entries(&[]),
            &|jane, waits| jane.contains("larch | claude | set-aside") && waits.contains(JANE),
        ),
        (
            "yes on both sides",
            entries(&[GUESS]),
            entries(&[YES]),
            entries(&[YES]),
            &|jane, waits| {
                jane.matches(YES).count() == 1 && !jane.contains("proposed") && waits.is_empty()
            },
        ),
        (
            "yes against other words",
            entries(&[GUESS]),
            entries(&[YES]),
            entries(&[&other_guess]),
            &|jane, waits| {
                jane.contains(GUESS) && jane.contains(&other_guess) && waits.contains(JANE)
            },
        ),
        (
            "no to two guesses",
            entries(&[GUESS, &other_guess]),
            entries(&[GUESS]),
            entries(&[&other_guess]),
            &|jane, waits| !jane.contains("Likes") && waits.is_empty(),
        ),
        (
            "yes with other words against no",
            entries(&[GUESS]),
            entries(&[&other_words]),
            entries(&[]),
            &|jane, waits| jane.contains(&other_words) && waits.contains(JANE),
        ),
        (
            "a new date against no",
            entries(&[GUESS]),
            entries(&[&moved]),
            entries(&[]),
            &|jane, waits| {
                jane.matches("larch").count() == 1 && jane.contains(&moved) && waits.contains(JANE)
            },
        ),
    ]);
}

/// Checks cases in which the first side forgot something.
fn check_forgotten(cases: &[Case]) {
    let forget = erased(&[FORGET]);
    for (what, old, one, two, is_right) in cases {
        check(
            what,
            &[(JANE, old[0]), (JOHN, old[1])],
            &[(JANE, one[0]), (JOHN, one[1]), ("erased.md", &forget)],
            &[(JANE, two[0]), (JOHN, two[1])],
            is_right,
        );
    }
}

#[test]
fn a_line_that_one_side_forgot_stays_gone() {
    let (with, without) = (entries(&[OAK]), entries(&[]));
    let (later, both) = (entries(&[OAK_LATER]), entries(&[OAK_LATER, OAK]));
    let [free, no_free] = ["Is ill.", ""].map(|context| {
        Text {
            context,
            ..Text::default()
        }
        .to_string()
    });
    check_forgotten(&[
        (
            "a new date",
            [&with, ""],
            [&without, ""],
            [&later, ""],
            &|jane, _, waits| !jane.contains("Carpenter") && waits.contains(JANE),
        ),
        (
            "moved to another page",
            [&with, &without],
            [&without, &without],
            [&without, &with],
            &|jane, john, waits| {
                !jane.contains("Carpenter") && !john.contains("Carpenter") && waits.contains(JOHN)
            },
        ),
        (
            "free text moved to another page",
            [&free, &without],
            [&no_free, &without],
            [&no_free, &free],
            &|jane, john, _| !jane.contains("ill") && !john.contains("ill"),
        ),
        (
            "the same words, new on another page",
            [&with, &without],
            [&without, &without],
            [&with, &later],
            &|jane, john, _| !jane.contains("Carpenter") && john.contains(OAK_LATER),
        ),
        (
            "the same words on another date",
            [&with, ""],
            [&without, ""],
            [&both, ""],
            &|jane, _, waits| {
                !jane.contains(OAK) && jane.contains(OAK_LATER) && waits.contains(JANE)
            },
        ),
        (
            "one line, while the other side took another one",
            [&entries(&[TEACHER, OAK]), ""],
            [&entries(&[TEACHER]), ""],
            [&entries(&[OAK]), ""],
            &|jane, _, _| !jane.contains(TEACHER) && !jane.contains(OAK),
        ),
        (
            "one of two copies, while the other side took the other one",
            [&with, &with],
            [&without, &with],
            [&with, &without],
            &|jane, john, waits| {
                !jane.contains("Carpenter") && john.contains(OAK) && waits.contains(JOHN)
            },
        ),
    ]);
}

#[test]
fn a_page_with_something_forgotten_is_named() {
    let (with, without) = (entries(&[OAK]), entries(&[]));
    let reworded = entries(&["- 2030-01-01 | Joiner | owner"]);
    let more = entries(&[FOREMAN, OAK]);
    let [ill_old, ill_new, ill_more] = ["Tired, ill", "Tired", "In Oslo, ill"].map(|summary| {
        Text {
            description: summary,
            ..Text::default()
        }
        .to_string()
    });
    check_forgotten(&[
        (
            "other words",
            [&with, ""],
            [&without, ""],
            [&reworded, ""],
            &|jane, _, waits| jane.contains("Joiner") && waits.contains(JANE),
        ),
        (
            "more about it",
            [&with, ""],
            [&without, ""],
            [&more, ""],
            &|jane, _, waits| !jane.contains(OAK) && jane.contains(FOREMAN) && waits.contains(JANE),
        ),
        (
            "the summary",
            [&ill_old, ""],
            [&ill_new, ""],
            [&ill_more, ""],
            &|jane, _, waits| {
                jane.contains("description: Tired\n")
                    && waits.contains(JANE)
                    && !waits.contains("ill")
                    && !waits.contains("Oslo")
            },
        ),
        (
            "the page, which the other side changed",
            [&with, ""],
            ["", ""],
            [&more, ""],
            &|jane, _, waits| jane.is_empty() && waits.contains(JANE),
        ),
        (
            "the page, from which the other side moved a line",
            [&with, &without],
            ["", &without],
            [&without, &with],
            &|jane, john, waits| {
                jane.is_empty() && !john.contains("Carpenter") && waits.contains(JOHN)
            },
        ),
        (
            "the page, which the other side deleted after it moved a line",
            [&with, &without],
            ["", &without],
            ["", &with],
            &|jane, john, waits| {
                jane.is_empty()
                    && !john.contains("Carpenter")
                    && waits.contains(JOHN)
                    && !waits.contains(JANE)
            },
        ),
    ]);
}

#[test]
fn a_yes_on_another_page_waits_there_when_its_page_was_forgotten() {
    let (guess, yes, without) = (entries(&[GUESS]), entries(&[YES]), entries(&[]));
    let other_guess = entries(&[&GUESS.replace("larch", "oak")]);
    let is_right = |jane: &str, john: &str, waits: &str| {
        jane.is_empty()
            && john.contains(GUESS)
            && john.matches("larch").count() == 1
            && waits.contains(&format!("{JOHN}`: one side answered a proposal"))
    };
    for (what, two) in [
        ("against a no", &without),
        ("against other words", &other_guess),
    ] {
        check_forgotten(&[(
            what,
            [&guess, &without],
            ["", &yes],
            [two, &without],
            &is_right,
        )]);
    }
    // The side that forgot something kept the page, so the line waits where it was.
    check_forgotten(&[(
        "the other side deleted the page",
        [&guess, &without],
        [&without, &yes],
        ["", &without],
        &|jane, john, waits| {
            jane.contains(GUESS) && !john.contains("larch") && waits.contains(JANE)
        },
    )]);
}

#[test]
fn a_page_or_a_last_copy_does_not_go_without_a_word() {
    let (with, without) = (entries(&[OAK]), entries(&[]));
    let more = entries(&[FOREMAN, OAK]);
    let (guess, yes) = (entries(&[GUESS]), entries(&[YES]));
    let doubt = "- 2030-01-01 | Carpenter | claude | proposed";
    let (with_guess, only_guess) = (entries(&[OAK, doubt]), entries(&[doubt]));
    let cases: [Case; 9] = [
        (
            "deleted here, changed there",
            [&with, ""],
            ["", ""],
            [&more, ""],
            &|jane, _, waits| jane.contains(&[FOREMAN, OAK].join("\n")) && waits.contains(JANE),
        ),
        (
            "deleted here, left alone there",
            [&with, ""],
            ["", ""],
            [&with, ""],
            &|jane, _, waits| jane.is_empty() && waits.is_empty(),
        ),
        (
            "joined into another page here, changed there",
            [&with, &without],
            ["", &with],
            [&more, &without],
            &|jane, john, waits| {
                jane.contains(FOREMAN)
                    && !jane.contains(OAK)
                    && john.contains(OAK)
                    && waits.contains(JANE)
            },
        ),
        (
            "deleted here, a yes there",
            [&guess, ""],
            ["", ""],
            [&yes, ""],
            &|jane, _, waits| {
                jane.contains(GUESS) && jane.matches("larch").count() == 1 && waits.contains(JANE)
            },
        ),
        (
            "deleted on both sides, with a yes on another page",
            [&guess, &without],
            ["", &without],
            ["", &yes],
            &|jane, john, waits| {
                jane.is_empty()
                    && john.contains(GUESS)
                    && john.matches("larch").count() == 1
                    && waits.contains(JOHN)
            },
        ),
        (
            "each takes another copy of a fact",
            [&with, &with],
            [&without, &with],
            [&with, &without],
            &|jane, john, waits| jane.contains(OAK) && john.contains(OAK) && waits.contains(JANE),
        ),
        (
            "each takes another copy of a fact, and a guess says the same",
            [&with_guess, &with],
            [&only_guess, &with],
            [&with_guess, &without],
            &|jane, john, waits| jane.contains(OAK) && john.contains(OAK) && waits.contains(JANE),
        ),
        (
            "one deletes the page with a copy, the other takes the other copy",
            [&with, &with],
            ["", &with],
            [&with, &without],
            &|jane, john, waits| jane.contains(OAK) && john.contains(OAK) && waits.contains(JOHN),
        ),
        (
            "a line that moves, and a new one",
            [&with, &without],
            [&without, &with],
            [&more, &without],
            &|jane, john, waits| {
                jane.contains(FOREMAN)
                    && !jane.contains(OAK)
                    && john.contains(OAK)
                    && waits.is_empty()
            },
        ),
    ];
    for (what, old, one, two, is_right) in cases {
        let [old, one, two] = [old, one, two].map(|text| [(JANE, text[0]), (JOHN, text[1])]);
        check(what, &old, &one, &two, is_right);
    }
    // A third copy on a page that nobody changed is enough.
    let versions = [(&with, &with), (&without, &with), (&with, &without)];
    let [old, one, two] =
        versions.map(|(jane, john)| store(&[(JANE, jane), (JOHN, john), ("people/ann.md", &with)]));
    let files = join(&old, &one, &two).files;
    assert!(!text(&files, JANE).contains(OAK) && !text(&files, JOHN).contains(OAK));
}

#[test]
fn new_text_goes_where_it_belongs_beside_that_of_the_other_side() {
    let page = |context| {
        Text {
            context,
            ..Text::default()
        }
        .to_string()
    };
    for (old, one, two, expected) in [
        (
            "### Care\n\nOil it.",
            "### Care\n\nOil it.\n\nWash it.",
            "### Care\n\nOil it.\n\n### Price\n\nA lot.",
            "### Care\n\nOil it.\n\nWash it.\n\n### Price\n\nA lot.",
        ),
        (
            "- Bills",
            "- Bills\n- Letters",
            "- Bills\n\nIn the shop:\n\n- Paint",
            "- Bills\n- Letters\n\nIn the shop:\n\n- Paint",
        ),
        // A new step stays below the one that the other side corrected.
        (
            "1. Sand\n2. Oil",
            "1. Sand\n2. Oil twice",
            "1. Sand\n2. Oil\n3. Dry",
            "1. Sand\n2. Oil twice\n3. Dry",
        ),
        (
            "Saw it.\n\nSand it.\n\nOil it.",
            "Saw it.\n\nSand it well.\n\nOil it twice.",
            "Saw it.\n\nSand it.\n\nOil it.\n\nDry it.",
            "Saw it.\n\nSand it well.\n\nOil it twice.\n\nDry it.",
        ),
    ] {
        check(
            old,
            &[(JANE, &page(old))],
            &[(JANE, &page(one))],
            &[(JANE, &page(two))],
            &|jane, _, waits| jane == page(expected) && waits.is_empty(),
        );
    }
}

#[test]
fn a_status_belongs_to_the_text_of_its_item() {
    let item = |status, verified, context, summary| Text {
        description: summary,
        status,
        verified,
        context,
        ..Text::default()
    };
    let old = item("draft", "", "Use larch.", "Larch").to_string();
    let yes = item("stable", "2030-01-05", "Use larch.", "Larch").to_string();
    let with_line = Text {
        entries: vec![OAK.to_owned()],
        ..item("draft", "", "Use larch.", "Larch")
    };
    let waits_again = |jane: &str, _: &str, waits: &str| {
        jane.contains("status: draft\nverified: \n") && waits.matches(JANE).count() == 1
    };
    for (what, other) in [
        (
            "other text",
            item("draft", "", "Use oak.", "Larch").to_string(),
        ),
        (
            "another summary",
            item("draft", "", "Use larch.", "Oak").to_string(),
        ),
        (
            "no",
            item("rejected", "", "Use larch.", "Larch").to_string(),
        ),
        ("deleted", String::new()),
        (
            "a yes to other text",
            item("stable", "2030-01-05", "Use oak.", "Larch").to_string(),
        ),
    ] {
        check(
            what,
            &[(JANE, &old)],
            &[(JANE, &yes)],
            &[(JANE, &other)],
            &waits_again,
        );
    }
    check(
        "a dated line changes no statement",
        &[(JANE, &old)],
        &[(JANE, &yes)],
        &[(JANE, &with_line.to_string())],
        &|jane, _, waits| {
            jane.contains("status: stable\nverified: { by: \"human:owner\", at: 2030-01-05 }\n")
                && jane.contains(OAK)
                && waits.is_empty()
        },
    );

    let [now, over, oak] = [
        ("stable", "Use larch."),
        ("deprecated", "Use larch."),
        ("stable", "Use oak."),
    ]
    .map(|(status, context)| item(status, "", context, "Larch").to_string());
    check(
        "replaced and corrected",
        &[(JANE, &now)],
        &[(JANE, &over)],
        &[(JANE, &oak)],
        &|jane, _, waits| {
            jane.contains("status: deprecated") && jane.contains("Use oak.") && waits.contains(JANE)
        },
    );
    check(
        "two items under one name, one of which waits",
        &[],
        &[(JANE, &now)],
        &[(JANE, &item("draft", "", "Use oak.", "Larch").to_string())],
        &|jane, _, waits| {
            jane.contains("status: draft")
                && jane.contains("Use larch.")
                && jane.contains("Use oak.")
                && waits.contains(JANE)
        },
    );
}

/// The page of Jane with these relations in `section`.
fn page_with(
    status: &'static str,
    verified: &'static str,
    section: &str,
    lines: &[&str],
) -> String {
    let text = Text {
        status,
        verified,
        context: "Use larch.",
        ..Text::default()
    };
    let mut lines = lines.join("\n");
    if !lines.is_empty() {
        lines = format!("\n{lines}\n");
    }
    format!("{text}\n## {section}\n{lines}")
}

#[test]
fn a_new_relation_takes_no_yes_back() {
    let item =
        |status, verified, relations: &[&str]| page_with(status, verified, "Rests on", relations);
    let (oak, larch) = (
        "- [Oak](../concepts/oak.md)",
        "- [Larch](../concepts/larch.md)",
    );
    let why = "- [Oak](../concepts/oak.md): the price of the boards";
    let is_stable = |jane: &str| {
        jane.contains("status: stable\nverified: { by: \"human:owner\", at: 2030-01-05 }\n")
    };
    let waits_again = |jane: &str, _: &str, waits: &str| {
        jane.contains("status: draft\n") && waits.matches(JANE).count() == 1
    };
    let old = item("draft", "", &[larch]);
    let yes = item("stable", "2030-01-05", &[larch]);
    check(
        "a link alone",
        &[(JANE, &old)],
        &[(JANE, &yes)],
        &[(JANE, &item("draft", "", &[larch, oak]))],
        &|jane, _, waits| {
            is_stable(jane) && jane.contains(oak) && jane.contains(larch) && waits.is_empty()
        },
    );
    check(
        "a link that goes away",
        &[(JANE, &old)],
        &[(JANE, &yes)],
        &[(JANE, &item("draft", "", &[]))],
        &|jane, _, waits| is_stable(jane) && !jane.contains(larch) && waits.is_empty(),
    );
    // The owner did not see the reason, so somebody reads it out.
    check(
        "a link with a reason",
        &[(JANE, &old)],
        &[(JANE, &yes)],
        &[(JANE, &item("draft", "", &[larch, why]))],
        &|jane, _, waits| {
            is_stable(jane) && jane.contains(why) && waits.contains("gave it a relation")
        },
    );
    let old = item("draft", "", &[larch, oak]);
    let yes = item("stable", "2030-01-05", &[larch, oak]);
    for (what, status, verified) in [
        ("a first reason on a link", "draft", ""),
        ("a yes to a first reason", "stable", "2030-01-05"),
    ] {
        check(
            what,
            &[(JANE, &old)],
            &[(JANE, &yes)],
            &[(JANE, &item(status, verified, &[larch, why]))],
            &|jane, _, waits| {
                is_stable(jane)
                    && jane.contains(&format!("{larch}\n{why}\n"))
                    && waits.contains("gave it a relation")
            },
        );
    }
    let old = item("draft", "", &[why]);
    let yes = item("stable", "2030-01-05", &[why]);
    check(
        "a yes to a reason and one to its link alone",
        &[(JANE, &old)],
        &[(JANE, &yes)],
        &[(JANE, &item("stable", "2030-01-05", &[oak]))],
        &waits_again,
    );
    for (what, relations) in [
        ("another reason", &[oak][..]),
        ("a reason that goes away with its link", &[]),
    ] {
        check(
            what,
            &[(JANE, &old)],
            &[(JANE, &yes)],
            &[(JANE, &item("draft", "", relations))],
            &waits_again,
        );
    }
    // Outside a section of relations, the words after a link are the statement itself.
    let context = |status, context| Text {
        status,
        context,
        ..Text::default()
    };
    check(
        "words in another section",
        &[(JANE, &context("draft", "Use larch.").to_string())],
        &[(JANE, &context("stable", "Use larch.").to_string())],
        &[(
            JANE,
            &context(
                "draft",
                "Use larch.\n\n- [Oak](../concepts/oak.md): not oak",
            )
            .to_string(),
        )],
        &waits_again,
    );
}

#[test]
fn a_yes_to_each_of_two_first_reasons_waits_again() {
    let item = |status, verified, line| page_with(status, verified, "Rests on", &[line]);
    let why = "- [Oak](../concepts/oak.md): the price";
    let other = "- [Oak](../concepts/oak.md): the weight";
    check(
        "each side confirms another reason",
        &[(JANE, &item("draft", "", "- [Oak](../concepts/oak.md)"))],
        &[(JANE, &item("stable", "2030-01-05", why))],
        &[(JANE, &item("stable", "2030-01-05", other))],
        &|jane, _, waits| {
            let holds_both = jane.contains(why) && jane.contains(other);
            holds_both && jane.contains("status: draft\n") && waits.contains("waits for the owner")
        },
    );
}

/// Whether the page of Jane has this status and just these lines under "Rests on".
fn rests_on(jane: &str, status: &str, expected: &[&str]) -> bool {
    let (_, list) = jane.split_once("## Rests on\n").unwrap();
    let mut lines: Vec<&str> = list.lines().filter(|line| !line.is_empty()).collect();
    let mut expected = expected.to_vec();
    lines.sort_unstable();
    expected.sort_unstable();
    lines == expected && jane.contains(&format!("status: {status}\n"))
}

#[test]
fn the_relations_of_both_sides_stand_in_one_list() {
    let page = |lines: &[&str]| page_with("stable", "", "Rests on", lines);
    let (larch, elm) = (
        "- [Larch](../concepts/larch.md)",
        "- [Elm](../concepts/elm.md)",
    );
    let (oak, title) = (
        "- [Oak](../concepts/oak.md)",
        "- [Oak tree](../concepts/oak.md)",
    );
    let (why, title_why, other) = (
        "- [Oak](../concepts/oak.md): the price",
        "- [Oak tree](../concepts/oak.md)：the price",
        "- [Oak](../concepts/oak.md): the weight",
    );
    let third_why = "- [An oak](../concepts/oak.md): the price";
    // The lines before, on both sides and in the result, and whether both sides changed one line.
    // Two new lines are no such change, so `kuma` only prints the page.
    for (what, old, one, two, expected, is_clash) in [
        (
            "each side adds a link",
            &[larch][..],
            &[larch, oak][..],
            &[larch, elm][..],
            &[larch, oak, elm][..],
            false,
        ),
        ("one adds a reason", &[], &[oak], &[why], &[oak, why], false),
        ("other titles", &[], &[oak], &[title], &[oak, title], false),
        (
            "one reason",
            &[],
            &[why],
            &[title_why],
            &[why, title_why],
            false,
        ),
        ("two reasons", &[], &[why], &[other], &[why, other], false),
        (
            "two lines of one side",
            &[larch],
            &[larch, oak, why],
            &[larch, elm],
            &[larch, oak, why, elm],
            false,
        ),
        (
            "a title and a reason",
            &[oak],
            &[title],
            &[why],
            &[title, why],
            true,
        ),
        (
            "no reason on both sides",
            &[why],
            &[oak],
            &[title],
            &[oak, title],
            true,
        ),
        (
            "two titles for a reason",
            &[why],
            &[title_why],
            &[third_why],
            &[title_why, third_why],
            true,
        ),
        (
            "two first reasons",
            &[oak],
            &[why],
            &[other],
            &[why, other],
            true,
        ),
    ] {
        let [old, one, two] = [old, one, two].map(|lines| store(&[(JANE, &page(lines))]));
        for (this, other) in [(&one, &two), (&two, &one)] {
            let joined = join(&old, this, other);
            let jane = text(&joined.files, JANE);
            assert!(rests_on(jane, "stable", expected), "{what}\n{jane}");
            let waits = text(&joined.files, "unsettled.md");
            assert_eq!(waits.contains(JANE), is_clash, "{what}\n{waits}");
            assert_eq!(joined.both.contains(Path::new(JANE)), !is_clash, "{what}");
        }
    }
}

#[test]
fn a_reason_that_one_side_took_away_stays_in_a_line_of_the_other() {
    let (why, title_why) = (
        "- [Oak](../concepts/oak.md): the price",
        "- [Oak tree](../concepts/oak.md): the price",
    );
    let (oak, other) = (
        "- [Oak](../concepts/oak.md)",
        "- [Oak](../concepts/oak.md): the weight",
    );
    let page = |status, lines: &[&str]| {
        let verified = if status == "stable" { "2030-01-05" } else { "" };
        page_with(status, verified, "Rests on", lines)
    };
    // The lines of the side that takes the reason away, those of the other side and of the result,
    // whether `unsettled.md` names the page, and whether the other side changed the reasons.
    for (what, taker, keeper, expected, is_named, is_changed) in [
        (
            "the line stays as it was",
            &[oak][..],
            &[why][..],
            &[oak][..],
            false,
            false,
        ),
        (
            "the link gets another text",
            &[oak],
            &[title_why],
            &[oak, title_why],
            true,
            false,
        ),
        (
            "the line goes",
            &[],
            &[title_why],
            &[title_why],
            true,
            false,
        ),
        (
            "the reason changes",
            &[oak],
            &[other],
            &[oak, other],
            true,
            true,
        ),
        (
            "another line comes",
            &[oak],
            &[title_why, other],
            &[oak, title_why, other],
            true,
            true,
        ),
        (
            "the line goes, and another one comes",
            &[],
            &[title_why, other],
            &[title_why, other],
            true,
            true,
        ),
    ] {
        check(
            &format!("{what}, stable"),
            &[(JANE, &page("stable", &[why]))],
            &[(JANE, &page("stable", taker))],
            &[(JANE, &page("stable", keeper))],
            &|jane, _, waits| {
                rests_on(jane, "stable", expected) && waits.contains(JANE) == is_named
            },
        );
        // A yes counts only for words that the other side left alone.
        let status = if is_changed { "draft" } else { "stable" };
        check(
            &format!("{what}, and the owner confirms the item without the reason"),
            &[(JANE, &page("draft", &[why]))],
            &[(JANE, &page("stable", taker))],
            &[(JANE, &page("draft", keeper))],
            &|jane, _, waits| rests_on(jane, status, expected) && waits.contains(JANE) == is_named,
        );
        check(
            &format!("{what}, and the owner confirms the item with a reason"),
            &[(JANE, &page("draft", &[why]))],
            &[(JANE, &page("draft", taker))],
            &[(JANE, &page("stable", keeper))],
            &|jane, _, waits| rests_on(jane, "draft", expected) && waits.contains(JANE),
        );
    }
}

#[test]
fn a_relation_that_the_other_side_wrote_anew_stays_also_after_a_forget() {
    let (why, title_why) = (
        "- [Oak](../concepts/oak.md): the price",
        "- [Oak tree](../concepts/oak.md): the price",
    );
    let (oak, other) = (
        "- [Oak](../concepts/oak.md)",
        "- [Oak](../concepts/oak.md): the weight",
    );
    let title_other = "- [Oak tree](../concepts/oak.md): the weight";
    let page = |lines: &[&str]| page_with("stable", "2030-01-05", "Rests on", lines);
    let topic = erased(&[FORGET]);
    for (what, taker, expected) in [
        ("a forgotten reason", &[oak][..], &[oak, title_why][..]),
        ("a forgotten line", &[], &[title_why]),
        (
            "another reason for a forgotten one",
            &[other],
            &[other, title_why],
        ),
    ] {
        check(
            what,
            &[(JANE, &page(&[why]))],
            &[(JANE, &page(taker)), ("erased.md", &topic)],
            &[(JANE, &page(&[title_why]))],
            &|jane, _, waits| {
                rests_on(jane, "stable", expected) && waits.contains("forgot something")
            },
        );
    }
    // The lines before, on both sides and in the result.
    for (what, old, one, two, expected) in [
        (
            "a reason that one side changed",
            &[why][..],
            &[other][..],
            &[title_why][..],
            &[title_why, other][..],
        ),
        (
            "one reason of two",
            &[why, other],
            &[why, oak],
            &[title_why, title_other],
            &[title_why, oak, title_other],
        ),
        (
            "each side takes another reason away",
            &[why, other],
            &[title_other],
            &[title_why],
            &[title_why, title_other],
        ),
    ] {
        check(
            what,
            &[(JANE, &page(old))],
            &[(JANE, &page(one))],
            &[(JANE, &page(two))],
            &|jane, _, waits| rests_on(jane, "stable", expected) && waits.contains(JANE),
        );
    }
    // The side that forgot a topic wrote the link anew, so its line is the one that stays.
    let moved = page(&[]).replace("Use larch.", &format!("Use larch.\n\n{why}"));
    check(
        "a line that moved, and a forgotten topic of the other side",
        &[(JANE, &page(&[why]))],
        &[(JANE, &moved)],
        &[(JANE, &page(&[title_why])), ("erased.md", &topic)],
        &|jane, _, waits| rests_on(jane, "stable", &[title_why]) && waits.contains(JANE),
    );
    check(
        "a deleted page",
        &[(JANE, &page(&[why]))],
        &[],
        &[(JANE, &page(&[title_why]))],
        &|jane, _, waits| jane.contains(title_why) && waits.contains(JANE),
    );
}

/// A link without a reason stands on many pages, and each one is a relation of its own.
#[test]
fn a_link_that_one_page_loses_stays_on_the_other_pages() {
    let (oak, title) = (
        "- [Oak](../concepts/oak.md)",
        "- [Oak tree](../concepts/oak.md)",
    );
    let page = |lines: &[&str]| page_with("stable", "2030-01-05", "Rests on", lines);
    let changed = |lines: &[&str]| page(lines).replace("Use larch.", "Use elm.");
    let topic = erased(&[FORGET]);
    check(
        "one side forgets a link of Jane, and the other changes its text on both pages",
        &[(JANE, &page(&[oak])), (JOHN, &page(&[oak]))],
        &[
            (JANE, &page(&[])),
            (JOHN, &page(&[oak])),
            ("erased.md", &topic),
        ],
        &[(JANE, &page(&[title])), (JOHN, &page(&[title]))],
        &|_, john, waits| rests_on(john, "stable", &[title]) && !waits.contains(JOHN),
    );
    check(
        "one side deletes John and changes the link of Jane, and the other changes John",
        &[(JANE, &page(&[oak])), (JOHN, &page(&[oak]))],
        &[(JANE, &page(&[title]))],
        &[(JANE, &page(&[oak])), (JOHN, &changed(&[oak]))],
        &|jane, john, waits| {
            rests_on(jane, "stable", &[title])
                && rests_on(john, "stable", &[oak])
                && waits.contains(JOHN)
        },
    );
}

#[test]
fn two_links_in_a_section_for_one_are_named() {
    let kind = defaults::files()
        .into_iter()
        .find(|(path, _)| path.ends_with("person.toml"));
    let kind = String::from_utf8(kind.unwrap().1).unwrap()
        + "\n[[sections]]\nname = \"Mentor\"\nlines = \"relation\"\nabout = \"One person.\"\n";
    let kind = ("kinds/person.toml", kind.as_str());
    let (ann, bo, eve) = (
        "- [Ann](../people/ann.md)",
        "- [Bo](../people/bo.md)",
        "- [Eve](../people/eve.md)",
    );
    let reason = "- [Ann](../people/ann.md): she taught him";
    for (what, old, one, two, count, is_named) in [
        (
            "each side fills it",
            &[][..],
            &[ann][..],
            &[bo][..],
            2,
            true,
        ),
        ("each side replaces it", &[ann], &[bo], &[eve], 2, true),
        ("one file", &[], &[ann], &[reason], 2, true),
        ("one side fills it", &[], &[ann], &[], 1, false),
        ("one side breaks it", &[], &[ann, bo], &[], 2, false),
    ] {
        let page = |lines: &[&str]| page_with("stable", "", "Mentor", lines);
        // The other side changes something else too.
        let other = page(two).replace("Use larch.", "Use oak.");
        check(
            what,
            &[kind, (JANE, &page(old))],
            &[kind, (JANE, &page(one))],
            &[kind, (JANE, &other)],
            &|jane, _, waits| {
                jane.matches("](../people/").count() == count
                    && waits.contains("the section `Mentor`") == is_named
            },
        );
    }
}

#[test]
fn a_renamed_source_keeps_every_path_to_it() {
    let source = |what: &str| {
        format!("---\ntype: source\ntitle: {what}\ndescription: {what}\nx-kuma-body: notes\n---\n")
    };
    let (item, item2) = ("sources/2030-01-01-plan.md", "sources/2030-01-01-plan-2.md");
    // A field and links from the root and from the folder, one of them the source of a line.
    let own = "sources/2030-01-02-own.md";
    let newer = format!(
        "---\ntype: source\ntitle: Own\nstatus: deprecated\nsuperseded_by: /{item}\nx-kuma-body: notes\n---\n"
    );
    let page = format!(
        "{}\n## Rests on\n\n- [Plan](/{item}): the size\n",
        entries(&[&format!("- 2030-01-05 | Read {item} | [Plan](../{item})")])
    );
    let one = store(&[(item, &source("Mine")), (own, &newer), (JANE, &page)]);
    let two = store(&[(item, &source("Theirs"))]);
    let files = join(&store(&[]), &one, &two).files;
    assert_eq!(text(&files, item2), source("Mine"));
    assert_eq!(text(&files, own), newer.replace(item, item2));
    assert_eq!(
        text(&files, JANE),
        page.replace(&format!("(/{item})"), &format!("(/{item2})"))
            .replace(&format!("(../{item})"), &format!("(../{item2})"))
    );
}

#[test]
fn a_field_that_both_sides_changed_holds_the_version_of_the_remote() {
    let versions = ["A person", "A builder", "A `roofer`"];
    let [old, one, two] = versions.map(|summary| {
        store(&[(
            JANE,
            &Text {
                description: summary,
                ..Text::default()
            }
            .to_string(),
        )])
    });
    let files = join(&old, &one, &two).files;
    assert!(text(&files, JANE).contains("description: A `roofer`\n"));
    assert!(text(&files, "unsettled.md").contains("the other one was `A builder`."));
    let files = join(&old, &two, &one).files;
    assert!(text(&files, JANE).contains("description: A builder\n"));
    assert!(text(&files, "unsettled.md").contains("the other one was `` A `roofer` ``."));

    // Of two dates, the later one stands on its own.
    let days = ["2030-01-01", "2030-01-08", "2030-01-09"];
    let [old, one, two] = days.map(|verified| {
        Text {
            verified,
            ..Text::default()
        }
        .to_string()
    });
    check(
        "dates",
        &[(JANE, &old)],
        &[(JANE, &one)],
        &[(JANE, &two)],
        &|jane, _, waits| {
            jane.contains("verified: { by: \"human:owner\", at: 2030-01-09 }\n") && waits.is_empty()
        },
    );
}

#[test]
fn every_form_of_text_stays_as_written() {
    let page = |tail: &str| {
        format!(
            "---\ntitle: Jane\n---\n\nAn opening.\n\n### Small\n\n    code\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```sh\n- no line\n## no heading\n```\n\n<!-- a comment -->\n\n1. One\n2. Two\n\n   More of two.\n\n[link]\n\n[link]: https://example.com\n\n## Same\n\nFirst\n\n## Same\n\n{tail}"
        )
    };
    let turned = page("Second\n").replace(
        "1. One\n2. Two\n\n   More of two.\n\n[link]",
        "[link]\n\n1. One\n2. Two\n\n   More of two.",
    );
    check(
        "another order of the blocks",
        &[(JANE, &page("Second\n"))],
        &[(JANE, &page("Second\n"))],
        &[(JANE, &turned)],
        &|jane, _, waits| jane == turned && waits.is_empty(),
    );
    let (old, one) = (page("Second\n"), page("Second\n\n- Mine\n"));
    let two = page("Second\n").replace("An opening.", "Another opening.");
    let expected = one.replace("An opening.", "Another opening.");
    check(
        "a rich page",
        &[(JANE, &old)],
        &[(JANE, &one)],
        &[(JANE, &two)],
        &|jane, _, waits| jane == expected && waits.is_empty(),
    );
    // A section that both sides changed is put together again, block by block.
    let two = two.replace("[link]\n\n", "[link]\n\nA new one.\n\n");
    let one = one.replace("    code\n", "    code\n\n- A list\n");
    let expected = one
        .replace("An opening.", "Another opening.")
        .replace("[link]\n\n", "[link]\n\nA new one.\n\n");
    check(
        "a rich section",
        &[(JANE, &old)],
        &[(JANE, &one)],
        &[(JANE, &two)],
        &|jane, _, waits| jane == expected && waits.is_empty(),
    );
}

#[test]
fn a_file_that_is_no_page_is_joined_as_a_whole() {
    let kind = "kinds/person.toml";
    let base = store(&[("notes.csv", "a"), (kind, "a"), (JANE, "no fields")]);
    let with = |path: &str, text: Option<&str>| {
        let mut files = base.clone();
        files.remove(Path::new(path));
        files.extend(text.map(|text| (path.into(), File::written(text.to_owned()))));
        files
    };
    for path in ["notes.csv", kind, JANE] {
        for (what, this, other, expected, is_named) in [
            ("one side", Some("b"), Some(text(&base, path)), "b", false),
            (
                "the other side",
                Some(text(&base, path)),
                Some("c"),
                "c",
                false,
            ),
            ("both alike", Some("b"), Some("b"), "b", false),
            ("both", Some("b"), Some("c"), "c", true),
            ("deleted here", None, Some("c"), "c", true),
            ("deleted there", Some("b"), None, "b", true),
        ] {
            let files = join(&base, &with(path, this), &with(path, other)).files;
            assert_eq!(text(&files, path), expected, "{path}: {what}");
            let waits = text(&files, "unsettled.md");
            assert_eq!(waits.contains(path), is_named, "{path}: {what}: {waits}");
        }
        let mut forgetting = with(path, None);
        forgetting.insert("erased.md".into(), File::written(erased(&[FORGET])));
        for (this, other) in [
            (&forgetting, &with(path, Some("c"))),
            (&with(path, Some("c")), &forgetting),
        ] {
            let files = join(&base, this, other).files;
            assert!(!files.contains_key(Path::new(path)), "{path}");
            assert!(text(&files, "unsettled.md").contains(path));
        }
    }
}

#[test]
fn the_never_rules_of_both_sides_count() {
    let hashes = ["a", "b", "c", "d"].map(|digit| digit.repeat(64));
    let rules = |level: &str, allowed: &[usize]| {
        let allowed: Vec<String> = allowed
            .iter()
            .map(|&n| format!("\"{}\"", hashes[n]))
            .collect();
        format!(
            "store_format = 2\n\n# Mine.\n[never]\nsecrets = \"{level}\"\nallowed = [{}]\n",
            allowed.join(", ")
        )
    };
    for (old, one, two, result) in [
        (
            rules("block", &[0, 1]),
            rules("block", &[1, 2]),
            rules("block", &[0, 1, 3]),
            rules("block", &[1, 2, 3]),
        ),
        (
            rules("block", &[]),
            rules("warn", &[]),
            rules("block", &[0]),
            rules("block", &[0]),
        ),
        (
            rules("off", &[]),
            rules("warn", &[0]),
            rules("off", &[1]),
            rules("warn", &[0, 1]),
        ),
    ] {
        let [old, one, two] = [&old, &one, &two].map(|text| store(&[(".kuma.toml", text)]));
        for (this, other) in [(&one, &two), (&two, &one)] {
            let files = join(&old, this, other).files;
            assert_eq!(text(&files, ".kuma.toml"), result);
            assert_eq!(text(&files, "unsettled.md"), "");
        }
    }
}

#[test]
fn a_list_of_topics_or_of_open_points_is_only_added_to_and_taken_from() {
    let list = |lines: &[&str]| format!("---\ntitle: List\n---\n\n{}\n", lines.join("\n"));
    for path in ["erased.md", "unsettled.md"] {
        // Each side takes another line away and adds one.
        check(
            path,
            &[(path, &list(&[OAK, TEACHER, FOREMAN]))],
            &[(path, &list(&[FOREMAN, TEACHER, GUESS]))],
            &[(path, &list(&[OAK, FOREMAN, FORGET]))],
            &|_, _, _| true,
        );
        let [old, one, two] =
            [&[OAK, TEACHER][..], &[OAK], &[TEACHER]].map(|lines| store(&[(path, &list(lines))]));
        let joined = join(&old, &one, &two);
        let left = text(&joined.files, path);
        assert!(!left.contains(OAK) && !left.contains(TEACHER), "{left}");
        assert!(joined.notes.is_empty(), "{:?}", joined.notes);
        // Both settle the same line, and each has a new one.
        let [old, one, two] = [OAK, GUESS, FORGET].map(|line| store(&[(path, &list(&[line]))]));
        let joined = join(&old, &one, &two);
        let left = text(&joined.files, path);
        assert!(left.contains(GUESS) && left.contains(FORGET) && !left.contains(OAK));
        assert!(joined.notes.is_empty(), "{:?}", joined.notes);
        let [old, one, two] = [
            list(&[OAK, TEACHER, FOREMAN]),
            list(&[FOREMAN, TEACHER, GUESS]),
            list(&[OAK, FOREMAN, FORGET]),
        ]
        .map(|text| store(&[(path, &text)]));
        let joined = join(&old, &one, &two);
        let lines: BTreeSet<&str> = text(&joined.files, path).lines().skip(4).collect();
        assert_eq!(lines, BTreeSet::from([FOREMAN, GUESS, FORGET]), "{path}");
        assert!(joined.notes.is_empty(), "{:?}", joined.notes);
    }
    // A line that is there already does not come twice.
    let page = |summary| {
        Text {
            description: summary,
            ..Text::default()
        }
        .to_string()
    };
    let [old, one, two] = ["A", "B", "C"].map(|summary| store(&[(JANE, &page(summary))]));
    let waits = text(&join(&old, &one, &two).files, "unsettled.md").to_owned();
    let [old, one, two] = [old, one, two].map(|mut files| {
        files.insert("unsettled.md".into(), File::written(waits.clone()));
        files
    });
    assert_eq!(text(&join(&old, &one, &two).files, "unsettled.md"), waits);
}

#[test]
fn two_new_sources_under_one_name_both_stay() {
    let source = |what: &str, file: &str| {
        format!(
            "---\ntype: source\ntitle: {what}\nsummary: {what}\nresource: /{file}\nx-kuma-body: notes\n---\n"
        )
    };
    let (item, raw) = ("sources/2030-01-01-plan.md", "sources/2030-01-01-plan.pdf");
    let (item2, raw2) = (
        "sources/2030-01-01-plan-2.md",
        "sources/2030-01-01-plan-2.pdf",
    );
    let (item3, raw3) = (item2.replace("-2.", "-3."), raw2.replace("-2.", "-3."));
    let link = "- 2030-01-05 | Read [the plan](../sources/2030-01-01-plan.md) | [Plan](../sources/2030-01-01-plan.md)";
    let (mine, theirs) = (source("Mine", raw), source("Theirs", raw));
    let old = store(&[(raw2, "taken")]);
    let one = store(&[
        (raw2, "taken"),
        (item, &mine),
        (raw, "mine"),
        (JANE, &entries(&[link])),
    ]);
    let two = store(&[
        (raw2, "taken"),
        (item, &theirs),
        (raw, "theirs"),
        (JOHN, &entries(&[link])),
    ]);
    let joined = join(&old, &one, &two);
    let files = &joined.files;
    assert_eq!(
        (text(files, item), text(files, raw)),
        (theirs.as_str(), "theirs")
    );
    assert_eq!(text(files, &item3), mine.replace(raw, &raw3));
    assert_eq!(text(files, &raw3), "mine");
    assert_eq!(
        text(files, JANE),
        entries(&[&link.replace("plan.md", "plan-3.md")])
    );
    assert_eq!(text(files, JOHN), entries(&[link]));
    let named: Vec<&Path> = joined.notes.iter().map(|note| note.0.as_path()).collect();
    assert_eq!(named, [Path::new(&item3)]);

    // A raw file whose item has a name of its own gets a name alone.
    let own = "sources/2030-01-02-own.md";
    let one = store(&[(own, &mine), (raw, "mine")]);
    let two = store(&[(item, &theirs), (raw, "theirs")]);
    let files = join(&store(&[]), &one, &two).files;
    assert_eq!(text(&files, own), mine.replace(raw, raw2));
    assert_eq!((text(&files, raw), text(&files, raw2)), ("theirs", "mine"));

    // A link with a coded letter does not follow, so somebody has to look at it.
    let coded = entries(&["- 2030-01-05 | [It](../sources/2030-01-01-pl%61n.md) | owner"]);
    let one = store(&[(item, &mine), (raw, "mine"), (JANE, &coded)]);
    let files = join(&store(&[]), &one, &two).files;
    assert_eq!(text(&files, JANE), coded);
    assert!(text(&files, "unsettled.md").contains(JANE));
}

/// The lines of three pages: the index of the page, the one of the section, and the line.
type Lines = BTreeSet<(usize, usize, String)>;

const PATHS: [&str; 3] = [JANE, JOHN, "people/ann.md"];
const WORDS: [&str; 5] = [
    "Carpenter",
    "Is ill",
    "Paid the rent",
    "Likes larch",
    "Builds a shed",
];

/// Random numbers from a seed, which makes a failure repeat.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % limit
    }

    fn place(&mut self) -> (usize, usize) {
        (self.below(3), self.below(2))
    }

    fn line(&mut self) -> (usize, usize, String) {
        let (page, section) = self.place();
        let end = ["owner", "claude", "claude | proposed"][self.below(3)];
        let line = format!(
            "- 2030-01-0{} | {} | {end}",
            1 + self.below(9),
            WORDS[self.below(5)]
        );
        (page, section, line)
    }

    /// One to three changes: a line added, taken away, moved, dated anew or confirmed.
    fn edit(&mut self, lines: &Lines) -> Lines {
        let mut lines = lines.clone();
        for _ in 0..=self.below(3) {
            let any = lines.iter().nth(self.below(lines.len().max(1))).cloned();
            let change = self.below(6);
            let Some(old) = any.filter(|_| change > 0) else {
                lines.insert(self.line());
                continue;
            };
            lines.remove(&old);
            let (page, section, line) = old;
            let new = match change {
                1 | 2 => continue,
                3 => {
                    let (page, section) = self.place();
                    (page, section, line)
                }
                4 => {
                    let day = 1 + self.below(9);
                    (page, section, format!("- 2030-01-0{day}{}", &line[12..]))
                }
                _ => (page, section, line.replace(" | proposed", "")),
            };
            lines.insert(new);
        }
        lines
    }
}

fn files_with(lines: &Lines, forgets: bool) -> Tree {
    let pages = [0, 1, 2].map(|page| {
        let of = |section| {
            let here = lines
                .iter()
                .filter(|line| (line.0, line.1) == (page, section));
            here.map(|line| line.2.clone()).collect()
        };
        Text {
            entries: of(0),
            earlier: of(1),
            ..Text::default()
        }
        .to_string()
    });
    let topics = erased(if forgets { &[FORGET] } else { &[] });
    store(&[
        (PATHS[0], &pages[0]),
        (PATHS[1], &pages[1]),
        (PATHS[2], &pages[2]),
        ("erased.md", &topics),
    ])
}

fn lines_in(files: &Tree) -> Lines {
    let mut lines = Lines::new();
    for (page, path) in PATHS.iter().enumerate() {
        let (entries, earlier) = text(files, path).split_once("\n## Earlier\n").unwrap();
        for (section, part) in [entries, earlier].into_iter().enumerate() {
            for line in part.lines().filter(|line| line.starts_with("- ")) {
                let is_new = lines.insert((page, section, line.to_owned()));
                assert!(is_new, "a line stands twice in: {part}");
            }
        }
    }
    lines
}

fn words(line: &str) -> &str {
    line.split(" | ").nth(1).unwrap()
}

fn is_guess(line: &str) -> bool {
    line.ends_with("proposed")
}

/// The words of the lines, and only of the facts with `facts`.
fn all_words<'a>(
    lines: impl IntoIterator<Item = &'a (usize, usize, String)>,
    facts: bool,
) -> BTreeSet<&'a str> {
    let lines = lines
        .into_iter()
        .filter(|line| !facts || !is_guess(&line.2));
    lines.map(|line| words(&line.2)).collect()
}

/// Asserts what every join has to keep. The first of the `sides` forgot something with `forgets`.
fn assert_kept(base: &Lines, sides: [&Lines; 2], forgets: bool, result: &Lines, is_named: bool) {
    let what = format!("{base:?}\n{sides:?}\nforgets: {forgets}\n{result:?}");
    let [one, two] = sides;
    let kept = &(base & one) & two;
    assert!(
        result.is_superset(&kept),
        "a line that both keep is lost, {what}"
    );
    for (side, other) in [(one, two), (two, one)] {
        let taken = all_words(base.difference(other), false);
        for new in side.difference(base).filter(|new| !result.contains(*new)) {
            assert!(
                is_named && taken.contains(words(&new.2)),
                "{new:?} is lost, {what}"
            );
        }
        // One side answered the guess and the other took it away. Equal words elsewhere would hide
        // which line that was.
        for guess in base
            .difference(other)
            .filter(|line| is_guess(&line.2) && !side.contains(*line))
        {
            let is_same = |line: &&(usize, usize, String)| words(&line.2) == words(&guess.2);
            let is_only = base.iter().filter(is_same).count() == 1
                && !other.iter().any(|line| is_same(&line));
            let facts = all_words(result, true);
            assert!(
                !is_only || !facts.contains(words(&guess.2)),
                "{guess:?} is a fact, {what}"
            );
        }
    }
    if forgets {
        // A line that the side wrote again elsewhere or in another form was not forgotten.
        let written = all_words(one.difference(base), false);
        let gone = base.difference(one);
        let mut gone = gone.filter(|line| !written.contains(words(&line.2)));
        let back = gone.find(|line| result.contains(*line));
        assert_eq!(back, None, "a forgotten line is back, {what}");
    }
    let [before, one, two, after] = [base, one, two, result].map(|lines| all_words(lines, true));
    let lost = &(&(&before & &one) & &two) - &after;
    assert!(lost.is_empty() || is_named, "a fact is gone, {what}");
}

#[test]
fn no_random_join_breaks_a_rule_without_a_word() {
    let mut random = Random(11);
    let mut named = 0;
    for _ in 0..300 {
        let base: Lines = (0..random.below(12)).map(|_| random.line()).collect();
        let (one, two) = (random.edit(&base), random.edit(&base));
        let forgets = random.below(5) < 2;
        let old = files_with(&base, false);
        let sides = [files_with(&one, forgets), files_with(&two, false)];
        let joined = join(&old, &sides[0], &sides[1]);
        let result = lines_in(&joined.files);
        let is_named = !joined.notes.is_empty();
        named += usize::from(is_named);
        assert_kept(&base, [&one, &two], forgets, &result, is_named);

        let back = join(&old, &sides[1], &sides[0]);
        assert_eq!(
            lines_in(&back.files),
            result,
            "the direction matters: {base:?}\n{one:?}\n{two:?}"
        );
        assert_eq!(back.notes, joined.notes);
        for (this, other) in [(&sides[0], &old), (&old, &sides[0]), (&sides[0], &sides[0])] {
            let joined = join(&old, this, other);
            assert!(
                joined.notes.is_empty() && joined.files == sides[0],
                "{base:?}\n{one:?}"
            );
        }
    }
    assert!((30..270).contains(&named), "{named} joins named something");
}

#[test]
fn a_link_that_goes_from_one_page_and_comes_on_another_is_no_move() {
    let oak = "- [Oak](../concepts/oak.md)";
    let page = |lines: &[&str]| page_with("stable", "", "Rests on", lines);
    let topic = erased(&[FORGET]);
    check(
        "one side forgets the link of Jane, and the other gives John the same link",
        &[(JANE, &page(&[oak])), (JOHN, &page(&[]))],
        &[
            (JANE, &page(&[])),
            (JOHN, &page(&[])),
            ("erased.md", &topic),
        ],
        &[(JANE, &page(&[])), (JOHN, &page(&[oak]))],
        &|jane, john, _| rests_on(jane, "stable", &[]) && rests_on(john, "stable", &[oak]),
    );
    check(
        "each side takes the link from one page and gives it to another",
        &[(JANE, &page(&[oak])), (JOHN, &page(&[oak]))],
        &[(JANE, &page(&[])), (JOHN, &page(&[oak]))],
        &[(JANE, &page(&[oak])), (JOHN, &page(&[]))],
        &|jane, john, _| rests_on(jane, "stable", &[]) && rests_on(john, "stable", &[]),
    );
}

#[test]
fn the_later_time_of_two_changes_stays() {
    let page = |time: &str| {
        let line = format!("generated: {{ by: \"agent:claude\", at: {time} }}\nstatus:");
        Text::default().to_string().replace("status:", &line)
    };
    let [old, noon, evening] = [
        "2030-01-01",
        "\"2030-01-08T12:00:00Z\"",
        "\"2030-01-08T20:00:00Z\"",
    ]
    .map(page);
    check(
        "two times of one day",
        &[(JANE, &old)],
        &[(JANE, &noon)],
        &[(JANE, &evening)],
        &|jane, _, waits| jane == evening && waits.is_empty(),
    );
}

#[test]
fn a_day_that_somebody_chose_is_not_lost_without_a_word() {
    let page = |day: &str| {
        let line = format!("stale_after: {day}\nstatus:");
        Text::default().to_string().replace("status:", &line)
    };
    let [old, one, two] = ["2030-01-01", "2030-02-01", "2030-03-01"].map(page);
    check(
        "each side sets another day",
        &[(JANE, &old)],
        &[(JANE, &one)],
        &[(JANE, &two)],
        &|jane, _, waits| {
            (jane == one && waits.contains("2030-03-01"))
                || (jane == two && waits.contains("2030-02-01"))
        },
    );
}
