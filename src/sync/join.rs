//! Joins two versions of a page line by line, with the last version that both sides share as the
//! reference (D-49).

use std::collections::BTreeSet;

use crate::check::answers::WAITING;
use crate::page::body;
use crate::page::front_matter;
use crate::page::kind::is_date;
use crate::page::kinds::Order;

/// A file as the parts that are joined one by one.
struct Page {
    /// The lines of the field block, by key.
    fields: Vec<(String, String)>,
    /// The sections by heading, and first the text before the first heading.
    sections: Vec<(String, Section)>,
}

/// A section, without the blank lines around it.
#[derive(Clone, PartialEq, Eq)]
struct Section {
    /// The line of the heading; empty before the first one.
    heading: String,
    text: String,
    /// The list items as written, when the section holds nothing else.
    items: Option<Vec<String>>,
}

/// One of the two sides of a join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// The version of this machine.
    This,
    /// The version of the other machine.
    Other,
}

impl Side {
    /// The option of `kuma sync` that names it.
    pub(crate) fn option(self) -> &'static str {
        match self {
            Side::This => "--this",
            Side::Other => "--other",
        }
    }
}

/// How the name of a question about a field starts.
pub(crate) const FIELD: &str = "the field ";

/// How the name of a question about a section starts.
pub(crate) const SECTION: &str = "the section ";

/// How to join a file.
pub(crate) struct Rules<'a> {
    /// The order of the dated lines in a section, if it has one.
    pub(crate) order: &'a dyn Fn(&str) -> Option<Order>,
    /// Which version of a part stays when both sides changed it differently. It gets the name of
    /// the part, the old version and both new ones; an empty one says that the part is not there.
    pub(crate) ask: &'a mut dyn FnMut(&str, [&str; 3]) -> Side,
}

/// The file with the changes of both sides. `None` when the file has another form than a page.
pub(crate) fn join(ancestor: &str, this: &str, other: &str, rules: &mut Rules) -> Option<String> {
    let (ancestor, this, other) = (read(ancestor)?, read(this)?, read(other)?);
    let mut text = String::from("---\n");
    for key in order(&this.fields, &other.fields) {
        let line = |page: &Page| find(&page.fields, key).cloned();
        let sides = (line(&ancestor), line(&this), line(&other));
        let later = |(_, this, other): (_, Option<String>, Option<String>)| {
            (key == "updated").then(|| later(this?, other?)).flatten()
        };
        let line = changed(sides.clone())
            .or_else(|| later(sides.clone()).map(Some))
            .unwrap_or_else(|| {
                let lines = [&sides.0, &sides.1, &sides.2];
                let lines = lines.map(|line| line.as_deref().unwrap_or(""));
                match (rules.ask)(&format!("{FIELD}`{key}`"), lines) {
                    Side::This => sides.1.clone(),
                    Side::Other => sides.2.clone(),
                }
            });
        if let Some(line) = line {
            text.push_str(&line);
            text.push('\n');
        }
    }
    text.push_str("---\n");
    let taken = taken(&ancestor, &this, &other);
    let is_fact = |(_, line): &&(&str, &str)| !is_waiting(line);
    let facts: Vec<(&str, &str)> = taken.iter().filter(is_fact).copied().collect();
    for name in order(&this.sections, &other.sections) {
        let section = |page: &Page| find(&page.sections, name).cloned();
        let sides = (section(&ancestor), section(&this), section(&other));
        // A line that both took away can stand here in other words of one side. The answers of the
        // owner decide about a proposal.
        let section = changed(sides.clone())
            .filter(|_| !is_disputed(&sides, name, &facts))
            .unwrap_or_else(|| join_section(sides, name, &taken, rules));
        for part in section.iter().flat_map(|s| [&s.heading, &s.text]) {
            if !part.is_empty() {
                text.push('\n');
                text.push_str(part);
                text.push('\n');
            }
        }
    }
    Some(text)
}

/// Whether the line is a proposal, about which the answers of the owner decide.
fn is_waiting(line: &str) -> bool {
    let end = line.rsplit_once('|').map(|(_, end)| end.trim());
    end.is_some_and(|end| WAITING.contains(&end))
}

/// Whether a side has a line in this section that can stand for one that both took away.
fn is_disputed(
    (ancestor, this, other): &(Option<Section>, Option<Section>, Option<Section>),
    name: &str,
    taken: &[(&str, &str)],
) -> bool {
    let items = |section: &Option<Section>| {
        let items = section.as_ref().map(|section| section.items.clone());
        let mut items = items.unwrap_or(Some(Vec::new()))?;
        items.retain(|line| !is_waiting(line));
        Some(items)
    };
    let (Some(old), Some(mine), Some(theirs)) = (items(ancestor), items(this), items(other)) else {
        return false;
    };
    let [mine, theirs] = [mine, theirs].map(|side| disputed(&old, &side, name, taken).0);
    mine != theirs
}

/// The version of a part that takes the change of each side. The outer `None` means that both
/// changed it differently, and the inner one that the part goes.
fn changed<T: PartialEq>((ancestor, this, other): (T, T, T)) -> Option<T> {
    if this == other || other == ancestor {
        Some(this)
    } else if this == ancestor {
        Some(other)
    } else {
        None
    }
}

/// The field line with the later date.
fn later(this: String, other: String) -> Option<String> {
    let date = |line: &str| line.split_once(": ").map(|(_, date)| date.to_owned());
    let dates = (date(&this)?, date(&other)?);
    (is_date(&dates.0) && is_date(&dates.1)).then(|| if dates.0 >= dates.1 { this } else { other })
}

fn find<'a, T>(parts: &'a [(String, T)], name: &str) -> Option<&'a T> {
    parts.iter().find(|part| part.0 == name).map(|part| &part.1)
}

/// The names of the parts of both sides. One that only the other side has comes after the part that
/// it follows there.
fn order<'a, T>(this: &'a [(String, T)], other: &'a [(String, T)]) -> Vec<&'a str> {
    let mut names: Vec<&str> = this.iter().map(|part| part.0.as_str()).collect();
    let mut next = 0;
    for (name, _) in other {
        next = 1 + if let Some(index) = names.iter().position(|known| known == name) {
            index
        } else {
            names.insert(next, name);
            next
        };
    }
    names
}

/// Joins a section that both sides changed: line by line when it is a list on every side, else as
/// one text.
fn join_section(
    (ancestor, this, other): (Option<Section>, Option<Section>, Option<Section>),
    name: &str,
    taken: &[(&str, &str)],
    rules: &mut Rules,
) -> Option<Section> {
    let part = if name.is_empty() {
        "the text before the first heading".to_owned()
    } else {
        format!("{SECTION}\"{name}\"")
    };
    // A section that a side does not have holds no line there.
    let items = |section: &Option<Section>| {
        let Some(section) = section else {
            return Some(Vec::new());
        };
        section.items.clone()
    };
    let (Some(old), Some(mut mine), Some(mut theirs)) =
        (items(&ancestor), items(&this), items(&other))
    else {
        let texts = [&ancestor, &this, &other];
        let texts = texts.map(|side| side.as_ref().map_or("", |side| &side.text));
        return match (rules.ask)(&part, texts) {
            Side::This => this,
            Side::Other => other,
        };
    };
    let [(mine_new, of_mine), (theirs_new, of_theirs)] =
        [&mine, &theirs].map(|side| disputed(&old, side, name, taken));
    let disputed = [mine_new, theirs_new];
    if disputed[0] != disputed[1] {
        let texts = [(&mine, 0), (&theirs, 1)].map(|(side, index)| {
            let lines: Vec<&str> = side
                .iter()
                .map(String::as_str)
                .filter(|line| disputed[index].contains(*line))
                .collect();
            lines.join("\n")
        });
        // A new line that both sides wrote comes back from the side that stays.
        let gone: Vec<&str> = of_mine.union(&of_theirs).copied().collect();
        match (rules.ask)(&part, [&gone.join("\n"), &texts[0], &texts[1]]) {
            Side::This => theirs.retain(|line| !disputed[1].contains(line)),
            Side::Other => mine.retain(|line| !disputed[0].contains(line)),
        }
    }
    let joined = join_items(&old, &mine, &theirs, (rules.order)(name));
    // The version that stayed can be the one without the section.
    if joined.is_empty() && (this.is_none() || other.is_none()) {
        return None;
    }
    Some(Section {
        heading: this.or(other)?.heading,
        text: joined.join("\n"),
        items: Some(joined),
    })
}

/// How often a line stands among others.
fn count(lines: &[String], line: &str) -> usize {
    lines.iter().filter(|known| *known == line).count()
}

/// The list items that both sides took away, each with the name of its section.
fn taken<'a>(ancestor: &'a Page, this: &Page, other: &Page) -> Vec<(&'a str, &'a str)> {
    let mut taken = Vec::new();
    for (name, section) in &ancestor.sections {
        let old = section.items.as_deref().unwrap_or_default();
        let [mine, theirs] = [this, other].map(|page| {
            let section = find(&page.sections, name);
            section.map_or(Some(&[][..]), |section| section.items.as_deref())
        });
        let (Some(mine), Some(theirs)) = (mine, theirs) else {
            continue;
        };
        let is_taken = |line: &&String| {
            let n = count(old, line);
            count(mine, line) < n && count(theirs, line) < n
        };
        let lines = old.iter().filter(is_taken);
        taken.extend(lines.map(|line| (name.as_str(), line.as_str())));
    }
    taken
}

/// The new lines of `side`, a version of the section `name`, that can stand for a line that both
/// sides took away, and the lines that they stand for. Nothing in the text says which one does, so
/// a line counts that has the same date or at least half of the words, and without such a line every
/// new one that is not like another line that both took away. For a line of another section, which
/// can have moved, more than half of the words count, unless the new line is at least as much like
/// one that only this side took away here.
fn disputed<'a>(
    old: &[String],
    side: &[String],
    name: &str,
    taken: &[(&'a str, &'a str)],
) -> (BTreeSet<String>, BTreeSet<&'a str>) {
    let new: BTreeSet<&String> = side.iter().filter(|line| !old.contains(line)).collect();
    let (here, elsewhere): (Vec<_>, Vec<_>) = taken.iter().partition(|line| line.0 == name);
    let is_near = |line: &str, new: &str| has_same_date(line, new) || has_like_words(line, new);
    let (mut disputed, mut replaced) = (BTreeSet::new(), BTreeSet::new());
    let mut add = |line: &'a str, like: Vec<&&String>| {
        if !like.is_empty() {
            replaced.insert(line);
        }
        disputed.extend(like.into_iter().map(|line| (*line).clone()));
    };
    for (_, line) in &here {
        let mut like: Vec<&&String> = new.iter().filter(|new| is_near(line, new)).collect();
        if like.is_empty() {
            let is_free = |new: &&&String| !here.iter().any(|(_, line)| is_near(line, new));
            like = new.iter().filter(is_free).collect();
        }
        add(line, like);
    }
    let is_own = |line: &&String| {
        count(side, line) < count(old, line) && !here.iter().any(|(_, taken)| taken == line)
    };
    let own: Vec<&String> = old.iter().filter(is_own).collect();
    for (_, line) in &elsewhere {
        // A line that moved word for word is the old version.
        let is_like = |new: &&&String| {
            let (shared, all) = shared_words(line, new);
            let is_other = |own: &&String| shared_words(own, new).0 >= shared;
            new.as_str() != *line && 2 * shared > all && !own.iter().any(is_other)
        };
        add(line, new.iter().filter(is_like).collect());
    }
    (disputed, replaced)
}

fn has_same_date(one: &str, two: &str) -> bool {
    date(one).is_some() && date(one) == date(two)
}

/// Whether two lines share at least half of the words of the shorter one.
fn has_like_words(one: &str, two: &str) -> bool {
    let (shared, all) = shared_words(one, two);
    shared > 0 && 2 * shared >= all
}

/// How many words two lines share, and how many the shorter one has.
fn shared_words(one: &str, two: &str) -> (usize, usize) {
    let words = |line: &str| -> BTreeSet<String> {
        // The source is the same on many lines, and so is the state of a commitment.
        let mut columns = line.split('|').map(str::trim).skip(1);
        let is_state = |text: &str| {
            let word = text.split(' ').next();
            matches!(word, Some("open" | "done" | "dropped"))
        };
        let text = match (date(line), columns.next()) {
            (Some(_), Some(state)) if is_state(state) && columns.clone().count() > 1 => {
                columns.next().unwrap_or(state)
            }
            (Some(_), Some(text)) => text,
            _ => line,
        };
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let (first, second) = (words(one), words(two));
    let shared = first.intersection(&second).count();
    (shared, first.len().min(second.len()))
}

/// Joins the lines of a list, each with the count that the changes of both sides give.
fn join_items(
    old: &[String],
    this: &[String],
    other: &[String],
    order: Option<Order>,
) -> Vec<String> {
    let mut joined: Vec<String> = Vec::new();
    let mut after = 0;
    for (line, is_new) in this
        .iter()
        .map(|line| (line, false))
        .chain(other.iter().map(|line| (line, true)))
    {
        let [old, mine, theirs] = [old, this, other].map(|lines| count(lines, line));
        let wanted = changed((old, mine, theirs)).unwrap_or(if mine < old && theirs < old {
            mine.min(theirs)
        } else {
            // What one side added stays, also when the other side took one away.
            mine + theirs - old
        });
        if count(&joined, line) < wanted {
            let index = if is_new {
                place(&joined, line, order).unwrap_or(after)
            } else {
                joined.len()
            };
            joined.insert(index, line.clone());
        }
        if is_new {
            after = joined
                .iter()
                .position(|known| known == line)
                .map_or(after, |index| index + 1);
        }
    }
    joined
}

/// Where a dated line goes among lines in this order.
fn place(lines: &[String], line: &str, order: Option<Order>) -> Option<usize> {
    let (order, new) = (order?, date(line)?);
    let follows = |known: &String| {
        date(known).is_some_and(|known| match order {
            Order::NewestFirst => known < new,
            Order::OldestFirst => known > new,
        })
    };
    Some(lines.iter().position(follows).unwrap_or(lines.len()))
}

/// The date that a dated line starts with.
fn date(line: &str) -> Option<&str> {
    line.get(2..12).filter(|date| is_date(date))
}

/// The parts of a file, or `None` when a part cannot be told from the next.
fn read(text: &str) -> Option<Page> {
    let front = front_matter::parse(text).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    if text.contains('\r') {
        return None;
    }
    let fields = front
        .fields
        .iter()
        .map(|field| Some((field.key.clone(), (*lines.get(field.line - 1)?).to_owned())))
        .collect::<Option<_>>()?;
    let start = front.body_line - 1;
    let offset = text.split_inclusive('\n').take(start).map(str::len).sum();
    let body = body::read(text, offset);
    let mut starts = vec![(start, String::new(), false)];
    for heading in &body.headings {
        if heading.level == pulldown_cmark::HeadingLevel::H2 {
            // A heading underlined with `---` has two lines.
            if !lines.get(heading.line - 1)?.starts_with("## ") {
                return None;
            }
            starts.push((heading.line - 1, heading.text.clone(), true));
        }
    }
    let mut sections: Vec<(String, Section)> = Vec::new();
    for (index, (first, name, headed)) in starts.iter().enumerate() {
        let end = starts.get(index + 1).map_or(lines.len(), |next| next.0);
        let first_text = first + usize::from(*headed);
        if sections.iter().any(|known| known.0 == *name) {
            return None;
        }
        let part = lines.get(first_text..end)?;
        let items: Vec<_> = body
            .items
            .iter()
            .filter(|item| (first_text..end).contains(&(item.line - 1)))
            .collect();
        let raw: Vec<String> = items
            .iter()
            .map(|item| lines[item.line - 1..item.last_line].join("\n"))
            .collect();
        let covered = |line: usize| {
            items
                .iter()
                .any(|item| (item.line..=item.last_line).contains(&line))
        };
        // A numbered list, a nested one and one with paragraphs in an item need more than their lines.
        let is_list = items.iter().all(|item| item.depth == 0)
            && raw.iter().all(|item| {
                item.starts_with("- ") && item.lines().all(|line| !line.trim().is_empty())
            })
            && (first_text..end).all(|index| lines[index].trim().is_empty() || covered(index + 1));
        sections.push((
            name.clone(),
            Section {
                heading: if *headed {
                    lines[*first].to_owned()
                } else {
                    String::new()
                },
                text: trimmed(part),
                items: is_list.then_some(raw),
            },
        ));
    }
    Some(Page { fields, sections })
}

/// The lines without the blank ones at the start and the end.
fn trimmed(lines: &[&str]) -> String {
    let is_text = |line: &&str| !line.trim().is_empty();
    let first = lines.iter().position(is_text).unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(is_text)
        .map_or(first, |last| last + 1);
    lines[first..end].join("\n")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Rules, Side, join};
    use crate::page::kinds::Order;

    const BASE: &str = "---\ntitle: Jane\nsummary: A carpenter.\nupdated: 2026-12-01\n---\n\n## Role\n\nBuilds sheds.\n\n## Agreed\n\n- 2026-12-05 | Oak | owner\n- 2026-12-03 | Paint | claude | proposed\n\n## Check again\n\n- 2027-01-05 | The price | owner\n\n## Entries\n";

    /// The joined text, and each question with both versions. Each answer is `side`.
    fn joined(
        ancestor: &str,
        this: &str,
        other: &str,
        side: Side,
    ) -> Option<(String, Vec<String>)> {
        let order = |name: &str| match name {
            "Agreed" | "Entries" => Some(Order::NewestFirst),
            "Check again" => Some(Order::OldestFirst),
            _ => None,
        };
        let mut asked = Vec::new();
        let mut ask = |part: &str, [_, this, other]: [&str; 3]| {
            asked.push(format!("{part}: {this} / {other}"));
            side
        };
        let mut rules = Rules {
            order: &order,
            ask: &mut ask,
        };
        let text = join(ancestor, this, other, &mut rules)?;
        Some((text, asked))
    }

    /// `BASE` with each text replaced by the one behind it.
    fn with(edits: &[(&str, &str)]) -> String {
        edits.iter().fold(BASE.to_owned(), |text, (old, new)| {
            assert_eq!(text.matches(old).count(), 1, "{old}");
            text.replace(old, new)
        })
    }

    /// Joins the two edits of `BASE` in both directions.
    fn check(what: &str, this: &[(&str, &str)], other: &[(&str, &str)], result: &[(&str, &str)]) {
        let (this, other, result) = (with(this), with(other), with(result));
        for (this, other) in [(&this, &other), (&other, &this)] {
            let (text, asked) = joined(BASE, this, other, Side::This).unwrap();
            assert_eq!((&text, asked), (&result, Vec::new()), "{what}");
        }
    }

    #[test]
    fn a_line_that_both_took_away_is_a_question_in_a_section_of_one_side() {
        const OAK: &str = "- 2026-12-05 | Oak | owner\n";
        let gone = with(&[(OAK, "")]);
        for line in ["- 2026-12-05 | Oak wood | owner", "- Oak was proposed"] {
            let moved = format!("{gone}\n## Earlier\n\n{line}\n");
            for (side, result) in [(Side::This, &gone), (Side::Other, &moved)] {
                let (text, asked) = joined(BASE, &gone, &moved, side).unwrap();
                assert_eq!(asked.len(), 1, "{line}: {asked:?}");
                assert_eq!(&text, result, "{line}");
            }
        }
    }

    #[test]
    fn a_line_that_has_an_old_version_here_does_not_stand_for_one_of_another_section() {
        let base = |agreed: &str, entry: &str| {
            let text = with(&[("- 2026-12-05 | Oak | owner", agreed)]);
            format!("{text}\n{entry}")
        };
        let roof = "- 2026-12-05 | The roof of the shed is green. | owner";
        let start = base(
            roof,
            "- 2026-12-07 | The door of the shed is green. | owner\n",
        );
        let gone = base(
            "",
            "- 2026-12-07 | The door of the shed is green. | owner\n",
        )
        .replace("\n\n\n", "\n\n");
        for entry in [
            "- 2026-12-07 | The door of the shed is red. | owner\n",
            "- 2026-12-08 | The neighbor of Jane is ill. | owner\n- 2026-12-07 | The door of the shed is green. | owner\n",
        ] {
            let edited = base("", entry).replace("\n\n\n", "\n\n");
            for (this, other) in [(&gone, &edited), (&edited, &gone)] {
                let (text, asked) = joined(&start, this, other, Side::This).unwrap();
                assert_eq!((&text, asked), (&edited, Vec::new()), "{entry}");
            }
        }
    }

    #[test]
    fn a_section_takes_the_lines_of_both_sides() {
        const OAK: &str = "- 2026-12-05 | Oak | owner\n";
        const PAINT: &str = "- 2026-12-03 | Paint | claude | proposed\n";
        const PRICE: &str = "- 2027-01-05 | The price | owner\n";
        for (what, this, other, result) in [
            (
                "each side adds a line, and the newest stands first",
                vec![(
                    OAK,
                    "- 2026-12-06 | Nails | owner\n- 2026-12-05 | Oak | owner\n",
                )],
                vec![(
                    OAK,
                    "- 2026-12-07 | Roof | owner\n- 2026-12-05 | Oak | owner\n",
                )],
                vec![(
                    OAK,
                    "- 2026-12-07 | Roof | owner\n- 2026-12-06 | Nails | owner\n- 2026-12-05 | Oak | owner\n",
                )],
            ),
            (
                "the soonest check stands first",
                vec![(
                    PRICE,
                    "- 2027-01-05 | The price | owner\n- 2027-03-01 | The roof | owner\n",
                )],
                vec![(
                    PRICE,
                    "- 2027-01-05 | The price | owner\n- 2027-02-01 | The paint | owner\n",
                )],
                vec![(
                    PRICE,
                    "- 2027-01-05 | The price | owner\n- 2027-02-01 | The paint | owner\n- 2027-03-01 | The roof | owner\n",
                )],
            ),
            (
                "one side changes a line beside the change of the other",
                vec![(OAK, "- 2026-12-05 | Larch | owner\n")],
                vec![(PAINT, "- 2026-12-03 | Paint | claude\n")],
                vec![
                    (OAK, "- 2026-12-05 | Larch | owner\n"),
                    (PAINT, "- 2026-12-03 | Paint | claude\n"),
                ],
            ),
            (
                "one side takes a line away and the other adds one",
                vec![(PAINT, "")],
                vec![(
                    PAINT,
                    "- 2026-12-03 | Paint | claude | proposed\n- 2026-12-02 | Glue | owner\n",
                )],
                vec![(PAINT, "- 2026-12-02 | Glue | owner\n")],
            ),
            (
                "both sides make the same change",
                vec![
                    (OAK, "- 2026-12-05 | Larch | owner\n"),
                    ("A carpenter.", "A builder."),
                ],
                vec![(OAK, "- 2026-12-05 | Larch | owner\n")],
                vec![
                    (OAK, "- 2026-12-05 | Larch | owner\n"),
                    ("A carpenter.", "A builder."),
                ],
            ),
            (
                "both sides write the same words again, one of them twice",
                vec![(
                    OAK,
                    "- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n",
                )],
                vec![(
                    OAK,
                    "- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n",
                )],
                vec![(
                    OAK,
                    "- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n",
                )],
            ),
            (
                "one side writes the same words once more, such as a second equal payment",
                vec![(
                    OAK,
                    "- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n",
                )],
                vec![(OAK, "- 2026-12-05 | Oak | owner\n"), (PAINT, "")],
                vec![
                    (
                        OAK,
                        "- 2026-12-05 | Oak | owner\n- 2026-12-05 | Oak | owner\n",
                    ),
                    (PAINT, ""),
                ],
            ),
        ] {
            check(what, &this, &other, &result);
        }
    }

    #[test]
    fn a_page_takes_the_fields_and_the_sections_of_both_sides() {
        for (what, this, other, result) in [
            (
                "the later day of the change stands, on either side",
                vec![("updated: 2026-12-01", "updated: 2026-12-09")],
                vec![
                    ("updated: 2026-12-01", "updated: 2026-12-08"),
                    ("sheds.", "roofs."),
                ],
                vec![
                    ("updated: 2026-12-01", "updated: 2026-12-09"),
                    ("sheds.", "roofs."),
                ],
            ),
            (
                "one side adds a field and a section",
                vec![
                    ("title: Jane\n", "title: Jane\naliases: []\n"),
                    ("sheds.", "roofs."),
                ],
                vec![("## Check again\n", "## Topics\n\n- One\n\n## Check again\n")],
                vec![
                    ("title: Jane\n", "title: Jane\naliases: []\n"),
                    ("sheds.", "roofs."),
                    ("## Check again\n", "## Topics\n\n- One\n\n## Check again\n"),
                ],
            ),
        ] {
            check(what, &this, &other, &result);
        }
    }

    #[test]
    fn a_part_that_both_sides_changed_differently_is_a_question() {
        const OAK: &str = "- 2026-12-05 | Oak | owner";
        for (this, other, question) in [
            (
                vec![("A carpenter.", "A builder.")],
                vec![("A carpenter.", "A roofer.")],
                "the field `summary`: summary: A builder. / summary: A roofer.",
            ),
            (
                vec![("Builds sheds.", "Builds roofs.")],
                vec![("Builds sheds.", "Builds boats.")],
                "the section \"Role\": Builds roofs. / Builds boats.",
            ),
            (
                vec![("| Oak |", "| Larch |")],
                vec![("| Oak |", "| Pine |")],
                "the section \"Agreed\": - 2026-12-05 | Larch | owner / - 2026-12-05 | Pine | owner",
            ),
            // A yes and a no.
            (
                vec![("claude | proposed", "claude")],
                vec![("- 2026-12-03 | Paint | claude | proposed\n", "")],
                "the section \"Agreed\": - 2026-12-03 | Paint | claude / ",
            ),
            // One side wrote a new line in other words and with another date.
            (
                vec![(OAK, "- 2026-12-09 | Everything else | owner")],
                vec![("- 2026-12-05 | Oak | owner\n", "")],
                "the section \"Agreed\": - 2026-12-09 | Everything else | owner / ",
            ),
            // Both sides moved a line to another section, each with other words.
            (
                vec![
                    ("- 2026-12-05 | Oak | owner\n", ""),
                    (
                        "## Entries\n",
                        "## Entries\n\n- 2026-12-05 | Oak, painted | owner\n",
                    ),
                ],
                vec![
                    ("- 2026-12-05 | Oak | owner\n", ""),
                    (
                        "## Entries\n",
                        "## Entries\n\n- 2026-12-05 | Oak, oiled | owner\n",
                    ),
                ],
                "the section \"Entries\": - 2026-12-05 | Oak, painted | owner / - 2026-12-05 | Oak, oiled | owner",
            ),
            // A numbered list and one with a paragraph in an item.
            (
                vec![("## Entries\n", "## Entries\n\n1. This\n")],
                vec![("## Entries\n", "## Entries\n\n1. Other\n")],
                "the section \"Entries\": 1. This / 1. Other",
            ),
            (
                vec![("## Entries\n", "## Entries\n\n- One\n\n  This\n")],
                vec![("## Entries\n", "## Entries\n\n- One\n\n  Other\n")],
                "the section \"Entries\": - One\n\n  This / - One\n\n  Other",
            ),
            // A list inside a list.
            (
                vec![("## Entries\n", "## Entries\n\n- One\n  - This\n")],
                vec![("## Entries\n", "## Entries\n\n- One\n  - Other\n")],
                "the section \"Entries\": - One\n  - This / - One\n  - Other",
            ),
            (
                vec![("- 2027-01-05 | The price | owner", "Nothing.")],
                vec![("| The price |", "| The offer |")],
                "the section \"Check again\": Nothing. / - 2027-01-05 | The offer | owner",
            ),
        ] {
            let (one, two) = (with(&this), with(&other));
            for (side, result) in [(Side::This, &one), (Side::Other, &two)] {
                let (text, asked) = joined(BASE, &one, &two, side).unwrap();
                assert_eq!((&text, asked), (result, vec![question.to_owned()]));
            }
        }
    }

    #[test]
    fn only_the_lines_that_can_be_one_line_are_disputed() {
        const PAINT: &str = "- 2026-12-03 | Paint | claude | proposed";
        const OAK: &str = "- 2026-12-05 | Oak | owner";
        // A copy that one side took goes, also when the other side took more of them.
        let base = with(&[(OAK, &[OAK; 3].join("\n"))]);
        let sides = [with(&[(OAK, &[OAK; 2].join("\n"))]), BASE.to_owned()];
        let (text, asked) = joined(&base, &sides[0], &sides[1], Side::This).unwrap();
        assert_eq!((text.as_str(), asked.len()), (BASE, 0));

        // An equal line that one side added stays when the other side took the old one away.
        let gone = with(&[("- 2026-12-05 | Oak | owner\n", "")]);
        let twice = with(&[(OAK, &[OAK; 2].join("\n"))]);
        for (one, two) in [(&twice, &gone), (&gone, &twice)] {
            let (text, asked) = joined(BASE, one, two, Side::This).unwrap();
            assert_eq!((text.as_str(), asked.len()), (BASE, 0));
        }

        // A line in the same words is the changed one, whatever its date, and another one is not.
        let moved = "- 2026-12-09 | Oak | owner\n- 2026-12-08 | Nails | owner";
        let (text, asked) = joined(BASE, &with(&[(OAK, moved)]), &gone, Side::Other).unwrap();
        assert_eq!(text, with(&[(OAK, "- 2026-12-08 | Nails | owner")]));
        assert_eq!(
            asked,
            ["the section \"Agreed\": - 2026-12-09 | Oak | owner / "]
        );

        // Half of the words are enough, and the state of a commitment is none of them.
        let old = "- 2026-12-05 | open | Buy four red nails | owner";
        let near = "- 2026-12-09 | open | Buy red paint | owner";
        let far = "- 2026-12-08 | open | Call Ann | owner";
        let base = with(&[(OAK, old)]);
        let one = with(&[(OAK, &format!("{near}\n{far}"))]);
        let (_, asked) = joined(&base, &one, &gone, Side::This).unwrap();
        assert_eq!(asked, [format!("the section \"Agreed\": {near} / ")]);

        // Of two lines with one date, that of this side stands first.
        let entry = |text: &str| format!("## Entries\n\n- 2026-12-05 | {text} | owner\n");
        let [one, two] = ["One", "Two"].map(|text| with(&[("## Entries\n", &entry(text))]));
        let (text, _) = joined(BASE, &one, &two, Side::This).unwrap();
        assert!(
            text.ends_with("| One | owner\n- 2026-12-05 | Two | owner\n"),
            "{text}"
        );

        // The lines that nobody disputes stay with either answer.
        let this = with(&[
            (
                OAK,
                "- 2026-12-08 | Nails | owner\n- 2026-12-05 | Larch | owner",
            ),
            (PAINT, "- 2026-12-03 | Paint | claude"),
        ]);
        let other = with(&[(
            OAK,
            "- 2026-12-07 | Roof | owner\n- 2026-12-05 | Pine | owner",
        )]);
        for (side, wood) in [(Side::This, "Larch"), (Side::Other, "Pine")] {
            let (text, asked) = joined(BASE, &this, &other, side).unwrap();
            let lines = format!(
                "- 2026-12-08 | Nails | owner\n- 2026-12-07 | Roof | owner\n- 2026-12-05 | {wood} | owner"
            );
            assert_eq!(
                text,
                with(&[(OAK, &lines), (PAINT, "- 2026-12-03 | Paint | claude")])
            );
            assert_eq!(asked.len(), 1);
        }
    }

    #[test]
    fn a_file_with_another_form_is_not_joined() {
        for text in [
            "No fields.\n",
            "---\ntitle: A\n---\n\n## One\n\n- a\n\n## One\n\n- b\n",
            "---\ntitle: A\n---\n\nOne\n---\n\n- a\n",
            "---\r\ntitle: A\r\n---\r\n",
        ] {
            assert_eq!(joined(text, text, text, Side::This), None, "{text:?}");
        }
    }

    /// Joins random edits of one list. The seed makes a failure repeat.
    #[test]
    fn no_join_loses_a_new_line_or_brings_back_one_that_a_side_took() {
        let mut seed: u64 = 1;
        let mut next = |limit: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % limit
        };
        let page = |lines: &BTreeSet<String>| {
            let lines: Vec<&str> = lines.iter().rev().map(String::as_str).collect();
            format!("---\ntitle: A\n---\n\n## Entries\n\n{}\n", lines.join("\n"))
        };
        let (mut merged, mut asked) = (0, 0);
        for round in 0..3000 {
            let base: BTreeSet<String> = (0..6)
                .map(|n| format!("- 2026-12-{:02} | Base {n} | owner", 1 + next(9)))
                .collect();
            let mut side = |name: &str| {
                let mut lines = base.clone();
                for n in 0..next(3) {
                    lines.insert(format!("- 2026-12-{:02} | {name} {n} | owner", 1 + next(9)));
                }
                for line in &base {
                    if next(6) == 0 {
                        lines.remove(line);
                    }
                }
                lines
            };
            let (this, other) = (side("This"), side("Other"));
            let taken_twice = base
                .iter()
                .any(|line| !this.contains(line) && !other.contains(line));
            let added = |lines: &BTreeSet<String>| lines.difference(&base).count();
            let (result, questions) =
                joined(&page(&base), &page(&this), &page(&other), Side::This).unwrap();
            if !questions.is_empty() {
                assert!(taken_twice, "round {round}");
                asked += 1;
                continue;
            }
            assert!(
                !taken_twice || added(&this) + added(&other) == 0,
                "round {round}"
            );
            let expected: BTreeSet<String> = base
                .iter()
                .filter(|line| this.contains(*line) && other.contains(*line))
                .chain(this.difference(&base))
                .chain(other.difference(&base))
                .cloned()
                .collect();
            let lines: Vec<&str> = result
                .lines()
                .filter(|line| line.starts_with("- "))
                .collect();
            let found: BTreeSet<String> = lines.iter().map(|line| (*line).to_owned()).collect();
            assert_eq!(
                (found, lines.len()),
                (expected.clone(), expected.len()),
                "round {round}"
            );
            assert!(
                lines.is_sorted_by(|a, b| a[..12] >= b[..12]),
                "round {round}: {result}"
            );
            merged += 1;
        }
        assert!(
            merged > 500 && asked > 300,
            "{merged} joined and {asked} asked"
        );
    }
}
