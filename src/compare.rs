//! Compares the quotes and the numbers of a text with the sources that it names (D-41).
//!
//! It finds a word or a number that a model copied wrong. It cannot find a wrong meaning, so what
//! it prints is a hint and refuses nothing.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;

use crate::body::{self, LinkForm};
use crate::check;
use crate::front_matter::{self, FrontMatter};
use crate::kind::is_date;
use crate::rules::{self, RawFile};
use crate::store;
use crate::web_page;

/// How long a save waits for the comparison, and for the text of one PDF: a file from outside can
/// be made so that reading it takes hours.
const TIME: Duration = Duration::from_secs(20);
const PDF_TIME: Duration = Duration::from_secs(5);
/// The largest text that is compared, in bytes: about ten long books.
const TEXT_BYTES: u64 = 5 * 1024 * 1024;

/// The fewest words of a quote that counts: a shorter one is often a name or a term.
const QUOTE_WORDS: usize = 4;

/// The first three letters of each month in English and Danish.
const MONTHS: [[&str; 2]; 12] = [
    ["jan", "jan"],
    ["feb", "feb"],
    ["mar", "mar"],
    ["apr", "apr"],
    ["may", "maj"],
    ["jun", "jun"],
    ["jul", "jul"],
    ["aug", "aug"],
    ["sep", "sep"],
    ["oct", "okt"],
    ["nov", "nov"],
    ["dec", "dec"],
];

/// The number words that a source can hold where the text has digits.
const NUMBER_WORDS: [(&str, &str); 24] = [
    ("one", "1"),
    ("two", "2"),
    ("three", "3"),
    ("four", "4"),
    ("five", "5"),
    ("six", "6"),
    ("seven", "7"),
    ("eight", "8"),
    ("nine", "9"),
    ("ten", "10"),
    ("eleven", "11"),
    ("twelve", "12"),
    ("tre", "3"),
    ("fire", "4"),
    ("fem", "5"),
    ("seks", "6"),
    ("syv", "7"),
    ("otte", "8"),
    ("ni", "9"),
    ("ti", "10"),
    ("elleve", "11"),
    ("tolv", "12"),
    ("half", "0.5"),
    ("dozen", "12"),
];

/// The units that a number is compared with, each with the name that all its forms share.
const UNITS: [(&str, &str); 33] = [
    ("%", "%"),
    ("percent", "%"),
    ("pct", "%"),
    ("procent", "%"),
    ("$", "$"),
    ("usd", "$"),
    ("dollar", "$"),
    ("dollars", "$"),
    ("€", "€"),
    ("eur", "€"),
    ("euro", "€"),
    ("euros", "€"),
    ("£", "£"),
    ("gbp", "£"),
    ("pounds", "£"),
    ("kr", "kr"),
    ("dkk", "kr"),
    ("kroner", "kr"),
    ("million", "million"),
    ("millions", "million"),
    ("millioner", "million"),
    ("mio", "million"),
    ("billion", "billion"),
    ("billions", "billion"),
    ("milliard", "billion"),
    ("milliarder", "billion"),
    ("mia", "billion"),
    ("km", "km"),
    ("kilometers", "km"),
    ("kilometres", "km"),
    ("kg", "kg"),
    ("kilograms", "kg"),
    ("kilo", "kg"),
];

#[expect(
    clippy::expect_used,
    reason = "the patterns are literals, and the tests run them"
)]
fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

static LINK: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\]\([^()\s]*(?:\([^()\s]*\)[^()\s]*)*\)|\]\[[^\[\]]*\]"));
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| pattern(r"https?://\S+|\bsources/[^\s|]+"));
static QUOTE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#""([^"]+)"|“([^“”]+)”|„([^„“”]+)[“”]|«([^«»]+)»|»([^«»]+)«|(?:^|[^\p{L}\p{N}”])”([^“”]+)”"#,
    )
});
static GAP: LazyLock<Regex> = LazyLock::new(|| pattern(r"\[[^\[\]]*\]|…|\.\.\."));
static DATE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b\d{4}-\d{2}-\d{2}\b"));
static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\d+(?:[.,'’\u{A0}\u{202F}]\d+)*"));
static FIRST: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*1[.)]\s"));
static ITEM_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^[ -]*(?:-?(?:\d{1,3}|[A-Za-z]|[ivxlcdm]+|[IVXLCDM]+)\. )+"));
static MARKER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*(?:[-*+]|\d+[.)])\s+"));

/// A paragraph or a list item, with the files that it names.
#[derive(Debug)]
struct Unit {
    line: usize,
    text: String,
    sources: BTreeSet<PathBuf>,
    /// The other files that it links to. A number can come from one of them.
    others: BTreeSet<PathBuf>,
}

/// One line for each paragraph or list item of the files that says something else than its
/// sources, or that kuma cannot compare. `tree` holds what the commit stores, and `before` gives the
/// last version of a file, whose unchanged parts are left out.
///
/// `quiet` leaves the text out, because a file can hold a secret that stops no save.
pub(crate) fn compare(
    tree: &Path,
    files: &[PathBuf],
    before: impl Fn(&Path) -> Option<String>,
    quiet: bool,
) -> Vec<String> {
    let lines = lines(tree, files, before, quiet, TIME);
    lines.into_iter().map(|line| line.text).collect()
}

/// One line of [`lines`].
#[derive(Debug)]
pub(crate) struct Line {
    pub(crate) text: String,
    /// Whether it says only that kuma cannot read the source.
    pub(crate) unread: bool,
}

/// What [`compare`] prints, with `time` as the limit of the whole comparison.
pub(crate) fn lines(
    tree: &Path,
    files: &[PathBuf],
    before: impl Fn(&Path) -> Option<String>,
    quiet: bool,
    time: Duration,
) -> Vec<Line> {
    let mut changed = Vec::new();
    for file in files.iter().filter(|file| {
        store::is_markdown(file) && !store::is_kind_file(file) && !store::is_hidden(file)
    }) {
        let Ok(text) = fs::read_to_string(tree.join(file)) else {
            continue;
        };
        let known: BTreeSet<String> = before(file)
            .map(|old| units(file, &old))
            .into_iter()
            .flatten()
            .map(|unit| without_marker(&unit.text))
            .collect();
        changed.extend(
            units(file, &text)
                .into_iter()
                .filter(|unit| !known.contains(&without_marker(&unit.text)))
                .map(|unit| (file.clone(), unit)),
        );
    }
    let mut lines = Vec::new();
    if changed.is_empty() {
        return lines;
    }
    let deadline = Instant::now() + time;
    let mut sources = Sources {
        tree: tree.to_path_buf(),
        read: BTreeMap::new(),
        deadline,
    };
    let (send, receive) = mpsc::channel();
    // The thread ends with the command when the time is over.
    thread::spawn(move || {
        for (file, unit) in changed {
            let message = sources.compare(&unit, quiet);
            let line = message.map(|line| Line {
                text: format!("{}:{}: {}", file.display(), unit.line, line.text),
                ..line
            });
            if line.is_some_and(|line| send.send(Some(line)).is_err()) {
                return;
            }
        }
        let _ = send.send(None);
    });
    // The second more lets the thread stop a command that it runs.
    let end = deadline + Duration::from_secs(1);
    loop {
        match receive.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(Some(line)) => lines.push(line),
            Ok(None) => return lines,
            Err(_) => {
                lines.push(Line {
                    text: "the comparison with the sources stopped, because it takes too long; compare the other quotes and numbers yourself"
                        .to_owned(),
                    unread: false,
                });
                return lines;
            }
        }
    }
}

/// The paragraphs and list items that name a source. Every one in the notes of a source is about
/// that source; the raw text of an older source is about none.
fn units(path: &Path, text: &str) -> Vec<Unit> {
    let Ok(fields) = front_matter::parse(text) else {
        return Vec::new();
    };
    let in_sources = path.starts_with("sources");
    let notes = in_sources && rules::holds_notes(&fields);
    if in_sources && !notes {
        return Vec::new();
    }
    let start = text
        .split_inclusive('\n')
        .take(fields.body_line - 1)
        .map(str::len)
        .sum();
    let folder = path.parent().unwrap_or_else(|| Path::new(""));
    let links: Vec<(usize, PathBuf)> = body::read(text, start)
        .links
        .iter()
        .filter(|link| link.form != LinkForm::DoubleBracket)
        .filter_map(|link| Some((link.line, rules::resolve_link(folder, &link.target)?)))
        .collect();
    let mut units: Vec<Unit> = Vec::new();
    let mut open = false;
    let mut numbered = None;
    for (index, line) in text.lines().enumerate().skip(fields.body_line - 1) {
        if line.trim().is_empty() || line.starts_with('#') {
            open = false;
            numbered = None;
            continue;
        }
        // Only the number 1 starts a list in a paragraph, and a later one goes on with a list that
        // stands as far to the left. Another one is a sentence that wraps.
        let number = line.trim_start().starts_with(|c: char| c.is_ascii_digit());
        let indent = line.len() - line.trim_start().len();
        let item = MARKER.is_match(line)
            && (!open
                || !number
                || FIRST.is_match(line)
                || numbered.is_some_and(|list| indent <= list));
        if item && number {
            numbered = Some(indent);
        }
        if !open || item {
            units.push(Unit {
                line: index + 1,
                text: String::new(),
                sources: notes.then(|| path.to_path_buf()).into_iter().collect(),
                others: BTreeSet::new(),
            });
            open = true;
        }
        if let Some(unit) = units.last_mut() {
            if !unit.text.is_empty() {
                unit.text.push(' ');
            }
            unit.text.push_str(line.trim());
            for (_, target) in links.iter().filter(|(at, _)| *at == index + 1) {
                if target.starts_with("sources") {
                    unit.sources.insert(target.clone());
                } else if target != path {
                    unit.others.insert(target.clone());
                }
            }
        }
    }
    for unit in &mut units {
        let parts: Vec<&str> = unit.text.split('|').map(str::trim).collect();
        unit.sources.extend(
            parts
                .iter()
                .rev()
                .take(2)
                .filter(|part| part.starts_with("sources/"))
                .map(PathBuf::from),
        );
    }
    units.retain(|unit| !unit.sources.is_empty());
    units
}

/// The text of a unit without the mark of its list item, whose number changes with the items above.
fn without_marker(unit: &str) -> String {
    MARKER.replace(unit, "").into_owned()
}

/// The text of a unit without its marker, its links, the paths of sources, and the dates and the
/// source of a dated line.
fn said(unit: &str) -> String {
    let text = MARKER.replace(unit, "");
    let mut parts: Vec<&str> = text.split('|').collect();
    if parts.len() >= 3 && is_date(parts[0].trim()) {
        parts.remove(0);
        while parts.len() > 1
            && parts
                .pop()
                .is_some_and(|last| matches!(last.trim(), "proposed" | "set-aside" | "claimed"))
        {
        }
    }
    // The state of a commitment.
    if parts.first().is_some_and(|part| {
        let mut words = part.split_whitespace();
        matches!(words.next(), Some("done" | "dropped"))
            && words.next().is_some_and(is_date)
            && words.next().is_none()
    }) {
        parts.remove(0);
    }
    let text = LINK.replace_all(&parts.join("|"), "]").into_owned();
    ADDRESS.replace_all(&text, " ").into_owned()
}

/// The sources of the store, each read once.
struct Sources {
    tree: PathBuf,
    deadline: Instant,
    read: BTreeMap<PathBuf, Option<Said>>,
}

impl Sources {
    fn compare(&mut self, unit: &Unit, quiet: bool) -> Option<Line> {
        let text = said(&unit.text);
        let claims = claims(&text);
        if claims.is_empty() {
            return None;
        }
        let (tree, deadline) = (self.tree.as_path(), self.deadline);
        for path in &unit.sources {
            self.read
                .entry(path.clone())
                .or_insert_with(|| source_text(tree, path, deadline).map(|text| Said::new(&text)));
        }
        let mut found = Vec::new();
        let mut unread = Vec::new();
        for path in &unit.sources {
            match self.read.get(path) {
                Some(Some(said)) => found.push(said),
                _ => unread.push(path.display().to_string()),
            }
        }
        let mut missing: Vec<&Claim> = claims
            .iter()
            .filter(|claim| !found.iter().any(|said| said.holds(claim)))
            .collect();
        if !missing.is_empty() {
            for path in &unit.others {
                let text = inside(tree, path).and_then(|full| fs::read_to_string(full).ok());
                if let Some(said) = text.map(|text| Said::new(&text)) {
                    missing.retain(|claim| !said.holds(claim));
                }
            }
        }
        if missing.is_empty() {
            return None;
        }
        if !unread.is_empty() {
            let unread = if quiet {
                "a source".to_owned()
            } else {
                unread.join(" and ")
            };
            return Some(Line {
                text: format!(
                    "not compared with {unread}, because kuma cannot read it; compare the quotes and numbers yourself"
                ),
                unread: true,
            });
        }
        let what = if quiet {
            "a quote or a number".to_owned()
        } else {
            let missing: Vec<String> = missing.into_iter().map(Claim::shown).collect();
            missing.join(", ")
        };
        Some(Line {
            text: format!("the source does not hold {what}; look whether it was copied wrong"),
            unread: false,
        })
    }
}

/// The text of a source, named by its item or by its raw file; `None` when kuma cannot read it.
fn source_text(tree: &Path, path: &Path, deadline: Instant) -> Option<String> {
    if !store::is_markdown(path) {
        return raw_text(tree, path, deadline);
    }
    let text = fs::read_to_string(inside(tree, path)?).ok()?;
    let fields = front_matter::parse(&text).ok()?;
    let body = match fields.text("file") {
        Some(file) if store::is_raw_place(Path::new(file)) => {
            raw_text(tree, Path::new(file), deadline)?
        }
        Some(_) => return None,
        // Notes are no source of themselves.
        None if rules::holds_notes(&fields) => return None,
        None => text
            .lines()
            .skip(fields.body_line - 1)
            .collect::<Vec<_>>()
            .join("\n"),
    };
    Some(format!("{}\n{body}", about(&fields)))
}

/// The facts about the source that stand in its fields and often not in its text.
fn about(fields: &FrontMatter) -> String {
    ["author", "published"]
        .iter()
        .filter_map(|key| fields.text(key))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The full path of a file of the store, and `None` for a path that leaves the store by `..` or a
/// symlink.
fn inside(tree: &Path, path: &Path) -> Option<PathBuf> {
    let mut real = tree.canonicalize().ok()?;
    let mut full = tree.to_path_buf();
    for part in path.components() {
        let Component::Normal(name) = part else {
            return None;
        };
        real.push(name);
        full.push(name);
    }
    (full.canonicalize().ok()? == real && real.is_file()).then_some(full)
}

fn raw_text(tree: &Path, path: &Path, deadline: Instant) -> Option<String> {
    let full = inside(tree, path)?;
    let extension = path.extension()?.to_str()?;
    if extension == "pdf" {
        return pdf_text(&full, deadline);
    }
    if fs::metadata(&full).ok()?.len() > TEXT_BYTES {
        return None;
    }
    let content = fs::read(&full).ok()?;
    if !RawFile::holds_text(extension, &content) || !RawFile::is_readable(extension, &content) {
        return None;
    }
    let text = check::decode_text(&content);
    if extension == "html" {
        let left = deadline.saturating_duration_since(Instant::now());
        return web_page::read_within(text, left).map(|page| page.text);
    }
    Some(text)
}

/// What the command `pdftotext` reads in the file, if it is installed and ends in time.
fn pdf_text(file: &Path, deadline: Instant) -> Option<String> {
    let mut child = Command::new("pdftotext")
        .args(["-q", "-enc", "UTF-8"])
        .arg(file)
        .arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let output = child.stdout.take()?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = output.take(TEXT_BYTES + 1).read_to_end(&mut bytes);
        let _ = send.send(read.is_ok().then_some(bytes));
    });
    let left = deadline.saturating_duration_since(Instant::now());
    let bytes = receive
        .recv_timeout(left.min(PDF_TIME))
        .ok()
        .flatten()
        .filter(|bytes| bytes.len() as u64 <= TEXT_BYTES);
    if bytes.is_none() {
        let _ = child.kill();
    }
    let success = child.wait().ok()?.success();
    let text = String::from_utf8_lossy(&bytes?).into_owned();
    (success && text.contains(char::is_alphanumeric)).then_some(text)
}

/// Something in a text that a source must hold.
#[derive(Debug)]
enum Claim {
    /// The parts of a quote between its gaps, each as [`squeezed`] gives it, and the quote as written.
    Quote(Vec<String>, String),
    /// A date, as year, month and day.
    Date([u32; 3], String),
    /// A number.
    Number(Number),
}

impl Claim {
    fn shown(&self) -> String {
        match self {
            Claim::Quote(_, text) => {
                let short: String = text.chars().take(80).collect();
                let more = if short.len() < text.len() { "…" } else { "" };
                format!("\"{short}{more}\"")
            }
            Claim::Date(_, text) => text.clone(),
            Claim::Number(number) => number.shown.clone(),
        }
    }
}

/// The quotes, dates and numbers of a text. What a quote holds counts once, as the quote.
fn claims(text: &str) -> Vec<Claim> {
    let mut claims = Vec::new();
    let mut rest = text.to_owned();
    for found in QUOTE.captures_iter(text) {
        let (whole, Some(inner)) = (found.get_match(), found.iter().skip(1).flatten().next())
        else {
            continue;
        };
        if words(inner.as_str()).len() < QUOTE_WORDS {
            continue;
        }
        let parts: Vec<String> = GAP
            .split(inner.as_str())
            .map(|part| squeezed(part).text)
            .filter(|part| !part.is_empty())
            .collect();
        claims.push(Claim::Quote(parts, inner.as_str().to_owned()));
        rest.replace_range(whole.range(), &" ".repeat(whole.len()));
    }
    let numbers = DATE.replace_all(&rest, |found: &regex::Captures<'_>| {
        let date = &found[0];
        let parts: Vec<u32> = date
            .split('-')
            .filter_map(|part| part.parse().ok())
            .collect();
        if let ([year, month, day], true) = (parts.as_slice(), is_date(date)) {
            claims.push(Claim::Date([*year, *month, *day], date.to_owned()));
            return " ".to_owned();
        }
        // No day of the calendar, so its numbers count.
        date.to_owned()
    });
    claims.extend(
        numbers_of(&numbers)
            .into_iter()
            .filter(|number| !number.in_word)
            .map(Claim::Number),
    );
    claims
}

/// A number and the units beside it.
#[derive(Debug)]
struct Number {
    /// The values that the digits can mean: `1.000` is a thousand in Danish and one in English.
    values: BTreeSet<String>,
    units: BTreeSet<&'static str>,
    /// Whether a letter stands right before it, as in `H2O`.
    in_word: bool,
    /// Whether it starts or ends a cell of a table, whose unit often stands in another cell.
    in_cell: bool,
    shown: String,
}

fn numbers_of(text: &str) -> Vec<Number> {
    let unit = |word: &str| {
        let word = word.to_lowercase();
        UNITS
            .iter()
            .find(|(form, _)| *form == word)
            .map(|(_, name)| *name)
    };
    NUMBER
        .find_iter(text)
        .map(|found| {
            let (before, after) = (&text[..found.start()], &text[found.end()..]);
            let mut units = BTreeSet::new();
            let mut shown = found.as_str().to_owned();
            // "5 million dollars" has two units, and a sentence that goes on has none.
            let mut next = after;
            for _ in 0..2 {
                let trimmed = next.trim_start_matches([' ', '-', '\u{A0}', '\u{202F}']);
                let end = trimmed
                    .char_indices()
                    .find(|(index, c)| {
                        if trimmed.starts_with(['%', '$', '€', '£']) {
                            *index > 0
                        } else {
                            !c.is_alphabetic()
                        }
                    })
                    .map_or(trimmed.len(), |(index, _)| index);
                let Some(name) = unit(&trimmed[..end]) else {
                    break;
                };
                units.insert(name);
                shown = format!("{shown} {}", &trimmed[..end]);
                next = &trimmed[end..];
            }
            let word = before
                .trim_end_matches([' ', '\u{A0}', '\u{202F}'])
                .rsplit(|c: char| !c.is_alphabetic() && !matches!(c, '$' | '€' | '£'))
                .next()
                .unwrap_or_default();
            // The unit before a number is a currency; "12 kg 40" gives none to 40.
            if let Some(name) = unit(word).filter(|name| ["$", "€", "£", "kr"].contains(name)) {
                units.insert(name);
                shown = format!("{word} {shown}");
            }
            Number {
                values: values(found.as_str()),
                units,
                in_word: before.ends_with(char::is_alphabetic),
                in_cell: before.trim_end().ends_with('|') || after.trim_start().starts_with('|'),
                shown,
            }
        })
        .collect()
}

/// The values that the digits can mean, without the separators of thousands and with a point before
/// the fraction. A form that is no number, such as a version, is its own value.
fn values(digits: &str) -> BTreeSet<String> {
    let groups: Vec<&str> = digits.split(|c: char| !c.is_ascii_digit()).collect();
    let marks: Vec<char> = digits.chars().filter(|c| !c.is_ascii_digit()).collect();
    let plain = |whole: &str, fraction: &str| {
        let whole = whole.trim_start_matches('0');
        let whole = if whole.is_empty() { "0" } else { whole };
        match fraction.trim_end_matches('0') {
            "" => whole.to_owned(),
            fraction => format!("{whole}.{fraction}"),
        }
    };
    let thousands = |groups: &[&str]| {
        groups.len() > 1 && groups[0].len() <= 3 && groups[1..].iter().all(|group| group.len() == 3)
    };
    let mut values = BTreeSet::new();
    let Some((&last, whole)) = groups.split_last() else {
        return values;
    };
    if marks.is_empty() {
        values.insert(plain(last, ""));
        return values;
    }
    let same = |marks: &[char]| marks.iter().all(|mark| *mark == marks[0]);
    if thousands(&groups) && same(&marks) {
        values.insert(plain(&groups.concat(), ""));
    }
    let (point, others) = (marks[marks.len() - 1], &marks[..marks.len() - 1]);
    if matches!(point, '.' | ',')
        && (others.is_empty() || (thousands(whole) && same(others) && others[0] != point))
    {
        values.insert(plain(&whole.concat(), last));
    }
    if values.is_empty() {
        values.insert(digits.to_owned());
    }
    values
}

/// The words of a text in lowercase, where a word is letters and digits.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// A text as its letters and digits alone, so that a line break, a hyphen at the end of a line,
/// markup and the form of a quote mark make no difference.
struct Squeezed {
    text: String,
    /// Where each word starts and ends in `text`.
    starts: BTreeSet<usize>,
    ends: BTreeSet<usize>,
}

fn squeezed(text: &str) -> Squeezed {
    let mut squeezed = Squeezed {
        text: String::new(),
        starts: BTreeSet::new(),
        ends: BTreeSet::new(),
    };
    for word in words(text) {
        squeezed.starts.insert(squeezed.text.len());
        for c in word.chars() {
            // A PDF can write two letters as one character.
            match c {
                'ﬀ' => squeezed.text.push_str("ff"),
                'ﬁ' => squeezed.text.push_str("fi"),
                'ﬂ' => squeezed.text.push_str("fl"),
                'ﬃ' => squeezed.text.push_str("ffi"),
                'ﬄ' => squeezed.text.push_str("ffl"),
                c => squeezed.text.push(c),
            }
        }
        squeezed.ends.insert(squeezed.text.len());
    }
    squeezed
}

/// What a source says, in the forms that a claim is compared with.
struct Said {
    squeezed: Squeezed,
    /// The same without the numbers of list items, because a quote can leave them out.
    unnumbered: Option<Squeezed>,
    words: Vec<String>,
    /// The units of each time that a value stands in the text.
    numbers: BTreeMap<String, Vec<BTreeSet<&'static str>>>,
}

impl Said {
    fn new(text: &str) -> Said {
        // The copy of a web page has marks around struck text, and the text that replaces it can
        // follow directly.
        let text = &text.replace("~~", " ");
        let mut numbers: BTreeMap<String, Vec<BTreeSet<&'static str>>> = BTreeMap::new();
        let mut add = |mut number: Number| {
            if number.in_cell && number.units.is_empty() {
                number.units.extend(UNITS.iter().map(|(_, name)| name));
            }
            for value in number.values {
                numbers.entry(value).or_default().push(number.units.clone());
            }
        };
        numbers_of(text).into_iter().for_each(&mut add);
        let mut digits = String::new();
        for word in text.split_whitespace() {
            let plain = word
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            match NUMBER_WORDS.iter().find(|(name, _)| *name == plain) {
                Some((_, value)) => digits.push_str(value),
                None => digits.push_str(word),
            }
            digits.push(' ');
        }
        numbers_of(&digits).into_iter().for_each(&mut add);
        // A text can name the day of "12.6.2026" in words, such as "June 12, 2026".
        for date in NUMBER.find_iter(text).map(|found| found.as_str()) {
            let parts: Vec<&str> = date.split('.').collect();
            if let [day, month, year] = parts[..]
                && day.len() <= 2
                && month.len() <= 2
                && matches!(year.len(), 2 | 4)
            {
                numbers_of(&parts.join(" ")).into_iter().for_each(&mut add);
            }
        }
        Said {
            squeezed: squeezed(text),
            unnumbered: match ITEM_NUMBER.replace_all(text, "") {
                Cow::Borrowed(_) => None,
                Cow::Owned(text) => Some(squeezed(&text)),
            },
            words: words(text),
            numbers,
        }
    }

    fn holds(&self, claim: &Claim) -> bool {
        match claim {
            Claim::Quote(parts, _) => parts.iter().all(|part| self.holds_words(part)),
            Claim::Date(date, _) => self.holds_date(*date),
            Claim::Number(number) => number.values.iter().any(|value| {
                self.numbers
                    .get(value)
                    .is_some_and(|found| found.iter().any(|units| number.units.is_subset(units)))
            }),
        }
    }

    /// Whether the letters stand in the text from the start of a word to the end of one.
    fn holds_words(&self, part: &str) -> bool {
        let forms = [Some(&self.squeezed), self.unnumbered.as_ref()];
        forms
            .into_iter()
            .flatten()
            .any(|Squeezed { text, starts, ends }| {
                text.match_indices(part)
                    .any(|(at, _)| starts.contains(&at) && ends.contains(&(at + part.len())))
            })
    }

    /// Whether the date stands in the text in any common form, such as "23. december 2026".
    fn holds_date(&self, [year, month, day]: [u32; 3]) -> bool {
        let number = |word: &String| -> Option<u32> {
            word.trim_end_matches(char::is_alphabetic).parse().ok()
        };
        let named = |word: &String| {
            MONTHS[month as usize - 1]
                .iter()
                .any(|name| word.starts_with(name))
        };
        let has_day = |words: &[String]| words.iter().any(|word| number(word) == Some(day));
        let by_name = self.words.iter().enumerate().any(|(at, word)| {
            named(word)
                && (has_day(&self.words[at.saturating_sub(2)..at])
                    || has_day(&self.words[at + 1..self.words.len().min(at + 3)]))
        });
        by_name
            || self.words.windows(3).any(|found| {
                let mut found: Vec<Option<u32>> = found.iter().map(number).collect();
                found.sort_unstable();
                [year, year % 100].iter().any(|year| {
                    let mut wanted = [Some(*year), Some(month), Some(day)];
                    wanted.sort_unstable();
                    found == wanted
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{Said, claims, compare, inside, said, values};

    #[test]
    fn names_only_a_file_of_the_store() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().join("store");
        fs::create_dir_all(tree.join("sources")).unwrap();
        fs::write(tree.join("sources/a.txt"), "a").unwrap();
        fs::write(home.path().join("b.txt"), "b").unwrap();
        let named = |path: &str| inside(&tree, Path::new(path));
        assert_eq!(named("sources/a.txt"), Some(tree.join("sources/a.txt")));
        for path in ["sources/../../b.txt", "sources", "sources/none.txt"] {
            assert_eq!(named(path), None, "{path}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.path(), tree.join("sources/up")).unwrap();
            assert_eq!(named("sources/up/b.txt"), None);
        }
    }

    /// What a line claims that the source does not hold.
    fn missing(source: &str, line: &str) -> Vec<String> {
        let source = Said::new(source);
        claims(&said(line))
            .iter()
            .filter(|claim| !source.holds(claim))
            .map(super::Claim::shown)
            .collect()
    }

    #[test]
    fn finds_a_changed_quote_number_or_date_and_passes_a_right_one() {
        let source = "Prices rose 40 percent, to 1.200 kr, on 3. marts 2026. \
                      The “old\nwood” is very dura-\nble and *cheap*, he said. \
                      In 2025, three mills sold 1,250.50 tons for $5 million. \
                      Water | 13,7. 17 | Bran. News of 12.6.2024.";
        for (line, wrong) in [
            ("- Prices rose 40%", vec![]),
            ("- Prices rose 48%", vec!["48 %"]),
            // The number stands in the source with another unit.
            ("- Prices rose 1,200 %", vec!["1,200 %"]),
            ("- It costs 1200 kroner", vec![]),
            ("- It costs kr 1.200", vec![]),
            ("- 3 mills sold 1.250,5 tons", vec![]),
            ("- 4 mills sold 1250.6 tons", vec!["4", "1250.6"]),
            ("- Sold for 5 million dollars", vec![]),
            ("- Sold for $6 million", vec!["$ 6 million"]),
            ("- Sold for 5 million kr", vec!["5 million kr"]),
            // The table gives the number without its unit.
            ("- It holds 13.7% water", vec![]),
            ("- It holds 17% bran", vec![]),
            ("- News of June 12, 2024", vec![]),
            ("- News of June 13, 2024", vec!["13"]),
            ("- From 2026-03-03 on", vec![]),
            ("- From 2026-03-04 on", vec!["2026-03-04"]),
            ("- \"the old wood is very durable\"", vec![]),
            ("- “very durable and cheap”", vec![]),
            ("- A 3” pipe costs 77 kr, and an 5” pipe too", vec!["77 kr"]),
            (
                "- _”very durable and dear”_",
                vec!["\"very durable and dear\""],
            ),
            ("- \"The old wood … and cheap, he said\"", vec![]),
            (
                "- \"the old wood is not durable\"",
                vec!["\"the old wood is not durable\""],
            ),
            // A part of a word is no quote of it.
            (
                "- \"ices rose 40 percent, to\"",
                vec!["\"ices rose 40 percent, to\""],
            ),
            ("- \"the old wood is ve\"", vec!["\"the old wood is ve\""]),
            ("- He calls it \"new dear wood\"", vec![]),
            ("- \"new wood is dear\"", vec!["\"new wood is dear\""]),
            (
                "- See [the 99 rules](https://example.com/77) and H2O",
                vec!["99"],
            ),
            (
                "- 2026-12-24 | Rose 40% | sources/2026-12-23-a.md | proposed",
                vec![],
            ),
            (
                "- 2026-12-24 | Rose 41% | sources/2026-12-23-a.md",
                vec!["41 %"],
            ),
            (
                "- 2026-12-01 | done 2026-12-09 | Sold 3 mills | owner",
                vec![],
            ),
            ("- Signed on 2026-02-30", vec!["02", "30"]),
            ("| Mills | sources/2026-12-24-a.txt | 3 |", vec![]),
            ("- See [the mills][1] and <https://example.com/77>", vec![]),
            ("7. A list of the mills", vec![]),
        ] {
            assert_eq!(missing(source, line), wrong, "{line}");
        }
    }

    #[test]
    fn reads_past_the_marks_in_the_copy_of_a_web_page() {
        let source = "Price ~~100~~ kr, 80 kr, was kr ~~120~~.\nOak | ~~40~~ | 30\n\
                      ~~30 days~~14 days notice until ~~3 March~~10 April 2026, ~~7~~5~~8~~\n\
                      ~~200.~~90 kr\n\
                      - 1. No dogs in here\n2. a. No cats in here\nDo you agree?\nNo. We accept.\n";
        for (line, wrong) in [
            ("- It was 100 kr", vec![]),
            ("- It is 80 kr", vec![]),
            ("- It was kr 120", vec![]),
            ("- Oak was 40 kr", vec![]),
            ("- It is 90 kr", vec![]),
            ("- It was 20090 kr", vec!["20090 kr"]),
            ("- \"14 days notice\" until 2026-04-10, and 5", vec![]),
            ("- It was 758", vec!["758"]),
            (
                "- \"Do you agree? We accept\"",
                vec!["\"Do you agree? We accept\""],
            ),
            ("- \"No dogs in here. No cats in here\"", vec![]),
            ("- \"1. No dogs in here\"", vec![]),
            ("- \"90 kr. No dogs in here\"", vec![]),
            (
                "- \"No cats in here. No dogs in here\"",
                vec!["\"No cats in here. No dogs in here\""],
            ),
        ] {
            assert_eq!(missing(source, line), wrong, "{line}");
        }
    }

    #[test]
    fn compares_each_paragraph_with_the_sources_that_it_names() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path();
        let write = |path: &str, text: &str| {
            fs::create_dir_all(tree.join(path).parent().unwrap()).unwrap();
            fs::write(tree.join(path), text).unwrap();
        };
        write("sources/a.txt", "It costs 40 kr.");
        write("sources/b.txt", "It costs 50 kr.");
        write(
            "sources/c.html",
            "<p>It lasts <b class=x>for many</b> years</p>",
        );
        write("sources/video.md", "---\nbody: notes\n---\n\nIt is long.\n");
        let source = "---\nfile: sources/a.txt\npublished: 2024-05-17\nbody: notes\n---\n\n";
        let a = "[a](../sources/a.txt)";
        for (path, text, printed) in [
            // One source that holds the number is enough.
            (
                "people/x.md",
                format!("{a} [b](../sources/b.txt) 50 kr"),
                None,
            ),
            (
                "people/x.md",
                format!("{a} [v](../sources/video.md) 60 kr"),
                Some("4: not compared with sources/video.md,"),
            ),
            // Two list items without an empty line between them.
            (
                "people/x.md",
                format!("- {a} 40 kr\n- [b](../sources/b.txt) 40 kr"),
                Some("5: the source does not hold 40 kr;"),
            ),
            (
                "people/x.md",
                "[Jane](jane-doe.md) paid 60 kr".to_owned(),
                None,
            ),
            (
                "people/x.md",
                "[c](../sources/c.html) \"it lasts for many years\"".to_owned(),
                None,
            ),
            (
                "sources/n.md",
                format!("{source}Of 2024-05-17: 40 kr."),
                None,
            ),
            (
                "sources/n.md",
                format!("{source}It costs 60 kr."),
                Some("7: the source does not hold 60 kr;"),
            ),
            // The raw text of an older source is not Claude's writing.
            ("sources/old.md", format!("{a} 60 kr"), None),
            // A sentence that starts a line with a number is no list item.
            (
                "sources/n.md",
                format!("{source}It cost 40 kr in\n1977. Later too."),
                Some("7: the source does not hold 1977;"),
            ),
            (
                "sources/n.md",
                format!("{source}- It cost 40 kr in\n  1977. Later too."),
                Some("7: the source does not hold 1977;"),
            ),
            (
                "sources/n.md",
                format!("{source}1. It cost 40 kr in\n   1977. Later too."),
                Some("7: the source does not hold 1977;"),
            ),
            (
                "people/x.md",
                format!("1. {a} 40 kr\n2. [b](../sources/b.txt) 40 kr"),
                Some("5: the source does not hold 40 kr;"),
            ),
        ] {
            let text = if text.starts_with("---") {
                text
            } else {
                format!("---\ntitle: X\n---\n{text}\n")
            };
            write(path, &text);
            let lines = compare(tree, &[path.into()], |_| None, false);
            let expected = printed.map(|printed| format!("{path}:{printed}"));
            assert_eq!(
                lines.len(),
                usize::from(expected.is_some()),
                "{text}: {lines:?}"
            );
            if let (Some(line), Some(expected)) = (lines.first(), expected) {
                assert!(line.starts_with(&expected), "{text}: {line}");
            }
        }
    }

    #[test]
    fn names_only_the_items_of_a_list_that_changed() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path();
        fs::create_dir(tree.join("sources")).unwrap();
        fs::write(tree.join("sources/a.txt"), "It costs 40 kr.").unwrap();
        let old = "---\ntitle: X\n---\n1. [a](sources/a.txt) 71 kr\n";
        let new = "---\ntitle: X\n---\n1. [a](sources/a.txt) 72 kr\n2. [a](sources/a.txt) 71 kr\n";
        fs::write(tree.join("hot.md"), new).unwrap();
        let lines = compare(tree, &["hot.md".into()], |_| Some(old.to_owned()), false);
        assert_eq!(
            lines,
            ["hot.md:4: the source does not hold 72 kr; look whether it was copied wrong"]
        );
    }

    #[test]
    fn reads_a_number_in_each_form_that_it_can_mean() {
        for (digits, wanted) in [
            ("0", vec!["0"]),
            ("007", vec!["7"]),
            ("1,000", vec!["1", "1000"]),
            ("1.000.000", vec!["1000000"]),
            ("1.234,50", vec!["1234.5"]),
            ("1,234.5", vec!["1234.5"]),
            ("1'234", vec!["1234"]),
            ("0.40", vec!["0.4"]),
            ("12,5", vec!["12.5"]),
            ("2.0.3", vec!["2.0.3"]),
        ] {
            assert_eq!(Vec::from_iter(values(digits)), wanted, "{digits}");
        }
    }
}
