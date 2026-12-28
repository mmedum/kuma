//! A page as its parts: its fields, its sections and their blocks, each as written. A join takes or
//! leaves them, and a save puts dated lines in their order.

use std::ops::Range;

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::page::kinds::{Kind, Lines};
use crate::page::{body, front_matter, line};

/// A page, cut into parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Page {
    /// The lines of the field block, by key.
    pub fields: Vec<(String, String)>,
    /// The sections in file order, first the text before the first heading.
    pub sections: Vec<Section>,
    /// Everything below the field block.
    body: String,
}

/// A `##` heading and what stands below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Section {
    /// The text of the heading, empty before the first one, and how many sections above it have the
    /// same text.
    pub name: Name,
    /// The heading as written.
    pub heading: String,
    /// Each item of a list, and each other block, such as a paragraph or a table.
    pub blocks: Vec<String>,
    /// The blocks with everything between them.
    text: String,
}

/// What tells the sections of a page apart.
pub(crate) type Name = (String, usize);

impl Page {
    /// Cuts a text into its parts. `None` when its field block cannot be read.
    pub(crate) fn read(text: &str) -> Option<Page> {
        let front = front_matter::parse(text).ok()?;
        let lines: Vec<&str> = text.lines().collect();
        let fields = front.fields.iter();
        let fields = fields.map(|field| (field.key.clone(), lines[field.line - 1].to_owned()));
        let body = body::after_fields(text, front.body_line);
        Some(Page {
            fields: fields.collect(),
            sections: sections(body),
            body: body.to_owned(),
        })
    }

    /// The line of this field.
    pub(crate) fn field(&self, key: &str) -> Option<&String> {
        let mut fields = self.fields.iter();
        fields.find(|field| field.0 == key).map(|field| &field.1)
    }

    pub(crate) fn section(&self, name: &Name) -> Option<&Section> {
        self.sections.iter().find(|section| section.name == *name)
    }
}

/// The text of an item with its dated lines in the order that its kind declares, or `None` when
/// they stand so already. A section that holds anything else keeps its order.
pub(crate) fn in_order(text: &str, kind: &Kind) -> Option<String> {
    let page = Page::read(text)?;
    let mut is_sorted = true;
    let sections = page.sections.iter().map(|section| {
        let mut blocks = section.blocks.clone();
        let declared = kind.section(&section.name.0);
        let declared =
            declared.filter(|one| matches!(one.lines, Lines::Dated | Lines::Commitments));
        if let Some(declared) = declared
            && blocks.iter().all(|block| line::date_of(block).is_some())
        {
            declared
                .order
                .sort(&mut blocks, |block| line::date_of(block));
        }
        is_sorted &= blocks == section.blocks;
        (section.name.clone(), section.heading.clone(), blocks)
    });
    let sections: Vec<(Name, String, Vec<String>)> = sections.collect();
    (!is_sorted).then(|| write(&page.fields, &sections, &[&page]))
}

/// The value in the line of a field.
pub(crate) fn value(line: &str) -> &str {
    line.split_once(':').map_or("", |(_, value)| value.trim())
}

/// The text of a page with these fields, and these sections with their headings and blocks. What
/// stands as in one of the `versions` keeps the form that it has there.
pub(crate) fn write(
    fields: &[(String, String)],
    sections: &[(Name, String, Vec<String>)],
    versions: &[&Page],
) -> String {
    let mut text = String::from("---\n");
    for (_, line) in fields {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("---\n");
    let is_like = |section: &Section, (_, heading, blocks): &(Name, String, Vec<String>)| {
        section.heading == *heading && section.blocks == *blocks
    };
    let is_whole = |page: &&&Page| {
        page.sections.len() == sections.len()
            && page
                .sections
                .iter()
                .zip(sections)
                .all(|(a, b)| is_like(a, b))
    };
    if let Some(page) = versions.iter().find(is_whole) {
        text.push_str(&page.body);
        return text;
    }
    for section in sections {
        let (name, heading, blocks) = section;
        let mut same = versions.iter().filter_map(|page| page.section(name));
        let written = same.find(|known| is_like(known, section));
        let below = written.map_or_else(|| spaced(blocks), |known| known.text.clone());
        for part in [heading, &below] {
            if !part.is_empty() {
                text.push('\n');
                text.push_str(part);
                text.push('\n');
            }
        }
    }
    text
}

/// The blocks below each other: the items of one list without an empty line between them.
fn spaced(blocks: &[String]) -> String {
    let mut text = String::new();
    let mut last = None;
    for block in blocks {
        let marker = marker(block);
        if !text.is_empty() {
            text.push_str(if marker.is_some() && marker == last {
                "\n"
            } else {
                "\n\n"
            });
        }
        text.push_str(block);
        last = marker;
    }
    text
}

/// The character that marks a list item: `-`, `*`, `+`, or the one after its number.
fn marker(block: &str) -> Option<char> {
    let mut events = Parser::new_ext(block, body::options());
    matches!(events.next(), Some(Event::Start(Tag::List(_)))).then_some(())?;
    block.trim_start().chars().find(|c| !c.is_ascii_digit())
}

/// How much of a page new blocks can take over: 0 when all are list items, 2 when one is a heading,
/// because what follows a heading or a new list belongs to it.
pub(crate) fn reach<'a>(blocks: impl Iterator<Item = &'a str>) -> u8 {
    let reach = |block: &str| match Parser::new_ext(block, body::options()).next() {
        Some(Event::Start(Tag::Heading { .. })) => 2,
        _ => u8::from(marker(block).is_none()),
    };
    blocks.map(reach).max().unwrap_or(0)
}

/// Every name in the `lists`, once. The first `present` of them are the sides, and an older version
/// can follow. The names stand in the order of the side that gave them another one, or that alone
/// changed them. One that this side lacks comes after the name that it follows in its own list.
pub(crate) fn merged<T: PartialEq + Clone>(lists: &[Vec<T>], present: usize) -> Vec<T> {
    let mut lists: Vec<&Vec<T>> = lists.iter().collect();
    let old = lists.get(present).copied();
    let is_old = |name: &T| old.is_some_and(|old| old.contains(name));
    if let ([this, other], [old]) = lists.split_at_mut(present) {
        let change = |side: &Vec<T>| {
            let kept = side.iter().filter(|name| old.contains(name));
            let is_kept = |name: &&T| side.contains(name);
            (!kept.eq(old.iter().filter(is_kept)), side != *old)
        };
        if change(other) > change(this) {
            std::mem::swap(this, other);
        }
    }
    let mut names: Vec<T> = Vec::new();
    for list in lists {
        let mut next = 0;
        for name in list {
            next = 1 + if let Some(index) = names.iter().position(|known| known == name) {
                index
            } else {
                // What replaced this one stands here, and what follows this one follows that too.
                if is_old(name) && names.get(next).is_some_and(|new| !is_old(new)) {
                    next += 1;
                }
                names.insert(next, name.clone());
                next
            };
        }
    }
    names
}

fn sections(body: &str) -> Vec<Section> {
    let mut sections = vec![(String::new(), String::new(), 0..0)];
    let mut blocks: Vec<Vec<String>> = vec![Vec::new()];
    for (range, heading) in top_blocks(body) {
        if let Some(name) = heading {
            sections.push((
                name,
                body[range.clone()].trim().to_owned(),
                range.end..range.end,
            ));
            blocks.push(Vec::new());
        } else if let (Some(section), Some(blocks)) = (sections.last_mut(), blocks.last_mut()) {
            section.2.end = range.end;
            blocks.push(body[range].trim_end().to_owned());
        }
    }
    let mut seen: Vec<String> = Vec::new();
    let sections = sections.into_iter().zip(blocks);
    sections
        .map(|((name, heading, text), blocks)| {
            let above = seen.iter().filter(|known| **known == name).count();
            seen.push(name.clone());
            let text = body[text].trim_end();
            let empty = text.len() - text.trim_start().len();
            // The spaces in front of the first line belong to it.
            let start = text[..empty].rfind('\n').map_or(0, |at| at + 1);
            Section {
                name: (name, above),
                heading,
                blocks,
                text: text[start..].to_owned(),
            }
        })
        .collect()
}

/// The range of each list item and each other block outside every list and quote, with the text of a
/// `##` heading. What the parser gives no event for, such as the address of a link, is a block too.
fn top_blocks(body: &str) -> Vec<(Range<usize>, Option<String>)> {
    let mut found: Vec<(Range<usize>, Option<String>)> = Vec::new();
    let mut depth = 0;
    let mut heading = None;
    for (event, range) in Parser::new_ext(body, body::options()).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                match tag {
                    Tag::Heading {
                        level: HeadingLevel::H2,
                        ..
                    } if depth == 0 => heading = Some(String::new()),
                    Tag::Item if depth == 1 => found.push((range, None)),
                    Tag::List(_) => {}
                    _ if depth == 0 => found.push((range, None)),
                    _ => {}
                }
                depth += 1;
            }
            Event::End(tag) => {
                depth -= 1;
                if depth == 0
                    && matches!(tag, TagEnd::Heading(_))
                    && let Some(name) = heading.take()
                {
                    found.push((range, Some(name.trim().to_owned())));
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some(name) = &mut heading {
                    name.push_str(&text);
                }
            }
            Event::Rule if depth == 0 => found.push((range, None)),
            _ => {}
        }
    }
    let mut blocks = Vec::new();
    let mut end = 0;
    for (range, heading) in found {
        // The spaces that make a line code stand before the range.
        let line = body[..range.start].rfind('\n').map_or(0, |at| at + 1);
        let is_empty = body[line..range.start].trim().is_empty();
        let start = if is_empty { line.max(end) } else { range.start };
        add_rest(body, end..start, &mut blocks);
        end = range.end;
        blocks.push((start..end, heading));
    }
    add_rest(body, end..body.len(), &mut blocks);
    blocks
}

/// Adds what stands between two blocks, when that is more than empty lines.
fn add_rest(body: &str, rest: Range<usize>, blocks: &mut Vec<(Range<usize>, Option<String>)>) {
    let text = &body[rest.clone()];
    if !text.trim().is_empty() {
        let start = rest.end - text.trim_start().len();
        blocks.push((start..rest.end, None));
    }
}

/// The keys of the fields of all versions, of which the first `present` are the sides.
pub(crate) fn keys(versions: &[&Page], present: usize) -> Vec<String> {
    let of = |page: &&Page| page.fields.iter().map(|field| field.0.clone()).collect();
    let lists: Vec<Vec<String>> = versions.iter().map(of).collect();
    merged(&lists, present)
}

/// The names of the sections of all versions, of which the first `present` are the sides.
pub(crate) fn names(versions: &[&Page], present: usize) -> Vec<Name> {
    let of = |page: &&Page| page.sections.iter().map(|one| one.name.clone()).collect();
    let lists: Vec<Vec<Name>> = versions.iter().map(of).collect();
    merged(&lists, present)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::{defaults, kinds};

    /// The text of an item with these sections.
    fn page(sections: &str) -> String {
        format!(
            "---\ntitle: Jane\n---\n\nAn opening.\n\n{sections}\n## Topics\n\n- 2030-01-01 | a\n- 2030-01-09 | b\n"
        )
    }

    #[test]
    fn dated_lines_go_in_the_order_of_their_section() {
        let kinds = kinds::load(&defaults::files());
        for (kind, written, expected) in [
            (
                "person",
                "## Agreed\n\n- 2030-01-01 | One | owner\n- 2030-01-03 | Three | owner\n  - more of three\n- 2030-01-02 | Two | owner\n",
                Some(
                    "## Agreed\n\n- 2030-01-03 | Three | owner\n  - more of three\n- 2030-01-02 | Two | owner\n- 2030-01-01 | One | owner\n",
                ),
            ),
            // Two lines of one day keep their order, so a second save changes nothing.
            (
                "person",
                "## Agreed\n\n- 2030-01-02 | Two | owner\n- 2030-01-01 | b | owner\n- 2030-01-01 | a | owner\n",
                None,
            ),
            (
                "person",
                "## Agreed\n\n- 2030-01-01 | One | owner\n- <!-- by phone -->2030-01-02 | Two | owner\n",
                Some(
                    "## Agreed\n\n- <!-- by phone -->2030-01-02 | Two | owner\n- 2030-01-01 | One | owner\n",
                ),
            ),
            // A commitment goes by the day on which it was made.
            (
                "project",
                "## Commitments\n\n- 2030-01-01 | done 2030-01-09 | One | owner\n- 2030-01-02 | open | Two | owner\n",
                Some(
                    "## Commitments\n\n- 2030-01-02 | open | Two | owner\n- 2030-01-01 | done 2030-01-09 | One | owner\n",
                ),
            ),
            // The soonest check comes first.
            (
                "concept",
                "## Check again\n\n- 2030-03-01 | The noise | owner\n- 2030-02-01 | The price | owner\n",
                Some(
                    "## Check again\n\n- 2030-02-01 | The price | owner\n- 2030-03-01 | The noise | owner\n",
                ),
            ),
            // The check refuses this paragraph, and moving lines around it would hide its place.
            (
                "person",
                "## Agreed\n\n- 2030-01-01 | One | owner\n\nA text.\n\n- 2030-01-02 | Two | owner\n",
                None,
            ),
        ] {
            let kind = kinds.kinds.iter().find(|found| found.name == kind).unwrap();
            let sorted = in_order(&page(written), kind);
            assert_eq!(sorted, expected.map(page), "{written}");
        }
    }
}
