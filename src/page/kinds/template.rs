//! Checks the template of a kind.

use super::{FieldType, Kind, STALE_AFTER, TAGS, template_path, wrong_name};
use crate::page::body;
use crate::page::finding::{Finding, Rule, finding_at};
use crate::page::front_matter::{self, GENERATED, SOURCES, USAGE_WINDOW, VERIFIED, Value};
use crate::page::kind::{Origin, Status, is_date};

/// The findings on the template of a kind: what it holds must fit the kind, so that an item made
/// from it can pass the check.
pub(super) fn template_findings(kind: &Kind) -> Vec<Finding> {
    let Some(template) = &kind.template else {
        return Vec::new();
    };
    let path = template_path(&kind.name);
    let at = |line: usize, message: String| finding_at(&path, line, Rule::Template, message);
    let mut findings = Vec::new();
    let fm = match front_matter::parse(template) {
        Ok(fm) => fm,
        Err(error) => return vec![at(error.line, error.message)],
    };
    // A file with a type is an item to every reader of the Open Knowledge Format.
    let type_field = fm.get("type");
    if type_field.is_none_or(|field| field.value != Value::Empty) {
        findings.push(at(
            type_field.map_or(1, |field| field.line),
            "the template holds `type:` without a value, which `kuma new` fills in".to_owned(),
        ));
    }
    for field in &fm.fields {
        let key = field.key.as_str();
        if !kind.allows(key) {
            findings.push(at(
                field.line,
                format!("the kind `{}` has no field `{}`", kind.name, field.name()),
            ));
            continue;
        }
        if let Some(name) = field.right_name() {
            findings.push(at(field.line, wrong_name(&name)));
        }
        if let Some(problem) = template_value_problem(kind, key, &field.value) {
            findings.push(at(field.line, problem));
        }
    }
    for (index, line) in template.lines().enumerate() {
        if line.contains("<!--") {
            findings.push(at(
                index + 1,
                "a template holds no comments, because each item would copy them; put the guidance in the texts of the kind".to_owned(),
            ));
        }
    }
    for heading in body::below(template, &fm).headings {
        if heading.level == pulldown_cmark::HeadingLevel::H1 {
            findings.push(at(
                heading.line,
                "the title belongs in the `title` field; use `##` for a section".to_owned(),
            ));
        } else if heading.level == pulldown_cmark::HeadingLevel::H2
            && kind.section(&heading.text).is_none()
        {
            findings.push(at(
                heading.line,
                format!(
                    "the kind `{}` declares no section `{}`",
                    kind.name, heading.text
                ),
            ));
        }
    }
    findings
}

/// Why a value that a template fills in would break the check in every item, if it would.
fn template_value_problem(kind: &Kind, key: &str, value: &Value) -> Option<String> {
    let declared = kind.field(key);
    if key == VERIFIED && *value != Value::Empty {
        return front_matter::confirmation_time(value).is_none().then(|| {
            format!("the template fills `{key}` with a value that the kind does not allow")
        });
    }
    // An empty list is only a place for the values of an item.
    let is_empty = match value {
        Value::Empty => true,
        Value::List(items) => key == SOURCES && items.is_empty(),
        _ => false,
    };
    if [GENERATED, SOURCES, USAGE_WINDOW].contains(&key) && !is_empty {
        return Some(format!(
            "the template leaves `{key}` empty, because it says something about one item"
        ));
    }
    if key == STALE_AFTER && matches!(value, Value::List(_)) {
        return Some(format!("`{key}` holds one date or time, not a list"));
    }
    if key == TAGS && matches!(value, Value::Text(_)) {
        return Some(format!("`{key}` holds a list, such as `[a, b]`"));
    }
    let fits = |text: &str| match key {
        "type" | "title" | "description" => true,
        "status" => Status::parse(text).is_some(),
        "origin" => Origin::parse(text).is_some(),
        "created" => is_date(text),
        STALE_AFTER => front_matter::is_time(text),
        _ => declared.is_none_or(|declared| {
            (declared.field_type != FieldType::Date || is_date(text))
                && (declared.values.is_empty() || declared.values.iter().any(|v| v == text))
        }),
    };
    let mut values = value.texts().iter();
    values.find(|text| !fits(text)).map(|text| {
        format!(
            "the template fills `{}` with `{text}`, which the kind does not allow",
            front_matter::written(key)
        )
    })
}
