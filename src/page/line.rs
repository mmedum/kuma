//! The dated line: `- YYYY-MM-DD | text | source`, with a state in front of the text of a
//! commitment and a mark at the end of a line that is no fact.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::page::blocks;
use crate::page::body::{Body, Item};
use crate::page::kind::{CommitmentState, is_date};
use crate::page::link;

/// The mark of a line that only says what its source says, and waits for no answer.
pub(crate) const CLAIMED: &str = "claimed";

/// The marks of a line that wait for an answer. An item waits by its `status`, which has names of
/// its own.
pub(crate) const WAITING: [&str; 2] = ["proposed", "set-aside"];

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static DATE_SHAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").expect("a valid pattern"));

/// A dated line, read from both ends: the date on the left, the mark and the source on the right,
/// and everything between them as its text, which may hold a `|` (D-22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) section: String,
    /// The parts between the `|` separators with comments removed and runs of whitespace read
    /// as one, the mark included. An address as the source has no `<` and `>` around it, and a
    /// link as the source is the path of its file from the store root, so its title never counts.
    pub(crate) parts: Vec<String>,
    /// Whether the line has a mark that waits for an answer.
    pub(crate) mark: bool,
    /// Whether the line has the mark `claimed`.
    pub(crate) claimed: bool,
}

impl Line {
    /// Reads the text of a list item in `section` of a file in `folder`. `None` when it has no text
    /// and source beside its date.
    pub(crate) fn read(folder: &Path, section: &str, text: &str) -> Option<Line> {
        let mut parts = split(text);
        if parts.len() < 3 {
            return None;
        }
        let last = parts.last().map_or("", String::as_str);
        let (mark, claimed) = (WAITING.contains(&last), last == CLAIMED);
        if (mark || claimed) && parts.len() < 4 {
            return None;
        }
        let source = parts.len() - 1 - usize::from(mark || claimed);
        let plain = address(&parts[source])
            .map(str::to_owned)
            .or_else(|| Some(linked(folder, &parts[source])?.to_str()?.to_owned()));
        if let Some(plain) = plain {
            parts[source] = plain;
        }
        Some(Line {
            section: section.to_owned(),
            parts,
            mark,
            claimed,
        })
    }

    /// Whether the line has no mark at all.
    pub(crate) fn is_unmarked(&self) -> bool {
        !self.mark && !self.claimed
    }

    /// The mark at the end; empty for a line without one.
    pub(crate) fn marked(&self) -> &str {
        let mark = self.parts.last().filter(|_| !self.is_unmarked());
        mark.map_or("", String::as_str)
    }

    /// The parts without the mark.
    pub(crate) fn unmarked(&self) -> &[String] {
        let end = self.parts.len() - usize::from(!self.is_unmarked());
        &self.parts[..end]
    }

    /// Who or what said it, without the `<` and `>` of an address.
    pub(crate) fn source(&self) -> &str {
        self.unmarked().last().map_or("", String::as_str)
    }

    /// What the line says: its text without the date and the source, and with the state of a
    /// commitment.
    pub(crate) fn says(&self) -> &[String] {
        let parts = self.unmarked();
        &parts[1..parts.len() - 1]
    }

    /// What the line is about: its text, without the state of a commitment, which changes while the
    /// commitment stays the same.
    pub(crate) fn about(&self) -> &[String] {
        self.commitment()
            .map_or_else(|| self.says(), |(_, _, what)| what)
    }

    /// The words and the date, which make it one fact.
    pub(crate) fn fact(&self) -> Fact {
        (self.words(), self.date().to_owned())
    }

    /// The words of [`Line::about`] as a reader sees them.
    pub(crate) fn words(&self) -> Vec<String> {
        let about = self.about().iter();
        about.map(|part| blocks::visible(part)).collect()
    }

    /// The date on the left, as written.
    pub(crate) fn date(&self) -> &str {
        self.parts[0].strip_prefix("- ").unwrap_or("")
    }

    /// Whether the line has the mark `claimed` and a source that makes no claim.
    pub(crate) fn claims_nothing(&self) -> bool {
        self.claimed && matches!(self.source(), "owner" | "claude")
    }

    /// Whether the line is a dated one: a section of free text can hold others that look alike.
    pub(crate) fn is_dated(&self) -> bool {
        let source = self.source();
        is_date(self.date()) && is_source(source) && !self.claims_nothing()
    }

    /// Whether the line states a fact: a dated line without a mark.
    pub(crate) fn is_fact(&self) -> bool {
        self.is_unmarked() && self.is_dated()
    }

    /// The state in front of the text; see [`read_state`].
    pub(crate) fn state(&self) -> Option<Result<CommitmentState, ()>> {
        let says = self.says();
        read_state(says.first().filter(|_| says.len() > 1)?)
    }

    /// The opening date, the state and the text of a commitment.
    pub(crate) fn commitment(&self) -> Option<(&str, &str, &[String])> {
        // Another text can start with the word of a state, such as "open house".
        self.state()?.ok()?;
        let (state, what) = self.says().split_first()?;
        Some((self.parts[0].as_str(), state, what))
    }
}

/// The parts of a line between its `|` separators, with comments removed and runs of whitespace
/// read as one.
fn split(text: &str) -> Vec<String> {
    blocks::without_comments(text)
        .split('|')
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// The file that `source` names when it is a link and nothing else.
fn linked(folder: &Path, source: &str) -> Option<PathBuf> {
    let (target, _) = link::at_start(source).filter(|(_, rest)| rest.is_empty())?;
    link::resolve(folder, target)
}

/// Whether the source of a dated line is written as a link.
pub(crate) fn has_linked_source(item: &Item) -> bool {
    written_source(item).is_some_and(|source| link::at_start(&source).is_some())
}

fn is_mark(part: &str) -> bool {
    part == CLAIMED || WAITING.contains(&part)
}

/// The words of a dated line and its first date. The same words on another date are another fact,
/// such as a rent that is paid each month.
pub(crate) type Fact = (Vec<String>, String);

/// The date that the text of a list item starts with, if it is one that exists.
pub(crate) fn date_of(text: &str) -> Option<String> {
    let text = blocks::without_comments(text);
    let date = text.strip_prefix("- ")?.split('|').next()?.trim();
    is_date(date).then(|| date.to_owned())
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([a-z][a-z0-9+.-]*://|mailto:)[^\s|]+$").expect("a valid pattern")
});

/// Whether `value` is a plain path from the store root to a file, such as `people/jane-doe.md`. Other
/// text has a space or no extension.
pub(crate) fn is_store_path(value: &str) -> bool {
    let name = value.rsplit('/').next();
    link::is_plain_path(value)
        && !value.contains(char::is_whitespace)
        && name
            .and_then(|name| name.rsplit_once('.'))
            .is_some_and(|(stem, extension)| {
                !stem.is_empty()
                    && !extension.is_empty()
                    && extension
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            })
}

/// The address that the source of a dated line gives, without the `<` and `>` that markdown needs
/// around it.
///
/// One without them is valid here, because rumdl refuses it (MD034) and takes a bare `mailto:`.
pub(crate) fn address(source: &str) -> Option<&str> {
    let inner = source
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'));
    match inner {
        Some(inner) => (URL.is_match(inner) && !inner.contains(['<', '>'])).then_some(inner),
        None => URL.is_match(source).then_some(source),
    }
}

/// Whether `value` is a source of a dated line: `owner`, `claude`, a path in the store, or an
/// address (D-22).
pub(crate) fn is_source(value: &str) -> bool {
    value == "owner" || value == "claude" || address(value).is_some() || is_store_path(value)
}

/// The state of a commitment, or why the text is not a state; `None` for text that is not
/// written as a state, such as "open house", which a plain line may hold.
pub(crate) fn read_state(text: &str) -> Option<Result<CommitmentState, ()>> {
    let (word, date) = text
        .split_once(' ')
        .map_or((text, None), |(word, date)| (word, Some(date.trim())));
    let state = CommitmentState::parse(word)?;
    if date.is_some_and(|date| !DATE_SHAPE.is_match(date)) {
        return None;
    }
    Some(match (state, date) {
        (CommitmentState::Open, None) => Ok(state),
        (CommitmentState::Done | CommitmentState::Dropped, Some(date)) if is_date(date) => {
            Ok(state)
        }
        _ => Err(()),
    })
}

/// The files of the store that the dated lines of `body` name as their source, each with the line
/// that its item starts on.
///
/// A line counts in every section and also when K009 rejects it, because a relation that is left
/// out looks like none.
pub(crate) fn sources(folder: &Path, body: &Body) -> Vec<(usize, PathBuf)> {
    let items = body.items.iter();
    items
        .filter_map(|item| Some((item.line, source_of(folder, item)?)))
        .collect()
}

/// The path in the store that a dated line names as its source, as a link or as a plain path.
pub(crate) fn source_of(folder: &Path, item: &Item) -> Option<PathBuf> {
    let source = written_source(item)?;
    linked(folder, &source).or_else(|| {
        (!source.contains(':') && is_store_path(&source)).then(|| PathBuf::from(source))
    })
}

/// The source of a dated line as it is written.
fn written_source(item: &Item) -> Option<String> {
    let mut parts = split(&item.text);
    while parts.last().is_some_and(|last| is_mark(last)) {
        parts.pop();
    }
    let (_, date) = parts.first()?.split_once(' ')?;
    if parts.len() < 3 || !DATE_SHAPE.is_match(date) {
        return None;
    }
    parts.pop()
}
