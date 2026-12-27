//! Kuma's own pattern of the never rules: a password after its cue word. Betterleaks finds
//! the keys and tokens of named services.

use std::sync::LazyLock;

use regex::Regex;

// A cue word, a separator and one word, with markdown emphasis or quotes around them. Words between the cue and the separator are left to
// Claude's judgment, because a wider pattern matches ordinary prose.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests compile it"
)]
static PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:^|[^\p{L}\p{N}])(password|passwd|pwd|pw|passphrase|pin[- ]?(?:koden?|code)|pin|adgangskoden?|kodeord(?:et)?)[*_]*(?:\s*[:=]|\s+(?:is|er))[*_]*\s*["'`]?([^\s"'`]{4,})["'`]?[.,;:!?)\]}*_]*(?:\s|$)"#,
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
        r#"(?i)(?:^|[^\p{L}\p{N}])(password|passwd|pwd|pw|passphrase|pin[- ]?(?:koden?|code)|pin|adgangskoden?|kodeord(?:et)?)(?:["']\]?)?\s*[:=]\s*["']([^\s"'`]{4,})["']"#,
    )
    .expect("a valid pattern")
});

// A cue inside a quoted text, as in `{"text":"password: x1y2"}`. The value follows it.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests compile it"
)]
static INSIDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[^\p{L}\p{N}]|\\[nrt]|\\u0026)(password|passwd|pwd|pw|passphrase|pin[- ]?(?:koden?|code)|pin|adgangskoden?|kodeord(?:et)?)[*_]*(?:\s*[:=]|\s+(?:is|er))[*_]*\s*",
    )
    .expect("a valid pattern")
});

// A quoted value in JSON that stands in JSON itself, where a backslash comes before each quote.
#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests compile it"
)]
static NESTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:^|[^\p{L}\p{N}]|\\[nrt])(password|passwd|pwd|pw|passphrase|pin[- ]?(?:koden?|code)|pin|adgangskoden?|kodeord(?:et)?)(?:\\+["']\]?)?(?:\s*[:=]|\s+(?:is|er))\s*\\+["']([^\s"'`]{4,}?)\\+["']"#,
    )
    .expect("a valid pattern")
});

/// The values that `line` gives as a password, each once, such as `Sommer2024!` in "Wifi password is
/// Sommer2024!".
///
/// A value counts when it holds a digit or a symbol and is not a mask such as `****`; the value of
/// a PIN counts when it is 4 to 8 digits.
pub fn passwords<'a>(line: &'a str) -> Vec<&'a str> {
    let mut found = Vec::new();
    for (pattern, quoted) in [(&PASSWORD, false), (&QUOTED, true)] {
        let mut from = 0;
        while let Some(captures) = pattern.captures_at(line, from) {
            let (Some(cue), Some(word)) = (captures.get(1), captures.get(2)) else {
                break;
            };
            let mut value = word.as_str();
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
    let mut add = |cue: &str, value: &'a str, is_sign: fn(char) -> bool| {
        let counts = if cue.to_lowercase().starts_with("pin") {
            (4..=8).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
        } else {
            value.len() >= 4
                && value.chars().any(is_sign)
                && !value
                    .chars()
                    .all(|c| matches!(c, '*' | '.' | 'x' | 'X' | '•'))
        };
        // The patterns above can have found it with the backslash of the next quote.
        if counts && !found.iter().any(|other| other.contains(value)) {
            found.push(value);
        }
    };
    let mut from = 0;
    while let Some(captures) = INSIDE.captures_at(line, from) {
        let (Some(whole), Some(cue)) = (captures.get(0), captures.get(1)) else {
            break;
        };
        from = cue.end();
        let value = closed(&line[..cue.start()], &line[whole.end()..]);
        if let Some(value) = value.and_then(embedded) {
            // A sentence in a file of messages often ends in a word such as "read-only".
            add(cue.as_str(), value, |c| c.is_ascii_digit());
        }
    }
    for captures in NESTED.captures_iter(line) {
        if let (Some(cue), Some(word)) = (captures.get(1), captures.get(2))
            && let Some(value) = embedded(word.as_str())
        {
            add(cue.as_str(), value, |c| !c.is_alphabetic());
        }
    }
    found
}

/// The word at the start of `after` when its quoted text ends there, or when an escape or the next
/// parameter of an address does. `before` is the text up to the cue.
fn closed<'a>(before: &str, after: &'a str) -> Option<&'a str> {
    // A longer word is no password, and reading each to its end takes hours on a crafted line.
    let mut chars = after.char_indices().take(200);
    let end = chars.find(|(_, c)| c.is_whitespace() || matches!(c, '"' | '\'' | '`'));
    let far = after.char_indices().nth(200);
    let word = &after[..end.or(far).map_or(after.len(), |(at, _)| at)];
    let mut ends = vec!["\\n", "\\r", "\\t"];
    if ["?", "&", "&amp;", "\\u0026"]
        .iter()
        .any(|mark| before.ends_with(mark))
    {
        ends.extend(["&", "\\u0026"]);
    }
    if let Some(cut) = ends.iter().filter_map(|mark| word.find(mark)).min() {
        return Some(&word[..cut]);
    }
    let mut rest = after[end?.0..].chars();
    let is_end = match rest.next()? {
        '"' | '`' => true,
        '\'' => !rest.next().is_some_and(char::is_alphanumeric),
        _ => false,
    };
    is_end.then_some(word)
}

/// A value inside a quoted text without its punctuation. `None` for code, such as `open("file")`,
/// whose quote opens a text, and for a placeholder, such as `{{password}}`.
fn embedded(word: &str) -> Option<&str> {
    let word = word.trim_end_matches('\\');
    if word.ends_with(['(', '[', '{']) {
        return None;
    }
    let value = word
        .trim_start_matches(['*', '_'])
        .trim_end_matches(['.', ',', ';', ':', '?', ')', ']', '}', '*', '_']);
    let is_name = value.starts_with('$') && !value.contains(char::is_lowercase);
    let is_placeholder = is_name
        || ["{", "[", "(", "<", "${", "$(", "%("]
            .iter()
            .any(|mark| value.starts_with(mark));
    (!is_placeholder).then_some(value)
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
    use std::time::{Duration, Instant};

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
            (r#"{"password":"solskin\\","x":1}"#, vec![r"solskin\\"]),
            (
                r#"{"text":"Wifi password is Sommer2024!","user":"a"}"#,
                vec!["Sommer2024!"],
            ),
            (r#"{"a":"Password: hunter22\nBye","b":1}"#, vec!["hunter22"]),
            (r#"<a title="password: hunter22">x</a>"#, vec!["hunter22"]),
            (r#"<a title="pwd: hunter22"class="x">"#, vec!["hunter22"]),
            (
                r#"<p>A 5" screen</p><a title="password: hunter22">"#,
                vec!["hunter22"],
            ),
            (
                "<p>Don't</p><a title='password: hunter22'>",
                vec!["hunter22"],
            ),
            (r#"password: hunter22",x"#, vec!["hunter22"]),
            (
                r#"{"m":"Password: q83vEjRWeJA==","x":1}"#,
                vec!["q83vEjRWeJA=="],
            ),
            (
                r#"{"m":"Password: hunter22\nI'm out","x":1}"#,
                vec!["hunter22"],
            ),
            (
                r#"{"u":"/?user=a\u0026pwd=hunter22\u0026x=1"}"#,
                vec!["hunter22"],
            ),
            (
                r#"{"a":"Hello\nPassword: hunter22","b":1}"#,
                vec!["hunter22"],
            ),
            (r#"<a href="/?user=a&amp;pin=4821&amp;x=1">"#, vec!["4821"]),
            (r#"<a href="/?password=hunter22&x=1">"#, vec!["hunter22"]),
            (r#""password: hunter22"=1"#, vec!["hunter22"]),
            ("note='PIN: 4821',", vec!["4821"]),
            (
                r#"{"log":"{\"password\":\"hunter22\",\"user\":1}"}"#,
                vec!["hunter22"],
            ),
            (
                r#"{"m":"The password is \"hunter22\", ok"}"#,
                vec!["hunter22"],
            ),
            (r#"{"m":"say \"pwd: hunter22\",ok"}"#, vec!["hunter22"]),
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
            "'The password is Ann-Lee's'",
            r#"{"m":"The password is wrong\n","x":1}"#,
            r#"{"m":"The password is wrong\"","x":1}"#,
            r#"{"m":"Password is **wrong**!","x":1}"#,
            r#"{"m":"password: {{password}}","x":1}"#,
            r#"{"m":"password: [REDACTED]","x":1}"#,
            r#"{"m":"password: ****","x":1}"#,
            r#"{"m":"The password is read-only","x":1}"#,
            r#"{"m":"Password is incorrect!","x":1}"#,
            r#"{"m":"{\"password\":\"{{password}}\"}"}"#,
            r#"password = open("/run/secrets/db").read()"#,
            r#"{"m":"The password is b0bby's","x":1}"#,
            r#"{"m":"The password is \"wrong\" again"}"#,
            r#"{"log":"{\"password\":\"••••\"}"}"#,
            r#"password = base64("x")"#,
            r#"{"cell":"password = base64(\"x\")","x":1}"#,
            r#"{"m":"password: {{db_pw_1}}","x":1}"#,
            r#"{"m":"password: ${DB_PASS_1}","x":1}"#,
            r#"{"m":"password: $DB_PASS_1","x":1}"#,
            r#"f"password={creds[0]}"+x"#,
            r#"<a href="/?user=a&amp;password=reset&amp;x=1">"#,
            r#"x = "a"; password = file("${path.module}/x")"#,
            r#"<a href="https://x.example/?password=reset&x=1">"#,
        ] {
            assert_eq!(passwords(line), Vec::<&str>::new(), "line {line:?}");
        }
    }

    #[test]
    fn reads_a_long_line_without_a_space() {
        // Reading each value to the end of the line takes more than a minute here.
        let line = "user=a&pw=abc1&".repeat(10_000) + "\",x";
        let start = Instant::now();
        assert_eq!(passwords(&line).len(), 1);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_line_gives_every_password_once() {
        for (line, expected) in [
            ("password: unknown pin: 4821", vec!["4821"]),
            (
                "password: hunter22 password: other123 password: hunter22",
                vec!["hunter22", "other123"],
            ),
            // The backslash belongs to the quote, and the hash in `allowed` needs one form.
            (r#"\"password=a1b2\" twice"#, vec![r"a1b2\"]),
            (r#"{"m": "password: **hunter22**"}"#, vec!["**hunter22**"]),
        ] {
            assert_eq!(passwords(line), expected, "line {line:?}");
        }
    }
}
