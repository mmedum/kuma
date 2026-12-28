//! Joins the lines of the pages of two sides, with the last version that both share as the
//! reference. [Joining a page](../../docs/sync.md#joining-a-page) states the rules, and the numbers
//! here are theirs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::page::body;
use crate::page::files;
use crate::page::kind::is_date;
use crate::page::kinds::Order;
use crate::page::line::{Line, WAITING};
use crate::page::parts::{self, Name, Page};

/// The pages of one version of the store.
pub(crate) type Pages = BTreeMap<PathBuf, Page>;

/// What Claude has to look at after a join: the page and the reason.
pub(crate) type Notes = BTreeSet<(PathBuf, String)>;

const FORGOTTEN: &str = "one side forgot something on this page, and the other changed the page; what was forgotten is gone, so read what is left";
const WAITS_AGAIN: &str = "one side answered a proposal, and the other took it away or changed its words; it waits for the owner again";
const TAKEN_AND_CHANGED: &str =
    "one side took a line away, and the other moved or changed it; it stays";
const BOTH_CHANGED: &str = "both sides changed one line, each in another way; both lines stay";
const BOTH_REPLACED: &str = "both sides replaced or took away one text; what each wrote stays";
const BOTH_TOOK: &str =
    "each side took away another line, so that nothing would be left; both lines stay";
const DELETED_AND_CHANGED: &str = "one side deleted the page, and the other changed it; it stays";
const TWO_NEW: &str = "both sides made a page under this name; it holds the text of both";
const ANSWERED_AND_CHANGED: &str =
    "one side changed the status, and the other the status or the text";

/// What the join has to know beside the pages.
pub(crate) struct Facts<'a> {
    /// Whether each side forgot something: its `erased.md` names one more topic.
    pub(crate) forgot: [bool; 2],
    /// The order of the dated lines in a section of a page, if it has one.
    pub(crate) order: &'a dyn Fn(&Path, &str) -> Option<Order>,
    /// Whether a page that no side changed states a fact with these words.
    pub(crate) elsewhere: &'a dyn Fn(&[String]) -> bool,
}

/// A block of a page and its place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Part {
    path: PathBuf,
    section: Name,
    text: String,
    /// How many equal blocks stand above it in the section.
    copy: usize,
    says: Says,
}

/// What a block says, which stays the same when it moves or gets another date, mark or source.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Says {
    words: Vec<String>,
    /// The date of a dated line.
    date: Option<String>,
    /// Whether it waits for an answer of the owner.
    waits: bool,
}

impl Says {
    fn read(text: &str) -> Says {
        let items = body::read(text, 0).items;
        let line = items.first().and_then(|item| {
            let line = Line::read("", &item.text)?;
            // A line that waits has an answer of its own, also without a valid source.
            (line.mark || line.is_dated()).then_some((item, line))
        });
        let Some((item, line)) = line else {
            return Says {
                words: vec![text.to_owned()],
                date: None,
                waits: false,
            };
        };
        let mut words = line.words();
        // A list inside the line is a part of what it says.
        let below: Vec<&str> = text.lines().skip(item.last_line).collect();
        words.extend((!below.is_empty()).then(|| below.join("\n")));
        Says {
            words,
            date: Some(line.date().to_owned()),
            waits: line.mark,
        }
    }

    fn is_fact(&self) -> bool {
        self.date.is_some() && !self.waits
    }

    fn is_same(&self, other: &Says) -> bool {
        self.words == other.words && self.date.is_some() == other.date.is_some()
    }
}

/// What one side did to the blocks.
struct Change {
    gone: BTreeSet<Part>,
    new: BTreeSet<Part>,
    /// Where each block went that the side took away in one place and wrote in another, or with
    /// another date, mark or source.
    moved: BTreeMap<Part, BTreeSet<Part>>,
}

impl Change {
    fn of(old: &BTreeSet<Part>, side: &BTreeSet<Part>) -> Change {
        let (gone, new) = (old - side, side - old);
        let mut moved: BTreeMap<Part, BTreeSet<Part>> = BTreeMap::new();
        for part in &gone {
            // A guess in the words of a fact is not that fact.
            let to = new.iter().filter(|new| {
                new.says.is_same(&part.says) && !(part.says.is_fact() && new.says.waits)
            });
            let to: BTreeSet<Part> = to.cloned().collect();
            if !to.is_empty() {
                moved.insert(part.clone(), to);
            }
        }
        Change { gone, new, moved }
    }

    /// The new texts of a section that come from no older block.
    fn written(&self, path: &Path, section: &Name) -> BTreeSet<&str> {
        let new = self.new.iter();
        new.filter(|part| part.path == path && part.section == *section)
            .filter(|part| !self.moved.values().any(|to| to.contains(*part)))
            .map(|part| part.text.as_str())
            .collect()
    }
}

struct Join<'a> {
    old: &'a Pages,
    sides: [&'a Pages; 2],
    facts: &'a Facts<'a>,
    changes: [Change; 2],
    /// The blocks that the joined pages hold.
    result: BTreeSet<Part>,
    /// The ones that rule 6 keeps.
    kept: BTreeSet<Part>,
    notes: Notes,
}

/// The joined text of each page that a side holds, and what Claude has to look at. The second of
/// the `sides` is the one on the remote. `None` as the text says that the page goes.
pub(crate) fn join(
    old: &Pages,
    sides: [&Pages; 2],
    facts: &Facts,
) -> (BTreeMap<PathBuf, Option<String>>, Notes) {
    let before = parts_of(old);
    let after = sides.map(parts_of);
    let changes = [&after[0], &after[1]].map(|side| Change::of(&before, side));
    // Rule 1.
    let both = &after[0] & &after[1];
    let mut result = &before & &both;
    result.extend(changes.iter().flat_map(|change| change.new.iter().cloned()));
    let mut join = Join {
        old,
        sides,
        facts,
        changes,
        result,
        kept: BTreeSet::new(),
        notes: Notes::new(),
    };
    join.settle_moves();
    join.name_replaced();
    join.keep_last();
    let paths: BTreeSet<&PathBuf> = sides.iter().flat_map(|side| side.keys()).collect();
    let pages = paths.into_iter();
    let pages = pages.map(|path| (path.clone(), join.page(path))).collect();
    (pages, join.notes)
}

fn parts_of(pages: &Pages) -> BTreeSet<Part> {
    pages
        .iter()
        .flat_map(|(path, page)| parts_in(path, page))
        .collect()
}

fn parts_in(path: &Path, page: &Page) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for section in &page.sections {
        let first = parts.len();
        for text in &section.blocks {
            let copy = parts[first..].iter().filter(|part| part.text == *text);
            parts.push(Part {
                path: path.to_path_buf(),
                section: section.name.clone(),
                text: text.clone(),
                copy: copy.count(),
                says: Says::read(text),
            });
        }
    }
    parts
}

/// Whether the page states a fact with these words.
pub(crate) fn states(page: &Page, words: &[String]) -> bool {
    let mut blocks = page.sections.iter().flat_map(|section| &section.blocks);
    blocks.any(|text| {
        let says = Says::read(text);
        says.is_fact() && says.words == words
    })
}

/// Whether the page is a list that only rule 1 joins, because no line in it is a fact.
fn is_list(path: &Path) -> bool {
    [Path::new("erased.md"), Path::new(files::UNSETTLED)].contains(&path)
}

impl Join<'_> {
    fn note(&mut self, path: &Path, reason: &str) {
        self.notes.insert((path.to_path_buf(), reason.to_owned()));
    }

    /// The blocks that a side took away, without those of the lists.
    fn gone(&self) -> BTreeSet<Part> {
        let gone = self.changes.iter().flat_map(|change| &change.gone);
        gone.filter(|part| !is_list(&part.path)).cloned().collect()
    }

    /// Rules 2, 4 and 5: a block that a side moved or changed, while the other did something else to
    /// it.
    fn settle_moves(&mut self) {
        for part in self.gone() {
            let moved = [0, 1].map(|side| self.changes[side].moved.get(&part).cloned());
            let is_gone = [0, 1].map(|side| self.changes[side].gone.contains(&part));
            match moved {
                [Some(one), Some(two)] if one != two => {
                    // The pages that hold the lines are the ones to read.
                    for to in &one | &two {
                        self.note(&to.path, BOTH_CHANGED);
                    }
                }
                [Some(to), None] if is_gone[1] => self.settle_move(&part, &to, 1),
                [None, Some(to)] if is_gone[0] => self.settle_move(&part, &to, 0),
                _ => {}
            }
        }
    }

    /// The side `taker` took the block away, and the other one moved or changed it.
    fn settle_move(&mut self, part: &Part, to: &BTreeSet<Part>, taker: usize) {
        if self.facts.forgot[taker] {
            self.result = &self.result - to;
            for part in to.iter().chain([part]) {
                self.note(&part.path, FORGOTTEN);
            }
        } else if part.says.waits && to.iter().any(|to| !to.says.waits) {
            self.result = &self.result - to;
            let has_page = self.sides.iter().any(|side| side.contains_key(&part.path));
            let place = to.first().filter(|_| !has_page).unwrap_or(part);
            self.result.insert(Part {
                path: place.path.clone(),
                section: place.section.clone(),
                ..part.clone()
            });
            self.note(&place.path, WAITS_AGAIN);
        } else {
            // The page that holds the line is the one to read.
            for to in to {
                self.note(&to.path, TAKEN_AND_CHANGED);
            }
        }
    }

    /// Rule 3: both sides took a block away, and wrote different ones in its section.
    fn name_replaced(&mut self) {
        for part in self.gone() {
            let [one, two] = &self.changes;
            if one.gone.contains(&part) && two.gone.contains(&part) {
                let [one, two] = [one, two].map(|side| side.written(&part.path, &part.section));
                if one != two {
                    self.note(&part.path, BOTH_REPLACED);
                }
            }
        }
    }

    /// Rule 6: each side took away another fact of one section, or another copy of one fact, and
    /// nothing would be left.
    fn keep_last(&mut self) {
        let gone = [0, 1].map(|side| {
            let (own, other) = (&self.changes[side], &self.changes[1 - side]);
            let is_alone = |part: &&Part| {
                part.says.is_fact()
                    && !is_list(&part.path)
                    && !other.gone.contains(*part)
                    && !own.moved.contains_key(*part)
            };
            let gone = own.gone.iter().filter(is_alone);
            gone.cloned().collect::<Vec<Part>>()
        });
        let mut kept = BTreeSet::new();
        for one in &gone[0] {
            for two in &gone[1] {
                let is_last = || {
                    let mut result = self.result.iter();
                    one.says.is_same(&two.says)
                        && !result.any(|part| part.says.is_fact() && part.says.is_same(&one.says))
                        && !(self.facts.elsewhere)(&one.says.words)
                };
                let is_emptied = || {
                    let is_here =
                        |part: &Part| part.path == one.path && part.section == one.section;
                    let mut left = self.result.iter();
                    self.facts.forgot == [false; 2]
                        && is_here(two)
                        && !left.any(|part| is_here(part) && part.says.is_fact())
                };
                if is_last() || is_emptied() {
                    // The copy that a side forgot stays gone, and the one that it left alone stays.
                    let pair = [one, two].into_iter().zip(self.facts.forgot);
                    let pair = pair.filter(|(_, is_forgotten)| !is_forgotten);
                    kept.extend(pair.map(|(part, _)| part.clone()));
                }
            }
        }
        for part in &kept {
            self.note(&part.path, BOTH_TOOK);
        }
        self.result.extend(kept.iter().cloned());
        self.kept = kept;
    }

    /// The joined text of a page.
    fn page(&mut self, path: &Path) -> Option<String> {
        let [this, other] = self.sides.map(|side| side.get(path));
        let old = self.old.get(path);
        match (this, other, old) {
            (Some(this), Some(other), _) => {
                let fields = self.fields(path, old, [this, other]);
                let versions: Vec<&Page> = [this, other].into_iter().chain(old).collect();
                Some(self.text(path, &fields, &versions, 2))
            }
            (Some(page), None, None) | (None, Some(page), None) => {
                Some(self.text(path, &page.fields, &[page], 1))
            }
            (Some(page), None, Some(old)) => self.half_deleted(path, page, old, 1),
            (None, Some(page), Some(old)) => self.half_deleted(path, page, old, 0),
            (None, None, _) => None,
        }
    }

    /// A page that the side `taker` deleted and the other one still holds.
    fn half_deleted(
        &mut self,
        path: &Path,
        page: &Page,
        old: &Page,
        taker: usize,
    ) -> Option<String> {
        let is_kept = self.kept.iter().any(|part| part.path == path);
        if page == old && !is_kept {
            return None;
        }
        if self.facts.forgot[taker] {
            self.note(path, FORGOTTEN);
            return None;
        }
        self.note(path, DELETED_AND_CHANGED);
        // A block that the other side moved before it deleted the page stands elsewhere.
        let moved = &self.changes[taker].moved;
        let own: BTreeSet<Part> = parts_in(path, page).into_iter().collect();
        let own = own
            .into_iter()
            .filter(|part| self.changes[taker].gone.contains(part) && !moved.contains_key(part));
        self.result.extend(own.collect::<Vec<Part>>());
        let mut fields = page.fields.clone();
        if is_waiting(old) && status(page) != status(old) {
            wait_again(&mut fields, old);
        }
        Some(self.text(path, &fields, &[page, old], 1))
    }

    /// The fields of a page that both sides hold.
    fn fields(
        &mut self,
        path: &Path,
        old: Option<&Page>,
        sides: [&Page; 2],
    ) -> Vec<(String, String)> {
        let forgetting = [0, 1].into_iter().find(|&side| {
            let gone = || self.changes[side].gone.iter().any(|part| part.path == path);
            self.facts.forgot[side]
                && !is_list(path)
                && old.is_some_and(|old| gone() || sides[side].fields != old.fields)
        });
        if forgetting.is_some()
            && sides[0] != sides[1]
            && sides.iter().all(|side| Some(*side) != old)
        {
            self.note(path, FORGOTTEN);
        }
        if old.is_none() && sides[0] != sides[1] && !is_list(path) {
            self.note(path, TWO_NEW);
        }
        let mut fields = Vec::new();
        let versions: Vec<&Page> = sides.into_iter().chain(old).collect();
        for key in parts::keys(&versions, 2) {
            let before = old.and_then(|old| old.field(&key));
            let lines = sides.map(|side| side.field(&key));
            let line = if lines[0] == lines[1] || lines[1] == before {
                lines[0]
            } else if lines[0] == before {
                lines[1]
            } else if let Some(date) = later(lines) {
                Some(date)
            } else if let Some(side) = forgetting {
                lines[side]
            } else if key == "status" && old.is_some_and(is_waiting) {
                // The status waits again, with a reason of its own.
                lines[1]
            } else {
                let lost = quoted(lines[0].map_or("", |line| parts::value(line)));
                let reason = format!(
                    "both sides changed the field `{key}`; the page holds one value, and the other one was {lost}"
                );
                self.note(path, &reason);
                lines[1]
            };
            fields.extend(line.map(|line| (key, line.clone())));
        }
        self.settle_status(path, old, sides, &mut fields);
        fields
    }

    /// Rule 5 for a whole item: its status belongs to its title, its summary and its text.
    fn settle_status(
        &mut self,
        path: &Path,
        old: Option<&Page>,
        sides: [&Page; 2],
        fields: &mut Vec<(String, String)>,
    ) {
        let Some(old) = old else {
            // Of two items under one name, the one that waits decides.
            if let Some(waiting) = sides.into_iter().find(|side| is_waiting(side)) {
                wait_again(fields, waiting);
            }
            return;
        };
        let answered = sides.map(|side| status(side) != status(old));
        let changed = sides.map(|side| statement(path, side) != statement(path, old));
        let is_clash = match answered {
            [true, true] => {
                status(sides[0]) != status(sides[1])
                    || statement(path, sides[0]) != statement(path, sides[1])
            }
            [true, false] => changed[1],
            [false, true] => changed[0],
            [false, false] => false,
        };
        if is_clash {
            if is_waiting(old) {
                wait_again(fields, old);
                self.note(path, WAITS_AGAIN);
            } else {
                self.note(path, ANSWERED_AND_CHANGED);
            }
        }
    }

    /// The text of a page with the blocks of the result. The first `present` of the `versions` are
    /// the sides that hold the page.
    fn text(
        &self,
        path: &Path,
        fields: &[(String, String)],
        versions: &[&Page],
        present: usize,
    ) -> String {
        let parts: Vec<Vec<Part>> = versions.iter().map(|page| parts_in(path, page)).collect();
        let result: Vec<&Part> = self
            .result
            .iter()
            .filter(|part| part.path == path)
            .collect();
        let mut names = parts::names(versions, present);
        for part in &result {
            if !names.contains(&part.section) {
                names.push(part.section.clone());
            }
        }
        let (sides, old) = versions.split_at(present);
        let mut sections = Vec::new();
        for name in names {
            let is_here = |part: &&Part| part.section == name;
            let lists = parts
                .iter()
                .map(|parts| parts.iter().filter(is_here).collect());
            let lists: Vec<Vec<&Part>> = lists.collect();
            let mut here: Vec<&Part> = parts::merged(&in_order(&lists, present), present);
            here.retain(|part| self.result.contains(*part));
            let missing: Vec<&Part> = result.iter().copied().filter(is_here).collect();
            here.extend(
                missing
                    .into_iter()
                    .filter(|part| !here.contains(part))
                    .collect::<Vec<_>>(),
            );
            let is_removed = old.iter().any(|page| page.section(&name).is_some())
                && sides.iter().any(|page| page.section(&name).is_none());
            if here.is_empty() && is_removed {
                continue;
            }
            // A section that is as in one version keeps the order that it has there.
            let is_new = !lists.contains(&here);
            if is_new && here.iter().all(|part| part.says.date.is_some()) {
                match (self.facts.order)(path, &name.0) {
                    Some(Order::NewestFirst) => here.sort_by(|a, b| b.says.date.cmp(&a.says.date)),
                    Some(Order::OldestFirst) => here.sort_by(|a, b| a.says.date.cmp(&b.says.date)),
                    None => {}
                }
            }
            let heading = versions.iter().find_map(|page| page.section(&name));
            let heading =
                heading.map_or_else(|| format!("## {}", name.0), |one| one.heading.clone());
            let blocks = here.into_iter().map(|part| part.text.clone()).collect();
            sections.push((name, heading, blocks));
        }
        parts::write(fields, &sections, versions)
    }
}

/// The blocks of one section in each version, the sides first, so that a new heading or list of one
/// side does not take over what the other side added at the same place.
fn in_order<'a>(lists: &[Vec<&'a Part>], present: usize) -> Vec<Vec<&'a Part>> {
    let mut lists = lists.to_vec();
    if let ([this, other], old) = lists.split_at_mut(present) {
        let reach = |side: &[&Part], base: &[&Part]| {
            let is_new =
                |part: &&&Part| !base.contains(*part) && !old.iter().any(|old| old.contains(*part));
            let new = side.iter().filter(is_new);
            parts::reach(new.map(|part| part.text.as_str()))
        };
        // Of two additions at one place, the merge puts the one of the second list first.
        if reach(other, this) > reach(this, other) {
            std::mem::swap(this, other);
        }
    }
    lists
}

fn status(page: &Page) -> &str {
    page.field("status").map_or("", |line| parts::value(line))
}

fn is_waiting(page: &Page) -> bool {
    WAITING.contains(&status(page))
}

/// Takes the status of a version that waits, and the day on which that one was verified.
fn wait_again(fields: &mut Vec<(String, String)>, waiting: &Page) {
    for key in ["status", "verified"] {
        let line = waiting.field(key).cloned();
        let index = fields.iter().position(|field| field.0 == key);
        match (index, line) {
            (Some(index), Some(line)) => fields[index].1 = line,
            (Some(index), None) => drop(fields.remove(index)),
            (None, Some(line)) => fields.push((key.to_owned(), line)),
            (None, None) => {}
        }
    }
}

/// What the status of an item is about: its title, its summary and the text outside its dated lines.
fn statement(path: &Path, page: &Page) -> Vec<String> {
    let fields = ["title", "summary"].into_iter();
    let fields = fields.filter_map(|key| page.field(key).cloned());
    let text = parts_in(path, page).into_iter();
    let text = text.filter(|part| part.says.date.is_none());
    fields.chain(text.map(|part| part.text)).collect()
}

/// The line with the later date, when both hold one.
fn later(lines: [Option<&String>; 2]) -> Option<&String> {
    let [one, two] = [lines[0]?, lines[1]?];
    let (first, second) = (parts::value(one), parts::value(two));
    (is_date(first) && is_date(second)).then(|| if first >= second { one } else { two })
}

/// A value as code, so that nothing in it counts as a link or as markdown.
fn quoted(value: &str) -> String {
    if value.is_empty() {
        "empty".to_owned()
    } else if value.contains('`') {
        format!("`` {value} ``")
    } else {
        format!("`{value}`")
    }
}
