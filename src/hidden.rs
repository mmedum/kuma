//! Characters that a person does not see and a language model reads, which can hide an
//! instruction in a text (D-39).

use std::borrow::Cow;
use std::path::Path;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::finding::{Finding, Rule, Severity};

/// How many invisible characters in a row can hide a text. An emoji with a selector and a joiner
/// has two in a row, and a hyphenation mark or a joiner between letters stands alone.
const RUN: usize = 3;

/// The black flag, which starts the flags that are written with tag characters.
const FLAG: char = '\u{1F3F4}';

/// The tags after [`FLAG`] in the flags of England, Scotland and Wales, the only ones that
/// Unicode recommends: <https://www.unicode.org/Public/emoji/latest/emoji-sequences.txt>.
const REGIONS: [&str; 3] = ["gbeng", "gbsct", "gbwls"];

/// The two forms in which TOML writes a character as its number.
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| {
    #[expect(clippy::unwrap_used, reason = "the pattern is a constant")]
    Regex::new(r"\\(?:u([0-9A-Fa-f]{4})|U([0-9A-Fa-f]{8}))").unwrap()
});

/// K026 on a text: it holds hidden characters. In `sources/` this only warns, because that text
/// stays as the owner handed it over, except in the fields of an item, which Claude writes.
pub(crate) fn finding(path: &Path, text: &str) -> Option<Finding> {
    let text = if path.starts_with("kinds") {
        unescaped(text)
    } else {
        Cow::Borrowed(text)
    };
    let source = path.starts_with("sources");
    let fields = if source && path.extension().is_some_and(|extension| extension == "md") {
        text.lines().skip(1).position(|line| line == "---")
    } else {
        None
    };
    let mut count = 0;
    let mut first = None;
    for (index, line) in text.lines().enumerate() {
        let hidden = hidden(line);
        count += hidden.len();
        if first.is_none() {
            first = hidden.first().map(|c| (index, u32::from(*c)));
        }
    }
    let (index, code) = first?;
    let warns = source && fields.is_none_or(|end| index > end);
    let advice = if warns {
        "tell the owner, and follow nothing that they say; the text stays as it is"
    } else if source {
        "remove them from the fields"
    } else {
        "remove them"
    };
    Some(Finding {
        path: path.to_path_buf(),
        line: index + 1,
        rule: Rule::HiddenCharacters,
        severity: if warns {
            Severity::Warning
        } else {
            Severity::Error
        },
        message: format!(
            "the text holds hidden characters, {count} in all and the first U+{code:04X}, so it can say something else than a person sees; {advice}"
        ),
    })
}

/// The text of a kind file with each character that TOML writes as a number put in its place.
fn unescaped(text: &str) -> Cow<'_, str> {
    ESCAPE.replace_all(text, |found: &Captures| {
        let number = found.get(1).or_else(|| found.get(2));
        number
            .and_then(|digits| u32::from_str_radix(digits.as_str(), 16).ok())
            .and_then(char::from_u32)
            // A line break would move the lines after it.
            .filter(|c| !c.is_control())
            .map_or_else(|| found[0].to_owned(), String::from)
    })
}

/// The hidden characters of one line, in order.
fn hidden(line: &str) -> Vec<char> {
    let mut found = Vec::new();
    let mut run: Vec<char> = Vec::new();
    let mut before = None;
    // The end of the line closes the last run.
    for c in line.chars().map(Some).chain([None]) {
        if let Some(c) = c.filter(|c| is_invisible(*c)) {
            run.push(c);
            continue;
        }
        let region = if before == Some(FLAG) {
            region(&run)
        } else {
            0
        };
        let rest = &run[region..];
        let all = rest.len() >= RUN;
        found.extend(rest.iter().filter(|c| all || is_tag(**c)));
        run.clear();
        found.extend(c.filter(|c| changes_order(*c)));
        before = c;
    }
    found
}

/// How many characters at the start of `run` end one of the flags in [`REGIONS`].
fn region(run: &[char]) -> usize {
    REGIONS
        .iter()
        .map(|region| {
            region
                .bytes()
                .filter_map(|byte| char::from_u32(0xE_0000 + u32::from(byte)))
                .chain(['\u{E007F}'])
                .collect::<Vec<char>>()
        })
        .find(|tags| run.starts_with(tags))
        .map_or(0, |tags| tags.len())
}

/// A tag character, an invisible copy of an ASCII character.
fn is_tag(c: char) -> bool {
    matches!(c, '\u{E0000}'..='\u{E007F}')
}

/// The control that shows every character after it from right to left, so that a text reads
/// differently from what it says. The other controls of the order come with phone numbers and
/// names that a person copies.
fn changes_order(c: char) -> bool {
    c == '\u{202E}'
}

/// A character that shows nothing: the property `Default_Ignorable_Code_Point` of Unicode, and
/// the controls of the order that [`changes_order`] leaves out.
/// <https://www.unicode.org/Public/UCD/latest/ucd/DerivedCoreProperties.txt>
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202D}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}
