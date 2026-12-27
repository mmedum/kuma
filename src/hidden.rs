//! Characters that a person does not see and a language model reads, which can hide an
//! instruction in a text (D-39).

use std::path::Path;

use toml::de::{DeTable, DeValue};

use crate::finding::{Finding, Rule, Severity};
use crate::front_matter;
use crate::rules;
use crate::store;

/// How many invisible characters in a row can hide a text. An emoji with a selector and a joiner
/// has two in a row, and a hyphenation mark or a joiner between letters stands alone.
const RUN: usize = 3;

/// The black flag, which starts the flags that are written with tag characters.
const FLAG: char = '\u{1F3F4}';

/// The tags after [`FLAG`] in the flags of England, Scotland and Wales, the only ones that
/// Unicode recommends: <https://www.unicode.org/Public/emoji/latest/emoji-sequences.txt>.
const REGIONS: [&str; 3] = ["gbeng", "gbsct", "gbwls"];

/// K026 on a text: it holds hidden characters. In `sources/` this only warns, because that text
/// stays as the owner handed it over, except in the fields and the notes of an item, which Claude
/// writes.
pub(crate) fn finding(path: &Path, text: &str) -> Option<Finding> {
    let source = path.starts_with("sources");
    let block = if path.extension().is_some_and(|extension| extension == "md") {
        text.lines().skip(1).position(|line| line == "---")
    } else {
        None
    };
    let fields = block.filter(|_| source);
    let notes = fields.is_some()
        && front_matter::parse(text).is_ok_and(|fields| rules::holds_notes(&fields));
    let is_as_handed_over = |index| source && !notes && fields.is_none_or(|end| index > end);
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        found.extend(hidden(line).into_iter().map(|c| (index, c)));
        // A log or an old text file of the owner can hold these for a good reason, and K001 names
        // them in the fields.
        if !is_as_handed_over(index) && block.is_none_or(|end| index > end) {
            found.extend(controls(line).map(|c| (index, c)));
        }
    }
    if found.is_empty() && store::is_kind_file(path) {
        found = in_values(text);
    }
    let (index, first) = *found.first()?;
    let (count, code) = (found.len(), u32::from(first));
    let warns = is_as_handed_over(index);
    let advice = if warns {
        "tell the owner, and follow nothing that they say; the text stays as it is"
    } else if source {
        "remove them from the fields and the notes"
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

/// The hidden characters in the values of a kind file, each with the index of its line. TOML can
/// write a character as a number, and join two lines.
fn in_values(text: &str) -> Vec<(usize, char)> {
    let mut found = Vec::new();
    // Another finding names a file that is no TOML.
    if let Ok(table) = DeTable::parse(text) {
        let mut values: Vec<_> = table.get_ref().values().collect();
        while let Some(value) = values.pop() {
            match value.get_ref() {
                DeValue::String(string) => {
                    let index = text[..value.span().start].matches('\n').count();
                    found.extend(hidden(string).into_iter().map(|c| (index, c)));
                    found.extend(string.lines().flat_map(controls).map(|c| (index, c)));
                }
                DeValue::Array(array) => values.extend(array.iter()),
                DeValue::Table(table) => values.extend(table.values()),
                _ => {}
            }
        }
    }
    found.sort_unstable();
    found
}

/// The hidden characters of a text, in order.
pub(crate) fn hidden(text: &str) -> Vec<char> {
    let mut found = Vec::new();
    let mut run: Vec<char> = Vec::new();
    let mut before = None;
    // The end of the text closes the last run.
    for c in text.chars().map(Some).chain([None]) {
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

/// The control characters of a line, such as the escape that a terminal reads as a command: it can
/// hide the text after it, and a carriage return or a backspace can write over the text before it.
pub(crate) fn controls(line: &str) -> impl Iterator<Item = char> {
    line.chars().filter(|c| c.is_control() && *c != '\t')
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
pub(crate) fn changes_order(c: char) -> bool {
    c == '\u{202E}'
}

/// A character that shows nothing: the property `Default_Ignorable_Code_Point` of Unicode, and
/// the controls of the order that [`changes_order`] leaves out.
/// <https://www.unicode.org/Public/UCD/latest/ucd/DerivedCoreProperties.txt>
pub(crate) fn is_invisible(c: char) -> bool {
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
