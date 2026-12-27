//! Kuma's own pattern of the never rules: a password after its cue word. Betterleaks finds
//! the keys and tokens of named services.

use std::sync::LazyLock;

use regex::Regex;

// A cue word, a separator and one word, with markdown emphasis or quotes around them. After a
// closing quote, more of a JSON or HTML file can follow, but not a letter, as in "don't". Words between the cue and the separator are left to
// Claude's judgment, because a wider pattern matches ordinary prose.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests compile it"
)]
static PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:^|[^\p{L}\p{N}])(password|passwd|pwd|pw|passphrase|pin[- ]?(?:koden?|code)|pin|adgangskoden?|kodeord(?:et)?)[*_]*(?:\s*[:=]|\s+(?:is|er))[*_]*\s*["'`]?([^\s"'`]{4,})(?:["'`][^\p{L}\p{N}]|["'`]?[.,;:!?)\]}*_]*(?:\s|$))"#,
    )
    .expect("a valid pattern")
});

// A quoted value, as in JSON and TOML, where the cue can be a quoted key and text can follow the
// closing quote directly.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests compile it"
)]
static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:^|[^\p{L}\p{N}])(password|passwd|pwd|pw|passphrase|pin[- ]?(?:koden?|code)|pin|adgangskoden?|kodeord(?:et)?)(?:\\?["']\]?)?\s*[:=]\s*\\?["']([^\s"'`]{4,})["']"#,
    )
    .expect("a valid pattern")
});

/// The values that `line` gives as a password, each once, such as `Sommer2024!` in "Wifi password is
/// Sommer2024!".
///
/// A value counts when it holds a digit or a symbol and is not a mask such as `****`; the value of
/// a PIN counts when it is 4 to 8 digits.
pub fn passwords(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (pattern, quoted) in [(&PASSWORD, false), (&QUOTED, true)] {
        let mut from = 0;
        while let Some(captures) = pattern.captures_at(line, from) {
            let (Some(cue), Some(word)) = (captures.get(1), captures.get(2)) else {
                break;
            };
            // In JSON inside JSON, a backslash stands before each quote.
            let mut value = word.as_str().trim_end_matches('\\');
            let counts = if cue.as_str().to_lowercase().starts_with("pin") {
                value = value.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
                (4..=8).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
            } else {
                let word = if quoted { value } else { spoken(value) };
                word.chars().any(|c| !c.is_alphabetic())
                    && !value
                        .chars()
                        .all(|c| matches!(c, '*' | '.' | 'x' | 'X' | '•'))
            };
            if counts && !found.contains(&value) {
                found.push(value);
            }
            // The word after an empty cue, such as `PIN:`, can be the next cue.
            from = cue.end();
        }
    }
    found
}

/// A word without the end of its sentence and the emphasis around it, because no symbol of the
/// password stands there: "The password is **wrong**."
fn spoken(value: &str) -> &str {
    let word = value.trim_end_matches(['.', ',', ';', ':', '?', ')', ']', '}']);
    let plain = word.trim_end_matches(['*', '_']);
    if plain == word {
        word
    } else {
        plain.trim_start_matches(['*', '_'])
    }
}

#[cfg(test)]
mod tests {
    use super::passwords;

    #[test]
    fn finds_a_password_after_its_cue() {
        for (line, expected) in [
            ("password: hunter22", vec!["hunter22"]),
            ("Wifi password is Sommer2024!", vec!["Sommer2024!"]),
            ("PIN: 4821", vec!["4821"]),
            ("adgangskode: \"Kaffe2024\"", vec!["Kaffe2024"]),
            ("kodeord er sol-skin", vec!["sol-skin"]),
            ("pw=tr0ub4dor and more", vec!["tr0ub4dor"]),
            ("**Password:** hunter22", vec!["hunter22"]),
            ("**Password**: hunter22", vec!["hunter22"]),
            ("- Password: `hunter22`.", vec!["hunter22"]),
            ("password: \"Kaffe2024\",", vec!["Kaffe2024"]),
            ("my_password=hunter22", vec!["hunter22"]),
            ("Min pinkode er 4821.", vec!["4821"]),
            ("PIN: 4821,", vec!["4821"]),
            (
                "values = [\"blue\", \"password: hunter22\"]",
                vec!["hunter22"],
            ),
            ("color = {note = \"password: hunter22\"}", vec!["hunter22"]),
            (
                "{\"password\":\"hunter22\",\"user\":\"a\"}",
                vec!["hunter22"],
            ),
            ("{'password': 'hunter22'}", vec!["hunter22"]),
            ("config[\"password\"] = \"hunter22\";", vec!["hunter22"]),
            ("{password=\"hunter22\",user=\"a\"}", vec!["hunter22"]),
            ("{\"pin\":\"4821\"}", vec!["4821"]),
            ("[PIN: 4821]", vec!["4821"]),
            ("{pin: 4821}", vec!["4821"]),
            ("pinkode: 12345678", vec!["12345678"]),
            ("passphrase: tr0ub4dor", vec!["tr0ub4dor"]),
            ("pwd: hunter22", vec!["hunter22"]),
            ("{\"passphrase\":\"tr0ub4dor\"}", vec!["tr0ub4dor"]),
            ("{\"pwd\":\"hunter22\"}", vec!["hunter22"]),
            ("Adgangskoden er Kaffe2024", vec!["Kaffe2024"]),
            ("kodeordet: sol-skin", vec!["sol-skin"]),
            ("Pinkoden er 4821", vec!["4821"]),
            ("PIN-kode: 4821", vec!["4821"]),
            ("PIN code: 4821", vec!["4821"]),
            ("{\"adgangskoden\":\"Kaffe2024\"}", vec!["Kaffe2024"]),
            ("{\"pin code\":\"4821\"}", vec!["4821"]),
            ("{\"kodeordet\":\"sol-skin\"}", vec!["sol-skin"]),
            ("Password: solskin!", vec!["solskin!"]),
            ("password: .solskin", vec![".solskin"]),
            ("password: _solskin", vec!["_solskin"]),
            ("{\"password\":\"solskin.\"}", vec!["solskin."]),
            (
                "{\"text\":\"Wifi password is Sommer2024!\",\"user\":\"a\"}",
                vec!["Sommer2024!"],
            ),
            ("<a title=\"password: hunter22\">x</a>", vec!["hunter22"]),
            ("\"password: hunter22\"=1", vec!["hunter22"]),
            (
                r#"{"log":"{\"password\":\"hunter22\",\"user\":1}"}"#,
                vec!["hunter22"],
            ),
            (r#"{"log":"say \"pwd: hunter22\" now"}"#, vec!["hunter22"]),
        ] {
            assert_eq!(passwords(line), expected, "line {line:?}");
        }
    }

    #[test]
    fn a_reference_or_a_mask_is_no_password() {
        for line in [
            "Password: Bitwarden",
            "password: unknown",
            "password: ****",
            "password: xxxx",
            "kodeord: i 1Password",
            "The password manager: Bitwarden",
            "pin = GPIO17",
            "PIN: 123",
            "Mit kodeord til banken er solskin77",
            "pin: 123456789",
            "1Password: kept there",
            "password_hint: Sommer2024",
            "password: ....",
            "password: XXXX",
            "password: ••••",
            "password: ab1",
            "mypassword: hunter22",
            "PIN: GPIO17",
            "PIN code: GPIO17",
            "Adgangskoden er forkert.",
            "The password is wrong, and nobody knows it",
            "(the password is unknown).",
            "The password is **wrong**.",
            "PIN: 482,",
            "\"password\": \"string\",",
            "\"password\": \"****\",",
            "\"password\": \"in Bitwarden\",",
            "\"password\": null,",
            "\"password\": \"\",",
            "\"pin\": \"GPIO17\",",
            "The password is Ann-Lee's",
            r#"{"log":"the password is wrong\"","user":1}"#,
        ] {
            assert_eq!(passwords(line), Vec::<&str>::new(), "line {line:?}");
        }
    }

    #[test]
    fn a_line_gives_every_password_once() {
        for (line, expected) in [
            ("password: unknown pin: 4821", vec!["4821"]),
            (
                "password: hunter22 password: other123 password: hunter22",
                vec!["hunter22", "other123"],
            ),
        ] {
            assert_eq!(passwords(line), expected, "line {line:?}");
        }
    }
}
