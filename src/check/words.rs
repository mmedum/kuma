//! The words of the facts outside the dated lines, which change only with the owner's yes (D-42).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pulldown_cmark::{CowStr, Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::page::body::{self, LinkForm};
use crate::page::document;
use crate::page::files::{self, Place};
use crate::page::front_matter::{FrontMatter, Value};
use crate::page::kinds::{FieldType, Kind, Kinds, Lines};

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
    heading: Option<HeadingLevel>,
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

/// The text without its comments. What looks like one inside code is text.
pub(crate) fn without_comments(text: &str) -> String {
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

/// What tells which words of a file are facts.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Reader<'a> {
    /// No words outside the dated lines, as in the core.
    Nothing,
    /// The kind of the item.
    Kind(&'a Kind),
    /// A source item.
    Source,
    /// An item whose kind is not known: all of its words.
    Unknown,
}

impl<'a> Reader<'a> {
    /// The reader of the file at this path from the store root. Without the kinds, every item
    /// counts with all of its words.
    pub(crate) fn of(path: &Path, kinds: Option<&'a Kinds>) -> Reader<'a> {
        if path.starts_with("sources") {
            return Reader::Source;
        }
        match files::place(path, kinds.unwrap_or(&Kinds::default())) {
            Place::Item(index) => {
                kinds.map_or(Reader::Unknown, |kinds| Reader::Kind(&kinds.kinds[index]))
            }
            Place::NoKind => Reader::Unknown,
            _ => Reader::Nothing,
        }
    }
}

/// How the words of a file count.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Guard {
    #[default]
    Nothing,
    /// The item is one statement, such as a decision or a fact.
    Statement,
    /// A page: its sections without dated lines, and its fields.
    Page,
    /// The raw text and the raw file of a source.
    Source,
}

/// The words of one version of a file that change only with a yes.
#[derive(Debug, Default, Clone)]
pub(crate) struct Words {
    guard: Guard,
    status: Option<String>,
    replaced_by: Option<PathBuf>,
    /// What the item replaces.
    replaces: Option<PathBuf>,
    /// Whether its kind has a field for what the item replaces, or is not known.
    names_replaced: bool,
    /// The values of the fields, each with its key.
    fields: BTreeSet<(String, String)>,
    /// The text of each section, block by block.
    texts: BTreeMap<String, Vec<String>>,
}

/// What a commit does to the words of one file.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Change {
    /// Words that went away.
    pub(crate) gone: usize,
    /// Words that are new or changed, and a `status` that stops being `current`.
    pub(crate) changed: usize,
}

/// The fields that hold no words of an item whose kind is not known.
const NO_WORDS: [&str; 7] = [
    "created", "origin", "status", "type", "updated", "verified", "sha256",
];

impl Words {
    /// Reads the words of a file, in which `dated` holds the line that each dated line starts on.
    pub(crate) fn read(
        text: &str,
        front_matter: &FrontMatter,
        dated: &[usize],
        reader: Reader,
    ) -> Words {
        let (guard, kind) = match reader {
            Reader::Source => (Guard::Source, None),
            Reader::Kind(kind) if kind.page => (Guard::Page, Some(kind)),
            // The lines of a history item have their own rules, because they move there and back.
            Reader::Kind(kind) if !kind.is_history() => (Guard::Statement, Some(kind)),
            Reader::Kind(_) | Reader::Nothing => (Guard::Nothing, None),
            Reader::Unknown => (Guard::Statement, None),
        };
        let path = |key: &str| front_matter.text(key).map(PathBuf::from);
        let mut words = Words {
            guard,
            status: front_matter.text("status").map(str::to_owned),
            replaced_by: path("replaced_by"),
            replaces: path("replaces"),
            names_replaced: kind.is_none_or(|kind| kind.field("replaces").is_some()),
            ..Words::default()
        };
        match guard {
            Guard::Nothing => {}
            Guard::Source => words.read_source(text, front_matter),
            Guard::Statement | Guard::Page => {
                words.read_fields(front_matter, kind);
                words.read_texts(text, front_matter.body_line, dated, kind);
            }
        }
        words
    }

    /// The raw text of a source, and the hash that stands for its raw file. Notes are no raw text.
    fn read_source(&mut self, text: &str, front_matter: &FrontMatter) {
        if let Some(hash) = front_matter.text("sha256") {
            self.fields.insert(("sha256".to_owned(), hash.to_owned()));
        }
        if !document::holds_notes(front_matter) {
            let raw = after_fields(text, front_matter.body_line).trim();
            if !raw.is_empty() {
                self.texts.insert(String::new(), vec![raw.to_owned()]);
            }
        }
    }

    fn read_fields(&mut self, front_matter: &FrontMatter, kind: Option<&Kind>) {
        for field in &front_matter.fields {
            let Value::Text(value) = &field.value else {
                continue;
            };
            let key = field.key.as_str();
            let holds_words = match (kind, kind.and_then(|kind| kind.field(key))) {
                (_, Some(declared)) => {
                    matches!(declared.field_type, FieldType::Text | FieldType::Date)
                }
                // Claude keeps the title and the summary of a page in step with its lines.
                (Some(_), None) => {
                    self.guard == Guard::Statement && matches!(key, "title" | "summary")
                }
                (None, None) => {
                    !NO_WORDS.contains(&key)
                        && Path::new(value).extension().is_none_or(|end| end != "md")
                }
            };
            if holds_words {
                self.fields
                    .insert((key.to_owned(), value.trim().to_owned()));
            }
        }
    }

    fn read_texts(&mut self, text: &str, body_line: usize, dated: &[usize], kind: Option<&Kind>) {
        for (section, block) in sections(text, body_line) {
            let declared = kind.and_then(|kind| kind.section(&section));
            if block.heading == Some(HeadingLevel::H2) {
                // A heading that the kind does not name says something itself.
                if declared.is_none() {
                    self.add_text(&section, format!("## {section}"));
                }
                continue;
            }
            // Linked text says what the linked items say, and is no fact itself.
            if declared.is_some_and(|section| section.lines == Lines::Linked) {
                continue;
            }
            // The dated lines have their own rules, and a link alone is no statement.
            let is_dated = dated.contains(&block.line);
            let is_heading = block.heading.is_some() && !block.text.is_empty();
            if !is_dated && (block.says || is_heading) {
                self.add_text(&section, block.text);
            }
        }
    }

    fn add_text(&mut self, section: &str, text: String) {
        self.texts.entry(section.to_owned()).or_default().push(text);
    }

    /// A `status` that is missing counts as `current`, because nothing says that the item waits.
    fn is_current(&self) -> bool {
        matches!(self.status.as_deref(), None | Some("current"))
    }

    /// Whether this version, which is `replaced`, names a `current` item of the commit that
    /// replaces the item at `path`.
    fn is_replaced(&self, path: &Path, files: &[Pair]) -> bool {
        self.status.as_deref() == Some("replaced")
            && files.iter().any(|(other, _, new)| {
                self.replaced_by.as_deref() == Some(other)
                    && new.is_some_and(|new| {
                        new.is_current()
                            && (!new.names_replaced || new.replaces.as_deref() == Some(path))
                    })
            })
    }

    /// Whether no text of the version needs a yes.
    pub(crate) fn has_no_text(&self) -> bool {
        self.texts.is_empty()
    }

    fn holds(&self, section: &str, text: &str) -> bool {
        let texts = self.texts.get(section);
        texts.is_some_and(|texts| texts.iter().any(|other| other == text))
    }
}

/// The blocks of a file whose body starts on `body_line`, each with the `##` heading above it. Their
/// lines count from the start of the file, and such a heading stands in its own section.
pub(crate) fn sections(text: &str, body_line: usize) -> Vec<(String, Block)> {
    let mut section = String::new();
    blocks(after_fields(text, body_line))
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

fn after_fields(text: &str, body_line: usize) -> &str {
    let fields = text.split_inclusive('\n').take(body_line - 1);
    &text[fields.map(str::len).sum()..]
}

/// The texts of `a` that `b` lacks, each counted as often as it stands there, and the other ones.
fn split<'a>(a: &'a [String], b: &[String]) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut rest: Vec<&String> = b.iter().collect();
    a.iter().map(String::as_str).partition(|text| {
        let found = rest.iter().position(|other| other == text);
        found.map(|index| rest.remove(index)).is_none()
    })
}

/// One file of a commit: its path, and its words before and after.
pub(crate) type Pair<'a> = (&'a Path, Option<&'a Words>, Option<&'a Words>);

/// What the commit `files` does to the words of its file at `index`.
pub(crate) fn change(files: &[Pair], index: usize) -> Change {
    let (path, old, new) = files[index];
    let Some(old) = old else {
        return Change::default();
    };
    match (old.guard, new) {
        (Guard::Nothing, _) => Change::default(),
        // A source can go away with its file, but what it holds stays as it was added.
        (Guard::Source, new) => {
            let same = new.is_none_or(|new| {
                let texts = &new.texts;
                old.fields.is_subset(&new.fields) && (old.texts.is_empty() || old.texts == *texts)
            });
            Change {
                gone: 0,
                changed: usize::from(!same),
            }
        }
        (Guard::Statement | Guard::Page, _) if !old.is_current() => Change::default(),
        (Guard::Statement, None) => {
            // Two items with the same words can become one.
            let kept = files.iter().filter_map(|(_, _, new)| *new).any(|new| {
                new.guard == old.guard
                    && new.is_current()
                    && new.fields == old.fields
                    && new.texts == old.texts
            });
            Change {
                gone: usize::from(!kept),
                changed: 0,
            }
        }
        (Guard::Statement | Guard::Page, new) => {
            let mut change = compare(files, index, old, new.unwrap_or(&Words::default()));
            if new.is_some_and(|new| !new.is_current() && !new.is_replaced(path, files)) {
                change.changed += 1;
            }
            change
        }
    }
}

/// Compares the fields and the texts of the file at `index`.
fn compare(files: &[Pair], index: usize, old: &Words, new: &Words) -> Change {
    let mut change = Change::default();
    let others = || {
        let all = files.iter().enumerate();
        all.filter(move |(other, _)| *other != index && old.guard == Guard::Page)
            .map(|(_, (_, old, new))| (page(*old), page(*new)))
    };
    let deleted = files[index].2.is_none();
    for field in old.fields.difference(&new.fields) {
        // The page that takes over a deleted one holds the same value.
        let kept =
            deleted && others().any(|(_, new)| new.is_some_and(|w| w.fields.contains(field)));
        change.gone += usize::from(!kept);
    }
    change.changed += new.fields.difference(&old.fields).count();

    let none = Vec::new();
    let sections: BTreeSet<&String> = old.texts.keys().chain(new.texts.keys()).collect();
    for section in sections {
        let before = old.texts.get(section).unwrap_or(&none);
        let after = new.texts.get(section).unwrap_or(&none);
        let (gone, stayed) = split(before, after);
        let (added, still) = split(after, before);
        // The order tells what a text belongs to, such as an item below a heading.
        change.changed += usize::from(stayed != still);
        // A text moved when another page of the commit holds it under the same heading.
        let arrived =
            |text: &&&str| others().any(|(_, new)| new.is_some_and(|new| new.holds(section, text)));
        let left = |text: &&&str| {
            others().any(|(old, new)| {
                old.is_some_and(|old| old.holds(section, text))
                    && new.is_none_or(|new| !new.holds(section, text))
            })
        };
        change.gone += gone.iter().filter(|text| !arrived(text)).count();
        change.changed += added.iter().filter(|text| !left(text)).count();
    }
    change
}

/// The words when they are the facts of a page.
fn page(words: Option<&Words>) -> Option<&Words> {
    words.filter(|words| words.guard == Guard::Page && words.is_current())
}
