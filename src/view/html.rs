//! The text of an item as safe HTML. Every text of the store counts as untrusted: no HTML of it
//! reaches the page as HTML, and only `http` and `https` addresses and the raw files of a few types
//! become links.

use std::fmt::Write as _;
use std::ops::{Range, RangeInclusive};
use std::path::Path;

use pulldown_cmark::{CowStr, Event, HeadingLevel, LinkType, Parser, Tag, TagEnd, html};

use crate::page::blocks;
use crate::page::body::{self, Item, after_fields};
use crate::page::document::{Document, holds_raw_text};
use crate::page::files;
use crate::page::front_matter::{FrontMatter, Value};
use crate::page::hidden::hidden;
use crate::page::kind::is_date;
use crate::page::kinds::RESOURCE;
use crate::page::line::Line;
use crate::page::link;
use crate::view::answer;

/// The types of a raw file that a browser shows as a picture, as plain text or in its own viewer for
/// PDF. HTML and SVG would run their scripts as a page.
const SHOWN: [&str; 7] = ["pdf", "txt", "png", "jpg", "jpeg", "gif", "webp"];

/// Writes the body of one item.
pub(crate) struct Writer<'a> {
    pub(crate) document: &'a Document,
    /// The folder of the store, where the raw files lie.
    pub(crate) store: &'a Path,
    /// What the page calls the owner.
    pub(crate) owner: &'a str,
    /// Whether a mark in the item waits for an answer.
    pub(crate) can_propose: bool,
    /// Whether the owner can say yes here. The page of an item from outside gives no answer to copy,
    /// because its words are not the owner's.
    pub(crate) can_answer: bool,
    /// Whether the page shows the file at this path from the store root.
    pub(crate) is_item: &'a dyn Fn(&Path) -> bool,
}

/// One block of the body outside every other one, with its place in the text.
type Block<'e> = (Vec<Event<'e>>, Range<usize>);

impl Writer<'_> {
    /// The body in its sections. An empty section is left out.
    pub(crate) fn body(&self) -> String {
        let Ok(fields) = &self.document.front_matter else {
            return String::new();
        };
        let text = after_fields(&self.document.text, fields.body_line);
        if holds_raw_text(self.document) {
            let mut out = format!("<pre>{}</pre>", escaped(text.trim()));
            add_section(&mut out, "<h2>Where it is from</h2>", &self.origins(fields));
            return out;
        }
        let mut out = String::new();
        let (mut heading, mut content) = (String::new(), String::new());
        for (events, range) in blocks_of(text) {
            if matches!(
                events.first(),
                Some(Event::Start(Tag::Heading {
                    level: HeadingLevel::H2,
                    ..
                }))
            ) {
                add_section(&mut out, &heading, &content);
                heading = self.safe(events);
                content.clear();
                continue;
            }
            let start = fields.body_line + text[..range.start].matches('\n').count();
            let end = start + text[range].trim_end().matches('\n').count();
            let rows = matches!(events.first(), Some(Event::Start(Tag::List(_))))
                .then(|| self.rows(&(start..=end)))
                .flatten();
            content.push_str(&rows.unwrap_or_else(|| self.safe(events)));
        }
        add_section(&mut out, &heading, &content);
        add_section(&mut out, "<h2>Where it is from</h2>", &self.origins(fields));
        out
    }

    /// The list on these lines as dated lines, when it holds nothing else.
    fn rows(&self, lines: &RangeInclusive<usize>) -> Option<String> {
        let items = self.document.body.iter().flat_map(|body| &body.items);
        let rows: Option<Vec<String>> = items
            .filter(|item| lines.contains(&item.line))
            .map(|item| self.row(item))
            .collect();
        Some(format!("<ul class=\"lines\">{}</ul>", rows?.concat()))
    }

    /// One dated line: its date, its text, who said it, and what its mark means.
    fn row(&self, item: &Item) -> Option<String> {
        if item.depth > 0 {
            return None;
        }
        let folder = link::folder_of(&self.document.path);
        let line = Line::read(folder, &item.section, &item.text)?;
        if !is_date(line.date()) {
            return None;
        }
        let mark = line.marked();
        let meaning = match mark {
            "proposed" if self.can_propose => "waits for your yes",
            "set-aside" if self.can_propose => "waits, and nobody answered",
            "claimed" => "only its source says so",
            _ => "",
        };
        let mut out = format!("<li class=\"{mark}\"><time>{}</time><div>", line.date());
        if let Some((_, state, _)) = line.commitment() {
            let _ = write!(out, "<b class=\"label\">{}</b> ", escaped(state));
        }
        let text = self.inline(&line.about().join(" | "));
        let _ = write!(out, "<span class=\"text\">{text}</span>");
        // Nearly every line is the owner's, so the page says that once at its end.
        if line.source() == "owner" && mark.is_empty() {
            out.push_str("</div></li>");
            return Some(out);
        }
        let _ = write!(out, "<small>{}", self.source(line.source()));
        if !meaning.is_empty() {
            let _ = write!(out, " <mark class=\"label\">{meaning}</mark>");
        }
        let note = blocks::seen(&line.about().join(" | "));
        // A yes without words would be one to the whole item.
        if self.can_answer && line.mark && !note.is_empty() {
            out.push_str(&button(&answer::yes(
                &self.document.path,
                line.date(),
                &note,
            )));
        }
        out.push_str("</small></div></li>");
        Some(out)
    }

    /// Who or what said a line.
    fn source(&self, source: &str) -> String {
        match source {
            "owner" => return format!("<span class=\"label\">{}</span>", escaped(self.owner)),
            "claude" => return "<span class=\"label\">Claude</span>".to_owned(),
            _ => {}
        }
        if is_web(source) {
            let host = source.split('/').nth(2).unwrap_or(source);
            return web_link(source, host);
        }
        if (self.is_item)(Path::new(source)) {
            return format!("<a href=\"{}\">{}</a>", page_of(source), escaped(source));
        }
        escaped(source)
    }

    /// One part of a dated line. Inside its line, a part that starts with `-` or `#` is no list
    /// item and no heading.
    fn inline(&self, text: &str) -> String {
        let text = format!("| {text}");
        let mut events: Vec<Event> = Parser::new_ext(&text, body::options()).collect();
        events.retain(|event| {
            !matches!(
                event,
                Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph)
            )
        });
        if let Some(Event::Text(first)) = events.first_mut() {
            let rest = first.strip_prefix('|').unwrap_or(first).trim_start();
            *first = CowStr::from(rest.to_owned());
        }
        self.safe(events)
    }

    /// The events as HTML, with the HTML of the text as plain text.
    fn safe<'e>(&self, events: impl IntoIterator<Item = Event<'e>>) -> String {
        let mut kept = Vec::new();
        let mut links = Vec::new();
        let mut images = Vec::new();
        // One block of HTML comes in several events, and a comment can go over all of them.
        let mut block = String::new();
        for event in events {
            match event {
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    let (href, after) = self.target(link_type, &dest_url);
                    if let Some(href) = &href {
                        kept.push(Event::Start(Tag::Link {
                            link_type: LinkType::Inline,
                            dest_url: CowStr::from(href.clone()),
                            title: CowStr::Borrowed(""),
                            id: CowStr::Borrowed(""),
                        }));
                    }
                    links.push((href.is_some(), after));
                }
                Event::End(TagEnd::Link) => {
                    let (is_written, after) = links.pop().unwrap_or_default();
                    if is_written {
                        kept.push(Event::End(TagEnd::Link));
                    }
                    kept.push(Event::Text(CowStr::from(after)));
                }
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    ..
                }) => images.push(self.target(link_type, &dest_url).1),
                Event::End(TagEnd::Image) => {
                    kept.push(Event::Text(CowStr::from(images.pop().unwrap_or_default())));
                }
                Event::Start(Tag::HtmlBlock) => {}
                Event::Html(text) => block.push_str(&text),
                Event::End(TagEnd::HtmlBlock) => {
                    let text = body::COMMENTS.replace_all(&block, "").trim().to_owned();
                    block.clear();
                    if !text.is_empty() {
                        kept.push(Event::Start(Tag::Paragraph));
                        kept.push(Event::Text(CowStr::from(text)));
                        kept.push(Event::End(TagEnd::Paragraph));
                    }
                }
                Event::InlineHtml(text) => {
                    let text = body::COMMENTS.replace_all(&text, "").into_owned();
                    kept.push(Event::Text(CowStr::from(text)));
                }
                event => kept.push(event),
            }
        }
        let mut out = String::new();
        html::push_html(&mut out, kept.into_iter());
        out
    }

    /// Where a link leads, if anywhere, and what stands after its text, which is the path of a raw
    /// file.
    fn target(&self, link_type: LinkType, target: &str) -> (Option<String>, String) {
        if is_web(target) {
            return (Some(target.to_owned()), String::new());
        }
        let is_path = !matches!(link_type, LinkType::Email | LinkType::WikiLink { .. });
        let path = link::resolve(link::folder_of(&self.document.path), target);
        let Some(path) = path.filter(|_| is_path) else {
            return (None, String::new());
        };
        let name = path.to_string_lossy();
        if (self.is_item)(&path) {
            (Some(page_of(&name)), String::new())
        } else if files::is_markdown(&path) {
            (None, String::new())
        } else {
            (self.address_of(&path), format!(" ({name})"))
        }
    }

    /// The address that opens a raw file, when a browser shows its type without running it as a page.
    fn address_of(&self, path: &Path) -> Option<String> {
        let kind = path.extension()?.to_str()?.to_ascii_lowercase();
        (is_raw_file(path) && SHOWN.contains(&kind.as_str()))
            .then(|| self.store.join(path).to_str().map(file_address))
            .flatten()
    }

    /// The raw file of a source and what the item names outside the store.
    fn origins(&self, fields: &FrontMatter) -> String {
        let mut out = String::new();
        if let Some(file) = fields.text(RESOURCE).and_then(link::in_field) {
            let name = escaped(&file.to_string_lossy());
            let name = match self.address_of(&file) {
                Some(address) => format!("<a href=\"{}\">{name}</a>", escaped(&address)),
                None => name,
            };
            let button = is_raw_file(&file).then(|| {
                let place = files::normalize(&self.store.join(&file));
                format!(
                    " <button type=\"button\" class=\"label path\" value=\"{}\">Copy the path</button>",
                    escaped(&place.to_string_lossy())
                )
            });
            let _ = write!(out, "<p>{name}{}</p>", button.unwrap_or_default());
        }
        let sources = fields.get("sources").map(|field| &field.value);
        let Some(Value::Maps(sources)) = sources else {
            return out;
        };
        for source in sources {
            let entry = |name: &str| source.entry_text(name).filter(|text| !text.is_empty());
            let Some(place) = entry("resource") else {
                continue;
            };
            let name = entry("title").unwrap_or(place);
            let link = if is_web(place) {
                web_link(place, name)
            } else {
                escaped(name)
            };
            let _ = write!(out, "<p>{link}</p>");
        }
        out
    }
}

/// Whether a path can name a raw file. Another clone can push a path that no check saw, and a line
/// break or a hidden character in a copied path can do harm where somebody pastes it.
fn is_raw_file(path: &Path) -> bool {
    let is_plain = |name: &str| !name.contains(char::is_control) && hidden(name).is_empty();
    files::is_raw_place(path) && path.to_str().is_some_and(is_plain)
}

fn add_section(out: &mut String, heading: &str, content: &str) {
    if !content.trim().is_empty() {
        let _ = write!(out, "<section>{heading}{content}</section>");
    }
}

fn web_link(address: &str, name: &str) -> String {
    format!("<a href=\"{}\">{}</a>", escaped(address), escaped(name))
}

/// A button that copies an answer.
fn button(answer: &str) -> String {
    format!(
        " <button type=\"button\" class=\"label\" value=\"{}\">Copy a yes for Claude</button>",
        escaped(answer)
    )
}

/// The blocks of `text` that stand in no other block.
fn blocks_of(text: &str) -> Vec<Block<'_>> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut depth = 0_usize;
    for (event, range) in Parser::new_ext(text, body::options()).into_offset_iter() {
        let opens = matches!(event, Event::Start(_));
        let closes = matches!(event, Event::End(_));
        match blocks.last_mut() {
            Some((events, _)) if depth > 0 => events.push(event),
            _ => blocks.push((vec![event], range)),
        }
        depth = depth + usize::from(opens) - usize::from(closes);
    }
    blocks
}

/// Whether an address is one of the web. The others can run a script or open a program.
fn is_web(address: &str) -> bool {
    let address = address.to_ascii_lowercase();
    address.starts_with("https://") || address.starts_with("http://")
}

/// The address of an item inside the page.
fn page_of(path: &str) -> String {
    format!("#/page/{}", encoded(path))
}

/// The address of a file on this machine, from its whole path.
fn file_address(path: &str) -> String {
    if !cfg!(windows) {
        return format!("file://{}", encoded(path));
    }
    let path = path.replace('\\', "/");
    match path.split_once(':') {
        Some((drive, rest)) => format!("file:///{drive}:{}", encoded(rest)),
        // A folder of another machine starts with two slashes and its name.
        None => format!("file:{}", encoded(&path)),
    }
}

/// A path as an address writes it.
fn encoded(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_./".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The text without a character that means something in HTML, also inside quote marks.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Writer;
    use crate::page::document::Document;
    use crate::page::kinds::Kinds;

    #[cfg(not(windows))]
    const STORE: [&str; 2] = [
        "/home/kim/my \"store\"",
        "file:///home/kim/my%20%22store%22",
    ];
    #[cfg(windows)]
    const STORE: [&str; 2] = [r"C:\Users\Kim\my store", "file:///C:/Users/Kim/my%20store"];

    fn body(text: &str) -> String {
        page("", text)
    }

    /// The body of a page with these fields and this text.
    fn page(fields: &str, text: &str) -> String {
        let text = format!("---\ntitle: Sam\n{fields}---\n\n{text}\n");
        let document = Document::new("people/sam.md".into(), text, true, &Kinds::default());
        Writer {
            document: &document,
            store: Path::new(STORE[0]),
            owner: "Kim & Co",
            can_propose: true,
            can_answer: true,
            is_item: &|path| path == Path::new("people/ann lee.md"),
        }
        .body()
    }

    #[test]
    fn no_html_of_the_store_reaches_the_page_as_html() {
        for (text, expected) in [
            (
                "a <b onclick=x>b</b>",
                "<p>a &lt;b onclick=x&gt;b&lt;/b&gt;</p>\n",
            ),
            (
                "<script>\nrun()\n</script>",
                "<p>&lt;script&gt;\nrun()\n&lt;/script&gt;</p>\n",
            ),
            ("<!-- a\n\nb -->", ""),
            ("a <!-- b --> c", "<p>a  c</p>\n"),
            ("[a](javascript:run)", "<p>a</p>\n"),
            ("[a](data:text/html,b)", "<p>a</p>\n"),
            ("![a](https://example.com/a.png)", "<p>a</p>\n"),
            (
                "[a](https://example.com/?a=\"b)",
                "<p><a href=\"https://example.com/?a=%22b\">a</a></p>\n",
            ),
            (
                "- 2026-12-20 | <i>a</i> | <https://example.com/a'b>",
                "<ul class=\"lines\"><li class=\"\"><time>2026-12-20</time><div><span class=\"text\">&lt;i&gt;a&lt;/i&gt;</span><small><a href=\"https://example.com/a&#39;b\">example.com</a></small></div></li></ul>",
            ),
        ] {
            let expected = match expected {
                "" => String::new(),
                _ => format!("<section>{expected}</section>"),
            };
            assert_eq!(body(text), expected, "{text}");
        }
    }

    #[test]
    fn a_link_leads_to_an_item_and_a_raw_file_shows_its_path() {
        for (text, expected) in [
            (
                "[Ann](<ann lee.md>)",
                "<a href=\"#/page/people/ann%20lee.md\">Ann</a>",
            ),
            ("[Plan](../sources/plan.html)", "Plan (sources/plan.html)"),
            ("![Plan](../sources/plan.png)", "Plan (sources/plan.png)"),
            ("[Plan](../plans/plan.pdf)", "Plan (plans/plan.pdf)"),
            ("[Gone](gone.md)", "Gone"),
        ] {
            let expected = format!("<section><p>{expected}</p>\n</section>");
            assert_eq!(body(text), expected, "{text}");
        }
    }

    #[test]
    fn a_raw_file_opens_only_when_its_type_can_hold_no_script() {
        for (name, opens) in [
            ("plan.pdf", true),
            ("plan.PDF", true),
            ("plan.txt", true),
            ("plan.png", true),
            ("plan.jpg", true),
            ("plan.jpeg", true),
            ("plan.gif", true),
            ("plan.webp", true),
            ("plan.html", false),
            ("plan.htm", false),
            ("plan.xhtml", false),
            ("plan.svg", false),
            ("plan.xml", false),
            ("plan.pdf.html", false),
            ("plan", false),
        ] {
            let address = format!("{}/sources/{name}", STORE[1]);
            let found = body(&format!("[Plan](../sources/{name})"));
            let expected = if opens {
                format!("<a href=\"{address}\">Plan</a> (sources/{name})")
            } else {
                format!("Plan (sources/{name})")
            };
            assert_eq!(found, format!("<section><p>{expected}</p>\n</section>"));
            let found = page(&format!("resource: /sources/{name}\n"), "");
            let link = format!("<a href=\"{address}\">sources/{name}</a>");
            assert_eq!(found.contains(&link), opens, "{found}");
            assert!(found.contains(&format!("sources/{name}")), "{found}");
            assert!(found.contains("Copy the path"), "{found}");
        }
    }

    #[test]
    fn a_path_that_names_no_raw_file_gives_nothing_to_open_or_copy() {
        for path in [
            "/%2Fetc%2Fplan.pdf",
            "/..%2F..%2Fplan.pdf",
            "/sources/..%2F..%2Fplan.pdf",
            "/sources/plan%0Arun%0A.pdf",
            "/sources/plan%E2%80%AE.pdf",
            "/people/plan.pdf",
        ] {
            let found = page(&format!("resource: {path}\n"), "");
            assert!(found.contains("<p>"), "{path}: {found}");
            assert!(!found.contains("<a "), "{path}: {found}");
            assert!(!found.contains("<button"), "{path}: {found}");
        }
    }

    #[test]
    fn a_dated_line_shows_its_date_its_state_its_source_and_its_mark() {
        let expected = "<section><h2>Notes</h2>\n<ul class=\"lines\">\
            <li class=\"proposed\"><time>2026-12-20</time><div><b class=\"label\">open</b> <span class=\"text\"># Ask | <em>Ann</em></span><small><span class=\"label\">Claude</span> <mark class=\"label\">waits for your yes</mark> <button type=\"button\" class=\"label\" value=\"My answer is yes to the note of 2026-12-20 in “people/sam.md”: “# Ask | Ann”. Read it again first, and save my yes only when it still says the same.\">Copy a yes for Claude</button></small></div></li>\
            <li class=\"\"><time>2026-12-19</time><div><span class=\"text\">Paid</span></div></li>\
            </ul></section>";
        let text = "## Empty\n\n## Notes\n\n- 2026-12-20 | open | # Ask | *Ann* | claude | proposed\n- 2026-12-19 | Paid | owner";
        assert_eq!(body(text), expected);
    }

    #[test]
    fn a_note_without_words_gives_no_answer_to_copy() {
        let found = body("- 2026-12-20 | ![](https://example.com/a.png) | claude | proposed");
        assert!(found.contains("waits for your yes"), "{found}");
        assert!(!found.contains("<button"), "{found}");
    }

    #[test]
    fn a_list_with_anything_but_dated_lines_keeps_all_of_its_text() {
        for (text, part) in [
            (
                "- 2026-12-20 | Paid | owner\n  - to Ann\n\n  in cash",
                "in cash",
            ),
            (
                "- 2026-12-20 | Paid | owner\n  - 2026-12-19 | the first half | owner",
                "the first half",
            ),
            ("- 2026-12-20 | Paid | owner\n- the rest", "the rest"),
        ] {
            let found = body(text);
            assert!(found.contains("2026-12-20 | Paid | owner"), "{found}");
            assert!(found.contains(part), "{found}");
        }
    }
}
