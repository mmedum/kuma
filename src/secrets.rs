//! Kuma's own patterns of the never rules: a password after its cue word, and card, IBAN and
//! national identity numbers. Betterleaks finds the keys and tokens of named services.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::{Captures, Regex};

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
/// The check that a match of a national identity number must pass, such as its check digit.
type IdCheck = fn(&Captures) -> bool;

/// National identity numbers: the name in a finding, the pattern, and the check. A check digit
/// or a date keeps ordinary numbers out.
static NATIONAL_IDS: LazyLock<Vec<(&'static str, Regex, IdCheck)>> = LazyLock::new(|| {
    let ids: [(&'static str, &str, IdCheck); 7] = [
        (
            "a Danish CPR number",
            r"\b([0-9]{2})([0-9]{2})[0-9]{2}-?[0-9]{4}\b",
            |c| date(number(&c[1]), number(&c[2])),
        ),
        // Ten digits need their separator, because ten bare digits are often other numbers.
        (
            "a Swedish personal identity number",
            r"\b(?:(?:19|20)?([0-9]{6})[-+]|(?:19|20)([0-9]{6}))([0-9]{4})\b",
            swedish,
        ),
        (
            "a Norwegian national identity number",
            r"\b([0-9]{6}) ?([0-9]{5})\b",
            norwegian,
        ),
        (
            "a Finnish personal identity code",
            r"\b([0-9]{2})([0-9]{2})([0-9]{2})[-+A-FU-Y]([0-9]{3})([0-9A-Y])\b",
            finnish,
        ),
        (
            "a US Social Security number",
            r"\b([0-9]{3})-([0-9]{2})-([0-9]{4})\b",
            |c| {
                let area = number(&c[1]);
                area != 0 && area != 666 && area < 900 && &c[2] != "00" && &c[3] != "0000"
            },
        ),
        // The letters that HMRC never uses as a prefix are left out of the pattern.
        (
            "a UK National Insurance number",
            r"\b([A-CEGHJ-PR-TW-Z][A-CEGHJ-NPR-TW-Z]) ?[0-9]{2} ?[0-9]{2} ?[0-9]{2} ?[A-D]\b",
            |c| !["BG", "GB", "NK", "KN", "TN", "NT", "ZZ"].contains(&&c[1]),
        ),
        (
            "a German tax ID",
            r"\b[1-9][0-9] ?[0-9]{3} ?[0-9]{3} ?[0-9]{3}\b",
            |c| german(&c[0]),
        ),
    ];
    ids.into_iter()
        .map(|(name, pattern, check)| {
            let (_, regex) = compile(&[(name, pattern)]).swap_remove(0);
            (name, regex, check)
        })
        .collect()
});

/// The values that `line` gives as a password, each once, such as `Sommer2024!` in "Wifi password is
/// Sommer2024!".
///
/// A value counts when it holds a digit or a symbol and is not a mask such as `****`; the value of
/// a PIN counts when it is 4 to 8 digits.
pub fn passwords(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(captures) = PASSWORD[0].1.captures_at(line, from) {
        let (Some(cue), Some(word)) = (captures.get(1), captures.get(2)) else {
            break;
        };
        let mut value = word.as_str();
        let counts = if cue.as_str().to_lowercase().starts_with("pin") {
            value = value.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
            (4..=8).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
        } else {
            value.chars().any(|c| !c.is_alphabetic())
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
    found
}

/// The personal numbers that `line` seems to hold, each once, with its kind and without its spaces
/// and dashes.
pub fn personal_numbers(line: &str) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    for number in runs(&CARD[0].1, line, luhn, card_groups) {
        found.push(("a card number", number));
    }
    for number in runs(&IBAN[0].1, line, iban, |_| true) {
        found.push(("an IBAN", number));
    }
    for (name, regex, check) in NATIONAL_IDS.iter() {
        for captures in regex.captures_iter(line).filter(|c| check(c)) {
            found.push((*name, captures[0].replace([' ', '-'], "")));
        }
    }
    let mut seen = BTreeSet::new();
    found.retain(|number| seen.insert(number.clone()));
    found
}

/// The numbers in `line` that match `regex` and pass `check`, without their separators.
///
/// A match may start or end with groups of another number, such as an expiry date, so every run of
/// whole groups is tried. A run that starts inside a match that failed must also pass `inside`.
fn runs(
    regex: &Regex,
    line: &str,
    check: fn(&str) -> bool,
    inside: fn(&str) -> bool,
) -> Vec<String> {
    let mut found = Vec::new();
    let mut from = 0;
    let mut failed_to = 0;
    while let Some(m) = regex.find_at(line, from) {
        let text = m.as_str();
        let ends: Vec<usize> = text
            .match_indices([' ', '-'])
            .map(|(end, _)| end)
            .chain([text.len()])
            .collect();
        let whole = m.start() >= failed_to;
        let run = ends.iter().find_map(|&end| {
            let number = text[..end].replace([' ', '-'], "");
            (check(&number) && (whole || inside(&text[..end]))).then_some((number, end))
        });
        if let Some((number, end)) = run {
            found.push(number);
            from = m.start() + end;
            failed_to = from;
        } else {
            from = m.start() + ends[0];
            if whole {
                failed_to = m.end();
            }
        }
    }
    found
}

/// Whether the groups of `run` are those of a card: 4 or more digits, except in the last group.
/// Shorter groups, such as those of phone numbers, often pass the Luhn check by chance.
fn card_groups(run: &str) -> bool {
    let mut groups = run.rsplit([' ', '-']);
    groups.next();
    groups.all(|group| group.len() >= 4)
}

fn luhn(candidate: &str) -> bool {
    (13..=19).contains(&digits(candidate).len()) && luhn_any_length(candidate)
}

/// Whether the digits of `candidate` pass the Luhn check, whatever their count.
fn luhn_any_length(candidate: &str) -> bool {
    let sum: u32 = digits(candidate)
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

/// The digits as a number; the patterns allow only digits, so 0 never stands for an error.
fn number(digits: &str) -> u32 {
    digits.parse().unwrap_or(0)
}

/// The digits of `text`, in order.
fn digits(text: &str) -> Vec<u32> {
    text.chars().filter_map(|c| c.to_digit(10)).collect()
}

/// Whether the day exists in the month; February has 29 days, because the year is not known
/// for every number.
fn date(day: u32, month: u32) -> bool {
    const DAYS: [u32; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    month
        .checked_sub(1)
        .and_then(|index| DAYS.get(index as usize))
        .is_some_and(|&last| (1..=last).contains(&day))
}

/// YYMMDD and four digits with a Luhn check digit; a coordination number adds 60 to the day.
fn swedish(c: &Captures) -> bool {
    let Some(birth) = c.get(1).or_else(|| c.get(2)).map(|m| m.as_str()) else {
        return false;
    };
    let day = number(&birth[4..6]);
    let day = if day > 60 { day - 60 } else { day };
    date(day, number(&birth[2..4])) && luhn_any_length(&format!("{birth}{}", &c[3]))
}

/// DDMMYY and five digits, the last two of which are mod-11 check digits; a D number adds 40 to
/// the day. Numbers issued from 2032 follow a changed check-digit rule (skatteetaten.no).
fn norwegian(c: &Captures) -> bool {
    let d = digits(&format!("{}{}", &c[1], &c[2]));
    let day = d[0] * 10 + d[1];
    let day = if day > 40 { day - 40 } else { day };
    let check = |weights: &[u32]| {
        let sum: u32 = weights.iter().zip(&d).map(|(w, x)| w * x).sum();
        match 11 - sum % 11 {
            11 => Some(0),
            10 => None,
            k => Some(k),
        }
    };
    date(day, d[2] * 10 + d[3])
        && check(&[3, 7, 6, 1, 8, 9, 4, 5, 2]) == Some(d[9])
        && check(&[5, 4, 3, 2, 7, 6, 5, 4, 3, 2]) == Some(d[10])
}

/// DDMMYY, a century sign, three digits and a check character from the nine digits mod 31.
fn finnish(c: &Captures) -> bool {
    const CHECK: &[u8] = b"0123456789ABCDEFHJKLMNPRSTUVWXY";
    let value: u64 = format!("{}{}{}{}", &c[1], &c[2], &c[3], &c[4])
        .parse()
        .unwrap_or(0);
    let index = usize::try_from(value % 31).unwrap_or(0);
    date(number(&c[1]), number(&c[2])) && c[5].as_bytes() == [CHECK[index]]
}

/// Eleven digits: in the first ten, one digit appears two or three times, never three in a row,
/// and no other repeats; the last is an ISO 7064 MOD 11,10 check digit.
fn german(text: &str) -> bool {
    let d = digits(text);
    let mut counts = [0u32; 10];
    for &x in &d[..10] {
        counts[x as usize] += 1;
    }
    let repeated: Vec<u32> = counts.iter().copied().filter(|&n| n > 1).collect();
    let mut product = 10;
    for &x in &d[..10] {
        let sum = match (x + product) % 10 {
            0 => 10,
            s => s,
        };
        product = sum * 2 % 11;
    }
    let check = match 11 - product {
        10 => 0,
        k => k,
    };
    matches!(repeated.as_slice(), [2 | 3])
        && !d[..10].windows(3).any(|w| w[0] == w[1] && w[1] == w[2])
        && check == d[10]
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

    #[test]
    fn finds_personal_numbers() {
        let cases = [
            ("Card 4111 1111 1111 1111 on file", vec!["a card number"]),
            ("IBAN DK50 0040 0440 1162 43", vec!["an IBAN"]),
            ("CPR 010190-1234", vec!["a Danish CPR number"]),
            ("card 4111 1111 1111 1111 123", vec!["a card number"]),
            ("card 4111 1111 1111 1111 12/28", vec!["a card number"]),
            ("12/28 4111 1111 1111 1111", vec!["a card number"]),
            ("2024 4111 1111 1111 1111", vec!["a card number"]),
            ("2024 3782 822463 10005", vec!["a card number"]),
            ("IBAN DK50 0040 0440 1162 43 DKK", vec!["an IBAN"]),
            ("IBAN DK50 0040 0440 1162 43 BIC DABADKKK", vec!["an IBAN"]),
            ("DK5000400440116243 TO ACCOUNT", vec!["an IBAN"]),
            (
                "Personnummer 811228-9874",
                vec!["a Swedish personal identity number"],
            ),
            (
                "Personnummer 19811228-9874",
                vec!["a Swedish personal identity number"],
            ),
            (
                "Personnummer 198112289874",
                vec!["a Swedish personal identity number"],
            ),
            (
                "Fødselsnummer 241288 45603",
                vec!["a Norwegian national identity number"],
            ),
            (
                "Henkilötunnus 131052-308T",
                vec!["a Finnish personal identity code"],
            ),
            ("SSN 123-45-6789", vec!["a US Social Security number"]),
            (
                "NI number AB 12 34 56 C",
                vec!["a UK National Insurance number"],
            ),
            (
                "NI number AB123456C",
                vec!["a UK National Insurance number"],
            ),
            ("Steuer-ID 86095742719", vec!["a German tax ID"]),
            ("Steuer-ID 86 095 742 719", vec!["a German tax ID"]),
            // A tripled digit apart, and IDs whose check digit needs the special cases of ISO 7064.
            ("Steuer-ID 12131456787", vec!["a German tax ID"]),
            ("Steuer-ID 10028904356", vec!["a German tax ID"]),
            ("Steuer-ID 10029854630", vec!["a German tax ID"]),
            (
                "Personnummer 811228+9874",
                vec!["a Swedish personal identity number"],
            ),
            (
                "Samordningsnummer 811261-9872",
                vec!["a Swedish personal identity number"],
            ),
            (
                "D-nummer 64128800083",
                vec!["a Norwegian national identity number"],
            ),
            (
                "D-nummer 41128800024",
                vec!["a Norwegian national identity number"],
            ),
            (
                "Henkilötunnus 131052+308T",
                vec!["a Finnish personal identity code"],
            ),
            (
                "Henkilötunnus 131052A308T",
                vec!["a Finnish personal identity code"],
            ),
            ("SSN 899-12-3456", vec!["a US Social Security number"]),
            (
                "CPR 010190-1234 and again 010190-1234",
                vec!["a Danish CPR number"],
            ),
            (
                "Samordningsnummer 811288-9871",
                vec!["a Swedish personal identity number"],
            ),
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
        assert_eq!(
            personal_numbers("Fødselsnummer 241288 45603, NI number AB 12 34 56 C"),
            vec![
                (
                    "a Norwegian national identity number",
                    "24128845603".to_owned()
                ),
                ("a UK National Insurance number", "AB123456C".to_owned()),
            ]
        );
        assert_eq!(
            personal_numbers("Cards 4222222222222 and 4111111111111111110"),
            vec![
                ("a card number", "4222222222222".to_owned()),
                ("a card number", "4111111111111111110".to_owned()),
            ]
        );
        assert_eq!(
            personal_numbers("Card 4111-1111-1111-1112, 5500-0000-0000-0004-123"),
            vec![("a card number", "5500000000000004".to_owned())]
        );
        assert_eq!(
            personal_numbers("Card 4111 1111 1111 1111 00"),
            vec![("a card number", "4111111111111111".to_owned())]
        );
        // One number can be of two kinds.
        assert_eq!(
            personal_numbers("Number 010190-1239 and 010190-1239"),
            vec![
                ("a Danish CPR number", "0101901239".to_owned()),
                (
                    "a Swedish personal identity number",
                    "0101901239".to_owned()
                ),
            ]
        );
        assert_eq!(
            personal_numbers("Card 4111111111111111110"),
            vec![("a card number", "4111111111111111110".to_owned())]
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
            // After its first group it passes the Luhn test, but a card has groups of 4 or more.
            "Ref 1 41 11 11 11 11 11 11 11",
            // The first 12 digits pass the Luhn test, but a card number has 13 to 19.
            "Ref 4111 1111 1117 0",
            // Its first three groups pass mod 97, but an IBAN has at least 15 characters.
            "Code DK49 0040 0440 1162 12",
            "Phone 12 34 56 78",
            // Each national number below breaks its check digit, its date or its letters.
            "Personnummer 811228-9875",
            "Personnummer 8112289874",
            "Fødselsnummer 24128845604",
            "Fødselsnummer 32128845603",
            "Henkilötunnus 131052-308U",
            "Henkilötunnus 131352-308T",
            "SSN 000-12-3456",
            "SSN 666-12-3456",
            "SSN 912-34-5678",
            "SSN 123-00-4567",
            "SSN 123-45-0000",
            "NI number GB 12 34 56 A",
            "NI number AB 12 34 56 E",
            "NI number DA 12 34 56 A",
            "NI number AO 12 34 56 A",
            "Steuer-ID 86095742710",
            "Steuer-ID 12345678903",
            "Steuer-ID 11145678903",
            // These pass their check digits but break their date or their repeated digits.
            "Personnummer 811328-9873",
            "Fødselsnummer 32128845606",
            "Fødselsnummer 24128800006",
            "Henkilötunnus 131352-3087",
            "Steuer-ID 11112345678",
            "Steuer-ID 11123456786",
            "Steuer-ID 01234567804",
            "Steuer-ID 15223456781",
            "Personnummer 188112289874",
            "Fødselsnummer 24128800502",
            "SSN 900-12-3456",
            "NI number BG 12 34 56 A",
            "NI number NK 12 34 56 A",
            "NI number KN 12 34 56 A",
            "NI number TN 12 34 56 A",
            "NI number NT 12 34 56 A",
            "NI number ZZ 12 34 56 A",
            "CPR 310290-1234",
            "CPR 310490-1234",
        ] {
            assert_eq!(personal_numbers(line), Vec::new(), "line {line:?}");
        }
    }
}
