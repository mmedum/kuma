//! The whole store as one page for a browser: its items, why they belong together, and what waits for
//! the owner. It reads the files that it is given, and writes and prints nothing.

mod answer;
mod clusters;
mod html;
mod layout;
mod map;
mod page;
mod reasons;
mod word;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::Serialize;

use crate::check::waiting::{self, Waiting};
use crate::page::blocks;
use crate::page::document::Document;
use crate::page::files::{self, Place};
use crate::page::front_matter::{self, FrontMatter, GENERATED, VERIFIED, Value};
use crate::page::kind::Status;
use crate::page::kinds::{Kind, Kinds};
use crate::page::line::{Line, WAITING};
use crate::page::link;
use crate::store::create;
use crate::text::shown;
use crate::view::html::Writer;
use crate::view::map::Cluster;

/// What the page is made from.
pub(crate) struct Input<'a> {
    /// The folder of the store.
    pub(crate) store: &'a Path,
    /// The markdown and the kind files of one commit, as paths from the store root.
    pub(crate) files: &'a [(PathBuf, Vec<u8>)],
    /// The kinds of that commit.
    pub(crate) kinds: &'a Kinds,
    /// The date as YYYY-MM-DD, which tells what has to be looked at again.
    pub(crate) today: Option<&'a str>,
    /// Why newer saves can be missing.
    pub(crate) problem: Option<&'a str>,
    /// The files that changed since the last view; none at the first one.
    pub(crate) changed: &'a BTreeSet<PathBuf>,
}

/// One item, as the script of the page reads it.
#[derive(Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a separate fact that the script reads by its name"
)]
struct Item {
    path: String,
    title: String,
    description: String,
    kind: String,
    status: String,
    names: Vec<String>,
    tags: Vec<String>,
    created: String,
    changed: String,
    confirmed: String,
    /// The path of the item that takes the place of this one.
    successor: String,
    /// Whether it came from outside and the owner has not confirmed it.
    outside: bool,
    /// Whether a join left two versions on it.
    unsettled: bool,
    /// Whether it changed since the last view.
    fresh: bool,
    /// What a person is, for a person whose page says it.
    word: Option<String>,
    /// Whether the map has a line from the owner to it: the owner works on each project, and the page
    /// of a person can name the owner.
    near: bool,
    /// Where it stands on the map, if it has a star.
    place: Option<map::Place>,
    /// The answer to copy when the whole item waits for a yes; empty otherwise.
    yes: String,
}

/// One thing that waits for the owner.
#[derive(Serialize)]
struct Ask {
    /// The place of the item in the list of items.
    item: usize,
    /// `proposal` or `check`.
    what: &'static str,
    date: String,
    /// The words of the line; empty when the whole item waits.
    text: String,
}

/// Why one item points to another.
#[derive(Serialize)]
struct Link {
    from: usize,
    to: usize,
    #[serde(flatten)]
    reason: reasons::Reason,
}

/// Everything that the script of the page reads.
#[derive(Serialize)]
struct Data<'a> {
    problem: Option<&'a str>,
    /// The names of the kinds, in the order of the store.
    kinds: Vec<&'a str>,
    items: Vec<Item>,
    asks: Vec<Ask>,
    links: Vec<Link>,
    /// The clusters of the map, the largest first.
    clusters: Vec<Cluster>,
    /// The files that cannot be read.
    unreadable: Vec<String>,
}

/// What the files of a store hold for the page.
#[derive(Default)]
struct Store<'a> {
    documents: Vec<Document>,
    /// The text of the core page.
    core: &'a str,
    /// The pages on which a join left two versions.
    unsettled: BTreeSet<PathBuf>,
    /// The files that cannot be read.
    unreadable: Vec<String>,
}

/// Sorts the files into what the page needs.
fn read<'a>(input: &Input<'a>) -> Store<'a> {
    let mut store = Store::default();
    for (path, bytes) in input.files {
        let text = str::from_utf8(bytes).ok();
        let place = files::place(path, input.kinds);
        match place {
            Place::Unsettled => store.unsettled = pages_in(text.unwrap_or_default()),
            Place::Item(_) | Place::NoKind | Place::Core => {
                let text = text.filter(|text| front_matter::parse(text).is_ok());
                let Some(text) = text else {
                    store.unreadable.push(shown(path));
                    continue;
                };
                if place == Place::Core {
                    store.core = text;
                }
                let document = Document::new(path.clone(), text.to_owned(), true, input.kinds);
                store.documents.push(document);
            }
            _ => {}
        }
    }
    store
}

/// The page as HTML.
pub(crate) fn render(input: &Input) -> Result<String, serde_json::Error> {
    let Store {
        documents,
        core,
        unsettled,
        unreadable,
    } = read(input);
    let owner = create::owner_in(core).unwrap_or("the owner");
    let known: BTreeMap<&Path, usize> = documents
        .iter()
        .enumerate()
        .map(|(at, document)| (document.path.as_path(), at))
        .collect();
    let mut data = Data {
        problem: input.problem,
        kinds: input
            .kinds
            .kinds
            .iter()
            .map(|kind| kind.name.as_str())
            .collect(),
        items: Vec::new(),
        asks: Vec::new(),
        links: Vec::new(),
        clusters: Vec::new(),
        unreadable,
    };
    let mut bodies = Vec::new();
    for (at, document) in documents.iter().enumerate() {
        let Ok(fields) = &document.front_matter else {
            continue;
        };
        let mut item = item(document, fields, owner);
        item.unsettled = unsettled.contains(&document.path);
        item.fresh = input.changed.contains(&document.path);
        let word = word::of(document, owner);
        item.near = item.kind == map::PROJECT || word.as_ref().is_some_and(|word| word.near);
        item.word = word.map(|word| word.text);
        let can_propose = waiting::can_propose(fields, document.kind());
        let can_answer = can_propose && !item.outside;
        if can_answer && matches!(fields.status(), Some(Status::Draft | Status::SetAside)) {
            item.yes = answer::yes(&document.path, "", "");
        }
        data.items.push(item);
        data.asks.extend(asks(at, document, fields, input.today));
        let links = reasons::of(document).into_iter();
        data.links.extend(links.filter_map(|(path, mut reason)| {
            if !can_propose && WAITING.contains(&reason.mark.as_str()) {
                reason.mark.clear();
            }
            let to = *known.get(path.as_path()).filter(|to| **to != at)?;
            Some(Link {
                from: at,
                to,
                reason,
            })
        }));
        let writer = Writer {
            document,
            store: input.store,
            owner,
            can_propose,
            can_answer,
            is_item: &|path| known.contains_key(path),
        };
        bodies.push(writer.body());
    }
    data.clusters = map::place(&mut data.items, &data.links, input.kinds);
    // Only a star has a line to the owner.
    for item in &mut data.items {
        if item.place.is_none() {
            item.word = None;
            item.near = false;
        }
    }
    page::whole(&data, &bodies)
}

/// The pages that `unsettled.md` names, one at the start of each line.
fn pages_in(unsettled: &str) -> BTreeSet<PathBuf> {
    let lines = unsettled.lines();
    lines
        .filter_map(|line| line.strip_prefix("- `")?.split_once('`'))
        .map(|(path, _)| PathBuf::from(path))
        .collect()
}

fn item(document: &Document, fields: &FrontMatter, owner: &str) -> Item {
    let field = |key: &str| fields.text(key).unwrap_or_default().to_owned();
    let list = |key: &str| {
        let value = fields.get(key).map(|field| &field.value);
        value.map_or_else(Vec::new, |value| value.texts().to_vec())
    };
    let time = |key: &str| {
        let value: Option<&Value> = fields.get(key).map(|field| &field.value);
        let time = value.and_then(|value| value.entry_text("at"));
        time.unwrap_or_default().to_owned()
    };
    let is_core = document.place == Place::Core;
    let successor = fields.text("superseded_by").and_then(link::in_field);
    Item {
        path: portable(&document.path),
        title: if is_core {
            owner.to_owned()
        } else {
            field("title")
        },
        description: field("description"),
        kind: match document.kind() {
            _ if is_core => "core".to_owned(),
            Some(kind) => kind.name.clone(),
            None => "no kind".to_owned(),
        },
        status: field("status"),
        names: list("aliases"),
        tags: list("tags"),
        created: field("created"),
        changed: time(GENERATED),
        confirmed: time(VERIFIED),
        successor: successor.map_or_default(|path| portable(&path)),
        outside: !is_core && waiting::is_unconfirmed_outside(fields, document.kind()),
        unsettled: false,
        fresh: false,
        word: None,
        near: false,
        place: None,
        yes: String::new(),
    }
}

/// A path as the script compares it.
fn portable(path: &Path) -> String {
    files::portable(path).to_string_lossy().into_owned()
}

/// What the item at place `at` asks of the owner.
fn asks(at: usize, document: &Document, fields: &FrontMatter, today: Option<&str>) -> Vec<Ask> {
    let kind: Option<&Kind> = document.kind.as_ref().map(Rc::as_ref);
    let waiting = Waiting::read(&document.path, &document.text, fields, kind, today);
    let of_line = |what: &'static str, line: &Line| Ask {
        item: at,
        what,
        date: line.date().to_owned(),
        text: blocks::seen(&line.about().join(" | ")),
    };
    let of_item = |what: &'static str| Ask {
        item: at,
        what,
        date: String::new(),
        text: String::new(),
    };
    let mut asks = Vec::new();
    asks.extend(waiting.is_draft.then(|| of_item("proposal")));
    asks.extend(
        waiting
            .proposed
            .iter()
            .map(|line| of_line("proposal", line)),
    );
    asks.extend(waiting.is_stale.then(|| of_item("check")));
    asks.extend(waiting.due.iter().map(|line| of_line("check", line)));
    asks
}
