//! Why an item points to another one, in the words of the store.

use std::path::PathBuf;

use serde::Serialize;

use crate::page::blocks;
use crate::page::document::{Document, Pointer, targets};
use crate::page::kind::{CommitmentState, is_date};
use crate::page::line::Line;
use crate::page::link;
use crate::page::relation;
use crate::text;

/// The most characters of a reason, so that a card beside a page stays small.
const LIMIT: usize = 160;

/// Why one item points to another.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Reason {
    /// The words of the store, or empty when only the section or the field says it.
    pub(crate) text: String,
    /// The mark of the line that holds the link, such as `proposed`, or `done` or `dropped` for a
    /// commitment that is settled; empty for any other fact.
    pub(crate) mark: String,
    /// The name of the section or of the field that holds the link.
    pub(crate) place: String,
}

/// Each file that `document` points to, with the reason. One that is given twice stands once.
pub(crate) fn of(document: &Document) -> Vec<(PathBuf, Reason)> {
    let mut found = Vec::new();
    for pointer in targets(document) {
        let reason = reason(document, &pointer);
        if !found
            .iter()
            .any(|(path, known)| *path == pointer.path && *known == reason)
        {
            found.push((pointer.path, reason));
        }
    }
    found
}

fn reason(document: &Document, pointer: &Pointer) -> Reason {
    let place = pointer.place.strip_prefix("## ");
    let place = place.unwrap_or(&pointer.place).to_owned();
    let folder = link::folder_of(&document.path);
    let items = document.body.iter().flat_map(|body| &body.items);
    let item = items
        .rev()
        .find(|item| (item.line..=item.last_line).contains(&pointer.line));
    // A field has its own line above the body, so no list item holds it.
    let Some(item) = item else {
        return Reason {
            text: text::cut(&pointer.text, LIMIT),
            mark: String::new(),
            place,
        };
    };
    let line = Line::read(folder, &item.section, &item.text).filter(|line| is_date(line.date()));
    if let Some(line) = line {
        return Reason {
            text: text::cut(&blocks::seen(&line.about().join(" | ")), LIMIT),
            mark: mark_of(&line),
            place: item.section.clone(),
        };
    }
    let relation = relation::read(folder, &item.text);
    let text = relation.filter(|relation| relation.target == pointer.path);
    Reason {
        text: text.map_or_else(
            || text::cut(&pointer.text, LIMIT),
            |relation| text::cut(&blocks::seen(&relation.reason), LIMIT),
        ),
        mark: String::new(),
        place,
    }
}

/// The mark of a line, or else how its commitment ended.
fn mark_of(line: &Line) -> String {
    let ended = match line.state() {
        Some(Ok(CommitmentState::Done)) => "done",
        Some(Ok(CommitmentState::Dropped)) => "dropped",
        _ => "",
    };
    let mark = Some(line.marked()).filter(|mark| !mark.is_empty());
    mark.unwrap_or(ended).to_owned()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Reason, of};
    use crate::page::document::Document;
    use crate::page::kinds::Kinds;

    #[test]
    fn a_reason_is_what_the_store_says_around_the_link() {
        let long = "word ".repeat(40);
        for (line, text, mark) in [
            (
                "- 2026-12-20 | See [Ann](ann.md) about it | owner",
                "See Ann about it",
                "",
            ),
            (
                "- 2026-12-20 | open | Ask [Ann](ann.md) | owner",
                "Ask Ann",
                "",
            ),
            (
                "- 2026-12-20 | done 2026-12-22 | Ask [Ann](ann.md) | owner",
                "Ask Ann",
                "done",
            ),
            (
                "- 2026-12-20 | dropped 2026-12-22 | Ask [Ann](ann.md) | owner",
                "Ask Ann",
                "dropped",
            ),
            (
                "- 2026-12-20 | done 2026-12-22 | Ask [Ann](ann.md) | claude | proposed",
                "Ask Ann",
                "proposed",
            ),
            (
                "- 2026-12-20 | Knows [Ann](ann.md) | claude | proposed",
                "Knows Ann",
                "proposed",
            ),
            (
                "- 2026-12-20 | It is dry | [Ann](ann.md) | claimed",
                "It is dry",
                "claimed",
            ),
            ("- [Ann](ann.md): the *size* of it", "the size of it", ""),
            ("- [Ann](ann.md)", "", ""),
            (
                "Larch lasts, says [Ann](ann.md).",
                "Larch lasts, says Ann.",
                "",
            ),
            (
                &format!("- [Ann](ann.md): {long}"),
                &format!("{}…", "word ".repeat(32).trim_end()),
                "",
            ),
            (
                &format!("- [Ann](ann.md): Kuma {}", "木".repeat(160)),
                &format!("Kuma {}…", "木".repeat(155)),
                "",
            ),
        ] {
            let page = format!("---\ntitle: Sam\n---\n\n## Notes\n\n{line}\n");
            let page = Document::new("people/sam.md".into(), page, true, &Kinds::default());
            let expected = Reason {
                text: text.to_owned(),
                mark: mark.to_owned(),
                place: "Notes".to_owned(),
            };
            assert_eq!(
                of(&page),
                [(PathBuf::from("people/ann.md"), expected)],
                "{line}"
            );
        }
    }
}
