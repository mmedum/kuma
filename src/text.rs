//! Small helpers for text.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

/// The text of a raw file: UTF-16 when it starts with a byte order mark for it, else UTF-8 with
/// U+FFFD for bytes that are not.
pub(crate) fn decode_text(content: &[u8]) -> String {
    let utf16 = |big_endian: bool| {
        let units = content[2..].as_chunks::<2>().0.iter().map(|&pair| {
            if big_endian {
                u16::from_be_bytes(pair)
            } else {
                u16::from_le_bytes(pair)
            }
        });
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match content {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8_lossy(content).into_owned(),
    }
}

/// The SHA-256 of the bytes, as lowercase hexadecimal digits.
pub(crate) fn sha256(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().fold(String::new(), |mut out, byte| {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Whether the bytes of a file of an unknown type are text: none is zero, or a byte order mark
/// says that they are UTF-16.
pub(crate) fn is_text(content: &[u8]) -> bool {
    !content.contains(&0) || matches!(content, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..])
}

/// The text, cut and with "…" once it has more characters than `limit`. It is cut at a word, unless
/// that leaves less than half of `limit`, as in a script without spaces.
pub(crate) fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let start: String = text.chars().take(limit).collect();
    let words = start.rfind(' ').map(|end| start[..end].trim_end());
    let words = words.filter(|words| words.chars().count() * 2 >= limit);
    format!("{}…", words.unwrap_or(start.trim_end()))
}

pub(crate) fn count(number: usize, one: &str, more: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { more })
}

pub(crate) fn named(paths: &[&PathBuf]) -> String {
    let names: Vec<String> = paths.iter().take(NAMED).map(|path| shown(path)).collect();
    let names = names.join(", ");
    if paths.len() > NAMED {
        format!("{names} and {} more", paths.len() - NAMED)
    } else {
        names
    }
}

/// The most paths that one line names.
pub(crate) const NAMED: usize = 10;

/// A path on one line, because a file name can hold a line break.
pub(crate) fn shown(path: &Path) -> String {
    path.display().to_string().replace(char::is_control, " ")
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn a_cut_ends_at_a_word_unless_that_loses_more_than_half() {
        for (text, expected) in [
            ("ten signs.", "ten signs."),
            // The last space within the limit, in the second half and in the first.
            ("abcde fghijkl", "abcde…"),
            ("abcd efghijkl", "abcd efghi…"),
            ("Kuma 台所の改装はいつ終わるか", "Kuma 台所の改装…"),
            ("Об электрификации", "Об электри…"),
            ("Το ηλεκτρονικό", "Το ηλεκτρο…"),
            ("في المستشفيات الكبيرة", "في المستشف…"),
            ("台所の改装はいつ終わるか", "台所の改装はいつ終わ…"),
        ] {
            assert_eq!(cut(text, 10), expected, "{text}");
        }
    }
}
