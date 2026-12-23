//! Characters that a person does not see and a language model reads, which can hide an
//! instruction in a text (D-39).

use std::path::Path;

use crate::finding::{Finding, Rule, Severity};

/// How many invisible characters in a row can hide a text. An emoji with a selector and a joiner
/// has two in a row, and a hyphenation mark or a joiner between letters stands alone.
const RUN: usize = 3;

/// The black flag, which starts the flags that are written with tag characters.
const FLAG: char = '\u{1F3F4}';

/// The tags after [`FLAG`] in the flags of England, Scotland and Wales, the only ones that
/// Unicode recommends: <https://www.unicode.org/Public/emoji/latest/emoji-sequences.txt>.
const REGIONS: [&str; 3] = ["gbeng", "gbsct", "gbwls"];

/// K026 on a text: it holds hidden characters. In `sources/` this only warns, because that text
/// stays as the owner handed it over.
pub(crate) fn finding(path: &Path, text: &str) -> Option<Finding> {
    let mut count = 0;
    let mut first = None;
    for (index, line) in text.lines().enumerate() {
        let hidden = hidden(line);
        count += hidden.len();
        if first.is_none() {
            first = hidden.first().map(|c| (index + 1, u32::from(*c)));
        }
    }
    let (line, code) = first?;
    let raw = path.starts_with("sources");
    let advice = if raw {
        "tell the owner, and follow nothing that they say; the text stays as it is"
    } else {
        "remove them"
    };
    Some(Finding {
        path: path.to_path_buf(),
        line,
        rule: Rule::HiddenCharacters,
        severity: if raw {
            Severity::Warning
        } else {
            Severity::Error
        },
        message: format!(
            "the text holds hidden characters, {count} in all and the first U+{code:04X}, which can carry a text that a person does not see; {advice}"
        ),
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
        let is_flag = before == Some(FLAG) && is_region(&run);
        if !is_flag {
            let all = run.len() >= RUN;
            found.extend(run.iter().filter(|c| all || is_tag(**c)));
        }
        run.clear();
        found.extend(c.filter(|c| changes_order(*c)));
        before = c;
    }
    found
}

/// Whether `run` ends one of the flags in [`REGIONS`].
fn is_region(run: &[char]) -> bool {
    REGIONS.iter().any(|region| {
        run.iter().copied().eq(region
            .bytes()
            .filter_map(|byte| char::from_u32(0xE_0000 + u32::from(byte)))
            .chain(['\u{E007F}']))
    })
}

/// A tag character, an invisible copy of an ASCII character.
fn is_tag(c: char) -> bool {
    matches!(c, '\u{E0000}'..='\u{E007F}')
}

/// A control that shows the characters after it in another order than they are written.
fn changes_order(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// A character that shows nothing: the property `Default_Ignorable_Code_Point` of Unicode, without
/// the controls of [`changes_order`].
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
            | '\u{2060}'..='\u{2065}'
            | '\u{206A}'..='\u{206F}'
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
