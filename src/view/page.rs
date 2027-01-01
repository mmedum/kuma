//! The file for the browser: the style, the data and the script in one, with a rule that lets nothing
//! else run and nothing load.

use std::fmt::Write as _;

use serde::Serialize;
use sha2::{Digest as _, Sha256};

/// The scripts, in the order in which they build on each other.
const SCRIPTS: [&str; 7] = [
    include_str!("graph.js"),
    include_str!("lights.js"),
    include_str!("stars.js"),
    include_str!("home.js"),
    include_str!("ties.js"),
    include_str!("item.js"),
    include_str!("view.js"),
];
const STYLE: &str = include_str!("view.css");
const PAGE: &str = include_str!("view.html");

/// The whole file. `bodies` holds the HTML of each item, in the order of the items in `data`.
pub(crate) fn whole(data: &impl Serialize, bodies: &[String]) -> Result<String, serde_json::Error> {
    // A browser reads CRLF as LF before it compares the hash, and git can write CRLF on Windows.
    let [script, style, page] =
        [&SCRIPTS.concat(), STYLE, PAGE].map(|text| text.replace("\r\n", "\n"));
    let rule = format!(
        "default-src 'none'; script-src 'sha256-{}'; style-src 'sha256-{}'; base-uri 'none'; form-action 'none'; require-trusted-types-for 'script'; trusted-types 'none'",
        hash(&script),
        hash(&style)
    );
    // The end of a script element is the only text that could leave it.
    let data = serde_json::to_string(data)?.replace('<', "\\u003c");
    let mut templates = String::new();
    for body in bodies {
        let _ = write!(templates, "<template>{body}</template>");
    }
    // The texts of the store go in last, so that none of them can name another place.
    Ok(page
        .replace("{{rule}}", &rule)
        .replace("{{style}}", &style)
        .replace("{{script}}", &script)
        .replacen("{{bodies}}", &templates, 1)
        .replacen("{{data}}", &data, 1))
}

/// The SHA-256 of a text as a content security policy writes it.
fn hash(text: &str) -> String {
    base64(&Sha256::digest(text.as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let part = |at: usize| u32::from(chunk.get(at).copied().unwrap_or(0));
        let bits = (part(0) << 16) | (part(1) << 8) | part(2);
        for at in 0..4 {
            if at > chunk.len() {
                out.push('=');
            } else {
                let letter = (bits >> (18 - 6 * at)) & 63;
                out.push(char::from(LETTERS[letter as usize]));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_follows_the_examples_of_rfc_4648() {
        for (text, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(text.as_bytes()), expected, "{text}");
        }
    }
}
