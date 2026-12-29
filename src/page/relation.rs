//! A relation: a list item that starts with a link to another file, and can say after a colon what
//! the link is for. The heading of its section gives the kind of the relation.

use std::path::{Path, PathBuf};

use crate::page::blocks::without_comments;
use crate::page::body::{Body, Item};
use crate::page::link;

/// The section that names the item whose place this one takes.
pub(crate) const REPLACES: &str = "Replaces";

/// One relation, read from a list item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Relation {
    /// The file that the link names, as a path from the store root. The text of the link never
    /// counts, because it only repeats a title.
    pub(crate) target: PathBuf,
    /// The words after the link, or empty.
    pub(crate) reason: String,
}

/// Reads the text of a list item in a file of `folder`: `- [Title](../folder/name.md)`, with
/// `: reason` after it when there is one. `None` for any other form.
pub(crate) fn read(folder: &Path, text: &str) -> Option<Relation> {
    let text = without_comments(text);
    let (target, rest) = link::at_start(text.trim().strip_prefix("- ")?.trim_start())?;
    let words = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    // A keyboard for Chinese or Japanese writes a wide colon, which takes no space after it.
    let after_colon = words.strip_prefix(": ").or_else(|| {
        let reason = words.strip_prefix('：')?.trim_start();
        (!reason.is_empty()).then_some(reason)
    });
    let reason = if rest.is_empty() {
        String::new()
    } else {
        after_colon?.to_owned()
    };
    Some(Relation {
        target: link::resolve(folder, target)?,
        reason,
    })
}

/// The list items of the section with this heading, in the order of the file.
pub(crate) fn items<'a>(body: &'a Body, section: &str) -> impl Iterator<Item = &'a Item> {
    let items = body.items.iter();
    items.filter(move |item| item.section == section)
}

/// The files that the relations under this heading name in the file at `path`.
pub(crate) fn targets(path: &Path, body: &Body, section: &str) -> Vec<PathBuf> {
    let folder = link::folder_of(path);
    items(body, section)
        .filter_map(|item| read(folder, &item.text))
        .map(|relation| relation.target)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Relation, read};

    #[test]
    fn a_relation_is_a_link_with_an_optional_reason() {
        for (text, expected) in [
            ("- [Shed](../projects/shed.md)", Some("")),
            (
                "- [Shed](/projects/shed.md): it   needs a door",
                Some("it needs a door"),
            ),
            (
                "- [Shed](../projects/shed.md): see [Oak](../concepts/oak.md)",
                Some("see [Oak](../concepts/oak.md)"),
            ),
            ("- [Shed](../projects/shed.md) <!-- old -->", Some("")),
            (
                "- [Shed](../projects/shed.md)：needs a door",
                Some("needs a door"),
            ),
            (
                "- [Shed](../projects/shed.md)： needs a door",
                Some("needs a door"),
            ),
            ("- [Shed](../projects/shed.md)：", None),
            ("- [Shed](../projects/shed.md) needs a door", None),
            ("- [Shed](../projects/shed.md):", None),
            ("- The [Shed](../projects/shed.md)", None),
            ("- projects/shed.md", None),
            ("- [Shed](https://example.org/shed.md)", None),
        ] {
            let relation = expected.map(|reason| Relation {
                target: PathBuf::from("projects/shed.md"),
                reason: reason.to_owned(),
            });
            assert_eq!(read(Path::new("facts"), text), relation, "{text}");
        }
    }
}
