//! The text of a markdown file as a reader sees it: paragraphs, list items, rows, headings and code.

use pulldown_cmark::{CowStr, Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::page::body::{self, LinkForm};

/// What a block is, where its text alone does not tell.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    #[default]
    Text,
    /// A heading of any level.
    Heading,
    /// The first row of a table, which names its columns.
    TableHead,
    /// A block of code.
    Code,
}

/// A paragraph, list item, table row, heading or block of code, as a reader sees it.
#[derive(Debug, Default)]
pub(crate) struct Block {
    pub(crate) part: Part,
    /// The text without the addresses of links and without emphasis.
    pub(crate) text: String,
    /// The line that it starts on, counted from 1.
    pub(crate) line: usize,
    /// Its links, each with its form and its target as written.
    pub(crate) links: Vec<(LinkForm, String)>,
    /// Its level when it is a heading outside every list and quote.
    pub(crate) heading: Option<HeadingLevel>,
    /// Whether it holds a letter or a digit outside its links.
    pub(crate) says: bool,
}

/// Reads markdown into the blocks that a reader sees.
struct Reading {
    blocks: Vec<Block>,
    now: Block,
    /// The open lists, each with its first number when it is numbered.
    lists: Vec<Option<u64>>,
    quotes: usize,
    links: usize,
    code: bool,
    html: String,
}

fn blocks(text: &str) -> Vec<Block> {
    let mut reading = Reading {
        blocks: Vec::new(),
        now: Block::default(),
        lists: Vec::new(),
        quotes: 0,
        links: 0,
        code: false,
        html: String::new(),
    };
    let (mut line, mut at) = (1, 0);
    for (event, range) in Parser::new_ext(text, body::options()).into_offset_iter() {
        if range.start > at {
            line += text[at..range.start].matches('\n').count();
            at = range.start;
        }
        reading.take(event, line);
    }
    reading.end(None);
    reading.blocks
}

impl Reading {
    fn take(&mut self, event: Event, line: usize) {
        match event {
            Event::Start(tag) => self.start(&tag, line),
            Event::End(tag) => self.close(tag),
            Event::Text(text) | Event::Code(text) => self.push(&text, line),
            Event::InlineHtml(html) if !html.starts_with("<!--") => self.push(&html, line),
            Event::Html(html) => {
                self.begin(line);
                self.html.push_str(&html);
            }
            Event::SoftBreak | Event::HardBreak => self.now.text.push(' '),
            _ => {}
        }
    }

    fn start(&mut self, tag: &Tag, line: usize) {
        match tag {
            Tag::Link { .. } | Tag::Image { .. } => {
                self.begin(line);
                self.now.links.push(body::link_of(tag));
                self.links += 1;
            }
            Tag::Strikethrough => self.push(&CowStr::from("~~"), line),
            Tag::Emphasis | Tag::Strong | Tag::TableCell => {}
            Tag::Item => {
                self.end(None);
                self.begin(line);
                // The place in a list in a list decides what the item belongs to.
                let inner = "- ".repeat(self.lists.len().saturating_sub(1));
                self.now.text.push_str(&inner);
                if let Some(Some(number)) = self.lists.last() {
                    self.now.text.push_str(&number.to_string());
                    self.now.text.push_str(". ");
                }
            }
            tag => {
                // The first paragraph of an item goes on with its mark.
                if !(matches!(tag, Tag::Paragraph) && !self.lists.is_empty() && !self.now.says) {
                    self.end(None);
                }
                match tag {
                    Tag::List(first) => self.lists.push(*first),
                    Tag::BlockQuote(_) => self.quotes += 1,
                    Tag::CodeBlock(_) => {
                        self.code = true;
                        self.begin(line);
                    }
                    _ => {}
                }
            }
        }
    }

    fn close(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Link | TagEnd::Image => self.links -= 1,
            TagEnd::Strikethrough => self.now.text.push_str("~~"),
            TagEnd::Emphasis | TagEnd::Strong => {}
            TagEnd::TableCell => self.now.text.push_str(" | "),
            TagEnd::Heading(level) => {
                let outside = self.lists.is_empty() && self.quotes == 0;
                let part = if outside { Part::Heading } else { Part::Text };
                self.end_as(part, outside.then_some(level));
            }
            TagEnd::TableHead => self.end_as(Part::TableHead, None),
            TagEnd::HtmlBlock => {
                let html = std::mem::take(&mut self.html);
                let line = self.now.line;
                self.push(&body::COMMENTS.replace_all(&html, ""), line);
                self.end(None);
            }
            tag => {
                self.end(None);
                match tag {
                    TagEnd::List(_) => {
                        self.lists.pop();
                    }
                    TagEnd::BlockQuote(_) => self.quotes -= 1,
                    TagEnd::CodeBlock => self.code = false,
                    _ => {}
                }
            }
        }
    }

    fn begin(&mut self, line: usize) {
        if self.now.line == 0 {
            self.now.line = line;
        }
    }

    fn push(&mut self, text: &str, line: usize) {
        self.begin(line);
        self.now.text.push_str(text);
        self.now.says |= self.links == 0 && text.contains(char::is_alphanumeric);
    }

    /// Ends the block, and keeps it when it holds any text.
    fn end(&mut self, heading: Option<HeadingLevel>) {
        let part = if self.code { Part::Code } else { Part::Text };
        self.end_as(part, heading);
    }

    fn end_as(&mut self, part: Part, heading: Option<HeadingLevel>) {
        let mut block = std::mem::take(&mut self.now);
        block.heading = heading;
        block.part = part;
        // The line breaks and the spaces of code are part of it.
        if !self.code {
            block.text = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        // A link without a text still points to something. A `##` heading of only such links opens no
        // section.
        let points = !block.links.is_empty() && heading != Some(HeadingLevel::H2);
        if !block.text.is_empty() || points {
            self.blocks.push(block);
        }
    }
}

/// A part of a dated line as a reader sees it, so that a link or an emphasis that is added changes
/// no word.
pub(crate) fn visible(part: &str) -> String {
    // Inside its line, a part that starts with `-` or `#` is no list item and no heading.
    let blocks = blocks(&format!("| {part}"));
    let texts: Vec<String> = blocks.into_iter().map(|block| block.text).collect();
    texts.join(" ")
}

/// The same without the mark in front, for a part that a person reads.
pub(crate) fn seen(part: &str) -> String {
    let text = visible(part);
    text.strip_prefix('|').unwrap_or(&text).trim().to_owned()
}

/// The text without its comments. What looks like one inside code is text.
pub(crate) fn without_comments(text: &str) -> String {
    if !text.contains("<!--") {
        return text.to_owned();
    }
    let mut kept = String::new();
    let mut at = 0;
    for (event, range) in Parser::new_ext(text, body::options()).into_offset_iter() {
        if matches!(&event, Event::InlineHtml(html) | Event::Html(html) if html.starts_with("<!--"))
            && range.start >= at
        {
            kept.push_str(&text[at..range.start]);
            // The rest of the line can follow a comment in the same piece of HTML.
            let html = &text[range.clone()];
            kept.push_str(&body::COMMENTS.replace_all(html, ""));
            at = range.end;
        }
    }
    kept.push_str(&text[at..]);
    kept
}

/// The blocks of a file whose body starts on `body_line`, each with the `##` heading above it. Their
/// lines count from the start of the file, and such a heading stands in its own section.
pub(crate) fn sections(text: &str, body_line: usize) -> Vec<(String, Block)> {
    let mut section = String::new();
    blocks(body::after_fields(text, body_line))
        .into_iter()
        .map(|mut block| {
            block.line += body_line - 1;
            if block.heading == Some(HeadingLevel::H2) {
                section.clone_from(&block.text);
            }
            (section.clone(), block)
        })
        .collect()
}
