//! The text of a new item: the template of its kind with the values and the relations in it.

use std::path::Path;

use crate::commands::new::{NewError, fields_of};
use crate::page::front_matter::{self, GENERATED, SOURCES, VERIFIED, Value};
use crate::page::kinds::Kind;
use crate::page::link;
use crate::store::files::Files;

/// The template with the values written into its field block. A field that the template lacks
/// goes at the end of the block.
pub(crate) fn fill(template: &str, values: &[(String, String)]) -> Result<String, NewError> {
    let mut lines: Vec<String> = template.lines().map(str::to_owned).collect();
    let Some(close) = lines
        .iter()
        .skip(1)
        .position(|line| line == "---")
        .map(|index| index + 1)
    else {
        return Err(NewError::Field(
            "the template has no field block".to_owned(),
        ));
    };
    let mut missing = Vec::new();
    for (key, value) in values {
        let line = render(key, value)?;
        match lines[1..close].iter().position(|existing| {
            existing
                .split_once(':')
                .is_some_and(|(name, _)| name == front_matter::written(key))
        }) {
            Some(index) => lines[index + 1] = line,
            None => missing.push(line),
        }
    }
    let tail = lines.split_off(close);
    lines.extend(missing);
    lines.extend(tail);
    Ok(lines.join("\n") + "\n")
}

/// A link for each path in the value of `--field`, with the title of its item. A path that names no
/// item is its own title, and the check then refuses the new item. `None` when the value holds
/// something else than paths.
pub(crate) fn links_to(files: &Files, kind: &Kind, value: &str) -> Option<Vec<String>> {
    // The name of a section can hold any letter, and that of a field cannot, so the value is read
    // under a name of its own.
    const PATHS: &str = "paths";
    let field = render(PATHS, value).ok()?;
    let fields = front_matter::parse(&format!("---\n{field}\n---\n")).ok()?;
    let from = Path::new(&kind.folder).join("new.md");
    let line_of = |path: &String| {
        let to = link::in_field(path)?;
        let title = fields_of(files, &to).and_then(|fields| Some(fields.text("title")?.to_owned()));
        let title = title.unwrap_or_else(|| to.display().to_string());
        Some(format!("- {}", link::to_file(&from, &to, &title)))
    };
    fields
        .get(PATHS)?
        .value
        .texts()
        .iter()
        .map(line_of)
        .collect()
}

/// The text with `relations` as lines at the end of the section, which it gets when it lacks it.
pub(crate) fn with_links(text: &str, section: &str, relations: &[String]) -> String {
    if relations.is_empty() {
        return text.to_owned();
    }
    let mut lines: Vec<&str> = text.lines().collect();
    let heading = format!("## {section}");
    let start = lines.iter().position(|line| *line == heading);
    let start = start.unwrap_or_else(|| {
        lines.extend(["", heading.as_str()]);
        lines.len() - 1
    });
    let below = lines[start + 1..].iter();
    let next = below.clone().position(|line| line.starts_with("## "));
    let end = next.map_or(lines.len(), |index| start + 1 + index);
    let last = lines[..end].iter().rposition(|line| !line.is_empty());
    let last = last.unwrap_or(start);
    let has_list = last > start && lines[last].starts_with("- ");
    let mut added: Vec<&str> = Vec::new();
    added.extend((!has_list).then_some(""));
    added.extend(relations.iter().map(String::as_str));
    added.extend(next.map(|_| ""));
    lines.splice(last + 1..end, added);
    lines.join("\n") + "\n"
}

/// The field line `key: value`, in double quotes when a YAML reader would read the plain value
/// as something else.
fn render(key: &str, value: &str) -> Result<String, NewError> {
    if value.contains(['\n', '\r']) {
        return Err(NewError::Field(format!("the value of `{key}` is one line")));
    }
    match key {
        VERIFIED => return Ok(format!("{key}: {}", front_matter::confirmed_at(value))),
        GENERATED => return Ok(format!("{key}: {}", front_matter::written_at(value))),
        // An address alone is one source.
        SOURCES if !value.is_empty() && !value.starts_with('[') => {
            return render(key, &format!("[{{ resource: \"{value}\" }}]"));
        }
        _ => {}
    }
    let name = front_matter::written(key);
    let reads_back = |line: &str| {
        front_matter::parse(&format!("---\n{line}\n---\n")).is_ok_and(|fm| {
            fm.get(key).is_some_and(|field| match &field.value {
                Value::Text(text) => text == value,
                Value::List(_) | Value::Maps(_) => value.starts_with('['),
                Value::Empty => value.is_empty(),
                Value::Map(_) => false,
            })
        })
    };
    let plain = format!("{name}: {value}");
    if reads_back(&plain) {
        return Ok(plain);
    }
    let quoted = format!("{name}: \"{value}\"");
    if reads_back(&quoted) {
        return Ok(quoted);
    }
    Err(NewError::Field(format!(
        "the value of `{key}` cannot be written in the field block; leave out `\"` and `\\`"
    )))
}
