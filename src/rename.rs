//! Gives a new file of this machine the next free name when another machine pushed a different file
//! under the same one (D-50).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pulldown_cmark::{Event, Parser, Tag};

use crate::body::{self, LinkForm};
use crate::kinds::{self, FileName, Kinds};
use crate::links;
use crate::pull::{self, Sides, Stop};
use crate::rules::{self, Document};
use crate::save::{self, Error};
use crate::settle;
use crate::store::{self, Place};

/// The message of the commit that gives the files their names.
const MESSAGE: &str = "Give a file another name, because another machine took it first";

/// The old name of each file, with the new one.
pub(crate) type Names = BTreeMap<PathBuf, PathBuf>;

/// Puts a commit on top of this side that renames each new item whose name the other side gave to
/// a different file. The raw file of a source and every link follow, and a link that
/// cannot follow stops the pull.
pub(crate) fn free(store: &Path, sides: &mut Sides) -> Result<Names, Stop> {
    let taken = clashes(store, sides)?;
    if taken.is_empty() {
        return Ok(Names::new());
    }
    let kinds = kinds::load(&save::files_at(store, &sides.this, store::is_kind_file)?);
    let documents = documents(store, &sides.this, &kinds)?;
    let names = names(store, sides, &documents, &taken)?;
    if names.is_empty() {
        return Ok(names);
    }
    let texts = relinked(&documents, &names)?;
    refuse_unsaved(store, &names, &texts)?;
    let mut files: BTreeMap<&PathBuf, Option<Vec<u8>>> = BTreeMap::new();
    for (path, bytes) in save::files_at(store, &sides.this, |path| names.contains_key(path))? {
        if let Some((old, new)) = names.get_key_value(&path) {
            files.insert(new, Some(bytes));
            files.insert(old, None);
        }
    }
    for (&path, text) in &texts {
        files.insert(names.get(path).unwrap_or(path), Some(text.clone().into()));
    }
    let files: Vec<_> = files.into_iter().collect();
    let tree = settle::write_tree(store, &sides.this, &files)?;
    let commit = save::git_ok(
        store,
        ["commit-tree", &tree, "-p", &sides.this, "-m", MESSAGE],
    )?;
    commit.trim().clone_into(&mut sides.this);
    Ok(names)
}

/// The files that both sides added under one name with another content.
fn clashes(store: &Path, sides: &Sides) -> Result<BTreeSet<PathBuf>, Error> {
    let mut files = pull::changed(store, &sides.ancestor, &sides.this)?;
    for (from, to) in [(&sides.ancestor, &sides.other), (&sides.this, &sides.other)] {
        let changed = pull::changed(store, from, to)?;
        files.retain(|file| changed.contains(file));
    }
    if files.is_empty() {
        return Ok(files);
    }
    let old = pull::listing(store, &sides.ancestor)?;
    let (this, other) = (
        pull::listing(store, &sides.this)?,
        pull::listing(store, &sides.other)?,
    );
    files.retain(|file| !old.contains(file) && this.contains(file) && other.contains(file));
    Ok(files)
}

/// The items, the core and the erased list of a commit.
fn documents(store: &Path, commit: &str, kinds: &Kinds) -> Result<Vec<Document>, Error> {
    let kind_names = Rc::new(kinds.kinds.iter().map(|kind| kind.name.clone()).collect());
    let files = save::files_at(store, commit, |path| {
        store::is_markdown(path) && !store::is_hidden(path) && !store::is_kind_file(path)
    })?;
    let read = |(path, bytes): (PathBuf, Vec<u8>)| {
        let place = store::place(&path, kinds);
        let kind = match place {
            Place::Item(position) => kinds.kinds.get(position).cloned(),
            _ => None,
        };
        // A file that is no text has no link that kuma reads, and no save takes it.
        let text = String::from_utf8(bytes).ok()?;
        let names = Rc::clone(&kind_names);
        Some(Document::new(path, place, text, true, kind, names))
    };
    Ok(files.into_iter().filter_map(read).collect())
}

/// The raw file that a source item names.
fn raw_of(document: &Document) -> Option<PathBuf> {
    let fields = document.front_matter.as_ref().ok()?;
    let is_source = document.kind.as_ref().is_some_and(|kind| kind.is_source());
    let raw = PathBuf::from(fields.text("file").filter(|_| is_source)?);
    store::is_raw_place(&raw).then_some(raw)
}

/// A free name for each file in `taken` that is an item or the raw file of one. An item and its raw
/// file get the same number, as `kuma new` gives them.
fn names(
    store: &Path,
    sides: &Sides,
    documents: &[Document],
    taken: &BTreeSet<PathBuf>,
) -> Result<Names, Error> {
    let old = pull::listing(store, &sides.ancestor)?;
    let mut used = pull::listing(store, &sides.this)?;
    let is_new = |raw: &PathBuf| used.contains(raw) && !old.contains(raw);
    let mut groups: Vec<(bool, Vec<PathBuf>)> = Vec::new();
    for document in documents {
        let Some(kind) = &document.kind else {
            continue;
        };
        let mut group = Vec::new();
        let raw = raw_of(document).filter(is_new);
        if taken.contains(&document.path) {
            group.push(document.path.clone());
            group.extend(raw);
        } else {
            group.extend(raw.filter(|raw| taken.contains(raw)));
        }
        if !group.is_empty() {
            groups.push((kind.file_name == FileName::Numbered, group));
        }
    }
    used.extend(old);
    used.extend(pull::listing(store, &sides.other)?);
    let mut names = Names::new();
    for (is_numbered, group) in groups {
        // Two items can name one raw file.
        let group: Vec<PathBuf> = group
            .into_iter()
            .filter(|path| !names.contains_key(path))
            .collect();
        let mut number = 1;
        let free = loop {
            number += 1;
            let new: Vec<PathBuf> = group
                .iter()
                .map(|path| numbered(path, number, is_numbered))
                .collect();
            // A file that no save took holds its name too.
            let is_free = |path: &PathBuf| {
                !used.contains(path) && std::fs::symlink_metadata(store.join(path)).is_err()
            };
            if new.iter().all(is_free) {
                break new;
            }
        };
        used.extend(free.iter().cloned());
        names.extend(group.into_iter().zip(free));
    }
    Ok(names)
}

/// The path with a number behind its name, or in place of the one there when `is_numbered`.
fn numbered(path: &Path, number: usize, is_numbered: bool) -> PathBuf {
    let text = |part: Option<&std::ffi::OsStr>| {
        part.map_or_else(String::new, |part| part.to_string_lossy().into_owned())
    };
    let stem = text(path.file_stem());
    let stem = match stem.rsplit_once('-') {
        Some((page, _)) if is_numbered => page,
        _ => &stem,
    };
    let extension = path
        .extension()
        .map_or_else(String::new, |part| format!(".{}", part.to_string_lossy()));
    store::portable(&path.with_file_name(format!("{stem}-{number}{extension}")))
}

/// Stops when a file with an edit that no save took names a file that gets another name, because
/// its link would then lead to the file of the other machine.
fn refuse_unsaved(
    store: &Path,
    names: &Names,
    texts: &BTreeMap<&PathBuf, String>,
) -> Result<(), Stop> {
    let mut found = BTreeSet::new();
    for path in save::unsaved(store)? {
        let text = std::fs::read(store.join(&path)).unwrap_or_default();
        let text = save::text(&text);
        let is_naming = |old: &PathBuf| {
            let name = old.file_name().unwrap_or_default();
            text.contains(&*name.to_string_lossy())
        };
        if names.contains_key(&path) || texts.contains_key(&path) || names.keys().any(is_naming) {
            found.insert(path);
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    Err(Stop::Retry(format!(
        "another machine has another file under the name {}, so the one here gets a new name, and an edit that no save took can link to it; save {} first",
        pull::names(names.keys()),
        pull::names(&found)
    )))
}

/// The text of each document that points to a renamed file, with the new names.
fn relinked<'a>(
    documents: &'a [Document],
    names: &Names,
) -> Result<BTreeMap<&'a PathBuf, String>, Stop> {
    let mut texts = BTreeMap::new();
    for document in documents {
        let old: BTreeSet<PathBuf> = links::targets(document)
            .into_iter()
            .map(|(_, path)| path)
            .filter(|path| names.contains_key(path))
            .collect();
        if old.is_empty() {
            continue;
        }
        let read = |text: String| {
            let (path, kind) = (document.path.clone(), document.kind.clone());
            let kind_names = Rc::clone(&document.kind_names);
            Document::new(path, document.place, text, true, kind, kind_names)
        };
        let paths = read(with_new_paths(document, names));
        let text = if links::holds_raw_text(&paths) {
            paths.text
        } else {
            with_new_links(&paths, names)
        };
        let result = read(text);
        // A link in a rare form, such as one with a coded letter, does not follow.
        let left = links::targets(&result).into_iter();
        let left: BTreeSet<PathBuf> = left
            .map(|(_, path)| path)
            .filter(|path| names.contains_key(path))
            .collect();
        if !left.is_empty() {
            return Err(Stop::Unsettled(format!(
                "both machines have another file under the name {}, and kuma cannot change the link to it in {}; write that link in its plain form and save",
                pull::names(&left),
                document.path.display()
            )));
        }
        texts.insert(&document.path, result.text);
    }
    Ok(texts)
}

/// The text with the new paths in the fields and in the sources of the dated lines.
fn with_new_paths(document: &Document, names: &Names) -> String {
    let mut lines: BTreeSet<usize> = BTreeSet::new();
    if let Ok(fields) = &document.front_matter {
        let kind = document.kind.as_ref();
        let is_path = |key: &str| {
            let field = kind.and_then(|kind| kind.field(key));
            field.is_some_and(|field| field.field_type == kinds::FieldType::Path)
        };
        let fields = fields.fields.iter().filter(|field| is_path(&field.key));
        lines.extend(fields.map(|field| field.line));
    }
    if let Some(body) = &document.body {
        for item in &body.items {
            let is_renamed = |path: &PathBuf| names.contains_key(path);
            if rules::source_of(item).as_ref().is_some_and(is_renamed) {
                lines.extend(item.line..=item.last_line);
            }
        }
    }
    let mut result = String::new();
    for (index, line) in document.text.split_inclusive('\n').enumerate() {
        let mut line = line.to_owned();
        if lines.contains(&(index + 1)) {
            for (old, new) in names {
                line = with_new_path(&line, &old.to_string_lossy(), &new.to_string_lossy());
            }
        }
        result.push_str(&line);
    }
    result
}

/// The line with `new` in place of each `old` that is no part of a longer path.
fn with_new_path(line: &str, old: &str, new: &str) -> String {
    let is_path = |c: char| c.is_alphanumeric() || "-_/.%".contains(c);
    let mut result = String::new();
    let mut rest = line;
    while let Some(start) = rest.find(old) {
        let (before, found) = rest.split_at(start);
        let after = &found[old.len()..];
        let is_whole = !before.ends_with(is_path) && !after.starts_with(is_path);
        result.push_str(before);
        result.push_str(if is_whole { new } else { old });
        rest = after;
    }
    result.push_str(rest);
    result
}

/// The text with the new names in the links of the body.
fn with_new_links(document: &Document, names: &Names) -> String {
    let Ok(fields) = &document.front_matter else {
        return document.text.clone();
    };
    let folder = document.path.parent().unwrap_or_else(|| Path::new(""));
    let start = document
        .text
        .split_inclusive('\n')
        .take(fields.body_line - 1);
    let start: usize = start.map(str::len).sum();
    let body = &document.text[start..];
    let mut edits: BTreeMap<usize, (usize, String)> = BTreeMap::new();
    let mut rename = |target: &str, range: Range<usize>, address: Option<usize>| {
        let Some((old, new)) = rules::resolve_link(folder, target)
            .as_ref()
            .and_then(|path| names.get_key_value(path))
        else {
            return;
        };
        let name =
            |path: &Path| save::text(path.file_name().unwrap_or_default().as_encoded_bytes());
        let old = name(old);
        let address =
            address.and_then(|at| Some(at + body[range.start + at..range.end].find(&old)?));
        if let Some(at) = address {
            edits.insert(start + range.start + at, (old.len(), name(new)));
        }
    };
    let parser = Parser::new_ext(body, body::options());
    // The address of a reference link stands in its definition.
    for (_, definition) in parser.reference_definitions().iter() {
        let range = definition.span.clone();
        let address = body[range.clone()].find("]:");
        rename(&definition.dest, range, address);
    }
    for (event, range) in parser.into_offset_iter() {
        if let Event::Start(tag @ (Tag::Link { .. } | Tag::Image { .. })) = event {
            let (form, target) = body::link_of(&tag);
            if form != LinkForm::DoubleBracket {
                let address = body[range.clone()].rfind("](");
                rename(&target, range, address);
            }
        }
    }
    let mut text = document.text.clone();
    for (at, (length, new)) in edits.into_iter().rev() {
        text.replace_range(at..at + length, &new);
    }
    text
}
