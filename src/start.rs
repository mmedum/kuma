//! `kuma start`: what Claude reads from the store when a session starts.
//!
//! A hook of Claude Code runs it, and Claude sees nothing of a hook that fails, so a problem is
//! part of the text and not an error.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use crate::answers::Version;
use crate::check;
use crate::front_matter::{self, Value};
use crate::items;
use crate::save;
use crate::store::{self, Place};

/// The most that Claude Code passes on from one hook, counted as JavaScript counts a text:
/// <https://code.claude.com/docs/en/hooks>.
const LIMIT: usize = 10_000;

/// The most paths that one line names.
const NAMED: usize = 10;

/// Which part of the text to print. Each has a hook of its own, because the limit is per hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// What needs attention, the forgotten topics and the core.
    Core,
    /// The kinds, and the title and path of every page.
    Index,
}

/// The text of one part, at most as long as a hook may print.
pub fn text(store_dir: &Path, part: Part) -> String {
    let result = match part {
        Part::Core => core(store_dir).map(|text| {
            let files = ["hot.md", "erased.md"].map(|name| store_dir.join(name));
            let rest = format!(
                "Read the rest in {} and {}.",
                files[0].display(),
                files[1].display()
            );
            fit(text, &rest)
        }),
        Part::Index => {
            index(store_dir).map(|text| fit(text, "Run `kuma kinds` and `kuma list` for the rest."))
        }
    };
    result.unwrap_or_else(|error| unavailable(&error.to_string()))
}

/// The text for a store that cannot be read.
pub fn unavailable(error: &str) -> String {
    format!(
        "Kuma, the owner's memory, cannot be read: {error}\nTell the owner once, and go on without it.\n"
    )
}

fn core(store_dir: &Path) -> Result<String, check::Error> {
    let kinds = check::load_kinds(store_dir)?;
    let mut proposals = 0;
    let mut proposed = Vec::new();
    let mut unreadable = Vec::new();
    for path in
        store::files(store_dir).map_err(|error| check::Error::Io(store_dir.to_path_buf(), error))?
    {
        if !matches!(store::place(&path, &kinds), Place::Item(_) | Place::NoKind) {
            continue;
        }
        let name = path.display().to_string();
        match read(store_dir, &path) {
            Some(text) if front_matter::parse(&text).is_ok() => {
                let count = Version::read(&text).proposals();
                if count > 0 {
                    proposals += count;
                    proposed.push(name);
                }
            }
            _ => unreadable.push(name),
        }
    }

    let mut out = format!(
        "# Kuma, the owner's memory\n\nThe store is {}.\n",
        store_dir.display()
    );
    let mut notes = Vec::new();
    if proposals > 0 {
        notes.push(format!(
            "{} for the owner's yes or no, in {}. Ask at a pause, and use none as a fact before.",
            count(proposals, "proposal waits", "proposals wait"),
            named(&proposed)
        ));
    }
    match save::unsaved(store_dir) {
        Ok(files) if files.is_empty() => {}
        Ok(files) => notes.push(format!(
            "{} not saved: {}. Another session may be at work there; if none is, save.",
            count(files.len(), "file is", "files are"),
            named(&files)
        )),
        Err(error) => notes.push(format!("Kuma cannot tell what is not saved: {error}")),
    }
    match save::unpushed(store_dir) {
        Ok(0) => {}
        Ok(commits) => notes.push(format!(
            "{} not pushed. The next save tries again.",
            count(commits, "save is", "saves are")
        )),
        Err(error) => notes.push(format!("Kuma cannot tell what is not pushed: {error}")),
    }
    if !unreadable.is_empty() {
        notes.push(format!(
            "{} not readable: {}. Run `kuma check`.",
            count(unreadable.len(), "item is", "items are"),
            named(&unreadable)
        ));
    }
    if !kinds.findings.is_empty() {
        notes.push("A file in `kinds/` breaks a rule. Run `kuma check`.".to_owned());
    }
    if !notes.is_empty() {
        out.push('\n');
    }
    for note in notes {
        let _ = writeln!(out, "- {note}");
    }

    // The core comes last, because only the last part is cut when the text is too long.
    match body(store_dir, "erased.md") {
        Some(topics) if topics.is_empty() => {}
        Some(topics) => {
            let _ = writeln!(
                out,
                "\n## Forgotten topics\n\nThe owner asked to forget these. Do not suggest them again.\n\n{topics}"
            );
        }
        None => out.push_str("\n`erased.md`, the forgotten topics, cannot be read.\n"),
    }
    match body(store_dir, "hot.md") {
        Some(core) if core.is_empty() => out.push_str("\nThe core page, `hot.md`, is empty.\n"),
        Some(core) => {
            let _ = writeln!(out, "\n## Core\n\n{core}");
        }
        None => out.push_str("\nThe core page, `hot.md`, cannot be read.\n"),
    }
    Ok(out)
}

fn index(store_dir: &Path) -> Result<String, check::Error> {
    let kinds = check::load_kinds(store_dir)?;
    let mut out = "# What Kuma holds\n\nRead a page before you answer about it. `kuma list` prints the other items too.\n\n## Kinds\n\n".to_owned();
    for kind in &kinds.kinds {
        let _ = writeln!(out, "- {}: {} When: {}", kind.name, kind.what, kind.when);
    }
    let mut pages = String::new();
    for path in
        store::files(store_dir).map_err(|error| check::Error::Io(store_dir.to_path_buf(), error))?
    {
        let Place::Item(position) = store::place(&path, &kinds) else {
            continue;
        };
        let Some(kind) = kinds.kinds.get(position).filter(|kind| kind.page) else {
            continue;
        };
        let Some(text) = read(store_dir, &path) else {
            continue;
        };
        let item = items::listed(path, Some(Rc::as_ref(kind)), &text);
        let mark = match item.status.as_str() {
            "-" | "current" => "",
            "proposed" => ", proposed",
            _ => continue,
        };
        let aliases = match front_matter::parse(&text)
            .ok()
            .and_then(|fm| fm.get("aliases").map(|field| field.value.clone()))
        {
            Some(Value::List(names)) if !names.is_empty() => {
                format!(", also {}", names.join(", "))
            }
            _ => String::new(),
        };
        let _ = writeln!(
            pages,
            "- {}{aliases} ({}, {}{mark})",
            item.title,
            item.kind,
            item.path.display()
        );
    }
    if !pages.is_empty() {
        let _ = write!(out, "\n## Pages\n\n{pages}");
    }
    Ok(out)
}

/// The text of a plain file of the store, if it can be read.
fn read(store_dir: &Path, path: &Path) -> Option<String> {
    let full = store_dir.join(path);
    if !fs::symlink_metadata(&full).ok()?.is_file() {
        return None;
    }
    fs::read_to_string(full).ok()
}

/// The text below the field block of a file, without the empty lines around it.
fn body(store_dir: &Path, name: &str) -> Option<String> {
    let text = read(store_dir, Path::new(name))?;
    let fields = front_matter::parse(&text).ok()?;
    let lines: Vec<&str> = text.lines().skip(fields.body_line - 1).collect();
    Some(lines.join("\n").trim().to_owned())
}

fn count(number: usize, one: &str, more: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { more })
}

fn named(paths: &[String]) -> String {
    let shown = paths[..paths.len().min(NAMED)].join(", ");
    if paths.len() > NAMED {
        format!("{shown} and {} more", paths.len() - NAMED)
    } else {
        shown
    }
}

/// The text, or its first whole lines after a line that says how to read the rest.
fn fit(text: String, rest: &str) -> String {
    let length = |text: &str| text.encode_utf16().count();
    if length(&text) <= LIMIT {
        return text;
    }
    let mut out =
        format!("This text is cut, because a hook may print {LIMIT} characters. {rest}\n\n");
    let mut used = length(&out);
    for line in text.split_inclusive('\n') {
        used += length(line);
        if used > LIMIT {
            break;
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn a_text_is_cut_at_a_line_once_it_passes_the_limit() {
        // Each character outside the basic plane counts as two.
        let line = format!("{}\n", "😀".repeat(49) + "a");
        let full = line.repeat(100);
        assert_eq!(fit(full.clone(), "Rest."), full);
        let cut = fit(full + "\n", "Rest.");
        assert!(cut.encode_utf16().count() <= 10_000);
        assert_eq!(
            cut.lines().next(),
            Some("This text is cut, because a hook may print 10000 characters. Rest.")
        );
        assert!(cut.ends_with(&line));
        assert_eq!(cut.matches(&line).count(), 99);
    }
}
