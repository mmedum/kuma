//! `kuma kinds`: describes the kinds.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use crate::check;
use crate::commands::output::fail;
use crate::page::defaults::{self, State};
use crate::page::front_matter;
use crate::page::kinds::{FieldType, Kind, Lines, Relations, Section, Target};
use crate::store::files::Files;
use crate::store::location::{self, Env};

/// The texts, fields and sections of a kind, and how it relates to the defaults, for Claude.
pub(crate) fn describe(kind: &Kind) -> String {
    let form = if kind.page { "page" } else { "single item" };
    let fields = fields_of(kind);
    let mut out = format!("## {}\n\n", kind.name);
    let _ = writeln!(out, "- Folder: `{}/`, one {form} per file", kind.folder);
    let _ = writeln!(out, "- What: {}", kind.what);
    let _ = writeln!(out, "- When: {}", kind.when);
    let _ = writeln!(out, "- File name: {}", kind.name_rule);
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
        let _ = writeln!(
            out,
            "- Section \"{}\"{}: {}",
            section.name,
            lines_of(kind, section),
            section.about
        );
    }
    let _ = writeln!(out, "- Default: {}", default_of(kind));
    out
}

/// The fields that this kind adds to the common ones, each with what it takes.
fn fields_of(kind: &Kind) -> Vec<String> {
    let mut fields = Vec::new();
    if kind.status {
        fields.push("`status` (required)".to_owned());
    }
    if kind.verified {
        fields.push(
            "`verified` (who confirmed it and when; required when `status` is `stable`)".to_owned(),
        );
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
            parts.push(target_of(kind, &field.target));
        }
        fields.push(format!(
            "`{}` ({})",
            front_matter::written(key),
            parts.join("; ")
        ));
    }
    fields
}

/// The form of the lines in a section, in words.
fn lines_of(kind: &Kind, section: &Section) -> String {
    match section.lines {
        Lines::Free => String::new(),
        Lines::Linked => " (linked text)".to_owned(),
        Lines::Dated if section.due => {
            " (dated lines; the date is the day of the next look)".to_owned()
        }
        Lines::Dated => " (dated lines)".to_owned(),
        Lines::Commitments => " (commitments)".to_owned(),
        Lines::Relation => section
            .relations
            .as_ref()
            .map_or_else(String::new, |relations| links_of(kind, relations)),
    }
}

/// How the kind relates to the default that it was copied from, in words.
fn default_of(kind: &Kind) -> String {
    match defaults::state(kind) {
        State::Own => "made in this store".to_owned(),
        State::Current => "the latest default, unedited".to_owned(),
        State::Older { revision, latest } => format!(
            "from default revision {revision}; revision {latest} is newer, so compare the two and propose the update to the owner"
        ),
        State::Edited { revision } => format!("edited from default revision {revision}"),
        State::Unknown => {
            "the stamp names a default that this kuma does not know; a newer kuma may".to_owned()
        }
    }
}

/// What a path or a link of this kind may name, in words.
fn target_of(kind: &Kind, target: &Target) -> String {
    match target {
        Target::Item => "to any item".to_owned(),
        Target::Same => format!("to a {}", kind.name),
        Target::Page => "to a page".to_owned(),
        Target::Raw => "to a raw file".to_owned(),
        Target::Kind(name) => format!("to a {name}"),
    }
}

/// What a section of relations takes, in words.
fn links_of(kind: &Kind, relations: &Relations) -> String {
    let number = if relations.list { "links" } else { "one link" };
    let required = if relations.required { "; required" } else { "" };
    format!(
        " ({number} {}{required})",
        target_of(kind, &relations.target)
    )
}

/// Prints each kind.
pub(crate) fn run(flag: Option<&Path>, env: &Env) -> ExitCode {
    let files = match location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| Files::in_folder(&store, |_| true).map_err(|error| error.to_string()))
    {
        Ok(files) => files,
        Err(message) => return fail("kuma kinds", &message),
    };
    let kinds = files.kinds();
    for kind in &kinds.kinds {
        println!("{}", describe(kind));
    }
    for finding in check::kind_findings(&files) {
        eprintln!("{finding}");
    }
    if kinds.findings.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
