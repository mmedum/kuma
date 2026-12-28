//! `kuma kinds`: describes the kinds.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use crate::check;
use crate::commands::output::fail;
use crate::page::defaults::{self, State};
use crate::page::kinds::{FieldType, Kind, Lines, Target};
use crate::store::location::{self, Env};

/// The texts, fields and sections of a kind, and how it relates to the defaults, for Claude.
pub(crate) fn describe(kind: &Kind) -> String {
    let mut out = String::new();
    let form = if kind.page { "page" } else { "single item" };
    let _ = writeln!(out, "## {}", kind.name);
    let _ = writeln!(out);
    let _ = writeln!(out, "- Folder: `{}/`, one {form} per file", kind.folder);
    let _ = writeln!(out, "- What: {}", kind.what);
    let _ = writeln!(out, "- When: {}", kind.when);
    let _ = writeln!(out, "- File name: {}", kind.name_rule);
    let mut fields: Vec<String> = Vec::new();
    if kind.status {
        fields.push("`status` (required)".to_owned());
    }
    if kind.verified {
        fields.push("`verified` (date; required when `status` is `current`)".to_owned());
    }
    for (key, field) in &kind.fields {
        let mut parts = vec![
            match field.field_type {
                FieldType::Text => "text",
                FieldType::Date => "date",
                FieldType::Path => "path",
                FieldType::Sha256 => "SHA-256",
            }
            .to_owned(),
        ];
        if field.list {
            parts.push("list".to_owned());
        }
        if field.required {
            parts.push("required".to_owned());
        }
        if !field.values.is_empty() {
            parts.push(format!("one of {}", field.values.join(", ")));
        }
        if field.field_type == FieldType::Path {
            parts.push(match &field.target {
                Target::Item => "to any item".to_owned(),
                Target::Same => format!("to a {}", kind.name),
                Target::Page => "to a page".to_owned(),
                Target::Raw => "to a raw file".to_owned(),
                Target::Kind(name) => format!("to a {name}"),
            });
        }
        fields.push(format!("`{key}` ({})", parts.join("; ")));
    }
    let _ = writeln!(
        out,
        "- Fields beyond the common ones: {}",
        if fields.is_empty() {
            "none".to_owned()
        } else {
            fields.join(", ")
        }
    );
    for section in &kind.sections {
        let lines = match section.lines {
            Lines::Free => String::new(),
            Lines::Linked => " (linked text)".to_owned(),
            Lines::Dated if section.due => {
                " (dated lines; the date is the day of the next look)".to_owned()
            }
            Lines::Dated => " (dated lines)".to_owned(),
            Lines::Commitments => " (commitments)".to_owned(),
        };
        let _ = writeln!(
            out,
            "- Section \"{}\"{lines}: {}",
            section.name, section.about
        );
    }
    let state = match defaults::state(kind) {
        State::Own => "made in this store".to_owned(),
        State::Current => "the latest default, unedited".to_owned(),
        State::Older { revision, latest } => format!(
            "from default revision {revision}; revision {latest} is newer, so compare the two and propose the update to the owner"
        ),
        State::Edited { revision } => format!("edited from default revision {revision}"),
        State::Unknown => {
            "the stamp names a default that this kuma does not know; a newer kuma may".to_owned()
        }
    };
    let _ = writeln!(out, "- Default: {state}");
    out
}

/// Prints each kind.
pub(crate) fn run(flag: Option<&Path>, env: &Env) -> ExitCode {
    let (store, kinds) = match location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| match check::load_kinds(&store) {
            Ok(kinds) => Ok((store, kinds)),
            Err(error) => Err(error.to_string()),
        }) {
        Ok(opened) => opened,
        Err(message) => return fail("kuma kinds", &message),
    };
    for kind in &kinds.kinds {
        println!("{}", describe(kind));
    }
    for finding in check::kind_findings(&store, &kinds) {
        eprintln!("{finding}");
    }
    if kinds.findings.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
