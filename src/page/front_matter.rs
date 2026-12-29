//! The field block at the top of a file: a strict subset of YAML.
//!
//! A field is `key: value` on one line. A value is empty, a plain scalar, a double-quoted
//! scalar, or a flow list such as `[a, b]`. The fields of the Open Knowledge Format that say who did
//! what and when hold flow maps, such as `{ by: "human:owner", at: 2026-12-20 }`. Anything else is
//! rejected, because a YAML reader may read it differently: `title: Rust: a note` is not valid YAML.

use std::fmt;
use std::sync::LazyLock;

use regex::Regex;

use crate::page::kind::{Status, is_date};

/// The field that says who confirmed an item and when.
pub(crate) const VERIFIED: &str = "verified";
/// The field that says who wrote the text of an item, and when it last changed.
pub(crate) const GENERATED: &str = "generated";
/// The field that lists what an item comes from, one map for each source.
pub(crate) const SOURCES: &str = "sources";
/// The field that says over which time the uses of the sources were counted.
pub(crate) const USAGE_WINDOW: &str = "usage_window";
/// The number of uses of a source, the only number that a field holds without quotes.
const USAGE_COUNT: &str = "usage_count";

/// The start of the name of each field that Kuma defines itself, as the Open Knowledge Format asks
/// a program to name them.
const OWN: &str = "x-kuma-";
/// The start of the name of a field that some program defines.
const EXTENSION: &str = "x-";
/// The fields that the Open Knowledge Format defines.
const OKF_FIELDS: [&str; 19] = [
    "type",
    "title",
    "description",
    "resource",
    "tags",
    SOURCES,
    USAGE_WINDOW,
    GENERATED,
    VERIFIED,
    "status",
    "superseded_by",
    "stale_after",
    "runtime",
    "parameters",
    "computation",
    "executor",
    "attester",
    "okf_version",
    "license",
];

/// The name of the field `key` in a file.
pub(crate) fn written(key: &str) -> String {
    if OKF_FIELDS.contains(&key) || is_foreign(key) {
        key.to_owned()
    } else {
        format!("{OWN}{key}")
    }
}

/// The name of a field without the start that marks it as one of Kuma.
pub(crate) fn short(name: &str) -> &str {
    name.strip_prefix(OWN).unwrap_or(name)
}

/// Whether another program defines the field `key`.
pub(crate) fn is_foreign(key: &str) -> bool {
    key.starts_with(EXTENSION)
}

/// The value of one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    /// Nothing after the colon.
    Empty,
    /// One scalar, plain or in double quotes, without the quotes.
    Text(String),
    /// A flow list, such as `[]` or `[people/a.md, facts/b.md]`.
    List(Vec<String>),
    /// A flow map, such as `{ by: "human:owner", at: 2026-12-20 }`, in the order of the file.
    Map(Vec<(String, Value)>),
    /// A flow list of flow maps, each a [`Value::Map`].
    Maps(Vec<Value>),
}

impl Value {
    /// The scalars of a value: one, or each item of a list. A map holds none of its own.
    pub(crate) fn texts(&self) -> &[String] {
        match self {
            Value::Empty | Value::Map(_) | Value::Maps(_) => &[],
            Value::Text(text) => std::slice::from_ref(text),
            Value::List(items) => items,
        }
    }

    /// The value with this name in a map.
    pub(crate) fn entry(&self, name: &str) -> Option<&Value> {
        let Value::Map(entries) = self else {
            return None;
        };
        let mut entries = entries.iter();
        entries.find(|(key, _)| key == name).map(|(_, value)| value)
    }

    /// The text with this name in a map.
    pub(crate) fn entry_text(&self, name: &str) -> Option<&str> {
        match self.entry(name)? {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// One field and the line that it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    /// The name before the colon, without the start that marks a field of Kuma.
    pub key: String,
    /// Whether the name in the file has that start.
    pub own: bool,
    /// The value after the colon.
    pub value: Value,
    /// The line, counted from 1.
    pub line: usize,
}

/// The fields of a file, and where its body starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FrontMatter {
    /// The fields in file order.
    pub fields: Vec<Field>,
    /// The first line after the closing `---`, counted from 1.
    pub body_line: usize,
}

impl Field {
    /// The name as it stands in the file.
    pub(crate) fn name(&self) -> String {
        if self.own {
            format!("{OWN}{}", self.key)
        } else {
            self.key.clone()
        }
    }

    /// The name that the field should have in the file, when it has another one.
    pub(crate) fn right_name(&self) -> Option<String> {
        let name = written(&self.key);
        (name.starts_with(OWN) != self.own).then_some(name)
    }
}

impl FrontMatter {
    /// The field with this name.
    pub(crate) fn get(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.key == key)
    }

    /// The text of this field, when it holds a scalar. A quoted empty value reads as [`Value::Empty`].
    pub(crate) fn text(&self, key: &str) -> Option<&str> {
        match self.get(key).map(|field| &field.value) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// The status of an item. `None` when the field is missing or names no status that exists.
    pub(crate) fn status(&self) -> Option<Status> {
        Status::parse(self.text("status")?)
    }
}

/// A map that says who did something and at which time, as written.
fn done(by: &str, time: &str) -> String {
    // A YAML reader of version 1.1 turns a time without quotes into another form.
    let quote = if is_date(time) { "" } else { "\"" };
    format!("{{ by: \"{by}\", at: {quote}{time}{quote} }}")
}

/// The value of [`VERIFIED`], as written, for an item that the owner confirmed at this time.
pub(crate) fn confirmed_at(time: &str) -> String {
    done("human:owner", time)
}

/// The value of [`GENERATED`], as written, for an item whose text Claude wrote at this time.
pub(crate) fn written_at(time: &str) -> String {
    done("agent:claude", time)
}

/// The time in a value that says who did something and when, if it has that form.
pub(crate) fn time_of(value: &Value) -> Option<&str> {
    let Value::Map(entries) = value else {
        return None;
    };
    let time = value.entry_text("at").filter(|time| is_time(time))?;
    let is_whole = entries.len() == 2 && value.entry_text("by").is_some_and(is_actor);
    is_whole.then_some(time)
}

/// The time in a value of [`VERIFIED`]. Only the owner confirms an item.
pub(crate) fn confirmation_time(value: &Value) -> Option<&str> {
    time_of(value).filter(|_| value.entry_text("by") == Some("human:owner"))
}

/// Whether `name` names a person, a group or a program as the Open Knowledge Format does:
/// `human:ann-lee`, or a program and its version, such as `scanner/2.1`.
pub(crate) fn is_actor(name: &str) -> bool {
    [':', '/'].into_iter().any(|mark| {
        name.split_once(mark)
            .is_some_and(|(kind, id)| !kind.is_empty() && !id.is_empty())
    }) && !name.contains(char::is_whitespace)
}

/// Whether `text` is a date as YYYY-MM-DD or a time as YYYY-MM-DDTHH:MM:SSZ that exists. Two of
/// them compare as text, because each time is in UTC.
pub(crate) fn is_time(text: &str) -> bool {
    let Some((date, time)) = text.split_once('T') else {
        return is_date(text);
    };
    let parts: Vec<&str> = time.strip_suffix('Z').unwrap_or("").split(':').collect();
    let is_below = |part: &str, limit: u8| {
        part.len() == 2
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u8>().is_ok_and(|number| number < limit)
    };
    is_date(date)
        && matches!(parts[..], [hour, minute, second]
            if is_below(hour, 24) && is_below(minute, 60) && is_below(second, 60))
}

/// The time that one line of a field block holds: a plain one, or the one of an act.
pub(crate) fn time_in(line: &str) -> Option<String> {
    let value = parse_line(line, 1).ok()?.value;
    match &value {
        Value::Text(text) => is_time(text).then(|| text.clone()),
        _ => time_of(&value).map(str::to_owned),
    }
}

/// Why a field block cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParseError {
    /// The line, counted from 1.
    pub line: usize,
    /// What is wrong, and what to do.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Reads the field block at the start of `text`.
///
/// A message never repeats the text of a line, because a rejected line may hold a secret.
pub(crate) fn parse(text: &str) -> Result<FrontMatter, ParseError> {
    if text.starts_with('\u{feff}') {
        return Err(ParseError {
            line: 1,
            message: "remove the byte order mark at the start of the file".to_owned(),
        });
    }
    // A last line without a line feed keeps a carriage return that `lines` does not remove.
    let mut lines = text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .enumerate();
    if !matches!(lines.next(), Some((_, "---"))) {
        return Err(ParseError {
            line: 1,
            message: "the file does not start with a field block; its first line must be `---`"
                .to_owned(),
        });
    }
    let mut fields: Vec<Field> = Vec::new();
    for (index, line) in lines {
        let number = index + 1;
        if line == "---" {
            return Ok(FrontMatter {
                fields,
                body_line: number + 1,
            });
        }
        let field = parse_line(line, number)?;
        if fields.iter().any(|known| known.key == field.key) {
            return Err(ParseError {
                line: number,
                message: format!("the field `{}` appears twice", field.key),
            });
        }
        fields.push(field);
    }
    Err(ParseError {
        line: 1,
        message: "the field block has no closing `---`".to_owned(),
    })
}

fn parse_line(line: &str, number: usize) -> Result<Field, ParseError> {
    let error = |message: String| ParseError {
        line: number,
        message,
    };
    if line.chars().any(is_forbidden) {
        return Err(error(
            "the line holds a tab or a control character, which a YAML reader rejects or changes"
                .to_owned(),
        ));
    }
    let Some((key, rest)) = line.split_once(':') else {
        return Err(error("the line is not a `key: value` line".to_owned()));
    };
    let name = short(key);
    let own = name != key;
    let is_foreign = !own && is_foreign_name(name);
    if !is_foreign && !is_key(name) {
        return Err(error(
            "a field name is lowercase letters and `_`, followed by `: `".to_owned(),
        ));
    }
    let value = if rest.is_empty() {
        Value::Empty
    } else if let Some(raw) = rest.strip_prefix(' ') {
        // YAML trims spaces only; Rust's trim would also remove a non-breaking space.
        parse_value(key, raw.trim_end_matches(' ')).map_err(error)?
    } else {
        return Err(error(format!("put a space after `{key}:`")));
    };
    Ok(Field {
        key: name.to_owned(),
        own,
        value,
        line: number,
    })
}

/// Characters that a YAML reader rejects, reads as a line break, or that hide in a value:
/// everything outside YAML's printable set, tabs, U+0085, U+2028, U+2029 and U+FEFF.
fn is_forbidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
        )
}

/// Whether `key` is a field name that every YAML reader reads as this same text.
pub(crate) fn is_key(key: &str) -> bool {
    // YAML 1.1 reads these keys as true, false or no value.
    const SPECIAL: [&str; 9] = ["y", "n", "yes", "no", "on", "off", "true", "false", "null"];
    let mut chars = key.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !SPECIAL.contains(&key)
}

/// Whether `key` is the name of a field of another program, such as `x-acme-owner`.
fn is_foreign_name(key: &str) -> bool {
    key.strip_prefix(EXTENSION).is_some_and(|rest| {
        let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
        !rest.is_empty() && rest.chars().all(is_part)
    })
}

fn parse_value(key: &str, raw: &str) -> Result<Value, String> {
    if raw.is_empty() {
        return Ok(Value::Empty);
    }
    if let Some(rest) = raw.strip_prefix('[') {
        let Some(inner) = rest.strip_suffix(']') else {
            return Err(format!("the list in `{key}` has no closing `]`"));
        };
        let inner = inner.trim_matches(' ');
        if inner.is_empty() {
            return Ok(Value::List(Vec::new()));
        }
        if key == SOURCES {
            let maps = list_items(inner).into_iter();
            let maps = maps.map(|item| map(key, item.trim_matches(' ')));
            return maps.collect::<Result<Vec<_>, _>>().map(Value::Maps);
        }
        return list_items(inner)
            .into_iter()
            .map(|item| item.trim_matches(' '))
            .map(|item| list_item(key, item))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List);
    }
    if [VERIFIED, GENERATED, USAGE_WINDOW].contains(&key) && raw.starts_with('{') {
        return map(key, raw);
    }
    if raw.starts_with('"') {
        let inner = quoted(key, raw)?;
        // The README counts a field with no value as missing, and quotes add no value.
        return Ok(if inner.trim().is_empty() {
            Value::Empty
        } else {
            Value::Text(inner.to_owned())
        });
    }
    if is_bad_date(raw) {
        return Err(bad_date_message(key));
    }
    match plain_problem(raw) {
        // A value of only white space, such as a non-breaking space, counts as missing.
        None if raw.trim().is_empty() => Ok(Value::Empty),
        None => Ok(Value::Text(raw.to_owned())),
        Some(reason) => Err(format!(
            "put the value of `{key}` in double quotes, because a YAML reader {reason}"
        )),
    }
}

/// Reads a flow map, which is no block of several lines, so that a field stays one line.
fn map(key: &str, raw: &str) -> Result<Value, String> {
    let Some(inner) = raw
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return Err(format!(
            "`{key}` holds no map, such as `{{ name: value }}`, or one without its closing `}}`"
        ));
    };
    let mut entries: Vec<(String, Value)> = Vec::new();
    for item in list_items(inner) {
        let entry = item.trim_matches(' ').split_once(": ");
        let Some((name, value)) = entry.filter(|(name, _)| is_key(name) || is_foreign_name(name))
        else {
            return Err(format!(
                "the map in `{key}` holds something else than `name: value` parts with commas between them"
            ));
        };
        if entries.iter().any(|(known, _)| known == name) {
            return Err(format!("the map in `{key}` holds a name twice"));
        }
        let value = value.trim_matches(' ');
        let is_number = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
        let value = if name == USAGE_WINDOW {
            map(name, value)?
        } else if name == USAGE_COUNT && is_number {
            Value::Text(value.to_owned())
        } else {
            Value::Text(list_item(key, value)?)
        };
        entries.push((name.to_owned(), value));
    }
    Ok(Value::Map(entries))
}

/// The items of a flow list or map, split at each comma outside double quotes and inner maps, so
/// `["Doe, Jane", Jane]` holds two items. A quote opens only at the start of a value, as in YAML.
fn list_items(inner: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut start = 0;
    let mut in_quote = false;
    let mut depth = 0_usize;
    for (index, c) in inner.char_indices() {
        match c {
            '"' if in_quote || starts_value(&inner[start..index]) => in_quote = !in_quote,
            '{' if !in_quote => depth += 1,
            '}' if !in_quote => depth = depth.saturating_sub(1),
            ',' if !in_quote && depth == 0 => {
                items.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    items.push(&inner[start..]);
    items
}

/// Whether a value starts after this part of a flow list or map.
fn starts_value(before: &str) -> bool {
    let before = before.trim_end_matches(' ');
    before.is_empty() || before.ends_with([':', ',', '{'])
}

fn list_item(key: &str, item: &str) -> Result<String, String> {
    if item.starts_with('"') {
        let inner = quoted(key, item)?;
        if inner.trim().is_empty() {
            return Err(format!("the list in `{key}` has an empty item"));
        }
        return Ok(inner.to_owned());
    }
    if item.is_empty() {
        return Err(format!("the list in `{key}` has an empty item"));
    }
    if item.contains(['[', ']', '{', '}', '?']) || item.trim().is_empty() {
        return Err(format!(
            "a list item in `{key}` may not hold `[`, `]`, `{{`, `}}` or `?`, or only white space"
        ));
    }
    if is_bad_date(item) {
        return Err(bad_date_message(key));
    }
    match plain_problem(item) {
        None => Ok(item.to_owned()),
        Some(reason) => Err(format!(
            "put the list item in `{key}` in double quotes, because a YAML reader {reason}"
        )),
    }
}

fn quoted<'a>(key: &str, raw: &'a str) -> Result<&'a str, String> {
    let Some(inner) = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return Err(format!("a quoted value in `{key}` has no closing `\"`"));
    };
    if inner.contains(['"', '\\']) {
        return Err(format!(
            "a quoted value in `{key}` may not hold `\"` or `\\`"
        ));
    }
    Ok(inner)
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    // YAML 1.2 core numbers, plus the YAML 1.1 forms that older readers still apply:
    // underscores, binary, and base 60 such as `12:30`.
    Regex::new(concat!(
        r"^(?:[-+]?(?:[0-9][0-9_]*(?:\.[0-9_]*)?|\.[0-9_]+)(?:[eE][-+]?[0-9]+)?",
        r"|[-+]?0x[0-9a-fA-F_]+|[-+]?0o[0-7_]+|[-+]?0b[01_]+",
        r"|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+(?:\.[0-9_]*)?",
        r"|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN))$",
    ))
    .expect("a valid pattern")
});

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
    // The YAML 1.1 timestamp form, which older readers turn into a date or a date and time.
    Regex::new(concat!(
        r"^[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}",
        r"(?:(?:[Tt]|[ \t]+)[0-9]{1,2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]*)?",
        r"(?:[ \t]*(?:Z|[-+][0-9]{1,2}(?::[0-9]{2})?))?)?$",
    ))
    .expect("a valid pattern")
});

/// Whether `value` has the form of a date, which a YAML reader turns into one, without being a
/// date that exists in the form `YYYY-MM-DD`. A YAML reader rejects `2026-02-30`.
fn is_bad_date(value: &str) -> bool {
    TIMESTAMP.is_match(value) && !value.contains([':', ' ', 't', 'T']) && !is_date(value)
}

fn bad_date_message(key: &str) -> String {
    format!(
        "`{key}` holds a date that does not exist or is not written YYYY-MM-DD, which a YAML reader rejects"
    )
}

/// Why a YAML reader does not read `value` unquoted as this same text, if it does not.
///
/// A date such as `2026-12-20` stays allowed: YAML 1.1 reads it as a date, which prints the same.
fn plain_problem(value: &str) -> Option<&'static str> {
    const BAD_START: [char; 20] = [
        '#', '&', '*', '!', '|', '>', '\'', '%', '@', '`', '{', '}', '[', ']', '"', ',', '?', ':',
        '-', ' ',
    ];
    const NULLS: [&str; 4] = ["~", "null", "Null", "NULL"];
    const BOOLS: [&str; 22] = [
        "true", "True", "TRUE", "false", "False", "FALSE", "yes", "Yes", "YES", "no", "No", "NO",
        "on", "On", "ON", "off", "Off", "OFF", "y", "Y", "n", "N",
    ];
    if value.is_empty()
        || value == "="
        || value == "<<"
        || value.starts_with(BAD_START)
        || value.ends_with([':', ' '])
        || value.contains(": ")
        || value.contains(" #")
    {
        Some("reads it as something else, or rejects it")
    } else if NULLS.contains(&value) {
        Some("reads it as no value")
    } else if BOOLS.contains(&value) {
        Some("reads it as true or false")
    } else if NUMBER.is_match(value) {
        Some("reads it as a number")
    } else if TIMESTAMP.is_match(value) && !is_date(value) {
        Some("reads it as a date and time")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::{Field, FrontMatter, Value, parse};

    fn field(key: &str, value: Value, line: usize) -> Field {
        Field {
            key: key.to_owned(),
            own: false,
            value,
            line,
        }
    }

    #[test]
    fn reads_each_value_form() {
        let text = "---\ntitle: Jane Doe\nsummary: \"Rust: a note\"\naliases: []\nnames: [\"Doe, Jane\", Jane]\nrests_on: [people/a.md, facts/b.md]\nverified:\nupdated: \n---\nBody\n";
        assert_eq!(
            parse(text),
            Ok(FrontMatter {
                fields: vec![
                    field("title", Value::Text("Jane Doe".to_owned()), 2),
                    field("summary", Value::Text("Rust: a note".to_owned()), 3),
                    field("aliases", Value::List(vec![]), 4),
                    field(
                        "names",
                        Value::List(vec!["Doe, Jane".to_owned(), "Jane".to_owned()]),
                        5
                    ),
                    field(
                        "rests_on",
                        Value::List(vec!["people/a.md".to_owned(), "facts/b.md".to_owned()]),
                        6
                    ),
                    field("verified", Value::Empty, 7),
                    field("updated", Value::Empty, 8),
                ],
                body_line: 10,
            })
        );
    }

    #[test]
    fn a_quoted_item_after_a_comma_keeps_its_comma() {
        let text = "---\naliases: [a, \"b, c\"]\n---\n";
        assert_eq!(
            parse(text).map(|fm| fm.fields[0].value.clone()),
            Ok(Value::List(vec!["a".to_owned(), "b, c".to_owned()]))
        );
    }

    #[test]
    fn a_quote_inside_a_plain_list_item_is_text() {
        let text = "---\naliases: [Doe\"x, y\"]\n---\n";
        assert_eq!(
            parse(text).map(|fm| fm.fields[0].value.clone()),
            Ok(Value::List(vec!["Doe\"x".to_owned(), "y\"".to_owned()]))
        );
    }

    #[test]
    fn rejects_lines_that_yaml_reads_differently() {
        let cases = [
            ("title: Rust: a note", 2),
            ("title: note # aside", 2),
            ("title: - item", 2),
            ("title: 'single'", 2),
            ("title: \"open", 2),
            ("title: \"has \\ backslash\"", 2),
            ("rests_on: [a.md", 2),
            ("rests_on: [a.md, ]", 2),
            ("aliases: [\"Doe, Jane]", 2),
            ("Title: Upper", 2),
            ("title:no space", 2),
            ("no colon here", 2),
            ("", 2),
        ];
        for (line, expected) in cases {
            let text = format!("---\n{line}\n---\n");
            let result = parse(&text);
            assert_eq!(
                result.as_ref().map_err(|e| e.line),
                Err(expected),
                "input {line:?} gave {result:?}"
            );
        }
    }

    #[test]
    fn rejects_values_that_yaml_reads_as_another_type_or_rejects() {
        let lines = [
            "title: null",
            "title: ~",
            "title: NULL",
            "summary: true",
            "summary: False",
            "summary: yes",
            "summary: off",
            "title: 2026",
            "title: -5",
            "title: 1e3",
            "title: 1.5",
            "title: .5",
            "title: 0x1F",
            "title: 0o17",
            "title: 0b101",
            "title: 1_000",
            "title: 12:30",
            "title: .inf",
            "title: .NaN",
            "aliases: [null]",
            "aliases: [a, 2026]",
            "aliases: [a{b}]",
            "aliases: [a}b]",
            "aliases: [a]b]",
            "aliases: [x:]",
            "aliases: [a, \"\"]",
            "title: x:",
            "title: a\tb",
            "title: a\u{1}b",
            "title: a\u{7f}b",
            "title: a\rtype",
            "title: a\u{85}b",
            "title: a\u{2028}b",
            "title: a\u{2029}b",
            "title: a\u{feff}b",
            "title: a\u{fffe}",
            "title: a\u{ffff}",
            "title: Null",
            "title: 1:30.5",
            "title: +0x1F",
            "title: +0b1",
            "title: +0o17",
            "title: ._5",
            "title: +._5",
            "title: ._",
            "title: +0x_",
            "title: =",
            "title: <<",
            "aliases: [=]",
            "aliases: [<<]",
            "title: 2026-13-45",
            "title: 2026-02-30",
            "aliases: [2026-13-45]",
            "title: 2026-12-20T10:00:00Z",
            "title: 2026-12-20 10:00:00",
            "title: 2026-12-20t10:00:00",
            "title: 2026-12-20  10:00:00",
            "title: 2026-12-20T10:00:00 +01:00",
            "title: 2026-1-5",
            "title: \"a\"\u{a0}",
            "title: [a]\u{a0}",
            "aliases: [a?b]",
            "aliases: [a, \u{a0}]",
            "on: x",
            "yes: x",
            "null: x",
            "1title: x",
        ];
        for line in lines {
            let text = format!("---\n{line}\n---\n");
            let result = parse(&text);
            assert_eq!(
                result.as_ref().map_err(|e| e.line),
                Err(2),
                "input {line:?} gave {result:?}"
            );
        }
    }

    #[test]
    fn reads_values_that_look_like_other_types_but_are_text() {
        let cases = [
            ("title: 2026-12-20", Value::Text("2026-12-20".to_owned())),
            ("title: v1.2.3", Value::Text("v1.2.3".to_owned())),
            ("title: \"2026\"", Value::Text("2026".to_owned())),
            ("title: \"null\"", Value::Text("null".to_owned())),
            ("title: nullable", Value::Text("nullable".to_owned())),
            ("title: \"\"", Value::Empty),
            ("title: \"  \"", Value::Empty),
            (
                "aliases: [\"2026\", a:b]",
                Value::List(vec!["2026".to_owned(), "a:b".to_owned()]),
            ),
            ("sha256: abc", Value::Text("abc".to_owned())),
            ("title: Jane\u{a0}", Value::Text("Jane\u{a0}".to_owned())),
            ("title: \u{a0}", Value::Empty),
            (
                "aliases: [\u{a0}a]",
                Value::List(vec!["\u{a0}a".to_owned()]),
            ),
            (
                "title: 2026-12-20 notes",
                Value::Text("2026-12-20 notes".to_owned()),
            ),
            ("title: nan", Value::Text("nan".to_owned())),
            ("title: \u{fdd0}", Value::Text("\u{fdd0}".to_owned())),
        ];
        for (line, expected) in cases {
            let key = line.split_once(':').map(|(key, _)| key).unwrap();
            let text = format!("---\n{line}\n---\n");
            assert_eq!(
                parse(&text).map(|fm| fm.fields),
                Ok(vec![field(key, expected.clone(), 2)]),
                "input {line:?}"
            );
        }
    }

    #[test]
    fn never_repeats_the_text_of_a_rejected_line() {
        for line in [
            "secret-token-text",
            "Secret: token-text",
            "title: token-text: more",
            "aliases: [token-text, {x}]",
            "title: \"token-text",
        ] {
            let text = format!("---\n{line}\n---\n");
            let error = parse(&text).unwrap_err();
            assert!(
                !error.message.contains("token-text"),
                "input {line:?} gave {error:?}"
            );
        }
    }

    #[test]
    fn reads_crlf_and_rejects_a_byte_order_mark() {
        assert_eq!(
            parse("---\r\ntitle: x\r\n---\r\n").map(|fm| fm.body_line),
            Ok(4)
        );
        assert_eq!(
            parse("---\r\ntitle: x\r\n---\r").map(|fm| fm.body_line),
            Ok(4)
        );
        let error = parse("\u{feff}---\ntitle: x\n---\n").unwrap_err();
        assert!(error.message.contains("byte order mark"), "{error:?}");
    }

    #[test]
    fn rejects_a_missing_or_unclosed_block() {
        assert_eq!(parse("title: x\n").map_err(|e| e.line), Err(1));
        assert_eq!(parse("").map_err(|e| e.line), Err(1));
        assert_eq!(parse("---\ntitle: x\n").map_err(|e| e.line), Err(1));
    }

    #[test]
    fn rejects_a_field_that_appears_twice() {
        assert_eq!(
            parse("---\ntitle: a\ntitle: b\n---\n").map_err(|e| e.line),
            Err(3)
        );
    }

    /// A small generator with a fixed seed, so that a failure repeats.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, bound: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(self.0 >> 33).unwrap() % bound
        }
    }

    #[test]
    fn written_fields_read_back_unchanged() {
        const WORDS: [&str; 8] = [
            "Jane",
            "Doe",
            "people/jane-doe.md",
            "2026-12-20",
            "æble",
            "a:b",
            "x#y",
            "Rust",
        ];
        let mut rng = Lcg(0x5EED);
        for round in 0..500 {
            let mut fields = Vec::new();
            let mut text = String::from("---\n");
            for index in 0..=rng.next(6) {
                let key = format!("field_{}", char::from(b'a' + u8::try_from(index).unwrap()));
                let words: Vec<&str> = (0..=rng.next(3)).map(|_| WORDS[rng.next(8)]).collect();
                let (written, value) = match rng.next(4) {
                    0 => (String::new(), Value::Empty),
                    1 => (words.join(" "), Value::Text(words.join(" "))),
                    2 => (
                        format!("\"{}: {}\"", words[0], words.join(" ")),
                        Value::Text(format!("{}: {}", words[0], words.join(" "))),
                    ),
                    _ => (
                        format!("[{}]", words.join(", ")),
                        Value::List(words.iter().map(|w| (*w).to_owned()).collect()),
                    ),
                };
                if written.is_empty() {
                    writeln!(text, "{key}:").unwrap();
                } else {
                    writeln!(text, "{key}: {written}").unwrap();
                }
                fields.push(field(&key, value, index + 2));
            }
            text.push_str("---\n");
            let body_line = fields.len() + 3;
            assert_eq!(
                parse(&text),
                Ok(FrontMatter { fields, body_line }),
                "round {round}, input:\n{text}"
            );
        }
    }
}
