//! The word beside a person on the map, such as "Sam's sister".

use crate::page::blocks;
use crate::page::document::Document;
use crate::page::kinds::{Kind, Lines};
use crate::page::line::Line;
use crate::page::link;
use crate::text;

/// The kind of a person, whose page says first what the person is to the owner.
pub(crate) const PERSON: &str = "person";
/// The most characters of a word, so that it fits under a name.
const LIMIT: usize = 34;

/// What a person is, in a few words.
pub(crate) struct Word {
    pub(crate) text: String,
    /// Whether it names the owner.
    pub(crate) near: bool,
}

/// What the first dated section of a person says first about the owner, or else says first. A line that
/// waits for a yes, or that only its source says, does not count.
pub(crate) fn of(document: &Document, owner: &str) -> Option<Word> {
    let kind: &Kind = document.kind().filter(|kind| kind.name == PERSON)?;
    let mut sections = kind.sections.iter();
    let section = sections.find(|section| section.lines == Lines::Dated)?;
    let folder = link::folder_of(&document.path);
    let items = document.body.iter().flat_map(|body| &body.items);
    let lines: Vec<String> = items
        .filter(|item| item.section == section.name)
        .filter_map(|item| Line::read(folder, &item.section, &item.text))
        .filter(Line::is_unmarked)
        .map(|line| blocks::seen(&line.about().join(" | ")))
        .collect();
    let first = match owner {
        "the owner" => owner,
        _ => owner.split(' ').next().unwrap_or(owner),
    };
    word(&lines, first)
}

/// The first of these lines that names the owner by `name`, or else the first of all.
fn word(lines: &[String], name: &str) -> Option<Word> {
    let mut thoughts = lines.iter().map(|line| thought(line));
    let near = thoughts.clone().find(|thought| names(thought, name));
    Some(Word {
        near: near.is_some(),
        text: text::cut(near.or_else(|| thoughts.next())?, LIMIT),
    })
}

/// The first thing that a line says. What follows can be about somebody else, as in "Husband of Ann,
/// Sam's sister".
fn thought(line: &str) -> &str {
    let signs = [
        ',', ';', ':', '(', '|', '—', '，', '、', '；', '：', '（', '。',
    ];
    // These signs also stand inside a word, such as "co-owner", so there the spaces count.
    let spaced = [". ", " - ", " – ", " / "].map(|sign| line.find(sign));
    let ends = spaced.into_iter().chain([line.find(signs)]).flatten();
    let first = &line[..ends.min().unwrap_or(line.len())];
    first.trim().trim_end_matches('.')
}

/// Whether `line` names the owner by `name`, as a word of its own. A script without upper and lower
/// case, such as Japanese, often writes no space after a name, so there any place counts.
fn names(line: &str, name: &str) -> bool {
    let is_letter = |next: Option<char>| {
        next.is_some_and(|sign| sign.is_lowercase() || sign.is_uppercase() || sign.is_numeric())
    };
    let is_at = |at: usize, long: usize| {
        !is_letter(line[..at].chars().next_back()) && !is_letter(line[at + long..].chars().next())
    };
    line.match_indices(name)
        .any(|(at, _)| is_at(at, name.len()))
        || (name == "the owner" && line.starts_with("The owner") && is_at(0, name.len()))
}

#[cfg(test)]
mod tests {
    use super::{names, word};

    #[test]
    fn a_word_is_the_first_thought_of_a_line() {
        for (line, expected) in [
            ("Sam's sister", "Sam's sister"),
            ("The aunt of Sam, a sister of Ann", "The aunt of Sam"),
            ("Works at Acme. Left in May", "Works at Acme"),
            (
                "Somebody Sam knows from the market near the harbor",
                "Somebody Sam knows from the…",
            ),
            (
                "Друг достопримечательностейигородов",
                "Друг достопримечательностейигородо…",
            ),
            ("渡辺さんの友達", "渡辺さんの友達"),
            ("Husband of Eve — Sam's sister", "Husband of Eve"),
            ("Husband of Eve—Sam's sister", "Husband of Eve"),
            ("Husband of Eve – Sam's sister", "Husband of Eve"),
            ("Husband of Eve - Sam's sister", "Husband of Eve"),
            ("Wife of Tom / Sam's sister", "Wife of Tom"),
            ("Sam's co-owner", "Sam's co-owner"),
            ("田中さんの夫、渡辺さんの友達", "田中さんの夫"),
        ] {
            let found = word(&[line.to_owned()], "Nobody").unwrap();
            assert_eq!((found.text.as_str(), found.near), (expected, false));
        }
    }

    #[test]
    fn a_line_brings_a_person_near_the_owner_only_by_the_first_thing_that_it_says() {
        for (lines, expected) in [
            (
                &["Husband of Ann, Sam's sister"][..],
                ("Husband of Ann", false),
            ),
            (&["Works at Acme", "Friend of Sam"], ("Friend of Sam", true)),
            // The name can stand after the cut.
            (
                &["Colleague at the harbor office of Sam"],
                ("Colleague at the harbor office of…", true),
            ),
        ] {
            let lines: Vec<String> = lines.iter().map(|&line| line.to_owned()).collect();
            let found = word(&lines, "Sam").unwrap();
            assert_eq!((found.text.as_str(), found.near), expected, "{lines:?}");
        }
        assert!(word(&[], "Sam").is_none());
    }

    #[test]
    fn the_owner_is_named_only_by_a_word_of_its_own() {
        for (line, expected) in [
            ("Sam's sister", true),
            ("A friend of Sam", true),
            ("Sells Samples", false),
            ("Knows Osam", false),
        ] {
            assert_eq!(names(line, "Sam"), expected, "{line}");
        }
        for (line, name, expected) in [
            ("The owner's sister", "the owner", true),
            ("A friend of the owner", "the owner", true),
            ("The ownership of the shed", "the owner", false),
            ("渡辺さんの友達", "渡辺", true),
            ("田中さんの友達", "渡辺", false),
        ] {
            assert_eq!(names(line, name), expected, "{line}");
        }
    }
}
