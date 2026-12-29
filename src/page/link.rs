//! The links and the paths of a store. Each part of the program turns a link, a field and the source
//! of a line into a path from the root of the store here, so that all of them compare one form.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

/// The folder from which the links in the file at `path` are read.
pub(crate) fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new(""))
}

/// The path from the store root that a link in a file of `folder` names, if it names one. A target
/// that starts with `/` is read from the store root. A URL, a link above the store root or one
/// with a `\` names none.
pub(crate) fn resolve(folder: &Path, target: &str) -> Option<PathBuf> {
    let target = target.split(['#', '?']).next().unwrap_or_default();
    // Two slashes start the address of another host.
    if target.is_empty() || target.starts_with("//") || target.contains(':') {
        return None;
    }
    let mut parts: Vec<String> = if target.starts_with('/') {
        Vec::new()
    } else {
        let folder = folder.components();
        folder
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect()
    };
    for part in target.split('/').map(percent_decoded) {
        match part.as_ref() {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            // Only Windows reads it as a separator, so the link would name a file there only.
            part if part.contains('\\') => return None,
            _ => parts.push(part.into_owned()),
        }
    }
    Some(PathBuf::from(parts.join("/")))
}

/// The path that the value of a field names. Kuma reads each from the store root, with or without a
/// `/` in front.
pub(crate) fn in_field(value: &str) -> Option<PathBuf> {
    resolve(Path::new(""), value)
}

/// The text with each `%2D` and the like as its character, or as written when that is no UTF-8.
pub(crate) fn percent_decoded(text: &str) -> Cow<'_, str> {
    if !text.contains('%') {
        return Cow::Borrowed(text);
    }
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = tail
            .get(..2)
            .filter(|hex| first == b'%' && hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(hex.unwrap_or(first));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8(bytes).map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Whether `value` is written plainly: no empty part, `.` or `..`, no `/` at either end and no `\`,
/// which separates folders on Windows only.
///
/// It reads the text, not `Path::components`, which drops a `.` inside a path.
pub(crate) fn is_plain_path(value: &str) -> bool {
    !value.contains('\\')
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    // The text can hold a pair of brackets or an escaped one, as markdown allows.
    Regex::new(r"^\[((?:[^\[\]\\]|\\.|\[[^\[\]]*\])*)\]\(<?([^()<>\s]+)>?\)")
        .expect("a valid pattern")
});

/// The target of the markdown link that `text` starts with, and the text after it.
pub(crate) fn at_start(text: &str) -> Option<(&str, &str)> {
    let found = LINK.captures(text)?;
    let target = found.get(2)?.as_str();
    Some((target, &text[found.get(0)?.end()..]))
}

/// A link from the item at `from` to the file at `to`, both paths from the store root. The title
/// loses the characters that would end the text of the link or split a dated line.
pub(crate) fn to_file(from: &Path, to: &Path, title: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| match c {
            '[' => '(',
            ']' => ')',
            '|' | '\\' => '/',
            other => other,
        })
        .collect();
    let up = "../".repeat(folder_of(from).components().count());
    format!("[{title}]({up}{})", to.display())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{at_start, resolve, to_file};

    #[test]
    fn a_target_becomes_a_path_from_the_root() {
        let people = Path::new("people");
        for (target, expected) in [
            ("../facts/shed.md", Some("facts/shed.md")),
            ("john.md#role", Some("people/john.md")),
            ("/facts/shed.md", Some("facts/shed.md")),
            ("/facts/../people/a%2Db.md", Some("people/a-b.md")),
            ("../../outside.md", None),
            ("/../outside.md", None),
            ("//example.org/a.md", None),
            ("https://example.org/a.md", None),
            ("#role", None),
        ] {
            assert_eq!(
                resolve(people, target),
                expected.map(PathBuf::from),
                "{target}"
            );
        }
    }

    #[test]
    fn a_link_at_the_start_gives_its_target_and_the_rest() {
        for (text, expected) in [
            ("[A](../b.md)", Some(("../b.md", ""))),
            ("[A [b] c](../b.md): why", Some(("../b.md", ": why"))),
            (r"[A \] c](../b.md) x", Some(("../b.md", " x"))),
            ("x [A](../b.md)", None),
            ("[A] (../b.md)", None),
            ("../b.md", None),
        ] {
            assert_eq!(at_start(text), expected, "{text}");
        }
    }

    #[test]
    fn a_title_cannot_break_its_link() {
        let link = to_file(
            Path::new("decisions/a.md"),
            Path::new("people/b.md"),
            r"Paint [red | blue\]",
        );
        assert_eq!(link, "[Paint (red / blue/)](../people/b.md)");
        assert_eq!(at_start(&link), Some(("../people/b.md", "")));
    }
}
