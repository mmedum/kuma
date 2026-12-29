//! Relations: the lines of a section with `lines = "relation"`, each a link to another item, and the
//! line of a history item that links to its page.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::page::body::{self, Body, Item, Link, LinkForm};
use crate::page::document::{Document, Index};
use crate::page::files;
use crate::page::finding::{Finding, Rule};
use crate::page::front_matter;
use crate::page::kinds::{Kinds, Relations};
use crate::page::link;
use crate::page::relation::{self, Relation};
use crate::store::files::Files;

const FORM: &str =
    "`- [Title](../folder/name.md)`, or `- [Title](../folder/name.md): what the link is for`";

/// The relation of a list item, which stands at the top of its list.
fn read(doc: &Document, item: &Item) -> Option<Relation> {
    if item.depth > 0 || item.below.is_some() {
        return None;
    }
    relation::read(link::folder_of(&doc.path), &item.text)
}

/// The sections for relations of the kind of `doc`, each with its heading.
fn sections(doc: &Document) -> impl Iterator<Item = (&str, &Relations)> {
    let sections = doc.kind().into_iter().flat_map(|kind| &kind.sections);
    sections.filter_map(|section| Some((section.name.as_str(), section.relations.as_ref()?)))
}

/// K033 and K003: a section for relations holds something else than its links, more of them than it
/// may, or none although an item must have one.
pub(crate) fn form(doc: &Document) -> Vec<Finding> {
    let Some(body) = doc.readable_body() else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for (name, relations) in sections(doc) {
        let invalid = |line, message| doc.finding(line, Rule::InvalidRelation, message);
        let blocks = body.blocks.iter().filter(|block| block.section == name);
        findings.extend(blocks.map(|block| {
            invalid(
                block.line,
                format!(
                    "the section \"{name}\" holds only links, each as {FORM}; move {} to another section",
                    block.what
                ),
            )
        }));
        let items: Vec<&Item> = relation::items(body, name).collect();
        findings.extend(
            items
                .iter()
                .filter(|item| read(doc, item).is_none())
                .map(|item| {
                    invalid(
                        item.line,
                        format!(
                            "a line under \"{name}\" is one link to a file in the store: {FORM}"
                        ),
                    )
                }),
        );
        if let (false, Some(second)) = (relations.list, items.get(1)) {
            findings.push(invalid(
                second.line,
                format!("the section \"{name}\" holds one link; ask the owner which one is right when two machines wrote one each"),
            ));
        }
        if relations.required && items.is_empty() {
            let heading = body.headings.iter().find(|heading| heading.text == name);
            findings.push(doc.finding(
                heading.map_or(1, |heading| heading.line),
                Rule::MissingField,
                format!("the section \"{name}\" is missing or has no link; write {FORM}"),
            ));
        }
    }
    findings
}

/// K006: a relation names no file, or a file of the wrong kind.
pub(crate) fn missing_targets(doc: &Document, index: &Index) -> Vec<Finding> {
    let (Some(kind), Some(body)) = (doc.kind(), doc.readable_body()) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for (name, relations) in sections(doc) {
        for item in relation::items(body, name) {
            let Some(relation) = read(doc, item) else {
                continue;
            };
            let found = index.kind_of(&relation.target);
            // The path is left out, because it may hold a secret.
            let message = if !index.files.contains(&relation.target) {
                format!(
                    "a link under \"{name}\" names no file in the store; correct it, or delete the line when the file was deleted"
                )
            } else if !relations.target.accepts(kind, found, false) {
                format!(
                    "a link under \"{name}\" names {}",
                    relations.target.describe(kind)
                )
            } else {
                continue;
            };
            findings.push(doc.finding(item.line, Rule::MissingPath, message));
        }
    }
    findings
}

/// The links that are relations, which [`missing_targets`] reads. A link in the words after one is
/// an ordinary link.
pub(crate) fn links<'a>(doc: &Document, body: &'a Body) -> Vec<&'a Link> {
    let mut links = Vec::new();
    for (name, _) in sections(doc) {
        for item in relation::items(body, name).filter(|item| read(doc, item).is_some()) {
            links.extend(body.links.iter().find(|link| {
                link.form == LinkForm::Markdown && (item.line..=item.last_line).contains(&link.line)
            }));
        }
    }
    links
}

/// The first paragraph of a history item above its headings, with its line, when nothing but dated
/// lines stands there otherwise.
pub(crate) fn opening_line(doc: &Document) -> Option<(usize, String)> {
    doc.kind().filter(|kind| kind.is_history())?;
    let block = doc.body.as_ref()?.blocks.first()?;
    if !block.section.is_empty() || block.what != body::PARAGRAPH {
        return None;
    }
    let lines = doc.text.lines().skip(block.line - 1);
    let lines: Vec<&str> = lines
        .map(str::trim)
        .take_while(|line| !line.is_empty())
        .collect();
    Some((block.line, lines.join(" ")))
}

/// K033: a history item does not start with the line that links to its page. The field `page`
/// names the page for Kuma, and the link shows it to every reader.
pub(crate) fn link_to_page(doc: &Document, index: &Index) -> Vec<Finding> {
    let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) else {
        return Vec::new();
    };
    let page = fm.text("page").and_then(link::in_field);
    // A path that names no file is K006's.
    let Some(page) = page.filter(|page| kind.is_history() && index.files.contains(page)) else {
        return Vec::new();
    };
    let opening = opening_line(doc);
    let named = opening.as_ref().and_then(|(_, text)| {
        let (target, rest) = link::at_start(text.strip_prefix("Older lines of ")?)?;
        link::resolve(link::folder_of(&doc.path), target).filter(|_| rest == ".")
    });
    if named == Some(page) {
        return Vec::new();
    }
    let line = opening.map_or(fm.body_line, |(line, _)| line);
    vec![doc.finding(
        line,
        Rule::InvalidRelation,
        "a history item starts with one line that links to the page in `x-kuma-page`, above the first heading: `Older lines of [Jane Doe](../people/jane-doe.md).`".to_owned(),
    )]
}

/// A relation that a save takes away: the item that held it, its section and the file that it named.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Left {
    pub(crate) path: PathBuf,
    pub(crate) section: String,
    pub(crate) target: PathBuf,
}

/// The relations that the `changed` files held in `last` and hold no more in `files`. One to a file
/// that the store no longer holds goes with that file, and those of a deleted item with the item.
///
/// A relation is still there when its target is new in another section of the item. A link in any
/// other item hides nothing, because it can be a relation of its own.
pub(crate) fn left(last: &Files, files: &Files, changed: &[PathBuf]) -> Vec<Left> {
    let (earlier, kinds) = (last.kinds(), files.kinds());
    let mut left = Vec::new();
    for path in changed.iter().filter(|path| files.file(path).is_some()) {
        let (old, new) = (held(last, &earlier, path), held(files, &kinds, path));
        let added = &new - &old;
        let is_moved = |target: &PathBuf| added.iter().any(|(_, new)| new == target);
        let gone = (&old - &new).into_iter();
        let gone = gone.filter(|(_, target)| files.file(target).is_some() && !is_moved(target));
        left.extend(gone.map(|(section, target)| Left {
            path: path.clone(),
            section,
            target,
        }));
    }
    left
}

/// The relations of one version of an item, each as its section and its target.
type Held = BTreeSet<(String, PathBuf)>;

fn held(files: &Files, kinds: &Kinds, path: &Path) -> Held {
    let read = || {
        let (kind, text) = (files::kind_of(path, kinds)?, files.text(path)?);
        let body = body::below(text, &front_matter::parse(text).ok()?);
        let names = kind.sections.iter().map(|section| &section.name);
        let names = names.filter(|name| kind.relations(name).is_some());
        let held = names.flat_map(|name| {
            let targets = relation::targets(path, &body, name).into_iter();
            targets.map(|target| (name.clone(), target))
        });
        Some(held.collect())
    };
    read().unwrap_or_default()
}
