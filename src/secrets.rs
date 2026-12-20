//! Kuma's own patterns of the never rules: a password after its cue word, and card, IBAN and
//! Danish CPR numbers. Betterleaks finds the keys and tokens of named services.

use std::sync::LazyLock;

use regex::Regex;

#[expect(
    clippy::expect_used,
    reason = "the patterns are literals, and a test compiles every one"
)]
fn compile(patterns: &[(&'static str, &str)]) -> Vec<(&'static str, Regex)> {
    patterns
        .iter()
        .map(|(name, pattern)| (*name, Regex::new(pattern).expect("a valid pattern")))
        .collect()
}

// A cue word, a separator and one word, with markdown emphasis or quotes around them. Words between the cue and the separator are left to
// Claude's judgment, because a wider pattern matches ordinary prose.
static PASSWORD: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    compile(&[(
        "password",
        r#"(?i)(?:^|[^\p{L}\p{N}])(password|passwd|pwd|pw|passphrase|pinkode|pin|adgangskode|kodeord)[*_]*(?:\s*[:=]|\s+(?:is|er))[*_]*\s*["'`]?([^\s"'`]{4,})["'`]?[.,;:!?)*_]*(?:\s|$)"#,
    )])
});

static CARD: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| compile(&[("card", r"\b(?:[0-9][ -]?){12,18}[0-9]\b")]));
static IBAN: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| compile(&[("iban", r"\b[A-Z]{2}[0-9]{2}(?: ?[A-Z0-9]){11,30}\b")]));
static CPR: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| compile(&[("cpr", r"\b([0-9]{2})([0-9]{2})[0-9]{2}-?[0-9]{4}\b")]));

/// The values that `line` gives as a password, such as `Sommer2024!` in "Wifi password is
/// Sommer2024!".
///
/// A value counts when it holds a digit or a symbol and is not a mask such as `****`; the value of
/// a PIN counts when it is 4 to 8 digits.
pub fn passwords(line: &str) -> Vec<&str> {
    PASSWORD[0]
        .1
        .captures_iter(line)
        .filter_map(|captures| {
            let cue = captures.get(1)?.as_str().to_lowercase();
            let mut value = captures.get(2)?.as_str();
            let counts = if cue.starts_with("pin") {
                value = value.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
                (4..=8).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
            } else {
                value.chars().any(|c| !c.is_alphabetic())
                    && !value
                        .chars()
                        .all(|c| matches!(c, '*' | '.' | 'x' | 'X' | '•'))
            };
            counts.then_some(value)
        })
        .collect()
}

/// The kinds of personal numbers that `line` seems to hold, each with the number without its
/// spaces and dashes.
pub fn personal_numbers(line: &str) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    // A match may run into the next number, such as an expiry date, so every run of whole
    // groups inside it is tried.
    if let Some(run) = CARD[0]
        .1
        .find_iter(line)
        .find_map(|m| group_runs(m.as_str(), &[' ', '-']).find(|run| luhn(run)))
    {
        found.push(("a card number", run));
    }
    if let Some(run) = IBAN[0].1.find_iter(line).find_map(|m| {
        group_runs(m.as_str(), &[' '])
            .filter(|run| run.starts_with(|c: char| c.is_ascii_uppercase()))
            .find(|run| iban(run))
    }) {
        found.push(("an IBAN", run));
    }
    if let Some(number) = CPR[0]
        .1
        .captures_iter(line)
        .find(|c| cpr(&c[1], &c[2]))
        .map(|c| c[0].replace('-', ""))
    {
        found.push(("a Danish CPR number", number));
    }
    found
}

/// Every run of whole groups in `text` that starts at its first group, joined without the
/// separators.
fn group_runs<'a>(text: &'a str, separators: &'a [char]) -> impl Iterator<Item = String> + 'a {
    let groups: Vec<&str> = text.split(separators).filter(|g| !g.is_empty()).collect();
    (1..=groups.len()).map(move |end| groups[..end].concat())
}

fn luhn(candidate: &str) -> bool {
    let digits: Vec<u32> = candidate.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, &digit)| {
            if index % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 { doubled - 9 } else { doubled }
            } else {
                digit
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

fn iban(candidate: &str) -> bool {
    let compact: String = candidate.chars().filter(|c| *c != ' ').collect();
    if !(15..=34).contains(&compact.len()) {
        return false;
    }
    let (head, tail) = compact.split_at(4);
    let mut remainder: u32 = 0;
    for c in tail.chars().chain(head.chars()) {
        let Some(value) = c.to_digit(36) else {
            return false;
        };
        let width = if value >= 10 { 100 } else { 10 };
        remainder = (remainder * width + value) % 97;
    }
    remainder == 1
}

fn cpr(day: &str, month: &str) -> bool {
    let day: u32 = day.parse().unwrap_or(0);
    let month: u32 = month.parse().unwrap_or(0);
    (1..=31).contains(&day) && (1..=12).contains(&month)
}

#[cfg(test)]
mod tests {
    use super::{passwords, personal_numbers};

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
            ("pinkode: 12345678", vec!["12345678"]),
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
            "PIN: 482,",
        ] {
            assert_eq!(passwords(line), Vec::<&str>::new(), "line {line:?}");
        }
    }

    #[test]
    fn finds_personal_numbers() {
        let cases = [
            ("Card 4111 1111 1111 1111 on file", vec!["a card number"]),
            ("IBAN DK50 0040 0440 1162 43", vec!["an IBAN"]),
            ("CPR 010190-1234", vec!["a Danish CPR number"]),
            ("card 4111 1111 1111 1111 123", vec!["a card number"]),
            ("card 4111 1111 1111 1111 12/28", vec!["a card number"]),
            ("IBAN DK50 0040 0440 1162 43 DKK", vec!["an IBAN"]),
            ("IBAN DK50 0040 0440 1162 43 BIC DABADKKK", vec!["an IBAN"]),
            ("DK5000400440116243 TO ACCOUNT", vec!["an IBAN"]),
        ];
        for (line, expected) in cases {
            let names: Vec<&str> = personal_numbers(line)
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            assert_eq!(names, expected, "line {line:?}");
        }
    }

    #[test]
    fn a_personal_number_is_hashed_without_its_separators() {
        assert_eq!(
            personal_numbers(
                "Card 4111-1111-1111-1111, CPR 010190-1234, IBAN DK50 0040 0440 1162 43"
            ),
            vec![
                ("a card number", "4111111111111111".to_owned()),
                ("an IBAN", "DK5000400440116243".to_owned()),
                ("a Danish CPR number", "0101901234".to_owned()),
            ]
        );
    }

    #[test]
    fn ordinary_numbers_are_not_personal() {
        for line in [
            "- 2026-12-20 | Paid 1250 DKK. | owner",
            "Card 4111 1111 1111 1112 fails the Luhn test",
            // The digits of DK50 0040 0440 1162 44 pass the Luhn test by chance, so 45 is used.
            "IBAN DK50 0040 0440 1162 45 fails mod 97",
            "Order 151390-1234 has month 13",
            "Order 320190-1234 has day 32",
            "Order 000190-1234 has day 0",
            // The first 12 digits pass the Luhn test, but a card number has 13 to 19.
            "Ref 4111 1111 1117 0",
            // Its first three groups pass mod 97, but an IBAN has at least 15 characters.
            "Code DK49 0040 0440 1162 12",
            "Phone 12 34 56 78",
        ] {
            assert_eq!(personal_numbers(line), Vec::new(), "line {line:?}");
        }
    }
}
