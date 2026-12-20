//! The files of a store and where each one sits.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::kinds::{self, Kinds};

/// Every file in the store except hidden files and folders, as paths from the store root, sorted.
/// Hidden entries, such as `.git/`, `.kuma.toml` or an editor's swap file, are no part of the
/// items.
pub fn files(store: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![store.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            // The type of the entry itself: a symlink to a folder is not followed.
            let is_dir = entry.file_type()?.is_dir();
            let path = entry.path();
            let relative = path.strip_prefix(store).unwrap_or(&path).to_path_buf();
            if path
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
            {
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
pub fn is_markdown(relative: &Path) -> bool {
    relative.extension().is_some_and(|ext| ext == "md")
}

/// Whether a file that is not markdown sits where raw files belong: directly in `sources/`.
pub fn is_raw_place(relative: &Path) -> bool {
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
pub enum Place {
    /// `hot.md`, the core.
    Core,
    /// `erased.md`, the topics that the owner asked Claude to forget.
    Erased,
    /// A file of the running record under `log/`.
    Log,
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
pub fn is_kind_file(relative: &Path) -> bool {
    names(relative).first() == Some(&kinds::FOLDER)
}

/// The place of a file, given its path from the store root and the kinds of the store.
pub fn place(relative: &Path, kinds: &Kinds) -> Place {
    if is_kind_file(relative) {
        return Place::KindFile;
    }
    if !is_markdown(relative) {
        return Place::Misplaced;
    }
    match names(relative).as_slice() {
        ["hot.md"] => Place::Core,
        ["erased.md"] => Place::Erased,
        ["log", _, _] => Place::Log,
        ["log", _] => Place::Misplaced,
        [folder, _] => kinds
            .kinds
            .iter()
            .position(|kind| kind.folder == *folder)
            .map_or(Place::NoKind, Place::Item),
        _ => Place::Misplaced,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Place, place};
    use crate::{defaults, kinds};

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
            ("log/laptop/2026-12-20-a.md", Place::Log),
            ("people/jane-doe.md", index("person")),
            ("history/people-jane-doe-1.md", index("history")),
            ("people/jane/doe.md", Place::Misplaced),
            ("log/2026-12-20-a.md", Place::Misplaced),
            ("log/laptop/old/2026-12-20-a.md", Place::Misplaced),
            ("people/jane-doe.MD", Place::Misplaced),
            ("notes/x.md", Place::NoKind),
            ("kinds/person.toml", Place::KindFile),
            ("kinds/person.md", Place::KindFile),
            ("log/x.md", Place::Misplaced),
            ("x.md", Place::Misplaced),
        ];
        for (path, expected) in cases {
            assert_eq!(place(Path::new(path), &kinds), expected, "{path}");
        }
    }
}
