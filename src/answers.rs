//! The owner's answers to proposals, which Claude names to `kuma save`, and the record of use;
//! the save checks each answer against the diff of its item (D-24).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::body;
use crate::front_matter;
use crate::kind::is_date;
use crate::kinds::{Kind, Kinds};
use crate::rules;
use crate::words::{self, Reader, Words};

/// An answer that Claude names for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The owner said yes.
    Yes,
    /// The owner said no.
    No,
    /// Claude took back its own proposal.
    Withdraw,
}

impl Answer {
    /// The option of `kuma save` that names it.
    pub fn option(self) -> &'static str {
        match self {
            Answer::Yes => "--yes",
            Answer::No => "--no",
            Answer::Withdraw => "--withdraw",
        }
    }

    /// The key of its trailer in the commit message.
    pub fn trailer(self) -> &'static str {
        match self {
            Answer::Yes => "Yes",
            Answer::No => "No",
            Answer::Withdraw => "Withdraw",
        }
    }
}

/// What Claude names to a save beside the files: the answers, and what the session used and
/// missed. Paths are from the store root.
#[derive(Debug, Default, Clone)]
pub struct Notes {
    /// The answers, each with its item.
    pub answers: Vec<(Answer, PathBuf)>,
    /// The items that an answer relied on.
    pub used: Vec<PathBuf>,
    /// The items that Claude created after the owner pointed out a miss.
    pub missed: Vec<PathBuf>,
    /// The full id of the commit that a finished health check read.
    pub checked: Option<String>,
}

impl Notes {
    /// Whether the save carries nothing but files.
    pub fn is_empty(&self) -> bool {
        self.answers.is_empty()
            && self.used.is_empty()
            && self.missed.is_empty()
            && self.checked.is_none()
    }

    /// The trailers of the commit message, such as `Used: people/jane-doe.md`.
    pub fn trailers(&self) -> Vec<String> {
        let answers = self
            .answers
            .iter()
            .map(|(answer, path)| (answer.trailer(), path));
        let used = self.used.iter().map(|path| ("Used", path));
        let missed = self.missed.iter().map(|path| ("Missed", path));
        answers
            .chain(used)
            .chain(missed)
            .map(|(key, path)| format!("{key}: {}", path.display()))
            .chain(
                self.checked
                    .iter()
                    .map(|commit| format!("Checked: {commit}")),
            )
            .collect()
    }
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static LINKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]\([^)]*\)").expect("a valid pattern"));

/// The markers of a quote, a list item and a task in front of a line.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static MARKERS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:> ?|[-*+] |[0-9]{1,9}[.)] |\[[ xX]\] )+").expect("a valid pattern")
});

/// The mark of a line that only says what its source says, and waits for no answer.
const CLAIMED: &str = "claimed";

/// The marks of a line and the values of `status` that wait for an answer.
pub(crate) const WAITING: [&str; 2] = ["proposed", "set-aside"];

/// What stands for the `status` of an item in [`Version::waiting`]. A line has more parts.
pub(crate) const STATUS: &str = "status";

/// The lines of a file, counted from 1, that wait for the owner's answer: its `status`, and each
/// dated line with a mark.
pub(crate) fn waiting_lines(text: &str) -> Vec<usize> {
    let Ok(fields) = front_matter::parse(text) else {
        return Vec::new();
    };
    let start = text
        .split_inclusive('\n')
        .take(fields.body_line - 1)
        .map(str::len)
        .sum();
    let status = fields
        .text("status")
        .is_some_and(|status| WAITING.contains(&status));
    let status = fields.get("status").filter(|_| status);
    let body = body::read(text, start);
    let marked = body
        .items
        .iter()
        .filter(|item| Line::read(&item.section, &item.text).is_some_and(|line| line.mark));
    status
        .map(|field| field.line)
        .into_iter()
        .chain(marked.map(|item| item.line))
        .collect()
}

/// A list item that reads as a dated line, as the answers compare it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    section: String,
    /// The parts between the `|` separators with comments removed and runs of whitespace read
    /// as one, the mark included. An address as the source has no `<` and `>` around it.
    parts: Vec<String>,
    /// Whether the line has a mark that waits for an answer.
    mark: bool,
    /// Whether the line has the mark `claimed`.
    claimed: bool,
}

impl Line {
    fn read(section: &str, text: &str) -> Option<Line> {
        let mut parts: Vec<String> = words::without_comments(text)
            .split('|')
            .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        if parts.len() < 3 {
            return None;
        }
        let last = parts.last().map_or("", String::as_str);
        let (mark, claimed) = (WAITING.contains(&last), last == CLAIMED);
        if (mark || claimed) && parts.len() < 4 {
            return None;
        }
        let source = parts.len() - 1 - usize::from(mark || claimed);
        let address = rules::address(&parts[source]).map(str::to_owned);
        if let Some(address) = address {
            parts[source] = address;
        }
        Some(Line {
            section: section.to_owned(),
            parts,
            mark,
            claimed,
        })
    }

    fn is_unmarked(&self) -> bool {
        !self.mark && !self.claimed
    }

    /// The parts without the mark.
    fn unmarked(&self) -> &[String] {
        let end = self.parts.len() - usize::from(!self.is_unmarked());
        &self.parts[..end]
    }

    fn source(&self) -> &str {
        self.unmarked().last().map_or("", String::as_str)
    }

    /// What the line says: its text without the date and the source, and with the state of a
    /// commitment.
    fn says(&self) -> &[String] {
        let parts = self.unmarked();
        &parts[1..parts.len() - 1]
    }

    /// What the line is about: its text, without the state of a commitment, which changes while the
    /// commitment stays the same.
    fn about(&self) -> &[String] {
        self.commitment()
            .map_or_else(|| self.says(), |(_, _, what)| what)
    }

    fn fact(&self) -> Fact {
        (self.words(), self.date().to_owned())
    }

    /// The words of [`Line::about`] as a reader sees them.
    fn words(&self) -> Vec<String> {
        let about = self.about().iter();
        about.map(|part| words::visible(part)).collect()
    }

    fn date(&self) -> &str {
        self.parts[0].strip_prefix("- ").unwrap_or("")
    }

    /// Whether the line is a dated one: a section of free text can hold others that look alike.
    fn is_dated(&self) -> bool {
        let source = self.source();
        is_date(self.date())
            && rules::is_source(source)
            && !(self.claimed && matches!(source, "owner" | "claude"))
    }

    /// Whether the line states a fact: a dated line without a mark.
    fn is_fact(&self) -> bool {
        self.is_unmarked() && self.is_dated()
    }

    /// The opening date, the state and the text of a commitment.
    fn commitment(&self) -> Option<(&str, &str, &[String])> {
        let parts = self.unmarked();
        if parts.len() < 4 {
            return None;
        }
        let state = parts[1].as_str();
        // Another text can start with the word of a state, such as "open house".
        rules::read_state(state)?.ok()?;
        Some((parts[0].as_str(), state, &parts[2..parts.len() - 1]))
    }
}

/// The words of a dated line and its first date. The same words on another date are another fact,
/// such as a rent that is paid each month.
pub(crate) type Fact = (Vec<String>, String);

/// The words of `facts`.
pub(crate) fn words_of(facts: &BTreeSet<Fact>) -> BTreeSet<Vec<String>> {
    facts.iter().map(|(words, _)| words.clone()).collect()
}

/// One version of a file, as the answers read it.
#[derive(Debug, Default, Clone)]
pub struct Version {
    lines: Vec<Line>,
    status: Option<String>,
    title: Option<String>,
    /// Whether `origin` is `claude` or `external`, so that the owner did not state the item.
    inferred: bool,
    /// Whether it is a topic page of Claude that states nothing outside its dated lines, so that
    /// it can be `current` without an answer.
    topic: bool,
    /// The sections that take the lines which are no longer true; `None` when the kind of the item
    /// is not known, and any section can be one.
    earlier: Option<BTreeSet<String>>,
    /// The sections whose lines move to one of those.
    replaced: BTreeSet<String>,
    plain: BTreeSet<String>,
    words: Words,
}

impl Version {
    /// Reads the dated lines, the plain lines and the `status` of a markdown file.
    pub fn read(text: &str) -> Version {
        Version::read_as(text, Reader::Nothing)
    }

    /// Reads the file and the words that `reader` finds in it.
    fn read_as(text: &str, reader: Reader) -> Version {
        let Ok(front_matter) = front_matter::parse(text) else {
            return Version::default();
        };
        let start = text
            .split_inclusive('\n')
            .take(front_matter.body_line - 1)
            .map(str::len)
            .sum();
        let body = body::read(text, start);
        let mut lines = Vec::new();
        let mut dated = Vec::new();
        let mut read: BTreeSet<usize> = body.headings.iter().map(|found| found.line).collect();
        for item in &body.items {
            if let Some(line) = Line::read(&item.section, &item.text) {
                // A line that waits has an answer of its own, also without a valid source.
                if line.mark || line.is_dated() {
                    dated.push(item.line);
                }
                lines.push(line);
                read.extend(item.line..=item.last_line);
            }
        }
        let fields = ["title", "summary"].into_iter();
        let plain = (1..)
            .zip(text.lines())
            .skip(front_matter.body_line - 1)
            .filter(|(number, _)| !read.contains(number))
            .map(|(_, line)| line)
            .chain(fields.filter_map(|key| front_matter.text(key)))
            .map(|line| {
                let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
                MARKERS.replace(&words, "").into_owned()
            })
            // A table border says nothing, and many items hold the same link.
            .filter(|line| LINKS.replace_all(line, "").contains(char::is_alphanumeric))
            .collect();
        let words = Words::read(text, &front_matter, &dated, reader);
        let kind = match reader {
            Reader::Kind(kind) => Some(kind),
            _ => None,
        };
        let replaced = kind.map_or_else(BTreeSet::new, |kind| {
            let sections = kind.sections.iter();
            let moves = sections.filter(|section| section.moves_to.is_some());
            moves.map(|section| section.name.clone()).collect()
        });
        Version {
            lines,
            topic: kind.is_some_and(Kind::is_topic)
                && front_matter.text("origin") == Some("claude")
                && words.has_no_text(),
            earlier: match reader {
                Reader::Unknown => None,
                _ => Some(kind.map_or_else(BTreeSet::new, Kind::earlier)),
            },
            replaced,
            status: front_matter.text("status").map(str::to_owned),
            title: front_matter.text("title").map(str::to_owned),
            inferred: matches!(front_matter.text("origin"), Some("claude" | "external")),
            plain,
            words,
        }
    }

    /// Reads the file at this path from the store root, with the words that are facts in its kind.
    /// Without the kinds, all words count.
    pub(crate) fn of_file(path: &Path, text: &str, kinds: Option<&Kinds>) -> Version {
        let version = Version::read_as(text, Reader::of(path, kinds));
        // The text of a source item proposes and states nothing.
        if path.starts_with("sources") {
            return Version {
                words: version.words,
                ..Version::default()
            };
        }
        version
    }

    /// The other text that a "forget this" can take away: each line of the body that is neither
    /// dated, a heading nor only links, without the markers in front of it, and the values of `title` and `summary`.
    pub(crate) fn plain(&self) -> &BTreeSet<String> {
        &self.plain
    }

    /// How many proposals wait for the owner: a `status` of `proposed`, and each line with that mark.
    pub fn proposals(&self) -> usize {
        let lines = self
            .lines
            .iter()
            .filter(|line| line.mark && line.parts.last().is_some_and(|mark| mark == "proposed"));
        lines.count() + usize::from(self.status.as_deref() == Some("proposed"))
    }

    /// The dated lines with the mark `proposed`, each as its parts.
    pub(crate) fn proposed(&self) -> BTreeSet<Vec<String>> {
        let lines = self.lines.iter().filter(|line| line.mark);
        lines
            .map(|line| line.parts.clone())
            .filter(|parts| parts.last().is_some_and(|mark| mark == "proposed"))
            .collect()
    }

    /// How many checks are due on the day `today`, a date as YYYY-MM-DD: the lines without a mark, in
    /// the sections of `kind` for them, whose day has come.
    pub fn checks_due(&self, kind: &Kind, today: &str) -> usize {
        let checks = self.lines.iter().filter(|line| {
            line.is_fact()
                && line.date() <= today
                && kind.section(&line.section).is_some_and(|found| found.due)
        });
        checks.count()
    }

    /// What waits for the owner's answer: each line with a mark, as its parts without the mark, and
    /// [`STATUS`] when the `status` waits.
    pub(crate) fn waiting(&self) -> BTreeSet<Vec<String>> {
        let lines = self.lines.iter().filter(|line| line.mark);
        let status = self.status.as_deref();
        let status = status.is_some_and(|status| WAITING.contains(&status));
        lines
            .map(|line| line.unmarked().to_vec())
            .chain(status.then(|| vec![STATUS.to_owned()]))
            .collect()
    }

    /// Whether a proposed line with these parts, as [`Version::waiting`] gives them, holds as a fact
    /// here, also with another date.
    pub(crate) fn states(&self, words: &[String]) -> bool {
        let mut facts = self.lines.iter().filter(|line| line.is_unmarked());
        facts.any(|line| line.parts[1..] == words[1..])
    }

    /// How many lines have these parts, as [`Version::waiting`] gives them, on any date and with or
    /// without a mark.
    pub(crate) fn count(&self, words: &[String]) -> usize {
        let lines = self.lines.iter().map(Line::unmarked);
        lines.filter(|line| line[1..] == words[1..]).count()
    }

    /// Each line as its parts without the date and the mark, so that a line whose date was renewed
    /// or whose proposal was answered is known again.
    pub(crate) fn undated(&self) -> BTreeSet<Vec<String>> {
        self.lines
            .iter()
            .map(|line| line.unmarked()[1..].to_vec())
            .collect()
    }

    /// Each line as its parts without the mark.
    pub(crate) fn dated(&self) -> BTreeSet<Vec<String>> {
        let lines = self.lines.iter();
        lines.map(|line| line.unmarked().to_vec()).collect()
    }

    /// Each line that states a fact.
    pub(crate) fn facts(&self) -> BTreeSet<Fact> {
        let facts = self.lines.iter().filter(|line| line.is_fact());
        facts.map(Line::fact).collect()
    }

    fn status_waits(&self) -> bool {
        self.status
            .as_deref()
            .is_some_and(|status| WAITING.contains(&status))
    }
}

/// One file of a commit: its version before and after, where it has one.
#[derive(Debug)]
pub struct Edit {
    /// The path from the store root.
    pub path: PathBuf,
    /// The version before the commit; `None` for a new file.
    pub old: Option<Version>,
    /// The version that the commit stores; `None` for a deleted file.
    pub new: Option<Version>,
    /// The versions that the store held, newest first. Only a change with
    /// [`Change::altered`] depends on them.
    pub earlier: Vec<Version>,
}

/// What the other files of a commit do, as far as it changes the meaning of one file's change.
#[derive(Debug, Default)]
struct Others {
    /// The lines with a mark that they add, as their parts, mark included.
    moved: BTreeSet<Vec<String>>,
    /// What the lines without a mark say that they add.
    said: BTreeSet<Vec<String>>,
    /// The words of the facts that the file holds on as many dates as before, or that another file
    /// of the commit holds after it.
    present: BTreeSet<Vec<String>>,
    /// The words of the lines with the mark `claimed` that any file held before or holds after.
    claims: BTreeSet<Vec<String>>,
    /// The titles of the new items with the status `current`.
    titles: BTreeSet<String>,
    /// The words of the facts that the file held before, on as many dates or more, or that another
    /// file of the commit lost.
    known: BTreeSet<Vec<String>>,
    /// The facts that the file held before.
    held: BTreeSet<Fact>,
}

impl Others {
    /// Whether a fact of the commit had the words of `line` before.
    fn knows(&self, line: &Line) -> bool {
        self.known.contains(&line.words()) || self.held.contains(&line.fact())
    }
}

/// The lines of `a` that `b` lacks, each counted as often as it appears.
fn minus(a: &[Line], b: &[Line]) -> Vec<Line> {
    let mut rest: Vec<&Line> = b.iter().collect();
    a.iter()
        .filter(|line| match rest.iter().position(|other| other == line) {
            Some(index) => {
                rest.remove(index);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

/// What the change of one file does to its proposals, and what it states without a yes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Proposed or set-aside lines that lost their mark.
    pub confirmed: usize,
    /// Proposed or set-aside lines that went away, commitments put back to the line that the store
    /// held before the proposal, and the `status` of a deleted item that waited.
    pub dropped: usize,
    /// Commitments that lost their mark and stay with a state that is neither the proposed one nor
    /// the one before it. This is no yes and no no, so no answer covers it.
    pub altered: usize,
    /// Whether a commitment went away while its section got another one without a mark, which can
    /// be its corrected text.
    pub reworded: bool,
    /// The ones among `dropped` whose text the commit states without a mark elsewhere: in another
    /// section or file, or with another date.
    pub kept: usize,
    /// What the change states as a fact that no proposal held: new lines without a mark that name
    /// another source than the owner or that a claim held, a new `current` item that Claude
    /// inferred or took from outside, and a `rejected` or `replaced` item that is `current` again.
    pub stated: usize,
    /// Facts whose words went away: lines without a mark, and words outside the dated lines.
    pub gone: usize,
    /// New or changed words of a fact outside the dated lines, a `current` statement that stops
    /// being one, and new lines that can be the changed words of a line that went away.
    pub changed: usize,
    /// The sections that a fact left for the one of what is no longer true, while no new fact took
    /// its place.
    pub over: BTreeSet<String>,
    /// The new `status` when it left `proposed` or `set-aside`. A `status` that went away counts
    /// as `current`, because nothing says any more that the item waits.
    pub status: Option<String>,
}

impl Change {
    /// Whether the change needs an answer. A "forget this", which `forgets` stands for, frees only
    /// what goes away.
    fn needs_answer(&self, forgets: bool) -> bool {
        let gone = if forgets {
            self.kept > 0 || self.changed > 0 || !self.over.is_empty()
        } else {
            self.dropped > 0 || self.rewords()
        };
        gone || self.confirmed > 0 || self.altered > 0 || self.stated > 0 || self.status.is_some()
    }

    /// Whether a fact lost or changed its words, or is said to be over.
    fn rewords(&self) -> bool {
        self.gone > 0 || self.changed > 0 || !self.over.is_empty()
    }

    /// Whether `CHANGED` says what to do about a refused change.
    fn changes_commitment(&self) -> bool {
        self.altered > 0 || (self.reworded && self.stated > 0)
    }

    /// Whether the change holds something that `answer` can be about. The record reads a commit
    /// with it, so it must accept every answer that any version of `kuma save` accepted.
    pub(crate) fn shows(&self, answer: Answer) -> bool {
        let status = self.status.as_deref();
        match answer {
            Answer::Yes => {
                self.confirmed > 0 || self.stated > 0 || self.rewords() || status == Some("current")
            }
            Answer::No => self.dropped + self.altered > 0 || status == Some("rejected"),
            Answer::Withdraw => self.dropped + self.altered > 0 || status == Some("replaced"),
        }
    }

    /// Whether `answer` covers all of the change.
    fn agrees(&self, answer: Answer, forgets: bool) -> bool {
        let status = self.status.as_deref();
        let only = |wanted: &str| status.is_none_or(|status| status == wanted);
        let nothing_stated = self.confirmed == 0
            && self.stated == 0
            && self.changed == 0
            && self.over.is_empty()
            && (self.gone == 0 || forgets);
        self.shows(answer)
            && self.altered == 0
            && match answer {
                Answer::Yes => (self.dropped == 0 || forgets) && only("current"),
                Answer::No => nothing_stated && only("rejected"),
                Answer::Withdraw => nothing_stated && only("replaced"),
            }
    }
}

/// Whether the commit is the owner's "forget this": it adds a line to `erased.md`.
///
/// A corrected topic is a removed line and an added one, so only more added lines than removed ones
/// count. No comparison of words can tell a corrected topic from another one.
pub fn forgets(edits: &[Edit]) -> bool {
    let empty = Version::default();
    edits
        .iter()
        .filter(|edit| edit.path == Path::new("erased.md"))
        .any(|edit| {
            let [old, new] = [&edit.old, &edit.new].map(|side| side.as_ref().unwrap_or(&empty));
            minus(&new.lines, &old.lines).len() > minus(&old.lines, &new.lines).len()
        })
}

/// The change of each file of one commit.
pub fn changes(edits: &[Edit]) -> Vec<(PathBuf, Change)> {
    let empty = Version::default();
    let added: Vec<Vec<Line>> = edits
        .iter()
        .map(|edit| {
            let [old, new] = [&edit.old, &edit.new].map(|side| side.as_ref().unwrap_or(&empty));
            minus(&new.lines, &old.lines)
        })
        .collect();
    let versions = || {
        edits
            .iter()
            .flat_map(|edit| edit.old.iter().chain(&edit.new))
    };
    let facts = |side: &Option<Version>| side.as_ref().map_or_default(Version::facts);
    let facts: Vec<_> = edits
        .iter()
        .map(|edit| (facts(&edit.old), facts(&edit.new)))
        .collect();
    let dates = |facts: &BTreeSet<Fact>, words: &Vec<String>| {
        facts.iter().filter(|(other, _)| other == words).count()
    };
    let claims: BTreeSet<Vec<String>> = versions()
        .flat_map(|version| version.lines.iter().filter(|line| line.claimed))
        .map(Line::words)
        .collect();
    let pairs: Vec<words::Pair> = edits
        .iter()
        .map(|edit| {
            let [old, new] = [&edit.old, &edit.new].map(|side| side.as_ref().map(|v| &v.words));
            (edit.path.as_path(), old, new)
        })
        .collect();
    edits
        .iter()
        .enumerate()
        .map(|(index, edit)| {
            let lines = |waits: bool| {
                added
                    .iter()
                    .enumerate()
                    .filter(move |(other, _)| *other != index)
                    .flat_map(|(_, lines)| lines)
                    .filter(move |line| if waits { line.mark } else { line.is_unmarked() })
            };
            // A fact of this file, or one that moved here because its own file lost it.
            let (before, after) = &facts[index];
            let mut known = words_of(before);
            known.retain(|words| dates(after, words) <= dates(before, words));
            let mut present = words_of(after);
            present.retain(|words| dates(after, words) >= dates(before, words));
            for (other, (old, new)) in facts.iter().enumerate() {
                let lost = words_of(old).into_iter();
                known.extend(lost.filter(|words| dates(new, words) < dates(old, words)));
                if other != index {
                    present.extend(words_of(new));
                }
            }
            let others = Others {
                moved: lines(true).map(|line| line.parts.clone()).collect(),
                said: lines(false).map(|line| line.says().to_vec()).collect(),
                titles: edits
                    .iter()
                    .filter(|other| other.old.is_none())
                    .filter_map(|other| other.new.as_ref())
                    .filter(|new| new.status.as_deref() == Some("current"))
                    .filter_map(|new| new.title.clone())
                    .collect(),
                known,
                held: before.clone(),
                present,
                claims: claims.clone(),
            };
            let mut change = change_of(edit, &others);
            let words = words::change(&pairs, index);
            change.gone += words.gone;
            change.changed += words.changed;
            change.over = over(edits, index);
            (edit.path.clone(), change)
        })
        .collect()
}

/// The sections of the file at `index` that a fact left for the section of what is no longer true,
/// while the commit adds no new fact in its place.
fn over(edits: &[Edit], index: usize) -> BTreeSet<String> {
    let (Some(old), new) = (&edits[index].old, &edits[index].new) else {
        return BTreeSet::new();
    };
    // The old kinds count too, so that a save that changes a kind frees no line.
    let is_earlier = |section: &str| {
        let mut versions = edits
            .iter()
            .flat_map(|edit| edit.old.iter().chain(&edit.new));
        versions.any(|version| {
            let sections = version.earlier.as_ref();
            sections.is_none_or(|sections| sections.contains(section))
        })
    };
    let states = |version: &Version, section: &str, words: &[String]| {
        let mut lines = version.lines.iter();
        lines.any(|line| line.section == section && line.is_fact() && line.words() == words)
    };
    // The sections where the commit states words that did not stand there before.
    let arrives = |words: &[String]| -> BTreeSet<&str> {
        let sections = edits.iter().flat_map(|edit| {
            let lines = edit.new.iter().flat_map(|version| &version.lines);
            lines
                .filter(|line| line.is_fact() && line.words() == words)
                .map(|line| line.section.as_str())
                .filter(|section| {
                    let old = edit.old.as_ref();
                    old.is_none_or(|old| !states(old, section, words))
                })
        });
        sections.collect()
    };
    // A fact that stood anywhere before is not new, such as one that comes back to the top. The
    // record reads only the files that a commit changed, so the others do not count here.
    let before: BTreeSet<Vec<String>> = edits
        .iter()
        .filter_map(|edit| {
            let old = edit.old.as_ref()?;
            let same = edit.new.as_ref().is_some_and(|new| new.lines == old.lines);
            (!same).then(|| words_of(&old.facts()))
        })
        .flatten()
        .collect();
    let empty = Version::default();
    let new = new.as_ref().unwrap_or(&empty);
    let gets_new = |section: &str| {
        let mut lines = new.lines.iter();
        lines.any(|line| {
            line.section == section && line.is_fact() && !before.contains(&line.words())
        })
    };
    let is_over = |line: &Line| {
        let words = line.words();
        let arrives = arrives(&words);
        // A line that also goes to another section, or to the same one of another file, moved.
        let moved = arrives
            .iter()
            .any(|section| *section == line.section || !is_earlier(section));
        let mut own = new.lines.iter().filter(|other| is_earlier(&other.section));
        let is_earlier_here = own.any(|other| other.is_fact() && other.words() == words);
        !moved && (is_earlier_here || !arrives.is_empty())
    };
    minus(&old.lines, &new.lines)
        .into_iter()
        .filter(|line| line.is_fact() && !states(new, &line.section, &line.words()))
        .filter(|line| !gets_new(&line.section) && is_over(line))
        .map(|line| line.section)
        .collect()
}

/// The lines beside each new fact in a section whose lines move away when they are no longer true,
/// so that Claude sees which of them the new one replaces. With `quiet`, only their number.
pub fn beside(edits: &[Edit], quiet: bool) -> Vec<String> {
    let mut messages = Vec::new();
    for edit in edits {
        let (Some(old), Some(new)) = (&edit.old, &edit.new) else {
            continue;
        };
        for section in &new.replaced {
            let here = |version: &Version| -> Vec<Line> {
                let lines = version.lines.iter();
                let here = lines.filter(|line| line.section == *section);
                here.cloned().collect()
            };
            let before = here(old);
            let is_new = |line: &Line| {
                let mut before = before.iter().filter(|other| other.is_fact());
                line.is_fact() && !before.any(|other| other.words() == line.words())
            };
            let (added, stayed): (Vec<Line>, Vec<Line>) = here(new).into_iter().partition(is_new);
            if added.is_empty() || stayed.is_empty() {
                continue;
            }
            let lines = if quiet {
                format!("holds {} other lines", stayed.len())
            } else {
                let lines = stayed
                    .iter()
                    .map(|line| format!("\n  {}", line.parts.join(" | ")));
                format!("also holds:{}", lines.collect::<String>())
            };
            messages.push(format!(
                "{}: the section `{section}` got a new line and {lines}",
                edit.path.display()
            ));
        }
    }
    messages
}

fn change_of(edit: &Edit, others: &Others) -> Change {
    let empty = Version::default();
    let old = edit.old.as_ref().unwrap_or(&empty);
    let new = edit.new.as_ref().unwrap_or(&empty);
    let mut result = change(old, new, &edit.earlier, others);
    if edit.new.is_none() && old.status_waits() {
        result.status = None;
        result.dropped += 1;
        // A rename that loses the mark on the way.
        if old
            .title
            .as_ref()
            .is_some_and(|title| others.titles.contains(title))
        {
            result.kept += 1;
        }
    }
    if edit.old.is_none() && new.inferred && !new.topic && new.status.as_deref() == Some("current")
    {
        result.stated += 1;
    }
    let refused = matches!(old.status.as_deref(), Some("rejected" | "replaced"));
    // As for a proposal, a `status` that went away counts as `current`.
    if edit.new.is_some() && refused && matches!(new.status.as_deref(), None | Some("current")) {
        result.stated += 1;
    }
    result
}

/// The change from `old` to `new` of one file.
fn change(old: &Version, new: &Version, earlier: &[Version], others: &Others) -> Change {
    let mut added = minus(&new.lines, &old.lines);
    let mut result = Change::default();
    let mut plain = Vec::new();
    let mut gone = Vec::new();
    let removed = minus(&old.lines, &new.lines);
    let (moved, stayed): (Vec<&Line>, Vec<&Line>) = removed
        .iter()
        .filter(|line| line.mark)
        .partition(|line| others.moved.contains(&line.parts));
    for line in stayed {
        // The same line with a mark, in any section, is no answer: it was set aside, it became a
        // claim of its source, or a fix to fit a kind moved it.
        if let Some(index) = added
            .iter()
            .position(|other| !other.is_unmarked() && other.unmarked() == line.unmarked())
        {
            added.remove(index);
            continue;
        }
        if line.commitment().is_none() {
            plain.push(line);
            continue;
        }
        match take_commitment(&mut added, line, earlier) {
            Some(Stays::Confirmed) => result.confirmed += 1,
            Some(Stays::PutBack) => result.dropped += 1,
            Some(Stays::Altered) => result.altered += 1,
            None => gone.push(line),
        }
    }
    count_words(&added, &removed, others, &mut result);
    gone.extend(confirm(plain, &mut added, others, &mut result));
    // A line that another file takes over with its mark waits there, unless it also stays here
    // without the mark.
    let (commitments, plain): (Vec<&Line>, Vec<&Line>) = moved
        .into_iter()
        .partition(|line| line.commitment().is_some());
    for line in commitments {
        match take_commitment(&mut added, line, earlier) {
            Some(Stays::Confirmed) => result.confirmed += 1,
            Some(Stays::Altered) => result.altered += 1,
            // The proposal waits in the other file, and the fact is back.
            Some(Stays::PutBack) | None => {}
        }
    }
    confirm(plain, &mut added, others, &mut result);

    for line in gone {
        result.dropped += 1;
        let here = added
            .iter()
            .position(|other| other.is_unmarked() && other.says() == line.says());
        if let Some(index) = here {
            added.remove(index);
        }
        if here.is_some() || others.said.contains(line.says()) {
            result.kept += 1;
        }
        result.reworded |= line.commitment().is_some()
            && added.iter().any(|other| {
                other.is_unmarked() && other.section == line.section && other.commitment().is_some()
            });
    }
    // A line is not new when a fact of the commit had its words before, as for a new date, a new
    // state of a commitment or a move.
    let news = added.iter().filter(|line| {
        line.is_fact()
            && !others.knows(line)
            && (line.source() != "owner" || others.claims.contains(&line.words()))
    });
    result.stated = news.count();
    if old.status_waits() && !new.status_waits() {
        let status = new.status.as_deref().unwrap_or("current");
        result.status = Some(status.to_owned());
    }
    result
}

/// How a commitment stays that lost its mark.
enum Stays {
    /// With the proposed state, which is a yes.
    Confirmed,
    /// As the line without a mark that the store held last, which is a no.
    PutBack,
    /// With any other state.
    Altered,
}

/// Takes the line of the same commitment without a mark, in the same section, out of `added`, and
/// tells how it stays.
fn take_commitment(added: &mut Vec<Line>, line: &Line, earlier: &[Version]) -> Option<Stays> {
    let (date, state, what) = line.commitment()?;
    let same = |other: &Line| {
        other.is_unmarked()
            && other.section == line.section
            && other
                .commitment()
                .is_some_and(|(d, _, w)| d == date && w == what)
    };
    let index = added.iter().position(same)?;
    let taken = added.remove(index);
    if taken.commitment().is_some_and(|(_, s, _)| s == state) {
        return Some(Stays::Confirmed);
    }
    // An older state than the last one is no way back, because a later fact replaced it.
    let last = earlier
        .iter()
        .find(|version| version.lines.iter().any(same));
    let held = last.is_some_and(|version| version.lines.contains(&taken));
    Some(if held { Stays::PutBack } else { Stays::Altered })
}

/// Pairs each of `lines`, which lost their mark, with the added line that states it as a fact, and
/// returns the ones without one.
///
/// A confirmed line keeps its date and text when the owner restated it, or keeps its source when it
/// was edited. All restated lines pair first, so an edit cannot take a restated line. A fact that
/// got another date or form is no edited proposal.
fn confirm<'a>(
    mut lines: Vec<&'a Line>,
    added: &mut Vec<Line>,
    others: &Others,
    result: &mut Change,
) -> Vec<&'a Line> {
    let without_source = |line: &Line| {
        let parts = line.unmarked();
        parts[..parts.len() - 1].to_vec()
    };
    for restated in [true, false] {
        let mut unpaired = Vec::new();
        for line in lines {
            let found = added.iter().position(|other| {
                other.is_unmarked()
                    && other.section == line.section
                    && other.commitment().is_none()
                    && if restated {
                        without_source(other) == without_source(line)
                    } else {
                        other.source() == line.source() && !others.knows(other)
                    }
            });
            let Some(index) = found else {
                unpaired.push(line);
                continue;
            };
            added.remove(index);
            result.confirmed += 1;
        }
        lines = unpaired;
    }
    lines
}

/// Counts the facts among the `removed` lines whose words no fact of the commit holds any more, and
/// the new facts of the same section, which can be their changed words.
fn count_words(added: &[Line], removed: &[Line], others: &Others, result: &mut Change) {
    let gone: Vec<&Line> = removed
        .iter()
        .filter(|line| line.is_fact() && !others.present.contains(&line.words()))
        .collect();
    result.gone = gone.len();
    let new = added
        .iter()
        .filter(|line| line.is_fact() && !others.knows(line));
    let changed = new.filter(|line| gone.iter().any(|other| other.section == line.section));
    result.changed = changed.count();
}

/// Why the answers disagree with the changes, one message per item. `forgets` says that the commit
/// is a "forget this", which takes lines and files away without an option.
pub fn disagreements(notes: &Notes, changes: &[(PathBuf, Change)], forgets: bool) -> Vec<String> {
    let none = Change::default();
    let change_of = |path: &Path| {
        changes
            .iter()
            .find(|(file, _)| file == path)
            .map_or(&none, |(_, change)| change)
    };
    let mut messages = Vec::new();
    let mut named: Vec<&Path> = Vec::new();
    for (answer, path) in &notes.answers {
        let options: BTreeSet<&str> = notes
            .answers
            .iter()
            .filter(|(_, other)| other == path)
            .map(|(other, _)| other.option())
            .collect();
        if named.contains(&path.as_path()) {
            continue;
        }
        named.push(path);
        if options.len() > 1 {
            messages.push(format!(
                "{}: named with {}; a confirmed line that was edited looks like a rejected line that was replaced, so save the answers apart",
                path.display(),
                options.into_iter().collect::<Vec<_>>().join(" and ")
            ));
            continue;
        }
        let change = change_of(path);
        if change.kept == 0 && change.agrees(*answer, forgets) {
            continue;
        }
        if change.kept == 0 && change.dropped > 0 && change.rewords() {
            messages.push(format!("{}: {BOTH}", path.display()));
        } else if change.changes_commitment() || (change.reworded && *answer == Answer::Yes) {
            messages.push(format!("{}: {CHANGED}", path.display()));
        } else if change.kept > 0 {
            messages.push(format!("{}: {KEPT}", path.display()));
        } else {
            let needs = match answer {
                Answer::Yes => {
                    "a proposed or set-aside line that lost its mark, `status` going to `current`, a fact that the owner did not state, or changed words of a fact, and no proposed line that went away"
                }
                Answer::No => {
                    "a proposed or set-aside line or item that went away, or `status` going to `rejected`, and nothing in the same file that needs --yes"
                }
                Answer::Withdraw => {
                    "a proposed or set-aside line or item that went away, or `status` going to `replaced`, and no other answer in the same file"
                }
            };
            let free = if change.needs_answer(forgets) {
                ""
            } else {
                ". It needs no answer, so save it without the option"
            };
            messages.push(format!(
                "{}: {} needs {needs}; the change of the file does not show that{free}",
                path.display(),
                answer.option()
            ));
        }
    }
    for (path, change) in changes {
        if change.needs_answer(forgets) && !named.contains(&path.as_path()) {
            messages.push(format!("{}: {}", path.display(), missing(change, forgets)));
        }
    }
    messages
}

/// The message for a line that loses its mark on the way to another place.
const KEPT: &str = "a proposal goes away here, and the same save states it as a fact elsewhere or with another date; save the owner's yes in its own place first with --yes, and move or change it in a later save";

/// The message for a commitment that loses its mark and changes in the same save.
const CHANGED: &str = "a proposed commitment loses its mark and changes its state or text in one save; for the owner's yes, remove only the mark and save with --yes, then change the state or the text in a later save; for a no, delete the line or put back the exact line from before the proposal, and save with --no";

/// The message for a file that loses a proposal and the words of a fact in one save.
const BOTH: &str = "a proposal and the words of a fact go away in one save, and one save takes one kind of answer for a file. When they moved, name the other file in the save too. Otherwise first take away only the proposal and save with --no or --withdraw, then change or delete the fact and save with --yes. When the item itself waits, start with the fact";

/// The message for a fact that loses or changes its words.
const REWORDED: &str = "the change takes away or changes the words of a fact, or adds words to one; name the owner's yes with --yes, or put the words back and add what is new as a line of its own. When the words moved, name the other file in the save too";

/// The message for a fact that is said to be over while nothing takes its place.
const OVER: &str = "a line moves to the section for what is no longer true, and no new line takes its place; add that line, or name the owner's yes with --yes";

/// What stands in a message before the names of the sections that lost a line.
pub(crate) const LEFT_SECTIONS: &str = ". The line left ";

/// What to do about a change that needs an answer and has none.
fn missing(change: &Change, forgets: bool) -> String {
    if change.changes_commitment() {
        return CHANGED.to_owned();
    }
    if change.kept > 0 {
        return KEPT.to_owned();
    }
    let status = change.status.as_deref();
    let answers = change.confirmed > 0 || change.dropped > 0 || status.is_some();
    if change.dropped > 0 && change.rewords() && !forgets {
        return BOTH.to_owned();
    }
    // A "forget this" frees the proposal that went away, and not the changed words.
    let freed = forgets && change.confirmed == 0 && status.is_none();
    if change.rewords() && (!answers || freed) {
        let only_over = change.changed == 0 && (change.gone == 0 || forgets);
        if only_over && !change.over.is_empty() {
            let sections: Vec<String> = change.over.iter().map(|s| format!("`{s}`")).collect();
            return format!("{OVER}{LEFT_SECTIONS}{}", sections.join(" and "));
        }
        return REWORDED.to_owned();
    }
    if !answers {
        return "the change states something as a fact that the owner did not; name the owner's yes with --yes, or mark it `proposed`, or `claimed` when a source says it, as in `- 2026-12-20 | Builds the shed. | claude | proposed`".to_owned();
    }
    let forgets = if forgets {
        "; a new line in `erased.md` frees only what goes away"
    } else {
        ""
    };
    format!(
        "the change answers a proposal; only the owner answers, so name a yes with --yes, a no with --no, or what you take back yourself with --withdraw{forgets}"
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Answer, Change, Edit, Notes, Others, Version, change, changes, disagreements};

    const P: &str = "- 2026-12-20 | Builds the shed. | claude | proposed";
    const T: &str = "- 2026-12-01 | Tea. | claude | proposed";
    const C: &str = "- 2026-12-01 | done 2026-12-20 | Order boards | claude | proposed";

    fn version(body: &str, status: &str) -> Version {
        Version::read(&format!("---\nstatus: {status}\n---\n\n{body}"))
    }

    #[test]
    fn a_change_counts_the_answers_to_its_proposals() {
        let in_a = |line: &str| format!("## A\n\n{line}\n");
        let cases: [(String, String, (usize, usize, usize)); 20] = [
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the shed. | claude"),
                (1, 0, 0),
            ),
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the barn. | claude"),
                (1, 0, 0),
            ),
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the shed. | owner"),
                (1, 0, 0),
            ),
            (in_a(P), "## A\n".to_owned(), (0, 1, 0)),
            (
                in_a(P),
                in_a("- 2026-12-20 | Builds the shed. | claude | set-aside"),
                (0, 0, 0),
            ),
            (in_a(P), format!("## A\n\n## B\n\n{P}\n"), (0, 0, 0)),
            (
                in_a(P),
                in_a("- 2026-12-21 | Pays in March. | claude | proposed"),
                (0, 1, 0),
            ),
            (
                in_a("- 2026-12-20 | Builds the shed. | claude"),
                "## A\n".to_owned(),
                (0, 0, 0),
            ),
            (
                in_a(P),
                "## A\n\n## B\n\n- 2026-12-20 | Builds the shed. | claude\n".to_owned(),
                (0, 1, 0),
            ),
            (
                in_a("- 2026-12-20 | Builds <!-- c --> the shed. | claude | proposed"),
                in_a(P),
                (0, 0, 0),
            ),
            (
                in_a("- 2026-12-20 | proposed"),
                "## A\n".to_owned(),
                (0, 0, 0),
            ),
            (
                in_a("- 2026-12-20 | x | proposed"),
                "## A\n".to_owned(),
                (0, 0, 0),
            ),
            (in_a(P), in_a("- 2026-12-20 | claude"), (0, 1, 0)),
            (
                in_a(&format!("{T}\n{P}")),
                in_a("- 2026-12-20 | Builds the barn. | claude\n- 2026-12-01 | Tea. | owner"),
                (2, 0, 0),
            ),
            (
                in_a(P),
                in_a("- 2026-12-20 | open | Builds the shed. | claude"),
                (0, 1, 1),
            ),
            (
                in_a(C),
                in_a("- 2026-12-01 | done 2026-12-20 | Order boards | claude"),
                (1, 0, 0),
            ),
            (
                in_a(C),
                in_a("- 2026-12-01 | open | Order boards | owner"),
                (0, 0, 0),
            ),
            (in_a(C), "## A\n".to_owned(), (0, 1, 0)),
            (
                in_a(C),
                in_a("- 2026-12-02 | done 2026-12-20 | Order boards | claude"),
                (0, 1, 0),
            ),
            (
                in_a(C),
                in_a("- 2026-12-01 | done 2026-12-20 | Order planks | claude"),
                (0, 1, 1),
            ),
        ];
        for (old, new, expected) in cases {
            let result = change(
                &version(&old, "current"),
                &version(&new, "current"),
                &[],
                &Others::default(),
            );
            let found = (result.confirmed, result.dropped, result.stated);
            assert_eq!(found, expected, "{old:?} -> {new:?}");
            assert_eq!(result.status, None, "{old:?}");
        }
    }

    /// The changes of a commit, from the body of each file before and after it.
    fn commit(files: &[(&str, Option<&str>, Option<&str>)]) -> Vec<Change> {
        let read = |lines: &str| version(&format!("## A\n\n{lines}\n"), "current");
        let edits: Vec<Edit> = files
            .iter()
            .map(|(path, old, new)| Edit {
                path: PathBuf::from(path),
                old: old.map(read),
                new: new.map(read),
                earlier: Vec::new(),
            })
            .collect();
        changes(&edits)
            .into_iter()
            .map(|(_, change)| change)
            .collect()
    }

    #[test]
    fn a_line_that_another_file_adds_moved_unless_it_also_stays_without_its_mark() {
        let fact = "- 2026-12-20 | Builds the shed. | claude";
        let edited = "- 2026-12-20 | Builds the shed soon. | claude";
        let done = C.trim_end_matches(" | proposed");
        let moved = Change::default();
        let confirmed = Change {
            confirmed: 1,
            ..Change::default()
        };
        let altered = Change {
            altered: 1,
            ..Change::default()
        };
        for (line, left, expected) in [
            (P, "", &moved),
            (P, fact, &confirmed),
            (P, edited, &confirmed),
            (C, "", &moved),
            (C, "- 2026-12-01 | open | Order boards | owner", &altered),
            (C, done, &confirmed),
        ] {
            let result = commit(&[("a.md", Some(line), Some(left)), ("b.md", None, Some(line))]);
            assert_eq!(&result[0], expected, "{line} -> {left}");
        }
        // The whole file can go when its line arrives elsewhere.
        let result = commit(&[("a.md", Some(P), None), ("b.md", Some(""), Some(P))]);
        assert_eq!(result, [Change::default(), Change::default()]);
    }

    #[test]
    fn a_line_whose_text_stays_elsewhere_without_its_mark_did_not_go_away() {
        let fact = "- 2026-12-20 | Builds the shed. | claude";
        let renewed = "- 2026-12-21 | Builds the shed. | owner";
        let kept = |files: &[(&str, Option<&str>, Option<&str>)]| {
            let first = commit(files).remove(0);
            (first.dropped, first.kept)
        };
        let in_b = |line: &str| format!("\n\n## B\n\n{line}");
        for (new, expected) in [
            (in_b(fact), (1, 1)),
            (in_b(renewed), (1, 1)),
            (in_b("- 2026-12-20 | Sells the shed. | claude"), (1, 0)),
        ] {
            assert_eq!(kept(&[("a.md", Some(P), Some(&new))]), expected, "{new}");
        }
        let done = in_b(C.trim_end_matches(" | proposed"));
        assert_eq!(kept(&[("a.md", Some(C), Some(&done))]), (1, 1));
        let redated = "- 2026-12-02 | done 2026-12-20 | Order boards | claude";
        assert_eq!(kept(&[("a.md", Some(C), Some(redated))]), (1, 1));
        for new in [Some(""), None] {
            let files = [("a.md", Some(P), new), ("b.md", None, Some(renewed))];
            assert_eq!(kept(&files), (1, 1), "{new:?}");
            let files = [
                ("a.md", Some(P), new),
                ("b.md", Some(renewed), Some(renewed)),
            ];
            assert_eq!(kept(&files), (1, 0), "{new:?}");
            // Another proposal of the same text states nothing.
            let waits = P.replace("12-20", "12-21");
            let files = [("a.md", Some(P), new), ("b.md", None, Some(&*waits))];
            assert_eq!(kept(&files), (1, 0), "{new:?}");
        }
    }

    #[test]
    fn a_fact_keeps_its_words_until_a_yes() {
        let tea = "- 2026-12-10 | Likes [tea](../a.md). | owner";
        let coffee = "- 2026-12-10 | Likes coffee. | owner";
        let open = "- 2026-12-10 | open | Pay Ann | owner";
        let of = |old: &str, new: &str| {
            let result = commit(&[("a.md", Some(old), Some(new))]).remove(0);
            (result.gone, result.changed)
        };
        for (old, new, expected) in [
            (tea, coffee, (1, 1)),
            (tea, "", (1, 0)),
            (tea, "- 2026-12-10 | Likes tea. | owner | proposed", (1, 0)),
            (
                tea,
                "- 2026-12-10 | Likes tea. | sources/a.md | claimed",
                (1, 0),
            ),
            (&format!("{tea}\n{coffee}"), tea, (1, 0)),
            (
                tea,
                "- 2026-12-11 | Likes [coffee](../a.md). | owner",
                (1, 1),
            ),
            (open, &open.replace("Ann", "Bo"), (1, 1)),
            // The line that is new stands in another section.
            (tea, &format!("\n\n## B\n\n{coffee}"), (1, 0)),
            // The same words: another date, state, source, link, place, or one of two copies.
            (tea, &tea.replace("12-10", "12-12"), (0, 0)),
            (tea, "- 2026-12-10 | Likes tea. | claude", (0, 0)),
            (tea, &format!("\n\n## B\n\n{tea}"), (0, 0)),
            (&format!("{tea}\n{tea}"), tea, (0, 0)),
            (open, &open.replace("open", "done 2026-12-12"), (0, 0)),
            // A line beside it, and a line with a mark or without a date.
            (tea, &format!("{coffee}\n{tea}"), (0, 0)),
            (P, T, (0, 0)),
            ("- Ann | Likes tea. | owner", "", (0, 0)),
        ] {
            assert_eq!(of(old, new), expected, "{old:?} -> {new:?}");
        }
        // A "forget this" that takes one line away and renews the date of another.
        let both = format!("{tea}\n{coffee}");
        assert_eq!(of(&both, &tea.replace("12-10", "12-12")), (1, 0));
        // The words move to another file, or stay in one of two.
        for (old, new) in [(None, Some(tea)), (Some(tea), Some(tea))] {
            let result = commit(&[("a.md", Some(tea), None), ("b.md", old, new)]);
            assert_eq!((result[0].gone, result[0].changed), (0, 0));
        }
    }

    #[test]
    fn a_claim_becomes_a_fact_only_with_a_yes() {
        let claim = "- 2026-12-10 | Prices rise. | sources/a.md | claimed";
        let fact = "- 2026-12-10 | Prices rise. | sources/a.md";
        let owner = "- 2026-12-11 | Prices rise. | owner";
        let none = Change::default();
        let stated = Change {
            stated: 1,
            ..Change::default()
        };
        for (old, new, expected) in [
            ("", claim, &none),
            (claim, "", &none),
            (
                claim,
                "- 2026-12-10 | Prices may rise. | sources/a.md | claimed",
                &none,
            ),
            (
                claim,
                "- 2026-12-10 | Prices rise. | claude | proposed",
                &none,
            ),
            (claim, fact, &stated),
            (claim, owner, &stated),
            (claim, &format!("{claim}\n{owner}"), &stated),
            (fact, &format!("{claim}\n{fact}"), &none),
            // An address reads the same with and without `<` and `>`, under each mark.
            (
                "- 2026-12-10 | Prices rise. | https://example.org/a | proposed",
                "- 2026-12-10 | Prices rise. | <https://example.org/a> | claimed",
                &none,
            ),
            // A proposal that turns out to be a claim of its source stays open to the owner's yes.
            (&format!("{fact} | proposed"), claim, &none),
        ] {
            let result = commit(&[("a.md", Some(old), Some(new))]).remove(0);
            assert_eq!(&result, expected, "{old:?} -> {new:?}");
        }
        let result = commit(&[
            ("a.md", Some(claim), Some(claim)),
            ("b.md", None, Some(owner)),
        ]);
        assert_eq!((&result[0], &result[1]), (&none, &stated));
        // The claim is as new as the fact that repeats it.
        let result = commit(&[("a.md", None, Some(claim)), ("b.md", None, Some(owner))]);
        assert_eq!((&result[0], &result[1]), (&none, &stated));
        // A proposal goes away when only a claim says the same, here or on another page.
        let dropped = Change {
            dropped: 1,
            ..Change::default()
        };
        let proposed = "- 2026-12-10 | Prices rise. | claude | proposed";
        let result = commit(&[
            ("a.md", Some(proposed), Some("")),
            ("b.md", None, Some(claim)),
        ]);
        assert_eq!((&result[0], &result[1]), (&dropped, &none));
        for new in [
            claim.to_owned(),
            claim
                .replace("rise", "may rise")
                .replace("sources/a.md", "claude"),
        ] {
            let result = commit(&[("a.md", Some(proposed), Some(&new))]).remove(0);
            assert_eq!(result, dropped, "{new}");
        }
    }

    #[test]
    fn only_a_new_fact_that_the_owner_did_not_state_needs_a_yes() {
        let mail = "- 2026-12-10 | Pay 10 euro. | <https://example.org/a>";
        let bill = "- 2026-12-10 | open | Pay Ann | <https://example.org/a>";
        let file = "- 2026-12-10 | Pay 10 euro. | sources/2026-12-01-bill.md";
        let guess = "- 2026-12-10 | Pay 10 euro. | claude";
        let count = |old: &str, new: &str| commit(&[("a.md", Some(old), Some(new))])[0].stated;
        let other = "- 2026-12-11 | Ann called. | <https://example.org/a>";
        for (old, new, expected) in [
            ("", mail, 1),
            ("", bill, 1),
            ("", file, 1),
            ("", "- 2026-12-10 | Pay. | mailto:ann@example.org", 1),
            ("", guess, 1),
            ("", "- 2026-12-10 | open | Pay Ann | claude", 1),
            (
                guess,
                &format!("{guess}\n- 2026-12-11 | Ann called. | claude"),
                1,
            ),
            (mail, &format!("{other}\n{mail}"), 1),
            (
                mail,
                &format!("{other}\n{}", mail.replace("12-10", "12-12")),
                1,
            ),
            // A line without a valid date stated nothing before, and is no fact that was edited.
            ("- **2026-12-10** | Pay 10 euro. | claude", guess, 1),
            ("- Ann | Called. | claude", guess, 1),
            // From the owner, or not stated as a fact.
            ("", &format!("{guess} | proposed"), 0),
            ("", "- 2026-12-10 | Pay 10 euro. | owner", 0),
            ("", "- 2026-12-10 | Pay 10 euro. | people/ann.md", 1),
            ("", &format!("{mail} | proposed"), 0),
            ("", "- a note | with bars | https://example.org/a", 0),
            // Other words, also with the source of the line that they take the place of.
            (guess, &guess.replace("10 euro", "12 euro"), 1),
            (mail, &mail.replace("10 euro", "10 euro in May"), 1),
            (
                mail,
                &mail.replace(['<', '>'], "").replace("10 euro", "12 euro"),
                1,
            ),
            // A line that exists: renewed, reordered, or with another source.
            (mail, &mail.replace("12-10", "12-12"), 0),
            (guess, &guess.replace("12-10", "12-12"), 0),
            ("- 2026-12-10 | Pay 10 euro. | owner", guess, 0),
            (&format!("{mail}\n{other}"), &format!("{other}\n{mail}"), 0),
            ("- 2026-12-10 | Pay 10 euro. | owner", mail, 0),
            (mail, &mail.replace(['<', '>'], ""), 0),
            // A commitment that changes its state, also with another source.
            (bill, &bill.replace("open", "done 2026-12-12"), 0),
            (
                "- 2026-12-10 | open | Pay Ann | owner",
                &bill.replace("open", "done 2026-12-12"),
                0,
            ),
            (mail, &format!("{other}\n{other}"), 2),
        ] {
            assert_eq!(count(old, new), expected, "{old:?} -> {new:?}");
        }
        // A fact that moves from one file to another, also when the first one gets a new line.
        for (left, expected) in [("", 0), (other, 1)] {
            let result = commit(&[("a.md", Some(mail), Some(left)), ("b.md", None, Some(mail))]);
            assert_eq!((result[0].stated, result[1].stated), (expected, 0));
        }
        // A copy of a proposal that still waits.
        let waits = format!("{mail} | proposed");
        let result = commit(&[
            ("a.md", Some(&waits), Some(&waits)),
            ("b.md", None, Some(mail)),
        ]);
        assert_eq!((result[0].stated, result[1].stated), (0, 1));
    }

    #[test]
    fn every_status_that_stops_waiting_is_an_answer() {
        let cases = [
            ("proposed", "current", Some("current")),
            ("set-aside", "rejected", Some("rejected")),
            ("proposed", "replaced", Some("replaced")),
            ("proposed", "", Some("current")),
            ("proposed", "set-aside", None),
            ("set-aside", "proposed", None),
            ("current", "rejected", None),
        ];
        for (before, after, expected) in cases {
            let result = change(
                &version("", before),
                &version("", after),
                &[],
                &Others::default(),
            );
            assert_eq!(result.status.as_deref(), expected, "{before} -> {after}");
        }
    }

    #[test]
    fn a_refused_or_replaced_item_that_is_current_again_needs_a_yes() {
        let item = |status: &str| Some(version("", status));
        for (before, after, expected) in [
            ("rejected", item("current"), 1),
            ("replaced", item("current"), 1),
            ("rejected", item(""), 1),
            ("replaced", item("proposed"), 0),
            ("rejected", item("replaced"), 0),
            ("current", item("current"), 0),
            ("rejected", None, 0),
        ] {
            let case = format!("{before} -> {after:?}");
            let edit = Edit {
                path: PathBuf::from("people/jane-doe.md"),
                old: item(before),
                new: after,
                earlier: Vec::new(),
            };
            let found = changes(&[edit]).remove(0).1;
            let expected = Change {
                stated: expected,
                ..Change::default()
            };
            assert_eq!(found, expected, "{case}");
        }
    }

    #[test]
    fn an_answer_must_agree_with_the_change() {
        let item = PathBuf::from("people/jane-doe.md");
        let of = |confirmed: usize, dropped: usize, status: Option<&str>| Change {
            confirmed,
            dropped,
            status: status.map(str::to_owned),
            ..Change::default()
        };
        let stated = |change: Change| Change {
            stated: 1,
            ..change
        };
        // Beside a proposal that went away or that the owner confirmed.
        let reworded = |gone: usize, changed: usize| Change {
            gone,
            changed,
            ..Change::default()
        };
        let beside = |gone: usize, changed: usize| Change {
            dropped: 1,
            ..reworded(gone, changed)
        };
        let kept = |change: Change| Change { kept: 1, ..change };
        let altered = |change: Change| Change {
            altered: 1,
            ..change
        };
        let cases = [
            (Answer::Yes, of(1, 0, None), true),
            (Answer::Yes, of(0, 0, Some("current")), true),
            (Answer::Yes, of(1, 0, Some("rejected")), false),
            (Answer::Yes, of(1, 1, None), false),
            (Answer::Yes, of(0, 0, None), false),
            (Answer::No, of(0, 1, None), true),
            (Answer::No, of(0, 0, Some("rejected")), true),
            (Answer::No, of(1, 1, None), false),
            (Answer::No, of(0, 1, Some("current")), false),
            (Answer::No, of(0, 0, None), false),
            (Answer::Withdraw, of(0, 1, None), true),
            (Answer::Withdraw, of(1, 1, None), false),
            (Answer::Withdraw, of(0, 1, Some("rejected")), false),
            (Answer::Withdraw, of(0, 0, None), false),
            (Answer::Withdraw, of(0, 0, Some("replaced")), true),
            (Answer::Withdraw, of(0, 0, Some("current")), false),
            (Answer::Yes, of(0, 0, Some("replaced")), false),
            (Answer::No, of(0, 0, Some("replaced")), false),
            (Answer::Yes, stated(of(0, 0, None)), true),
            (Answer::Yes, stated(of(1, 0, None)), true),
            (Answer::No, stated(of(0, 1, None)), false),
            (Answer::Withdraw, stated(of(0, 1, None)), false),
            (Answer::Yes, reworded(1, 0), true),
            (Answer::Yes, reworded(0, 1), true),
            (Answer::No, reworded(1, 0), false),
            (Answer::Withdraw, reworded(0, 1), false),
            (Answer::No, beside(1, 0), false),
            (Answer::No, beside(0, 1), false),
            (Answer::Withdraw, beside(1, 0), false),
            (Answer::Withdraw, beside(0, 1), false),
            (Answer::Yes, beside(1, 0), false),
            (Answer::Yes, kept(of(0, 1, None)), false),
            (Answer::No, kept(of(0, 1, None)), false),
            (Answer::Withdraw, kept(of(0, 1, None)), false),
            (Answer::Yes, altered(of(1, 0, None)), false),
            (Answer::No, altered(of(0, 1, None)), false),
            (Answer::Withdraw, altered(of(0, 1, None)), false),
        ];
        for (answer, found, agrees) in cases {
            let notes = Notes {
                answers: vec![(answer, item.clone())],
                ..Notes::default()
            };
            let messages = disagreements(&notes, &[(item.clone(), found)], false);
            assert_eq!(messages.is_empty(), agrees, "{answer:?}: {messages:?}");
        }
        // A "forget this" frees what goes away, so a no covers the proposal beside it.
        for (found, agrees) in [(beside(1, 0), true), (beside(0, 1), false)] {
            let notes = Notes {
                answers: vec![(Answer::No, item.clone())],
                ..Notes::default()
            };
            let messages = disagreements(&notes, &[(item.clone(), found)], true);
            assert_eq!(messages.is_empty(), agrees, "{messages:?}");
        }
        // The message for changed words in a "forget this" names the one answer that works.
        let messages = disagreements(&Notes::default(), &[(item, beside(0, 1))], true);
        assert!(
            messages[0].contains("changes the words of a fact"),
            "{messages:?}"
        );
    }

    #[test]
    fn a_forgetting_frees_only_what_goes_away() {
        let none = Change::default;
        let status = |status: &str| Some(status.to_owned());
        // The change, and whether it needs an answer in an ordinary commit and in a "forget this".
        for (found, ordinary, forgetting) in [
            (none(), false, false),
            (
                Change {
                    dropped: 1,
                    ..none()
                },
                true,
                false,
            ),
            (
                Change {
                    dropped: 1,
                    kept: 1,
                    ..none()
                },
                true,
                true,
            ),
            (
                Change {
                    confirmed: 1,
                    ..none()
                },
                true,
                true,
            ),
            (Change { gone: 1, ..none() }, true, false),
            (
                Change {
                    changed: 1,
                    ..none()
                },
                true,
                true,
            ),
            (
                Change {
                    stated: 1,
                    ..none()
                },
                true,
                true,
            ),
            (
                Change {
                    status: status("current"),
                    ..none()
                },
                true,
                true,
            ),
        ] {
            let changes = [(PathBuf::from("people/jane-doe.md"), found)];
            for (forgets, expected) in [(false, ordinary), (true, forgetting)] {
                let messages = disagreements(&Notes::default(), &changes, forgets);
                assert_eq!(
                    messages.len(),
                    usize::from(expected),
                    "{changes:?} {forgets}"
                );
            }
        }
    }
}
