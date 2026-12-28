//! The files of a store and where each one sits.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use crate::page::kinds::{self, Kind, Kinds};

/// Every file in the store except hidden files and folders, as paths from the store root, sorted.
/// Hidden entries, such as `.git/`, `.kuma.toml` or an editor's swap file, are no part of the
/// items.
pub(crate) fn files(store: &Path) -> io::Result<Vec<PathBuf>> {
    walk(store, false)
}

/// Every hidden file in the store and every file in a hidden folder, as paths from the store
/// root, sorted. `.git` is left out, because git commits nothing under that name.
pub(crate) fn hidden_files(store: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = walk(store, true)?;
    files.retain(|file| is_hidden(file));
    Ok(files)
}

/// Whether a hidden file or folder is gone or refuses to be read. Git can commit neither, and a
/// save checks its own copy, so the check skips it.
pub(crate) fn is_out_of_reach(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
    )
}

/// Whether a path from the store root names a hidden file or a file in a hidden folder.
pub(crate) fn is_hidden(relative: &Path) -> bool {
    relative
        .iter()
        .any(|name| name.as_encoded_bytes().starts_with(b"."))
}

/// A path from the store root with `/` between its parts, also on Windows. The store and its
/// history hold such paths, so every machine must write them in one form.
pub(crate) fn portable(relative: &Path) -> PathBuf {
    if cfg!(windows)
        && let Some(text) = relative.to_str()
    {
        PathBuf::from(text.replace('\\', "/"))
    } else {
        relative.to_path_buf()
    }
}

/// Every file in the folder, hidden ones only with `hidden`, as paths from there, sorted.
pub(crate) fn walk(store: &Path, hidden: bool) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![store.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Err(error) if hidden && is_out_of_reach(&error) => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            // The type of the entry itself: a symlink to a folder is not followed.
            let is_dir = entry.file_type()?.is_dir();
            let path = entry.path();
            let relative = portable(path.strip_prefix(store).unwrap_or(&path));
            if is_hidden(&relative) && (!hidden || relative.iter().any(|name| name == ".git")) {
                continue;
            }
            if is_dir {
                folders.push(path);
            } else {
                files.push(relative);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Whether a path names a markdown file, which ends in `.md` in lowercase.
pub(crate) fn is_markdown(relative: &Path) -> bool {
    relative.extension().is_some_and(|ext| ext == "md")
}

/// Whether a file that is not markdown sits where raw files belong: directly in `sources/`.
pub(crate) fn is_raw_place(relative: &Path) -> bool {
    matches!(names(relative).as_slice(), ["sources", _])
}

fn names(relative: &Path) -> Vec<&str> {
    relative
        .components()
        .map(|part| match part {
            Component::Normal(name) => name.to_str().unwrap_or(""),
            _ => "",
        })
        .collect()
}

/// Where a file sits in the store, which decides the rules that apply to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// `hot.md`, the core.
    Core,
    /// `erased.md`, the topics that the owner asked Claude to forget.
    Erased,
    /// `unsettled.md`, what Claude has to settle after a join.
    Unsettled,
    /// An item directly in the folder of a kind: the index of the kind in [`Kinds::kinds`].
    Item(usize),
    /// A file in `kinds/`.
    KindFile,
    /// A markdown file directly in a folder that no kind declares.
    NoKind,
    /// Anywhere else.
    Misplaced,
}

/// Whether a path from the store root lies in `kinds/`.
pub(crate) fn is_kind_file(relative: &Path) -> bool {
    names(relative).first() == Some(&kinds::FOLDER)
}

/// The place of a file, given its path from the store root and the kinds of the store.
pub(crate) fn place(relative: &Path, kinds: &Kinds) -> Place {
    if is_kind_file(relative) {
        return Place::KindFile;
    }
    if !is_markdown(relative) {
        return Place::Misplaced;
    }
    match names(relative).as_slice() {
        ["hot.md"] => Place::Core,
        ["erased.md"] => Place::Erased,
        [UNSETTLED] => Place::Unsettled,
        [folder, _] => kinds
            .kinds
            .iter()
            .position(|kind| kind.folder == *folder)
            .map_or(Place::NoKind, Place::Item),
        _ => Place::Misplaced,
    }
}

/// The kind of the item at a path from the store root; `None` for any other file.
pub(crate) fn kind_of<'a>(relative: &Path, kinds: &'a Kinds) -> Option<&'a Rc<Kind>> {
    match place(relative, kinds) {
        Place::Item(index) => kinds.kinds.get(index),
        _ => None,
    }
}

/// The file at the root of a store that marks the folder as a store.
pub(crate) const STORE_FILE: &str = ".kuma.toml";

/// The list of what Claude has to settle after a join of two sides.
pub(crate) const UNSETTLED: &str = "unsettled.md";

/// The store format that this kuma reads and writes.
pub(crate) const STORE_FORMAT: i64 = 1;

/// Removes `.` and `..` without reading the file system, so that a missing path still resolves.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// `path`, read from the store root, as a plain path from there, which is empty for the root itself.
/// `None` when it lies outside the store.
pub(crate) fn from_root(store: &Path, path: &Path) -> Option<PathBuf> {
    let root = normalize(store);
    let full = normalize(&root.join(path));
    // The store can be named by a symlink, and the file by its real path.
    let relative = full
        .strip_prefix(&root)
        .or_else(|_| full.strip_prefix(real_path(&root)));
    relative.ok().map(portable)
}

/// The `store_format` that the text of a `.kuma.toml` names, if it can be read.
pub(crate) fn format_of(text: &str) -> Option<i64> {
    text.parse::<toml::Table>()
        .ok()?
        .get("store_format")?
        .as_integer()
}

/// The path of a folder without symlinks, in the form that a person types and git reads.
pub(crate) fn real_path(folder: &Path) -> PathBuf {
    let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    // On Windows, `canonicalize` writes `\\?\` before the drive.
    match real.to_str().and_then(|real| real.strip_prefix(r"\\?\")) {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => PathBuf::from(plain),
        _ => real,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Place, place, portable};
    use crate::page::defaults;
    use crate::page::kinds;

    #[test]
    fn a_backslash_is_a_separator_on_windows_only() {
        let expected = if cfg!(windows) { "a/b.md" } else { "a\\b.md" };
        // The text is compared, because Windows takes both separators for one path.
        assert_eq!(portable(Path::new("a\\b.md")).to_str(), Some(expected));
    }

    #[test]
    fn places_follow_the_folders() {
        let kinds = kinds::load(&defaults::files());
        let index = |name: &str| {
            Place::Item(
                kinds
                    .kinds
                    .iter()
                    .position(|kind| kind.name == name)
                    .unwrap(),
            )
        };
        let cases = [
            ("hot.md", Place::Core),
            ("erased.md", Place::Erased),
            ("unsettled.md", Place::Unsettled),
            ("log/laptop/2026-12-20-a.md", Place::Misplaced),
            ("people/jane-doe.md", index("person")),
            ("history/people-jane-doe-1.md", index("history")),
            ("people/jane/doe.md", Place::Misplaced),
            ("log/2026-12-20-a.md", Place::NoKind),
            ("log/laptop/old/2026-12-20-a.md", Place::Misplaced),
            ("people/jane-doe.MD", Place::Misplaced),
            ("notes/x.md", Place::NoKind),
            ("kinds/person.toml", Place::KindFile),
            ("kinds/person.md", Place::KindFile),
            ("log/x.md", Place::NoKind),
            ("x.md", Place::Misplaced),
        ];
        for (path, expected) in cases {
            assert_eq!(place(Path::new(path), &kinds), expected, "{path}");
        }
    }
}
