//! The body of a markdown file as a `CommonMark` reader sees it: headings, links and list items.
//!
//! The rules read the body through `pulldown-cmark`, so that code, HTML comments and every form
//! of heading, list and link count as a markdown renderer shows them.

use std::ops::Range;
use std::sync::LazyLock;

use pulldown_cmark::{Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd};
use regex::Regex;

use crate::page::front_matter::FrontMatter;

/// A heading and the line that it starts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heading {
    /// The line, counted from 1 in the whole file.
    pub line: usize,
    /// The level: 1 for `#` or a title underlined with `=`.
    pub level: HeadingLevel,
    /// The text, without the markers and the spaces around it.
    pub text: String,
}

/// The form of a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkForm {
    /// A markdown link: inline, reference or autolink.
    Markdown,
    /// An image.
    Image,
    /// A link in double brackets, such as `[[Jane Doe]]`.
    DoubleBracket,
}

/// A link and the section that holds it. An HTML `<a href>` counts as a markdown link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    /// The line, counted from 1 in the whole file.
    pub line: usize,
    /// The text of the nearest `##` heading above, or empty before the first one.
    pub section: String,
    /// The form of the link.
    pub form: LinkForm,
    /// Where a markdown link or an image points, as written; empty for an HTML link.
    pub target: String,
}

/// A list item, nested or not, and the section that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    /// The line of the list marker, counted from 1 in the whole file.
    pub line: usize,
    /// The last of the item's own lines, counted in the same way.
    pub last_line: usize,
    /// The text of the nearest `##` heading above, or empty before the first one.
    pub section: String,
    /// The item's own lines from its marker on, trimmed and joined with spaces, without the
    /// lists nested in it.
    pub text: String,
    /// How deep the item is nested: 0 for an item of a top-level list.
    pub depth: usize,
    /// The line of the first text that the item holds below a list nested in it, if any.
    pub below: Option<usize>,
}

/// A block outside every list, such as a paragraph or a table, and the section that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    /// The line that the block starts on, counted from 1 in the whole file.
    pub line: usize,
    /// The text of the nearest `##` heading above, or empty before the first one.
    pub section: String,
    /// What the block is, such as "a paragraph", for a message.
    pub what: &'static str,
}

impl Block {
    fn new(line: usize, section: &str, what: &'static str) -> Block {
        Block {
            line,
            section: section.to_owned(),
            what,
        }
    }
}

/// What a message calls a paragraph.
pub(crate) const PARAGRAPH: &str = "a paragraph";

/// What the rules read in a body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Body {
    /// Every heading, in file order.
    pub headings: Vec<Heading>,
    /// Every link and image, in file order.
    pub links: Vec<Link>,
    /// Every list item, in file order.
    pub items: Vec<Item>,
    /// Every block outside the lists, except `##` headings and HTML comments.
    pub blocks: Vec<Block>,
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static HTML_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<a\s[^>]*\bhref\s*=").expect("a valid pattern"));

/// A comment. `<!-->` and `<!--->` are whole ones.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
pub(crate) static COMMENTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--(?:-?>|.*?-->)").expect("a valid pattern"));

/// The markdown that a store holds beyond `CommonMark`.
pub(crate) fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_WIKILINKS
}

/// Reads the body of `text` below its field block.
pub(crate) fn below(text: &str, fields: &FrontMatter) -> Body {
    let body = after_fields(text, fields.body_line);
    read(text, text.len() - body.len())
}

/// The text below the field block, when the body starts on `body_line`.
pub(crate) fn after_fields(text: &str, body_line: usize) -> &str {
    let fields = text.split_inclusive('\n').take(body_line - 1);
    &text[fields.map(str::len).sum()..]
}

/// Reads the body of `text`, which starts at byte `start`.
pub(crate) fn read(text: &str, start: usize) -> Body {
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(index, _)| index + 1))
        .collect();
    let line_of = |offset: usize| line_starts.partition_point(|&line_start| line_start <= offset);
    let body = &text[start..];
    let mut result = Body::default();
    let mut section = String::new();
    let mut heading: Option<(HeadingLevel, usize, String)> = None;
    let mut links_before_heading = 0;
    let mut items: Vec<(Range<usize>, String, usize)> = Vec::new();
    let mut list_ranges: Vec<Range<usize>> = Vec::new();
    let mut lists = 0_usize;
    // Lists, quotes, tables and the like that are open: a block inside one is part of it.
    let mut containers = 0_usize;
    for (event, range) in Parser::new_ext(body, options()).into_offset_iter() {
        let line = line_of(start + range.start);
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                if containers == 0 && level != HeadingLevel::H2 {
                    result.blocks.push(Block::new(line, &section, "a heading"));
                }
                heading = Some((level, line, String::new()));
                links_before_heading = result.links.len();
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, line, name)) = heading.take() {
                    // An inline comment leaves a space at the end of the text before it.
                    let text = name.trim().to_owned();
                    if level == HeadingLevel::H2 {
                        section.clone_from(&text);
                        // A link inside the heading belongs to the section that it opens.
                        for link in &mut result.links[links_before_heading..] {
                            link.section.clone_from(&text);
                        }
                    }
                    result.headings.push(Heading { line, level, text });
                }
            }
            Event::Text(part) | Event::Code(part) => {
                if let Some((_, _, name)) = heading.as_mut() {
                    name.push_str(&part);
                }
            }
            Event::Start(ref tag @ (Tag::Link { .. } | Tag::Image { .. })) => {
                let (mut form, mut target) = link_of(tag);
                if form == LinkForm::DoubleBracket
                    && let Some(address) = address_after(&body[range.end..])
                {
                    (form, target) = (LinkForm::Markdown, address.to_owned());
                }
                result.links.push(Link {
                    line,
                    section: section.clone(),
                    form,
                    target,
                });
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                for _ in HTML_LINK.find_iter(&html) {
                    result.links.push(Link {
                        line,
                        section: section.clone(),
                        form: LinkForm::Markdown,
                        target: String::new(),
                    });
                }
            }
            Event::Start(Tag::Item) => {
                items.push((range, section.clone(), lists.saturating_sub(1)));
            }
            Event::Start(Tag::List(_)) => {
                list_ranges.push(range);
                lists += 1;
                containers += 1;
            }
            Event::End(TagEnd::List(_)) => {
                lists -= 1;
                containers -= 1;
            }
            Event::Start(tag) => {
                if containers == 0
                    && let Some(what) = block_name(&tag, &body[range.clone()])
                {
                    result.blocks.push(Block::new(line, &section, what));
                }
                if is_container(&tag) {
                    containers += 1;
                }
            }
            Event::End(tag) if is_container_end(tag) => containers -= 1,
            Event::Rule if containers == 0 => {
                result.blocks.push(Block::new(line, &section, "a rule"));
            }
            _ => {}
        }
    }
    result.items = own_items(body, &items, &list_ranges, &|offset| {
        line_of(start + offset)
    });
    result
}

/// The list items with their own text, without the lists nested in them.
fn own_items(
    body: &str,
    items: &[(Range<usize>, String, usize)],
    lists: &[Range<usize>],
    line_of: &dyn Fn(usize) -> usize,
) -> Vec<Item> {
    let mut result = Body::default();
    for (range, section, depth) in items {
        let (range, section, depth) = (range.clone(), section.clone(), *depth);
        let nested: Vec<&Range<usize>> = lists
            .iter()
            .filter(|list| list.start > range.start && list.start < range.end)
            .collect();
        let own_end = nested.first().map_or(range.end, |list| list.start);
        let own = body[range.start..own_end].trim_end();
        let text = own
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        result.items.push(Item {
            line: line_of(range.start),
            last_line: line_of(range.start + own.len().saturating_sub(1)),
            section,
            text,
            depth,
            below: text_below(body, &nested, range.end).map(line_of),
        });
    }
    result.items
}

/// Where the first text starts that stands after one of the lists `nested` in an item, and before
/// the item ends. The lists go in file order, and one can stand inside another.
fn text_below(body: &str, nested: &[&Range<usize>], item_end: usize) -> Option<usize> {
    let mut end = nested.first()?.end;
    let later = nested.iter().skip(1).map(|list| (list.start, list.end));
    for (next, next_end) in later.chain([(item_end, item_end)]) {
        let gap = body.get(end..next).unwrap_or("");
        if !is_comment(gap) {
            let mut text = gap.trim_start();
            while let Some(comment) = COMMENTS.find(text).filter(|found| found.start() == 0) {
                text = text[comment.end()..].trim_start();
            }
            return Some(end + gap.len() - text.len());
        }
        end = end.max(next_end);
    }
    None
}

/// The form and the target of a link or an image.
pub(crate) fn link_of(tag: &Tag<'_>) -> (LinkForm, String) {
    match tag {
        Tag::Link {
            link_type: LinkType::WikiLink { .. },
            dest_url,
            ..
        }
        | Tag::Image {
            link_type: LinkType::WikiLink { .. },
            dest_url,
            ..
        } => (LinkForm::DoubleBracket, dest_url.to_string()),
        Tag::Image { dest_url, .. } => (LinkForm::Image, dest_url.to_string()),
        // The parser gives the address of `<jane@example.com>` without its scheme.
        Tag::Link {
            link_type: LinkType::Email,
            dest_url,
            ..
        } => (LinkForm::Markdown, format!("mailto:{dest_url}")),
        Tag::Link { dest_url, .. } => (LinkForm::Markdown, dest_url.to_string()),
        _ => (LinkForm::Markdown, String::new()),
    }
}

/// The web address in round brackets at the start of `rest`, as after `[[1]]` in a text with
/// numbered sources.
fn address_after(rest: &str) -> Option<&str> {
    let address = rest.strip_prefix('(')?.split([')', ' ', '\n']).next()?;
    address.contains("://").then_some(address)
}

/// What a block that starts with `tag` is, for a message, if the rules count it.
fn block_name(tag: &Tag<'_>, source: &str) -> Option<&'static str> {
    match tag {
        Tag::Paragraph => Some(PARAGRAPH),
        Tag::BlockQuote(_) => Some("a quote"),
        Tag::CodeBlock(_) => Some("a code block"),
        Tag::Table(_) => Some("a table"),
        Tag::HtmlBlock if !is_comment(source) => Some("HTML"),
        _ => None,
    }
}

/// Whether a text holds nothing but HTML comments, which a renderer does not show.
fn is_comment(html: &str) -> bool {
    COMMENTS.replace_all(html, "").trim().is_empty()
}

/// Whether a block of this kind holds other blocks or lines that are part of it.
fn is_container(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph | Tag::BlockQuote(_) | Tag::CodeBlock(_) | Tag::Table(_) | Tag::HtmlBlock
    )
}

/// Whether an end event closes a block that `is_container` counts.
fn is_container_end(tag: TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Paragraph
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::Table
            | TagEnd::HtmlBlock
    )
}

#[cfg(test)]
mod tests {
    use pulldown_cmark::HeadingLevel;

    use super::{LinkForm, read};

    #[test]
    fn reads_headings_in_every_form_and_skips_code_and_comments() {
        let text = "intro\n   # Indented\n\nUnderlined\n===\n\n## Entries ##\n\n````md\n```\n# in code\n````\n\n<!--\n# in a comment\n-->\n";
        let body = read(text, 6);
        let found: Vec<(usize, HeadingLevel)> =
            body.headings.iter().map(|h| (h.line, h.level)).collect();
        assert_eq!(
            found,
            vec![
                (2, HeadingLevel::H1),
                (4, HeadingLevel::H1),
                (7, HeadingLevel::H2)
            ]
        );
    }

    #[test]
    fn reads_items_with_their_section_and_own_text() {
        let text = "## Entries ##\n\n- 2026-12-01 | a\n  wrapped | owner\n  - nested\n* star\n\n1. numbered\n";
        let body = read(text, 0);
        let found: Vec<(usize, &str, &str)> = body
            .items
            .iter()
            .map(|item| (item.line, item.section.as_str(), item.text.as_str()))
            .collect();
        assert_eq!(
            found,
            vec![
                (3, "Entries", "- 2026-12-01 | a wrapped | owner"),
                (5, "Entries", "- nested"),
                (6, "Entries", "* star"),
                (8, "Entries", "1. numbered"),
            ]
        );
    }

    #[test]
    fn a_level_two_heading_names_the_section() {
        let text = "## `Entries` <!-- note -->\n\n### Older\n\n- a\n\n# Title\n\n- b\n";
        let body = read(text, 0);
        let sections: Vec<&str> = body
            .items
            .iter()
            .map(|item| item.section.as_str())
            .collect();
        assert_eq!(sections, vec!["Entries", "Entries"]);
    }

    #[test]
    fn reads_each_link_form() {
        let text = "## Related\n\n[a](a.md) [b][1] ![c](c.png) [[d]] `[[e]]` ![[f]] <a href=\"g.md\">g</a>\n\n[1]: b.md\n";
        let found: Vec<(usize, LinkForm)> = read(text, 0)
            .links
            .iter()
            .map(|link| (link.line, link.form))
            .collect();
        assert_eq!(
            found,
            vec![
                (3, LinkForm::Markdown),
                (3, LinkForm::Markdown),
                (3, LinkForm::Image),
                (3, LinkForm::DoubleBracket),
                (3, LinkForm::DoubleBracket),
                (3, LinkForm::Markdown)
            ]
        );
    }
}
