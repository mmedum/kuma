//! Linked text: each paragraph and list item links to the items that it rests on.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::page::blocks::{self, Block, Part};
use crate::page::body::LinkForm;
use crate::page::document::{self, Document, Index, is_linked};
use crate::page::files::Place;
use crate::page::finding::{Finding, Rule};
use crate::page::front_matter;

/// What a paragraph starts with that has no source: general knowledge of Claude, or a gap.
const NO_SOURCE: &str = "No source:";

/// K028: a paragraph or a list item of linked text rests on no other item, or links to a file that
/// the store does not hold.
pub(crate) fn unlinked_text(doc: &Document, index: &Index) -> Vec<Finding> {
    let (Some(kind), Ok(fields)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    // The block of code after a text belongs to it.
    let mut above = false;
    for (section, block) in blocks::sections(&doc.text, fields.body_line) {
        if !is_linked(kind, &section) {
            above = false;
            continue;
        }
        let is_title = matches!(block.part, Part::Heading | Part::TableHead);
        if block.part == Part::Code && above {
            continue;
        }
        above = !is_title;
        // Without a letter or a digit outside its links, only a block with links says something.
        if !block.says && block.links.is_empty() {
            continue;
        }
        let needs_no_link = is_title || has_no_source(&block.text);
        if let Some(message) = problem(doc, index, &block.links, needs_no_link) {
            findings.push(doc.finding(block.line, Rule::UnlinkedText, message.to_owned()));
        }
    }
    findings
}

/// The files that a block of the item at `path` links to.
pub(crate) fn targets(path: &Path, block: &Block) -> BTreeSet<PathBuf> {
    let folder = path.parent().unwrap_or_else(|| Path::new(""));
    let links = block.links.iter();
    links
        .filter_map(|(_, target)| document::resolve_link(folder, target))
        .collect()
}

/// What is wrong with a block that has these links. The path of a link is left out, because it may
/// hold a secret.
fn problem(
    doc: &Document,
    index: &Index,
    links: &[(LinkForm, String)],
    needs_no_link: bool,
) -> Option<&'static str> {
    let folder = doc.path.parent().unwrap_or_else(|| Path::new(""));
    let mut supported = needs_no_link;
    for (form, target) in links {
        match document::resolve_link(folder, target) {
            Some(path) if !index.files.contains(&path) => {
                return Some(
                    "this text links to a file that the store does not hold; correct the link, or rewrite the text without what it took from that file",
                );
            }
            Some(path) => {
                supported |= *form == LinkForm::Markdown
                    && path != doc.path
                    && matches!(index.places.get(&path), Some(Place::Item(_)))
                    && !index.unconfirmed.contains(&path);
            }
            None => {}
        }
    }
    (!supported).then_some(
        "this text needs a link to the item that it rests on, such as `[Larch article](../sources/2026-12-01-larch-article.md)`; its own page and an item that the owner has not confirmed do not count. Start it with `No source:` when nothing in the store says it",
    )
}

/// Whether the text of a block, after the mark of a list item, starts with [`NO_SOURCE`].
fn has_no_source(text: &str) -> bool {
    let text = text.trim_start_matches("- ");
    let unnumbered = text
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .strip_prefix(". ");
    unnumbered.unwrap_or(text).starts_with(NO_SOURCE)
}

/// The sources that a topic page linked to in `old` and not in `new`, because a rewrite can drop a
/// point without a trace.
pub(crate) fn sources_left(path: &Path, old: &str, new: &str) -> BTreeSet<PathBuf> {
    let sources = |text: &str| -> BTreeSet<PathBuf> {
        let line = front_matter::parse(text).map_or(1, |fields| fields.body_line);
        blocks::sections(text, line)
            .iter()
            .flat_map(|(_, block)| targets(path, block))
            .filter(|target| target.starts_with("sources"))
            .collect()
    };
    sources(old).difference(&sources(new)).cloned().collect()
}
