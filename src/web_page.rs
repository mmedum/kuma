//! The text of a web page that a person sees, without its code (D-41).

use std::borrow::Cow;
use std::cell::{self, RefCell};
use std::collections::HashMap;
use std::panic;
use std::rc::Rc;
use std::sync::{LazyLock, mpsc};
use std::thread;
use std::time::Duration;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, LocalName, Namespace, ParseOpts, QualName, ns, parse_document};
use regex::Regex;

use crate::rules::RAW_BYTES;

/// The elements that start a line of their own. A list item, a row and a cell have their own rules.
const LINES: [&str; 35] = [
    "address",
    "article",
    "aside",
    "body",
    "br",
    "caption",
    "center",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dt",
    "fieldset",
    "figcaption",
    "footer",
    "form",
    "header",
    "hgroup",
    "hr",
    "legend",
    "listing",
    "main",
    "marquee",
    "menu",
    "nav",
    "optgroup",
    "option",
    "plaintext",
    "search",
    "section",
    "summary",
    "template",
    "text",
    "xmp",
];
/// The elements that an empty line sets apart.
const APART: [&str; 15] = [
    "blockquote",
    "dl",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ol",
    "p",
    "pre",
    "table",
    "title",
    "ul",
];
/// The elements whose content is code or another page.
const CODE: [&str; 7] = [
    "iframe", "noembed", "noframes", "noscript", "script", "style", "template",
];
/// The parts of a drawing that no browser draws where they stand.
const UNDRAWN: [&str; 6] = ["clipPath", "defs", "marker", "mask", "pattern", "symbol"];
/// The elements that take the content of a template as their own, beside those with a name of their
/// own making.
const HOSTS: [&str; 18] = [
    "article",
    "aside",
    "blockquote",
    "body",
    "div",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "main",
    "nav",
    "p",
    "section",
    "span",
];
/// The elements whose text a browser shows only when it cannot show the element itself, or never.
const FALLBACK: [&str; 7] = [
    "annotation",
    "annotation-xml",
    "audio",
    "canvas",
    "datalist",
    "object",
    "video",
];
/// The longest cell of a table, in bytes, that stands on the line of its row. Old pages put a whole
/// article into one cell.
const CELL: usize = 200;
/// The most columns of a row that a cell can widen it to: a page can ask for thousands in each row.
const COLUMNS: usize = 100;
/// The most elements, attributes and texts of a page. A browser copies the open elements into each
/// paragraph, so that a page of a few kilobytes can ask for gigabytes.
const PARTS: usize = 2_000_000;
/// The marks around text that the page strikes out.
const STRUCK: &str = "~~";

/// The text of a page, and what was left out.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Page {
    /// The text that a person sees, one line per paragraph.
    pub(crate) text: String,
    /// The number of characters in the parts that a browser does not show as text.
    pub(crate) hidden: usize,
}

/// Reads the text of an HTML page, or gives up after `limit` or when the page grows too large: a
/// page can be made so that reading it takes hours. The thread then ends with the command.
pub(crate) fn read_within(html: String, limit: Duration) -> Option<Page> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || send.send(read(&html)));
    receive.recv_timeout(limit).ok()
}

/// Ends the thread that reads a page, without a message.
fn give_up() -> ! {
    panic::resume_unwind(Box::new("the page is too large"))
}

fn read(html: &str) -> Page {
    let nodes = parse_document(Tree::new(), ParseOpts::default()).one(html);
    let mut writer = Writer::default();
    writer.write(&nodes);
    let mut text = String::new();
    let mut empty = false;
    for line in writer.out.lines().map(str::trim_end) {
        if line.is_empty() {
            empty = true;
            continue;
        }
        if empty && !text.is_empty() {
            text.push('\n');
        }
        empty = false;
        text.push_str(line);
        text.push('\n');
    }
    Page {
        text,
        hidden: writer.hidden,
    }
}

/// A part of the page, whose place in the list of all parts names it.
#[derive(Debug, Default)]
struct Node {
    parent: Option<usize>,
    children: Vec<usize>,
    text: String,
    element: Option<Element>,
}

#[derive(Debug)]
struct Element {
    name: Rc<QualName>,
    attributes: Vec<Attribute>,
    /// The parser found that this part of a formula holds a part of a page.
    holds_page: bool,
}

impl Element {
    fn name(&self) -> &str {
        &self.name.local
    }

    fn value(&self, name: &str) -> Option<String> {
        self.written(name).map(str::to_lowercase)
    }

    /// The value of an attribute, in the case that the page gives it.
    fn written(&self, name: &str) -> Option<&str> {
        let mut all = self.attributes.iter();
        all.find(|attribute| *attribute.name.local == *name)
            .map(|attribute| &*attribute.value)
    }

    /// The number that an attribute of a list or of its item gives.
    fn number(&self, name: &str) -> Option<i64> {
        let value = self.written(name)?.trim_start();
        let digits = value.trim_start_matches(['+', '-']);
        let end = digits.find(|c: char| !c.is_ascii_digit());
        let end = value.len() - digits.len() + end.unwrap_or(digits.len());
        value[..end].parse().ok()
    }

    /// How many columns or rows a cell takes. No rows at all means every row that follows.
    fn span(&self, name: &str) -> Option<usize> {
        let value = self.value(name)?;
        let digits = value.trim_start().trim_start_matches('+');
        let end = digits.find(|c: char| !c.is_ascii_digit());
        digits[..end.unwrap_or(digits.len())].parse().ok()
    }
}

#[derive(Debug)]
struct Name(Rc<QualName>);

impl ElemName for Name {
    fn ns(&self) -> &Namespace {
        &self.0.ns
    }

    fn local_name(&self) -> &LocalName {
        &self.0.local
    }
}

/// The page as the parser of html5ever builds it, by the rules that browsers follow. The first node
/// is the document.
#[derive(Debug)]
struct Tree {
    nodes: RefCell<Vec<Node>>,
    /// How many of [`PARTS`] the page has so far.
    parts: cell::Cell<usize>,
}

impl Tree {
    fn new() -> Tree {
        Tree {
            nodes: RefCell::new(vec![Node::default()]),
            parts: cell::Cell::new(0),
        }
    }

    fn add(&self, node: Node) -> usize {
        let attributes = node.element.as_ref().map_or(0, |e| e.attributes.len());
        self.parts.set(self.parts.get() + 1 + attributes);
        if self.parts.get() > PARTS {
            give_up();
        }
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(node);
        nodes.len() - 1
    }

    /// Puts the child before the one at `at`, and joins a text with the text before it.
    fn insert(&self, parent: usize, at: usize, child: NodeOrText<usize>) {
        let child = match child {
            NodeOrText::AppendNode(child) => {
                self.remove_from_parent(&child);
                child
            }
            NodeOrText::AppendText(text) => {
                let mut nodes = self.nodes.borrow_mut();
                let before = at.checked_sub(1).map(|at| nodes[parent].children[at]);
                if let Some(before) = before.filter(|before| !nodes[*before].text.is_empty()) {
                    nodes[before].text.push_str(&text);
                    return;
                }
                drop(nodes);
                self.add(Node {
                    text: text.to_string(),
                    ..Node::default()
                })
            }
        };
        let mut nodes = self.nodes.borrow_mut();
        nodes[child].parent = Some(parent);
        nodes[parent].children.insert(at, child);
    }

    fn place(&self, child: usize) -> Option<(usize, usize)> {
        let nodes = self.nodes.borrow();
        let parent = nodes[child].parent?;
        let at = nodes[parent].children.iter().rposition(|c| *c == child)?;
        Some((parent, at))
    }
}

impl TreeSink for Tree {
    type Handle = usize;
    type Output = Vec<Node>;
    type ElemName<'a> = Name;

    fn finish(self) -> Vec<Node> {
        self.nodes.into_inner()
    }

    fn parse_error(&self, _message: Cow<'static, str>) {}

    fn get_document(&self) -> usize {
        0
    }

    #[expect(
        clippy::expect_used,
        reason = "the parser asks for the name of elements only"
    )]
    fn elem_name(&self, target: &usize) -> Name {
        let nodes = self.nodes.borrow();
        Name(
            nodes[*target]
                .element
                .as_ref()
                .expect("an element")
                .name
                .clone(),
        )
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> usize {
        self.add(Node {
            element: Some(Element {
                name: Rc::new(name),
                attributes: attrs,
                holds_page: flags.mathml_annotation_xml_integration_point,
            }),
            ..Node::default()
        })
    }

    fn create_comment(&self, _text: StrTendril) -> usize {
        self.add(Node::default())
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> usize {
        self.add(Node::default())
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        let at = self.nodes.borrow()[*parent].children.len();
        self.insert(*parent, at, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &usize,
        prev_element: &usize,
        child: NodeOrText<usize>,
    ) {
        if self.place(*element).is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    /// The content of a template hangs on the template itself, because no text comes from it.
    fn get_template_contents(&self, target: &usize) -> usize {
        *target
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }

    fn is_mathml_annotation_xml_integration_point(&self, target: &usize) -> bool {
        let nodes = self.nodes.borrow();
        let element = nodes[*target].element.as_ref();
        element.is_some_and(|element| element.holds_page)
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &usize, child: NodeOrText<usize>) {
        if let NodeOrText::AppendNode(child) = &child {
            self.remove_from_parent(child);
        }
        if let Some((parent, at)) = self.place(*sibling) {
            self.insert(parent, at, child);
        }
    }

    fn add_attrs_if_missing(&self, target: &usize, attrs: Vec<Attribute>) {
        if let Some(element) = &mut self.nodes.borrow_mut()[*target].element {
            for new in attrs {
                if element.attributes.iter().all(|old| old.name != new.name) {
                    element.attributes.push(new);
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &usize) {
        if let Some((parent, at)) = self.place(*target) {
            let mut nodes = self.nodes.borrow_mut();
            nodes[parent].children.remove(at);
            nodes[*target].parent = None;
        }
    }

    fn reparent_children(&self, node: &usize, new_parent: &usize) {
        let mut nodes = self.nodes.borrow_mut();
        let children = std::mem::take(&mut nodes[*node].children);
        for child in &children {
            nodes[*child].parent = Some(*new_parent);
        }
        nodes[*new_parent].children.extend(children);
    }
}

/// What holds for a part of the page because of the elements around it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the elements around a part switch each of them on its own"
)]
#[derive(Debug, Default, Clone, Copy)]
struct Around {
    content: Content,
    /// A browser does not show it at all.
    gone: bool,
    /// The style `visibility` hides it, which an element further in can undo.
    invisible: bool,
    /// Its spaces and line breaks count.
    pre: bool,
    /// How many lists are around it.
    lists: usize,
    /// The list that numbers its items, when that is the closest one.
    numbered: Option<usize>,
    /// The page strikes it out.
    struck: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Content {
    #[default]
    Text,
    /// A drawing, of which only some elements hold text.
    Drawing,
    Code,
}

impl Around {
    fn within(self, element: &Element, style: &Style, nodes: &[Node], at: usize) -> Around {
        let name = element.name();
        let content = match self.content {
            // Of a switch, a browser shows one part, which is the first one in common pages.
            Content::Drawing if follows_in(nodes, at, "switch") => Content::Code,
            Content::Drawing if UNDRAWN.contains(&name) => Content::Code,
            Content::Text if matches!(name, "desc" | "metadata") => Content::Code,
            Content::Text if name == "title" && element.name.ns == ns!(svg) => Content::Code,
            Content::Text if is_shadow(element, nodes, at) => Content::Text,
            Content::Text | Content::Drawing if CODE.contains(&name) => Content::Code,
            Content::Text if name == "svg" => Content::Drawing,
            Content::Drawing if matches!(name, "text" | "foreignObject") => Content::Text,
            around => around,
        };
        Around {
            content,
            gone: self.gone || style.gone || FALLBACK.contains(&name),
            invisible: style.invisible.unwrap_or(self.invisible),
            pre: self.pre || matches!(name, "listing" | "plaintext" | "pre" | "textarea" | "xmp"),
            lists: self.lists + usize::from(matches!(name, "ul" | "ol" | "menu" | "dir")),
            numbered: match name {
                "ol" => Some(at),
                "ul" | "menu" | "dir" => None,
                _ => self.numbered,
            },
            struck: self.struck || matches!(name, "del" | "s" | "strike"),
        }
    }

    fn shows(self) -> bool {
        self.content == Content::Text && !self.gone && !self.invisible
    }
}

/// What the element itself says about how it shows.
#[derive(Debug, Default)]
struct Style {
    gone: bool,
    invisible: Option<bool>,
    /// It starts a line of its own, whatever its name.
    block: bool,
}

impl Style {
    fn of(element: &Element) -> Style {
        let (mut display, mut visibility) = (None, None);
        let style = element.value("style").unwrap_or_default();
        for declaration in COMMENT.replace_all(&style, " ").split(';') {
            let Some((property, value)) = declaration.split_once(':') else {
                continue;
            };
            let (value, important) = match value.split_once('!') {
                Some((value, mark)) => (value.trim(), mark.trim() == "important"),
                None => (value.trim(), false),
            };
            let (kept, known): (&mut Option<(String, bool)>, bool) = match property.trim() {
                "display" => (&mut display, DISPLAY.is_match(value)),
                "visibility" => (&mut visibility, VISIBILITY.is_match(value)),
                _ => continue,
            };
            // The last one counts, unless an earlier one is more important.
            if known && (important || !kept.as_ref().is_some_and(|(_, important)| *important)) {
                *kept = Some((value.to_owned(), important));
            }
        }
        // A browser shows a part that is "until-found" when a search finds it.
        let closed = element
            .value("hidden")
            .is_some_and(|value| value != "until-found")
            || element.value("popover").is_some()
            || (element.name() == "dialog" && element.value("open").is_none());
        let (gone, block) = match &display {
            Some((value, _)) => (
                value == "none",
                ["block", "flex", "grid", "table", "list-item", "flow-root"]
                    .contains(&value.as_str()),
            ),
            None => (closed, false),
        };
        let invisible = visibility.and_then(|(value, _)| match value.as_str() {
            "hidden" | "collapse" => Some(true),
            "visible" | "initial" => Some(false),
            _ => None,
        });
        // A label over several lines gives each one its place.
        let label = element.name() == "tspan"
            && ["x", "dy"].iter().any(|name| element.value(name).is_some());
        Style {
            gone,
            invisible,
            block: block || label,
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "the patterns are literals, and the tests run them"
)]
fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

static COMMENT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)/\*.*?\*/"));
static DISPLAY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(none|contents|(inline-)?(block|flex|grid|table)|inline|table-[a-z-]+|list-item|flow-root|ruby|math|-webkit-[a-z-]+|initial|inherit|unset|revert)$",
    )
});
static VISIBILITY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(visible|hidden|collapse|initial|inherit|unset|revert)$"));

/// Writes the text of the page.
#[derive(Debug, Default)]
struct Writer {
    out: String,
    hidden: usize,
    /// For each open table, how many rows below still hold a cell of a row above, by column.
    tables: Vec<Vec<usize>>,
    rows: Vec<Row>,
    cells: Vec<Cell>,
    /// What keeps a raised or lowered number apart from the number before it, until its text comes.
    apart: Option<char>,
    /// The number of the next item of each numbered list.
    numbers: HashMap<usize, i64>,
    /// Where the mark of a list item ends, until the line has other text.
    mark: Option<usize>,
    /// For each open list item, where it starts, and the mark of the item around it.
    items: Vec<(usize, Option<usize>)>,
    /// Whether the text at the end is in [`STRUCK`] marks that are still open.
    is_struck: bool,
}

/// An open row of a table.
#[derive(Debug)]
struct Row {
    start: usize,
    /// The number of columns so far.
    columns: usize,
    /// How many of them the last cell took beyond its first one.
    extra: usize,
}

/// An open cell of a table.
#[derive(Debug)]
struct Cell {
    start: usize,
    /// Whether it holds a table of its own, whose rows keep their lines.
    table: bool,
}

/// A step through the page, which goes without recursion because a page can be nested deeply.
enum Step {
    Enter(usize, Around),
    Leave(usize, usize, bool),
}

impl Writer {
    fn write(&mut self, nodes: &[Node]) {
        let mut steps = vec![Step::Enter(0, Around::default())];
        while let Some(step) = steps.pop() {
            // The store takes no larger copy.
            if self.out.len() as u64 > RAW_BYTES {
                give_up();
            }
            match step {
                Step::Enter(at, around) => {
                    let node = &nodes[at];
                    self.text(&node.text, around);
                    let mut inside = around;
                    if let Some(element) = &node.element {
                        let style = Style::of(element);
                        inside = around.within(element, &style, nodes, at);
                        let is_counted = element.name() == "li"
                            && inside.content == Content::Text
                            && !inside.gone;
                        let number = if is_counted {
                            inside
                                .numbered
                                .and_then(|list| self.number(nodes, list, element))
                        } else {
                            None
                        };
                        let mut visible = inside;
                        // An invisible row and cell keep their place in the table.
                        visible.invisible &=
                            !matches!(element.name(), "table" | "tr" | "td" | "th");
                        if visible.shows() {
                            if follows_in(nodes, at, "mfrac") {
                                self.out.push('/');
                            } else if let Some(sign) = sign_before(nodes, at) {
                                self.apart = Some(sign);
                            }
                            self.enter(element, inside.lists, style.block, number.as_deref());
                            steps.push(Step::Leave(at, inside.lists, style.block));
                        }
                    }
                    let children = node.children.iter().rev();
                    steps.extend(children.map(|child| Step::Enter(*child, inside)));
                }
                Step::Leave(at, lists, block) => {
                    if let Some(element) = &nodes[at].element {
                        self.leave(element.name(), lists, block);
                    }
                    if sign_before(nodes, at).is_some() {
                        self.apart = None;
                    }
                }
            }
        }
        self.end_struck();
    }

    /// The number of an item as its list writes it, such as `5` or `b`.
    fn number(&mut self, nodes: &[Node], list: usize, item: &Element) -> Option<String> {
        let element = nodes[list].element.as_ref()?;
        let is_reversed = element.value("reversed").is_some();
        let next = self.numbers.entry(list).or_insert_with(|| {
            element.number("start").unwrap_or_else(|| {
                if is_reversed {
                    items_of(nodes, list)
                } else {
                    1
                }
            })
        });
        let number = item.number("value").unwrap_or(*next);
        *next = number.saturating_add(if is_reversed { -1 } else { 1 });
        let is_number = |form: &&str| matches!(*form, "1" | "a" | "A" | "i" | "I");
        let is_mark = |form: &&str| {
            ["disc", "circle", "square", "none"]
                .iter()
                .any(|mark| form.eq_ignore_ascii_case(mark))
        };
        // Only an item can have a mark in the place of its number.
        let own = item
            .written("type")
            .filter(|form| is_number(form) || is_mark(form));
        let form = own.or(element.written("type").filter(is_number));
        Some(match form {
            Some("a") => letters(number),
            Some("A") => letters(number).to_uppercase(),
            Some("i") => roman(number),
            Some("I") => roman(number).to_uppercase(),
            Some("1") | None => number.to_string(),
            Some(_) => return None,
        })
    }

    fn text(&mut self, text: &str, around: Around) {
        if around.content != Content::Text {
            return;
        }
        if around.shows() {
            // A soft hyphen shows only where a line breaks, and a search for the word misses it.
            for c in text.chars().filter(|c| *c != '\u{AD}') {
                let is_space = matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{0C}');
                // In a `pre`, each line has marks of its own.
                if (!is_space && !around.struck) || (around.pre && c == '\n') {
                    self.end_struck();
                }
                self.keep_apart(c);
                if !is_space && around.struck && !self.is_struck {
                    self.out.push_str(STRUCK);
                    self.is_struck = true;
                }
                if !is_space || around.pre {
                    self.out.push(c);
                } else if !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
                    self.out.push(' ');
                }
            }
        } else {
            self.hidden += text.chars().filter(|c| !c.is_whitespace()).count();
        }
    }

    /// Closes the marks around struck text, before the spaces that follow it.
    fn end_struck(&mut self) {
        if std::mem::take(&mut self.is_struck) {
            let end = self.out.trim_end_matches([' ', '\n']).len();
            self.out.insert_str(end, STRUCK);
        }
    }

    /// Without the sign, `10<sup>6</sup>` reads as 106.
    fn keep_apart(&mut self, next: char) {
        // A footnote can follow the period or the comma after a number.
        if let Some(sign) = self.apart.take()
            && self
                .out
                .trim_end_matches(['.', ','])
                .ends_with(|c: char| c.is_ascii_digit())
            && (next.is_ascii_digit() || matches!(next, '-' | '+' | '−'))
        {
            self.out.push(sign);
        }
    }

    fn enter(&mut self, element: &Element, lists: usize, block: bool, number: Option<&str>) {
        match element.name() {
            "li" => {
                self.line();
                self.items.push((self.out.len(), self.mark));
                let waits = self.waits();
                if !waits {
                    self.out
                        .push_str(&"  ".repeat(lists.saturating_sub(1).min(9)));
                }
                // The first item of an inner list goes on the line of the outer item.
                if let Some(number) = number {
                    self.out.push_str(number);
                    self.out.push_str(". ");
                } else if !waits {
                    self.out.push_str("- ");
                }
                self.mark = Some(self.out.len());
            }
            "tr" => {
                self.line();
                if let Some(cell) = self.cells.last_mut() {
                    cell.table = true;
                }
                let start = self.out.len();
                self.rows.push(Row {
                    start,
                    columns: 0,
                    extra: 0,
                });
            }
            "td" | "th" => {
                let columns = element.span("colspan").unwrap_or(1).max(1);
                let rows = match element.span("rowspan") {
                    Some(0) => usize::MAX,
                    rows => rows.unwrap_or(1),
                };
                self.start_cell(columns, rows);
            }
            name => {
                self.part(name, lists, block);
                if name == "table" {
                    self.tables.push(Vec::new());
                }
            }
        }
    }

    /// Starts a cell in the next column that no cell of a row above takes.
    fn start_cell(&mut self, columns: usize, rows: usize) {
        if let (Some(row), Some(below)) = (self.rows.last_mut(), self.tables.last_mut()) {
            let mut bars = usize::from(row.columns > 0) + row.extra;
            while let Some(left) = below.get_mut(row.columns).filter(|left| **left > 0) {
                *left -= 1;
                row.columns += 1;
                bars += 1;
            }
            // The first cell counts always, so that a row with more columns keeps its text.
            let columns = columns.min(COLUMNS.saturating_sub(row.columns)).max(1);
            row.extra = columns - 1;
            let end = row.columns + columns;
            if below.len() < end {
                below.resize(end, 0);
            }
            below[row.columns..end].fill(rows - 1);
            row.columns = end;
            let start = row.start;
            self.bars(start, bars);
        }
        self.cells.push(Cell {
            start: self.out.len(),
            table: false,
        });
    }

    fn bars(&mut self, start: usize, count: usize) {
        let row = self.out[start..].trim_end_matches(' ');
        // After a cell of several lines, the next one starts a line.
        if row.ends_with('\n') {
            return;
        }
        let end = start + row.len();
        self.cut(end);
        for _ in 0..count {
            let apart = self.out.len() == start || self.out.ends_with(' ');
            let bar = if apart { "| " } else { " | " };
            self.out.push_str(bar);
        }
    }

    fn leave(&mut self, name: &str, lists: usize, block: bool) {
        match name {
            "li" => {
                let item = self.items.pop();
                if let Some((start, mark)) = item.filter(|_| self.waits()) {
                    // The item is empty, and the one around it can still get text.
                    self.cut(start);
                    self.mark = mark;
                } else {
                    self.line();
                }
            }
            "tr" => {
                if let Some(row) = self.rows.pop() {
                    if let Some(below) = self.tables.last_mut() {
                        for left in below.iter_mut().skip(row.columns) {
                            *left = left.saturating_sub(1);
                        }
                    }
                    if self.out[row.start..]
                        .chars()
                        .all(|c| matches!(c, '|' | ' '))
                    {
                        self.cut(row.start);
                    }
                }
                self.line();
            }
            "td" | "th" => {
                self.end_struck();
                if let Some(cell) = self.cells.pop()
                    && !cell.table
                    && self.out.len() - cell.start <= CELL
                {
                    let words: Vec<&str> = self.out[cell.start..].split_whitespace().collect();
                    let text = words.join(" ");
                    self.cut(cell.start);
                    self.out.push_str(&text);
                }
            }
            _ => {
                if name == "table" {
                    self.tables.pop();
                } else if matches!(name, "thead" | "tbody" | "tfoot")
                    && let Some(below) = self.tables.last_mut()
                {
                    // No cell reaches out of its group of rows.
                    below.clear();
                }
                self.part(name, lists, block);
            }
        }
    }

    /// The break before and after an element.
    fn part(&mut self, name: &str, lists: usize, block: bool) {
        // A list in a list continues it.
        if APART.contains(&name) && !(matches!(name, "ul" | "ol") && lists > 1) {
            self.line();
            if !self.waits() {
                self.out.push('\n');
            }
        } else if block || LINES.contains(&name) || APART.contains(&name) {
            self.line();
        }
    }

    /// Whether the line holds only the mark of a list item, whose first block goes on that line.
    fn waits(&self) -> bool {
        self.mark == Some(self.out.len())
    }

    /// Takes away the text from `at` on.
    fn cut(&mut self, at: usize) {
        self.out.truncate(at);
        if self.mark.is_some_and(|mark| mark > at) {
            self.mark = None;
        }
    }

    fn line(&mut self) {
        self.end_struck();
        if !self.out.is_empty() && !self.out.ends_with('\n') && !self.waits() {
            self.out.push('\n');
        }
    }
}

/// How many items a list numbers: those that a browser shows, whose closest list it is.
fn items_of(nodes: &[Node], list: usize) -> i64 {
    let mut count = 0;
    let mut inside: Vec<usize> = nodes[list].children.clone();
    while let Some(at) = inside.pop() {
        if let Some(element) = &nodes[at].element {
            let around = Around::default().within(element, &Style::of(element), nodes, at);
            if around.gone || around.content == Content::Code || around.lists > 0 {
                continue;
            }
            count += i64::from(element.name() == "li");
        }
        inside.extend(&nodes[at].children);
    }
    count
}

/// A number as the letters of a list: a to z, then aa.
fn letters(number: i64) -> String {
    let mut left = match u32::try_from(number) {
        Ok(left) if left > 0 => left,
        _ => return number.to_string(),
    };
    let mut letters = Vec::new();
    while left > 0 {
        left -= 1;
        letters.extend(char::from_digit(left % 26 + 10, 36));
        left /= 26;
    }
    letters.iter().rev().collect()
}

/// A number in Roman numerals, which end before 4000.
fn roman(number: i64) -> String {
    const DIGITS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    if !(1..4000).contains(&number) {
        return number.to_string();
    }
    let mut left = number;
    let mut roman = String::new();
    for (value, digits) in DIGITS {
        while left >= value {
            roman.push_str(digits);
            left -= value;
        }
    }
    roman
}

/// Whether a browser shows the content of this template in the place of its parent's.
fn is_shadow(element: &Element, nodes: &[Node], at: usize) -> bool {
    let host = nodes[at]
        .parent
        .and_then(|parent| nodes[parent].element.as_ref());
    element.name() == "template"
        && element
            .value("shadowrootmode")
            .is_some_and(|mode| matches!(mode.as_str(), "open" | "closed"))
        && host.is_some_and(|host| HOSTS.contains(&host.name()) || host.name().contains('-'))
}

/// Whether the element stands in one of this name and is not the first one there.
fn follows_in(nodes: &[Node], at: usize, name: &str) -> bool {
    let above = nodes[at].parent.map(|parent| &nodes[parent]);
    above.is_some_and(|above| {
        above.element.as_ref().is_some_and(|e| e.name() == name)
            && above
                .children
                .iter()
                .find(|child| nodes[**child].element.is_some())
                != Some(&at)
    })
}

/// What keeps the first number of an element apart from the number before it.
fn sign_before(nodes: &[Node], at: usize) -> Option<char> {
    match nodes[at].element.as_ref()?.name() {
        "sup" => return Some('^'),
        "sub" => return Some('_'),
        "mfrac" | "msqrt" | "mroot" => return Some(' '),
        _ => {}
    }
    let above = &nodes[nodes[at].parent?];
    let name = above.element.as_ref()?.name();
    // To count the parts of every element takes too long on a page with one long list.
    if !matches!(
        name,
        "msup" | "mover" | "msubsup" | "munderover" | "msub" | "munder" | "mroot" | "mmultiscripts"
    ) {
        return None;
    }
    let place = above
        .children
        .iter()
        .filter(|child| nodes[**child].element.is_some())
        .position(|child| *child == at)?;
    match (name, place) {
        ("msup" | "mover", 1) | ("msubsup" | "munderover", 2) => Some('^'),
        ("msub" | "munder" | "mroot" | "msubsup" | "munderover", 1) => Some('_'),
        // The base, then pairs of a lowered and a raised part.
        ("mmultiscripts", 1..) => Some(if place % 2 == 1 { '_' } else { '^' }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Page, read, read_within};

    #[test]
    fn gives_up_on_a_page_that_takes_too_long() {
        let mut html = "<p".to_owned();
        for n in 0..200_000 {
            html.push_str(" a");
            html.push_str(&n.to_string());
        }
        html.push_str(">x</p>");
        assert_eq!(read_within(html, Duration::from_millis(50)), None);
        let page = read_within("<p>x</p>".to_owned(), Duration::from_mins(1));
        assert_eq!(page.map(|page| page.text).as_deref(), Some("x\n"));
    }

    /// Each page with its text and the number of characters that it hides.
    fn assert_pages(pages: &[(&str, &str, usize)]) {
        for (html, text, hidden) in pages {
            let expected = Page {
                text: (*text).to_owned(),
                hidden: *hidden,
            };
            assert_eq!(read(html), expected, "{html}");
        }
    }

    #[test]
    fn keeps_the_text_that_a_person_sees() {
        assert_pages(&[
            (
                "<title>Shed</title><style>p{}</style><script>if (a<b) '<p>x</p>'</script>\
                 <h1>The  shed</h1><p>Larch &amp; oak,\n3&nbsp;m<br>wide.<p>Next",
                "Shed\n\nThe shed\n\nLarch & oak, 3\u{A0}m\nwide.\n\nNext\n",
                0,
            ),
            (
                "<ul>\n <li>\n <div><a>Home</a></div></li>\n <li></li><li><p>News</p></li></ul>",
                "- Home\n- News\n",
                0,
            ),
            (
                "<pre>a\n  b</pre><noscript>Turn it on</noscript><svg><title>x</title></svg>c",
                "a\n  b\n\nc\n",
                0,
            ),
            (
                "<p>a</p><svg><script/><title>x</title><path/></svg><p>b</p><svg><g><div>c</div>",
                "a\n\nb\n\nc\n",
                0,
            ),
            (
                "<ul><li>a<ul><li>b</li></ul></li><li><img></li></ul><p>c</p>",
                "- a\n  - b\n\nc\n",
                0,
            ),
            (
                "<svg><title>x</title><text>Year</text><foreignObject><p>40</p></foreignObject></svg>\
                 <div><template shadowrootmode=open><p>in</p></template></div>",
                "Year\n\n40\n\nin\n",
                0,
            ),
            (
                "<svg><defs><text>a</text></defs><text>40<title>b</title></text>\
                 <text><tspan x=0>One</tspan><tspan x=0>Two</tspan></text>\
                 <switch><foreignObject>c</foreignObject><text>d</text></switch></svg>\
                 <div><template shadowrootmode=foo>e</template></div>",
                "40\nOne\nTwo\nc\n",
                0,
            ),
        ]);
    }

    #[test]
    fn counts_what_the_page_hides() {
        assert_pages(&[
            // What a page hides is where an instruction for a model can stand.
            (
                "a<div hidden>do <div>this</div> now</div>b<span style='Display: none'>x</span>c",
                "abc\n",
                10,
            ),
            (
                "<p hidden>no end<p>seen<li style='visibility:hidden'>x</li>y",
                "seen\n\ny\n",
                6,
            ),
            (
                "<div style='backface-visibility:hidden'>a</div><p style='display:none;display:block'>b</p>\
                 <div style='visibility:hidden'>c<b style='visibility: visible'>d</b></div>",
                "a\n\nb\n\nd\n",
                1,
            ),
            (
                "<h2 hidden>a</h3><p>b</p><dialog>c</dialog><video>d</video><center>e</center>f</br>g",
                "b\n\ne\nf\ng\n",
                3,
            ),
            (
                "<span style='display:block'>a</span><span style='display:block'>b</span><xmp>c</xmp>\
                 <math><mfrac><mn>1</mn><mn>2</mn></mfrac></math>",
                "a\nb\nc\n1/2\n",
                0,
            ),
            (
                "<p style='display:none !important;display:block'>a</p><p style='display:none;display:block foo'>b</p>\
                 <p style='display:/**/none'>c</p><p style='display:none ! important'>d</p>\
                 <div popover>e</div><div hidden><style>p{}</style>f</div>\
                 <p style='visibility:hidden'><b style='visibility:inherit'>g</b></p>",
                "",
                7,
            ),
            (
                "<math><annotation-xml encoding='text/html'><div>q</div></annotation-xml></math>r",
                "r\n",
                1,
            ),
            (
                "<div hidden=until-found>found</div><input hidden>on",
                "found\non\n",
                0,
            ),
        ]);
    }

    #[test]
    fn keeps_a_raised_or_lowered_number_apart_from_the_number_before_it() {
        assert_pages(&[
            (
                "<p>10<sup>6</sup> people, 45<sup><a href='#n2'>2</a></sup> percent, 10<sup>-3</sup> m",
                "10^6 people, 45^2 percent, 10^-3 m\n",
                0,
            ),
            (
                "<p>5<sup>1</sup>/<sub>2</sub> euro, 1011<sub>2</sub>, <b>4</b><sup> 9</sup>",
                "5^1/2 euro, 1011_2, 4 9\n",
                0,
            ),
            // Words and an empty mark stay as they are.
            (
                "<p>the 1<sup>st</sup> of H<sub>2</sub>O, 7<sup></sup>8, 110 m<sup>2</sup>, 3<sup hidden>4</sup>5",
                "the 1st of H2O, 78, 110 m2, 35\n",
                1,
            ),
            (
                "<math><msup><mn>10</mn><mn>6</mn></msup></math>, <math><msub><mn>12</mn><mn>3</mn></msub></math>",
                "10^6, 12_3\n",
                0,
            ),
            ("<pre>10<sup>6</sup></pre>", "10^6\n", 0),
            (
                "<p>10<sup>−3</sup>, 10<sup>+4</sup>, in 2020.<sup>3</sup> and 1,500,<sup>4</sup>",
                "10^−3, 10^+4, in 2020.^3 and 1,500,^4\n",
                0,
            ),
            (
                "<math><munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mn>10</mn></munderover></math>, \
                 <math><msubsup><mo>∫</mo><mn>0</mn><mn>1</mn></msubsup></math>, \
                 <math><mmultiscripts><mn>10</mn><none/><mn>6</mn></mmultiscripts></math>, \
                 <math><mroot><mn>8</mn><mn>3</mn></mroot></math>",
                "∑i=1^10, ∫0^1, 10^6, 8_3\n",
                0,
            ),
            (
                "<math><mover><mn>10</mn><mn>6</mn></mover></math>, <math><munder><mn>12</mn><mn>3</mn></munder></math>",
                "10^6, 12_3\n",
                0,
            ),
            (
                "<math><msubsup><mn>10</mn><mn>2</mn><mn>3</mn></msubsup></math>, \
                 <math><mmultiscripts><mn>10</mn><mn>6</mn><none/></mmultiscripts></math>, \
                 <math><mn>5</mn><mfrac><mn>1</mn><mn>2</mn></mfrac></math>, \
                 <math><mn>2</mn><msqrt><mn>3</mn></msqrt></math>",
                "10_2^3, 10_6, 5 1/2, 2 3\n",
                0,
            ),
            (
                "<math><msup><mn>10</mn><mrow></mrow></msup><mn>5</mn></math>",
                "105\n",
                0,
            ),
        ]);
    }

    #[test]
    fn keeps_the_columns_of_a_table() {
        assert_pages(&[
            (
                "<ul><li>One<li>Two</ul><table><tr><th>Wood<th>Price<tr><td>Larch<td>40</table>",
                "- One\n- Two\n\nWood | Price\nLarch | 40\n",
                0,
            ),
            (
                "<ul><li hidden><p>one</p><ul><li>two</ul></li><li>seen</ul>\
                 <table><tr><td style='display:none'><div>three</div></td><td>4</table>",
                "- seen\n\n4\n",
                11,
            ),
            ("<div><span hidden>x</div><p>text</p>", "text\n", 1),
            (
                "<header>a</header><noscript><p>on</noscript><template><tr><td>x</template><p>b",
                "a\n\nb\n",
                0,
            ),
            (
                "<table><tr><th></th><th>2024</th><th><p>2025</p></th></tr>\
                 <tr><td><div>Price</div></td><td>40<br></td><td>50</td></tr></table>",
                "| 2024 | 2025\nPrice | 40 | 50\n",
                0,
            ),
            // An empty item in a cell, in an item.
            (
                "<ul><li><table><tr><td><ul><li></li></ul></td><td>5</td></tr></table></li></ul>",
                "- | 5\n",
                0,
            ),
            (
                "<table><tr><th>Wood<th>Year<th>Price<tr><td rowspan=2>Larch<td>2024<td>40\
                 <tr><td>2025<td>50<tr><td colspan=2>Oak<td>60</table>",
                "Wood | Year | Price\nLarch | 2024 | 40\n| 2025 | 50\nOak | | 60\n",
                0,
            ),
            (
                "<table><thead><tr><th rowspan=3>Wood<th>Price</thead><tr><td>Oak<td>40\
                 <tr><td rowspan=0>Ash<td>1<tr><td>2<tr><td>3</table>",
                "Wood | Price\nOak | 40\nAsh | 1\n| 2\n| 3\n",
                0,
            ),
            (
                "<table><tr><td><table><tr><td>Wood<td>Price<tr><td>Larch<td>40</table></table>",
                "Wood | Price\nLarch | 40\n",
                0,
            ),
            (
                "<table><tr style='visibility:hidden'><td style='visibility:visible'>a\
                 <td style='visibility:visible'>b</table>",
                "a | b\n",
                0,
            ),
        ]);
    }

    #[test]
    fn marks_what_the_page_strikes_out() {
        assert_pages(&[
            (
                "<p>Price <del>100</del><ins>200</ins> kr. You may <s>not</s> cancel. <strike>Old </strike>end.",
                "Price ~~100~~200 kr. You may ~~not~~ cancel. ~~Old~~ end.\n",
                0,
            ),
            // Each line and each cell has marks of its own, and a part in a part has no second ones.
            (
                "<del><p>One</p><p>Two <s>three</s></p></del><s></s><s> </s><p>four",
                "~~One~~\n\n~~Two three~~\n\nfour\n",
                0,
            ),
            (
                "<pre><del>You may cancel\nwithin 14 days</del>\nNo refund</pre>",
                "~~You may cancel~~\n~~within 14 days~~\nNo refund\n",
                0,
            ),
            (
                "<body style='visibility:hidden'><s style='visibility:visible'>end",
                "~~end~~\n",
                0,
            ),
            (
                "<table><tr><td><s>40</s><td>50</table><ul><li><del>No dogs</del></ul><pre><s>a  b\n</s>c</pre>",
                "~~40~~ | 50\n\n- ~~No dogs~~\n\n~~a  b~~\nc\n",
                0,
            ),
        ]);
    }

    #[test]
    fn keeps_the_numbers_of_a_list() {
        assert_pages(&[
            (
                "<ol start=5><li>Pay rent<li>No dogs<li value=9>No cats<li>End</ol><ul><li>x</ul>",
                "5. Pay rent\n6. No dogs\n9. No cats\n10. End\n\n- x\n",
                0,
            ),
            (
                "<ol reversed><li>a<li>b<li>c</ol><ol start=-1><li>d<li>e<li>f</ol>",
                "3. a\n2. b\n1. c\n\n-1. d\n0. e\n1. f\n",
                0,
            ),
            (
                "<ol type=a start=26><li>x<li>y</ol><ol type=A><li>x</ol>\
                 <ol type=i start=1994><li>x</ol><ol type=I start=4><li>x</ol><ol type=i start=4000><li>x</ol>",
                "z. x\naa. y\n\nA. x\n\nmcmxciv. x\n\nIV. x\n\n4000. x\n",
                0,
            ),
            // The inner list has numbers of its own, and the outer one goes on after it.
            (
                "<ol><li>One<ol type=a><li>in<li>out</ol><li>Two<ul><li>x</ul><li><ol><li>deep</ol></ol>",
                "1. One\n  a. in\n  b. out\n2. Two\n  - x\n3. 1. deep\n",
                0,
            ),
            // An invisible or empty item counts, as in a browser, and one that is gone does not.
            (
                "<ol><li style='visibility:hidden'>a<li><li hidden>b<li><p>c</p><p>d</p></ol>",
                "3. c\n\nd\n",
                2,
            ),
            // What a template holds shows nowhere, and `reversed` counts what the list numbers.
            (
                "<ol><template><li>{{row}}</template><li>x<template><li>y</template><li>z</ol>",
                "1. x\n2. z\n",
                0,
            ),
            (
                "<ol reversed><div><li>Gold <li hidden>Ad</li><li>Silver<ul><li>x</ul></div>\n</ol>",
                "2. Gold\n1. Silver\n  - x\n",
                2,
            ),
            ("<ol type=disc><li>x<li type=none>y</ol>", "1. x\n- y\n", 0),
            (
                "<ol type=a><li type=foo>x<li type=Disc>y<li type=1>z</ol>",
                "a. x\n- y\n3. z\n",
                0,
            ),
            (
                "<ol><li type=a>x<li>y<menu><li>z</menu></ol>",
                "a. x\n2. y\n  - z\n",
                0,
            ),
            // An empty item in an item leaves the outer one its mark.
            (
                "<ul><li><table><tr><td></td><td><ul><li></li></ul></td></tr></table>Text</ul>",
                "- Text\n",
                0,
            ),
            (
                "<ol><li><ol><li></li><li>x</li></ol></li><li>b</ol>",
                "1. 2. x\n2. b\n",
                0,
            ),
            // The ends of each form, and what stands around a number.
            (
                "<ol type=a start=0><li>x</ol><ol type=i start=0><li>x</ol><ol type=i start=3999><li>x</ol>\
                 <ol start=' 5px'><li>x</ol><ol start=9223372036854775807><li>x<li>y</ol><ol start=x><li>x</ol>",
                "0. x\n\n0. x\n\nmmmcmxcix. x\n\n5. x\n\n\
                 9223372036854775807. x\n9223372036854775807. y\n\n1. x\n",
                0,
            ),
            // Text as long as the mark of the empty item before it.
            ("<ul><li></li>ab<p>c</p></ul>", "ab\n\nc\n", 0),
            // A line of a person that looks like the mark of an item is none.
            ("<p>5. </p><p>- </p><p>Text</p>", "5.\n\n-\n\nText\n", 0),
        ]);
    }

    #[test]
    fn leaves_out_the_hyphens_that_a_person_does_not_see() {
        assert_pages(&[(
            "<p>energi&shy;politik</p><pre>a&shy;b</pre><p hidden>a&shy;b",
            "energipolitik\n\nab\n",
            3,
        )]);
    }

    #[test]
    fn gives_up_on_a_page_that_grows_too_large() {
        let minute = Duration::from_mins(1);
        // A browser copies the open elements and their attributes into each paragraph.
        let open = (0..3000).fold(String::new(), |all, n| all + &format!("<b id={n}>"));
        let many = format!("<p>{open}{}", "<p>x".repeat(3000));
        assert_eq!(read_within(many, minute), None);
        let wide = (0..3000).fold(String::new(), |all, n| all + &format!(" a{n}"));
        let many = format!("<p><b{wide}>{}", "<p>x".repeat(3000));
        assert_eq!(read_within(many, minute), None);
        // The limit is 2 million parts, and each paragraph here has 1,003.
        let thousand = (0..1000).fold(String::new(), |all, n| all + &format!(" a{n}"));
        let page = |paragraphs| format!("<p><b{thousand}>{}", "<p>x".repeat(paragraphs));
        assert!(read_within(page(1990), minute).is_some());
        assert_eq!(read_within(page(2000), minute), None);
        // Each row is one cell longer than the one above.
        let rows = format!("<table>{}", "<tr><td rowspan=0>1".repeat(10_000));
        assert_eq!(read_within(rows, minute), None);
    }

    #[test]
    fn reads_a_long_list() {
        let html = format!("<ul>{}</ul>", "<li>x".repeat(100_000));
        let page = read_within(html, Duration::from_secs(20)).unwrap();
        assert_eq!(page.text.lines().count(), 100_000);
    }

    #[test]
    fn keeps_a_page_of_wide_cells_small() {
        let html = format!("<table>{}", "<tr><td colspan=1000>a<td>b".repeat(1000));
        assert!(read(&html).text.len() < 300_000);
        let html = format!("<table><tr>{}", "<td colspan=1000>a".repeat(1000));
        assert_eq!(read(&html).text.matches('a').count(), 1000);
    }

    #[test]
    fn reads_any_mix_of_tags() {
        const PARTS: [&str; 26] = [
            "<table>",
            "</table>",
            "<tr>",
            "<td>",
            "<td colspan=2 rowspan=3>",
            "</td>",
            "<ul>",
            "</ul>",
            "<li>",
            "</li>",
            "<p>",
            "<div hidden>",
            "</div>",
            "<b>",
            "</b>",
            "<svg>",
            "<text>",
            "<template>",
            "<template shadowrootmode=open>",
            "</template>",
            "<tbody>",
            "<pre>",
            " ",
            "æ",
            "- ",
            "5 kr\n",
        ];
        let mut seed: u64 = 1;
        for _ in 0..20_000 {
            let mut html = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let at = usize::try_from(seed >> 33).unwrap() % PARTS.len();
                html.push_str(PARTS[at]);
            }
            let read = std::panic::catch_unwind(|| read(&html));
            assert!(read.is_ok(), "{html:?}");
        }
    }
}
