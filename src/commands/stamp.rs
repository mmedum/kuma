//! The times that a save writes into an item: when its text last changed, and when the owner
//! confirmed it (D-67).

use std::path::Path;

use crate::check::compare::Version;
use crate::page::files;
use crate::page::front_matter::{self, FrontMatter, GENERATED, VERIFIED};
use crate::page::kind::Status;
use crate::page::kinds::Kinds;

/// The text of the item at `path` with its times, or `None` when they stand so already. `last` is its
/// text in the last commit, and `now` the time of the save.
///
/// An item that says the same keeps the time of its text, so that a link or an empty line renews
/// nothing. A confirmation stands only for what the owner stated: it is renewed when an item becomes
/// `stable` or its facts change, because both need the owner, and a claim or a proposal renews none.
pub(super) fn stamped(
    path: &Path,
    text: &str,
    last: Option<&str>,
    kinds: &Kinds,
    now: &str,
) -> Option<String> {
    let kind = files::kind_of(path, kinds)?;
    let fields = front_matter::parse(text).ok()?;
    let last = last.and_then(|last| Some((last, front_matter::parse(last).ok()?)));
    let kept = |key: &str| {
        let (last, before) = last.as_ref()?;
        line_of(last, before, key)
    };
    let version = |text| Version::of_file(path, text, Some(kinds));
    let says_same = last.as_ref().is_some_and(|(last, before)| {
        if kind.verified {
            version(text).says_same(&version(last))
        } else {
            is_same_page((text, &fields), (last, before))
        }
    });
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    let generated = kept(GENERATED)
        .filter(|_| says_same)
        .unwrap_or_else(|| format!("{GENERATED}: {}", front_matter::written_at(now)));
    set(&mut lines, &fields, GENERATED, &generated);
    if kind.verified {
        let is_stable = |fields: &FrontMatter| fields.status() == Some(Status::Stable);
        let is_confirmed = last.as_ref().is_some_and(|(last, before)| {
            is_stable(before) && version(text).states_same(&version(last))
        });
        let verified = if is_stable(&fields) {
            kept(VERIFIED)
                .filter(|_| is_confirmed)
                .unwrap_or_else(|| format!("{VERIFIED}: {}", front_matter::confirmed_at(now)))
        } else {
            // Nobody confirms an item that waits, so a time by hand goes away.
            kept(VERIFIED).unwrap_or_else(|| format!("{VERIFIED}:"))
        };
        set(&mut lines, &fields, VERIFIED, &verified);
    }
    let stamped = lines.concat();
    (stamped != text).then_some(stamped)
}

/// Whether two texts of a page are the same but for the stamp and empty lines. A page counts whole,
/// because its linked text needs no yes and says something.
fn is_same_page(
    (text, fields): (&str, &FrontMatter),
    (last, before): (&str, &FrontMatter),
) -> bool {
    let own = |text: &str, fields: &FrontMatter| -> Vec<String> {
        let stamp = fields.get(GENERATED).map(|field| field.line);
        let lines = text.lines().enumerate();
        lines
            .filter(|(index, line)| Some(index + 1) != stamp && !line.trim().is_empty())
            .map(|(_, line)| line.trim_end().to_owned())
            .collect()
    };
    own(text, fields) == own(last, before)
}

/// The line of a field as it stands in `text`, when it holds a time.
fn line_of(text: &str, fields: &FrontMatter, key: &str) -> Option<String> {
    let field = fields.get(key)?;
    front_matter::time_of(&field.value)?;
    text.lines().nth(field.line - 1).map(str::to_owned)
}

/// Writes the line of a field in its place. The check names a field that an item lacks.
fn set(lines: &mut [String], fields: &FrontMatter, key: &str, line: &str) {
    if let Some(field) = fields.get(key) {
        let old = &mut lines[field.line - 1];
        let end = if old.ends_with("\r\n") { "\r\n" } else { "\n" };
        *old = format!("{line}{end}");
    }
}
