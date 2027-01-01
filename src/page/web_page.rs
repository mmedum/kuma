//! The text of a web page that a person sees, without its code (D-41).

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{LazyLock, mpsc};
use std::thread;
use std::time::Duration;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, LocalName, Namespace, ParseOpts, QualName, ns, parse_document};
use regex::Regex;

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
/// The marks around text that the page strikes out, which are those of markdown.
const STRUCK: &str = "~~";

/// The text of a page, and what was left out.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Page {
    /// The text that a person sees, one line per paragraph.
    pub(crate) text: String,
    /// The number of characters in the parts that a browser does not show as text.
    pub(crate) hidden: usize,
}

/// Reads the text of an HTML page, or gives up after `limit`: a page can be made so that reading
/// it takes hours. The thread then ends with the command.
pub(crate) fn read_within(html: String, limit: Duration) -> Option<Page> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || send.send(read(&html)));
    receive.recv_timeout(limit).ok()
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
        let mut all = self.attributes.iter();
        all.find(|attribute| *attribute.name.local == *name)
            .map(|attribute| attribute.value.to_lowercase())
    }

    /// How many columns or rows a cell takes. No rows at all means every row that follows.
    fn span(&self, name: &str) -> Option<usize> {
        usize::try_from(self.number(name)?).ok()
    }

    /// The whole number at the start of the value of an attribute.
    fn number(&self, name: &str) -> Option<i64> {
        let value = self.value(name)?;
        let value = value.trim_start();
        let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
        let after = digits.trim_start_matches(|c: char| c.is_ascii_digit());
        value[..value.len() - after.len()].parse().ok()
    }

    /// Whether it is a list that counts up.
    fn counts(&self) -> bool {
        self.name() == "ol" && self.value("reversed").is_none()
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
}

impl Tree {
    fn new() -> Tree {
        Tree {
            nodes: RefCell::new(vec![Node::default()]),
        }
    }

    fn add(&self, node: Node) -> usize {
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
    /// The closest list, when it counts its items.
    counted: Option<usize>,
    /// That list or item writes its number in plain digits.
    plain: bool,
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
            counted: match name {
                "ul" | "ol" | "menu" | "dir" => element.counts().then_some(at),
                _ => self.counted,
            },
            plain: style.plain.unwrap_or(if name == "ol" {
                element.value("type").is_none_or(|form| form == "1")
            } else {
                self.plain
            }),
            struck: self.struck || style.struck || matches!(name, "del" | "s" | "strike"),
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
    /// Whether the numbers of its list are plain digits, when it says so.
    plain: Option<bool>,
    struck: bool,
}

impl Style {
    fn of(element: &Element) -> Style {
        let (mut display, mut visibility, mut marker, mut line) = (None, None, None, None);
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
                "list-style" | "list-style-type" => (&mut marker, true),
                "text-decoration" | "text-decoration-line" => (&mut line, true),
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
        let plain = marker.and_then(|(value, _)| {
            let mut words = value.split_whitespace();
            let form = words.find(|word| !matches!(*word, "inside" | "outside" | "inherit"))?;
            Some(form == "decimal")
        });
        // A label over several lines gives each one its place.
        let label = element.name() == "tspan"
            && ["x", "dy"].iter().any(|name| element.value(name).is_some());
        Style {
            gone,
            invisible,
            block: block || label,
            plain,
            struck: line.is_some_and(|(value, _)| value.contains("line-through")),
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
    /// The number of the next item of each list that counts.
    numbers: HashMap<usize, i64>,
    /// For each open list item, where it starts, and the mark of the item around it.
    items: Vec<(usize, Option<usize>)>,
    /// Where the mark of a list item ends, while no text follows it.
    mark: Option<usize>,
    /// Whether the text at the end stands in [`STRUCK`] marks that are still open.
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
            match step {
                Step::Enter(at, around) => {
                    let node = &nodes[at];
                    self.text(&node.text, around);
                    let mut inside = around;
                    if let Some(element) = &node.element {
                        let style = Style::of(element);
                        inside = around.within(element, &style, nodes, at);
                        // An invisible item counts too, and one that is gone does not.
                        let is_counted = element.name() == "li"
                            && inside.content == Content::Text
                            && !inside.gone;
                        let number = inside
                            .counted
                            .filter(|_| is_counted)
                            .map(|list| self.number(nodes, list, element))
                            .filter(|_| inside.plain);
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
                            self.enter(element, inside.lists, style.block, number);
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

    /// The number of a list item, which the item, its list or the item before it gives.
    fn number(&mut self, nodes: &[Node], list: usize, item: &Element) -> i64 {
        let next = self.numbers.entry(list).or_insert_with(|| {
            let start = nodes[list].element.as_ref().and_then(|e| e.number("start"));
            start.unwrap_or(1)
        });
        let number = item.number("value").unwrap_or(*next);
        *next = number.saturating_add(1);
        number
    }

    fn text(&mut self, text: &str, around: Around) {
        if around.content != Content::Text {
            return;
        }
        if !around.shows() {
            self.hidden += text.chars().filter(|c| !c.is_whitespace()).count();
            return;
        }
        // A soft hyphen shows only where a line breaks, and a search for the word misses it.
        for c in text.chars().filter(|c| *c != '\u{AD}') {
            let is_space = matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{0C}');
            // Each line has marks of its own, also the lines of a `pre`.
            if (!is_space && !around.struck) || (around.pre && c == '\n') {
                self.end_struck();
            }
            self.keep_apart(c);
            if !c.is_whitespace() && around.struck && !self.is_struck {
                self.out.push_str(STRUCK);
                self.is_struck = true;
            }
            if !is_space || around.pre {
                self.out.push(c);
            } else if !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
                self.out.push(' ');
            }
        }
    }

    /// Closes the marks around struck text, before the spaces that follow it.
    fn end_struck(&mut self) {
        if std::mem::take(&mut self.is_struck) {
            let end = self.out.trim_end().len();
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

    fn enter(&mut self, element: &Element, lists: usize, block: bool, number: Option<i64>) {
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
                    self.out.push_str(&number.to_string());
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
        self.mark = self.mark.filter(|mark| *mark <= at);
    }

    fn line(&mut self) {
        self.end_struck();
        if !self.out.is_empty() && !self.out.ends_with('\n') && !self.waits() {
            self.out.push('\n');
        }
    }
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
    // To count the parts of every element takes minutes on a page with one long list.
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

    #[test]
    fn reads_a_long_list_fast() {
        let html = format!("<ol>{}</ol>", "<li>a".repeat(200_000));
        let page = read_within(html, Duration::from_secs(20)).unwrap();
        assert!(page.text.ends_with("\n200000. a\n"));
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
    fn marks_struck_text() {
        assert_pages(&[
            (
                "<p>Price: <del>100</del> 80 euro, <s>10 </s>days",
                "Price: ~~100~~ 80 euro, ~~10~~ days\n",
                0,
            ),
            (
                "<del><p>One <b>two</b></p><p>three</p></del>four <s> </s><strike hidden>x</strike><strike>five</strike>",
                "~~One two~~\n\n~~three~~\n\nfour ~~five~~\n",
                1,
            ),
            // Many editors strike text with a style of the element.
            (
                "<p><span style='text-decoration: line-through'>100</span> 80 <i style='text-decoration:underline'>euro</i>, <b style='TEXT-DECORATION-LINE:underline line-through'>10</b> days",
                "~~100~~ 80 euro, ~~10~~ days\n",
                0,
            ),
            // A hard space is no text either.
            (
                "<p>10 <del>&nbsp;</del>x <del>&nbsp;20&nbsp;</del>",
                "10 \u{A0}x \u{A0}~~20~~\n",
                0,
            ),
            (
                "<pre><s>a\n b</s> c</pre><table><tr><td><s>40</s><td>50</table>",
                "~~a~~\n ~~b~~ c\n\n~~40~~ | 50\n",
                0,
            ),
            (
                "<ul><li><s>Oak</s><li><s>Ash</s> tree</ul><p>10<sup><s>6</s></sup>",
                "- ~~Oak~~\n- ~~Ash~~ tree\n\n10^~~6~~\n",
                0,
            ),
        ]);
    }

    #[test]
    fn keeps_the_numbers_of_a_list() {
        assert_pages(&[
            ("<ol><li>One<li><p>Two</p></ol>", "1. One\n2. Two\n", 0),
            (
                "<ol start=5><li>a<li value=9>b<li>c</ol><ol start=-1><li>d<li>e</ol>",
                "5. a\n9. b\n10. c\n\n-1. d\n0. e\n",
                0,
            ),
            // An item that no browser shows does not count, and one without text does.
            (
                "<ol><li hidden>x<li>a<li><li style='visibility:hidden'>y<li>b</ol>",
                "1. a\n4. b\n",
                2,
            ),
            (
                "<ol><li>a<ul><li>b</ul><ol><li>c<li>d</ol><li><ol><li>e</ol><li>f</ol>",
                "1. a\n  - b\n  1. c\n  2. d\n2. 1. e\n3. f\n",
                0,
            ),
            // Letters, Roman numbers and a list that counts down get no number that they do not show.
            (
                "<ol type=a><li>a</ol><ol reversed><li>b</ol><ol start=x><li>c</ol>",
                "- a\n\n- b\n\n1. c\n",
                0,
            ),
            // Word processors give the style to each item.
            (
                "<ol><li style='list-style-type:decimal'>a<li style='list-style-type:decimal'>b\
                 <ol><li style='list-style-type: lower-alpha'>c</ol></ol>",
                "1. a\n2. b\n  - c\n",
                0,
            ),
            (
                "<ol style='list-style:none inside'><li>a<li style='list-style:decimal'>b</ol>\
                 <ol style='list-style:inside'><li>c</ol><ol type=i><li>d<ol><li>e</ol></ol>",
                "- a\n2. b\n\n1. c\n\n- d\n  1. e\n",
                0,
            ),
            (
                "<table><tr><td><ol><li>a<li>b</ol><td>5</table><p>2. <p>x",
                "1. a 2. b | 5\n\n2.\n\nx\n",
                0,
            ),
        ]);
    }

    #[test]
    fn leaves_out_a_soft_hyphen() {
        assert_pages(&[(
            "<p>car&shy;pen\u{AD}ter<pre>wood&shy;en</pre>",
            "carpenter\n\nwooden\n",
            0,
        )]);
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
    fn keeps_a_page_of_wide_cells_small() {
        let html = format!("<table>{}", "<tr><td colspan=1000>a<td>b".repeat(1000));
        assert!(read(&html).text.len() < 300_000);
        let html = format!("<table><tr>{}", "<td colspan=1000>a".repeat(1000));
        assert_eq!(read(&html).text.matches('a').count(), 1000);
    }

    #[test]
    fn reads_any_mix_of_tags() {
        const PARTS: [&str; 30] = [
            "<table>",
            "</table>",
            "<tr>",
            "<td>",
            "<td colspan=2 rowspan=3>",
            "<s>",
            "</s>",
            "<ol>",
            "</ol>",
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
