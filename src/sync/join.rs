//! Joins two versions of a store, with the last version that both share as the reference. It gets three
//! lists of files and makes one; it runs no git and reads no history.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::check::never;
use crate::page::document::Document;
use crate::page::files::{self, STORE_FILE, UNSETTLED};
use crate::page::kinds::{self, Kinds, Lines};
use crate::page::parts::Page;
use crate::sync::lines::{self, Facts, Notes, Pages};
use crate::sync::rename;

/// A file of one version of the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct File {
    /// The mode and the object of git; `None` for a text that the join wrote.
    pub(crate) entry: Option<String>,
    /// The text, when the join reads the file.
    pub(crate) text: Option<String>,
}

impl File {
    pub(crate) fn written(text: String) -> File {
        File {
            entry: None,
            text: Some(text),
        }
    }
}

/// The files of one version, as paths from the store root.
pub(crate) type Tree = BTreeMap<PathBuf, File>;

/// The result of a join.
#[derive(Debug)]
pub(crate) struct Joined {
    /// Every file of the joined store.
    pub(crate) files: Tree,
    /// What Claude has to settle. `unsettled.md` holds a line for each.
    pub(crate) notes: Notes,
    /// The other pages that both sides changed.
    pub(crate) both: BTreeSet<PathBuf>,
}

const FILE_FORGOTTEN: &str =
    "one side deleted this file when it forgot something, and the other changed it; it is gone";
const FILE_DELETED: &str = "one side deleted this file, and the other changed it; it stays";
const FILE_CHANGED: &str = "both sides changed this file; the version on the remote stays, and the other one is in the git history";

/// The text of an `unsettled.md` without a line.
const EMPTY: &str = "---\ntitle: Unsettled\n---\n";

/// Whether the join reads the text of this file.
pub(crate) fn is_read(path: &Path) -> bool {
    path == Path::new(STORE_FILE) || files::is_kind_file(path) || is_page(path)
}

fn is_page(path: &Path) -> bool {
    files::is_markdown(path) && !files::is_hidden(path) && !files::is_kind_file(path)
}

/// Joins `this` with `other`, the version on the remote.
pub(crate) fn join(old: &Tree, this: &Tree, other: &Tree) -> Joined {
    let mut notes = Notes::new();
    let forgot = [this, other].map(|side| topics(side) > topics(old));
    let mut files = Tree::new();
    let kind_files: BTreeSet<&PathBuf> = [this, other].into_iter().flat_map(Tree::keys).collect();
    for path in kind_files
        .into_iter()
        .filter(|path| files::is_kind_file(path))
    {
        let versions = [old, this, other].map(|files| files.get(path));
        let file = whole(path, versions, forgot, &mut notes);
        files.extend(file.map(|file| (path.clone(), file)));
    }
    let kinds = kinds_in(&files);
    let this = &rename::free(&kinds, old, this, other, &mut notes);

    let mut pages = [Pages::new(), Pages::new(), Pages::new()];
    let mut both = BTreeSet::new();
    let paths: BTreeSet<&PathBuf> = [this, other].into_iter().flat_map(Tree::keys).collect();
    for path in [old, this, other]
        .into_iter()
        .flat_map(Tree::keys)
        .collect::<BTreeSet<_>>()
    {
        let versions = [old, this, other].map(|files| files.get(path));
        if files::is_kind_file(path) {
            continue;
        }
        if versions[0] == versions[1] && versions[0] == versions[2] {
            files.extend(versions[0].map(|file| (path.clone(), file.clone())));
        } else if let Some(read) = read(path, versions) {
            if versions[1] != versions[2] && versions[1..].iter().all(|side| *side != versions[0]) {
                both.insert(path.clone());
            }
            for (pages, page) in pages.iter_mut().zip(read) {
                pages.extend(page.map(|page| (path.clone(), page)));
            }
        } else if paths.contains(path) {
            let file = whole(path, versions, forgot, &mut notes);
            files.extend(file.map(|file| (path.clone(), file)));
        }
    }

    let order = |path: &Path, name: &str| {
        let section = files::kind_of(path, &kinds)?.section(name)?;
        (section.lines != Lines::Free).then_some(section.order)
    };
    let relations =
        |path: &Path, name: &str| files::kind_of(path, &kinds)?.relations(name).cloned();
    let elsewhere = |words: &[String]| {
        let same = files.iter().filter(|(path, _)| is_page(path));
        let mut pages =
            same.filter_map(|(path, file)| Some((path, Page::read(file.text.as_deref()?)?)));
        pages.any(|(path, page)| lines::states(path, &page, words))
    };
    let facts = Facts {
        forgot,
        order: &order,
        relations: &relations,
        elsewhere: &elsewhere,
    };
    let [old_pages, this_pages, other_pages] = &pages;
    let (texts, about_lines) = lines::join(old_pages, [this_pages, other_pages], &facts);
    for (path, text) in texts {
        files.extend(text.map(|text| (path, File::written(text))));
    }
    keep_raw_files(&mut files, &kinds, old, [this, other]);
    notes.extend(about_lines);
    both.retain(|path| files.contains_key(path) && !notes.iter().any(|note| note.0 == *path));
    note_down(&mut files, &notes);
    Joined { files, notes, both }
}

/// How many topics the owner asked to forget. A corrected topic is no new one.
fn topics(files: &Tree) -> usize {
    let text = files
        .get(Path::new("erased.md"))
        .and_then(|file| file.text.as_ref());
    let page = text.and_then(|text| Page::read(text));
    let blocks = page
        .iter()
        .flat_map(|page| &page.sections)
        .flat_map(|section| &section.blocks);
    blocks.filter(|block| block.starts_with("- ")).count()
}

fn kinds_in(files: &Tree) -> Kinds {
    let read = files
        .iter()
        .filter_map(|(path, file)| Some((path.as_path(), Some(file.text.as_deref()?))));
    kinds::load(read)
}

/// The versions of a page. `None` when the file is no page, or when one version cannot be read.
fn read(path: &Path, versions: [Option<&File>; 3]) -> Option<[Option<Page>; 3]> {
    if !is_page(path) {
        return None;
    }
    let mut pages = [None, None, None];
    for (page, file) in pages.iter_mut().zip(versions) {
        if let Some(file) = file {
            *page = Some(Page::read(file.text.as_deref()?)?);
        }
    }
    Some(pages)
}

/// The version of a file that is joined as a whole; `None` when it goes.
fn whole(
    path: &Path,
    [old, this, other]: [Option<&File>; 3],
    forgot: [bool; 2],
    notes: &mut Notes,
) -> Option<File> {
    let mut note = |reason: &str| {
        notes.insert((path.to_path_buf(), reason.to_owned()));
    };
    if this == other || other == old {
        return this.cloned();
    }
    if this == old {
        return other.cloned();
    }
    let taker = usize::from(this.is_some());
    let (Some(one), Some(two)) = (this, other) else {
        if forgot[taker] {
            note(FILE_FORGOTTEN);
            return None;
        }
        note(FILE_DELETED);
        return this.or(other).cloned();
    };
    let text = |file: &File| file.text.clone();
    if path == Path::new(STORE_FILE)
        && let (Some(one), Some(two)) = (text(one), text(two))
        && let Some(joined) = never::joined(old.and_then(text).as_deref(), &one, &two)
    {
        return Some(File::written(joined));
    }
    note(FILE_CHANGED);
    Some(two.clone())
}

/// Puts back the raw file of each source that stays although one side deleted it. The side that
/// still holds the raw file gives it.
fn keep_raw_files(files: &mut Tree, kinds: &Kinds, old: &Tree, sides: [&Tree; 2]) {
    let is_half_deleted = |path: &PathBuf| {
        old.contains_key(path) && sides.iter().any(|side| !side.contains_key(path))
    };
    let sources = files.iter().filter(|(path, _)| is_half_deleted(path));
    let raw_files = sources.filter_map(|(path, file)| {
        let source = Document::new(path.clone(), file.text.clone()?, true, kinds);
        let raw = rename::raw_of(&source).filter(|raw| !files::is_markdown(raw))?;
        let kept = sides.iter().find_map(|side| side.get(&raw))?;
        Some((raw, kept.clone()))
    });
    for (raw, kept) in raw_files.collect::<Vec<_>>() {
        files.entry(raw).or_insert(kept);
    }
}

/// Adds a line for each note to `unsettled.md`.
fn note_down(files: &mut Tree, notes: &Notes) {
    if notes.is_empty() {
        return;
    }
    let known = files
        .get(Path::new(UNSETTLED))
        .and_then(|file| file.text.clone());
    let known = known.unwrap_or_else(|| EMPTY.to_owned());
    let has_lines = known.lines().any(|line| line.starts_with("- "));
    let mut text = known.trim_end().to_owned();
    text.push_str(if has_lines { "\n" } else { "\n\n" });
    for (path, reason) in notes {
        let line = format!("- `{}`: {reason}.", path.display());
        if !known.lines().any(|known| known == line) {
            // Writing to a String cannot fail.
            let _ = writeln!(text, "{line}");
        }
    }
    files.insert(PathBuf::from(UNSETTLED), File::written(text));
}

#[cfg(test)]
mod tests;
