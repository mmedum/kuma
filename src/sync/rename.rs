//! Gives a new source of this side the next free name when the other side made a different one under the
//! same name.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, LinkType, Parser, Tag};

use crate::page::body;
use crate::page::document::{self, Document};
use crate::page::files;
use crate::page::kinds::{FieldType, Kinds, RESOURCE};
use crate::page::line;
use crate::page::link;
use crate::store::git;
use crate::sync::join::{File, Tree};
use crate::sync::lines::Notes;

/// The old name of each file, with the new one.
type Names = BTreeMap<PathBuf, PathBuf>;

/// The files of this side, in which each new source whose name the other side gave to a different one
/// has the next free name. Its raw file and every link of this side follow.
pub(crate) fn free(
    kinds: &Kinds,
    old: &Tree,
    this: &Tree,
    other: &Tree,
    notes: &mut Notes,
) -> Tree {
    let is_source = |path: &Path| files::kind_of(path, kinds).is_some_and(|kind| kind.is_source());
    let is_raw = |path: &Path| !files::is_markdown(path) && files::is_raw_place(path);
    let is_taken = |(path, file): &(&PathBuf, &File)| {
        let is_other = other.get(*path).is_some_and(|other| other != *file);
        is_other && !old.contains_key(*path) && (is_source(path) || is_raw(path))
    };
    let taken: BTreeSet<&PathBuf> = this.iter().filter(is_taken).map(|(path, _)| path).collect();
    if taken.is_empty() {
        return this.clone();
    }
    let documents: Vec<Document> = this
        .iter()
        .filter(|(path, _)| files::is_markdown(path) && !files::is_kind_file(path))
        .filter_map(|(path, file)| {
            let text = file.text.clone()?;
            Some(Document::new(path.clone(), text, true, kinds))
        })
        .collect();
    let names = names(&documents, &taken, [old, this, other]);
    let mut files = this.clone();
    for document in &documents {
        if renamed_targets(document, &names).is_empty() {
            continue;
        }
        let new = relinked(document, &names);
        // A link in a rare form, such as one with a coded letter, does not follow.
        for left in renamed_targets(&new, &names) {
            let reason = format!(
                "a link here still leads to `{}`, which is the source of the other side; the one that it means is `{}`",
                left.display(),
                names[&left].display()
            );
            notes.insert((document.path.clone(), reason));
        }
        files.insert(document.path.clone(), File::written(new.text));
    }
    for (old, new) in &names {
        let file = files.remove(old).map(|file| (new.clone(), file));
        files.extend(file);
        // The raw file of a source needs no line of its own.
        if files::is_markdown(old) || !names.contains_key(&old.with_extension("md")) {
            let reason = format!(
                "both sides made a source under the name `{}`, so this one got its own name; when the two are about the same, keep one",
                old.display()
            );
            notes.insert((new.clone(), reason));
        }
    }
    files
}

/// The raw file that a source item names.
pub(crate) fn raw_of(document: &Document) -> Option<PathBuf> {
    let fields = document.front_matter.as_ref().ok()?;
    let is_source = document.kind.as_ref().is_some_and(|kind| kind.is_source());
    let raw = link::in_field(fields.text(RESOURCE).filter(|_| is_source)?)?;
    files::is_raw_place(&raw).then_some(raw)
}

/// A free name for each file in `taken`. A source and its raw file get the same number, as `kuma new`
/// gives them.
fn names(documents: &[Document], taken: &BTreeSet<&PathBuf>, versions: [&Tree; 3]) -> Names {
    let is_known = |path: &PathBuf| versions.iter().any(|files| files.contains_key(path));
    let is_new = |path: &PathBuf| versions[1].contains_key(path) && !versions[0].contains_key(path);
    let items = documents
        .iter()
        .filter(|document| taken.contains(&document.path));
    let items = items.map(|document| {
        let raw = raw_of(document).filter(is_new);
        std::iter::once(document.path.clone()).chain(raw).collect()
    });
    // A raw file whose item has a name of its own comes alone.
    let alone = taken.iter().map(|path| vec![(*path).clone()]);
    let mut names = Names::new();
    for mut group in items.chain(alone).collect::<Vec<Vec<PathBuf>>>() {
        group.retain(|path| !names.contains_key(path));
        let mut number = 2;
        let new = loop {
            let new: Vec<PathBuf> = group.iter().map(|path| numbered(path, number)).collect();
            if !new.iter().any(is_known) {
                break new;
            }
            number += 1;
        };
        names.extend(group.into_iter().zip(new));
    }
    names
}

/// The path with a number behind its stem.
fn numbered(path: &Path, number: usize) -> PathBuf {
    let stem = git::text(path.file_stem().unwrap_or_default().as_encoded_bytes());
    let extension = path
        .extension()
        .map_or_else(String::new, |part| format!(".{}", part.to_string_lossy()));
    files::portable(&path.with_file_name(format!("{stem}-{number}{extension}")))
}

/// The renamed files that a document points to under their old names.
fn renamed_targets(document: &Document, names: &Names) -> BTreeSet<PathBuf> {
    let targets = document::targets(document)
        .into_iter()
        .map(|target| target.path);
    targets.filter(|path| names.contains_key(path)).collect()
}

/// The document with the new names in its fields, its sources and its links.
fn relinked(document: &Document, names: &Names) -> Document {
    let paths = document.with_text(with_new_paths(document, names));
    if document::holds_raw_text(&paths) {
        return paths;
    }
    let text = with_new_links(&paths, names);
    document.with_text(text)
}

/// The text with the new paths in the fields and in the sources of the dated lines that are plain
/// paths. A source that is a link follows with the other links. The words of a line stay, also when
/// they hold a path.
fn with_new_paths(document: &Document, names: &Names) -> String {
    let mut lines: Vec<String> = document
        .text
        .split_inclusive('\n')
        .map(str::to_owned)
        .collect();
    if let Ok(fields) = &document.front_matter {
        for field in &fields.fields {
            let declared = document
                .kind
                .as_ref()
                .and_then(|kind| kind.field(&field.key));
            if declared.is_some_and(|declared| declared.field_type == FieldType::Path) {
                let line = &mut lines[field.line - 1];
                for (old, new) in names {
                    while let Some(at) = last_path(line, old) {
                        line.replace_range(at, &new.to_string_lossy());
                    }
                }
            }
        }
    }
    let body = document.body.as_ref();
    for item in body
        .filter(|_| !document::holds_raw_text(document))
        .map_or(&[][..], |body| &body.items)
    {
        let source = line::source_of(link::folder_of(&document.path), item)
            .filter(|_| !line::has_linked_source(item));
        if let Some((old, new)) = source.and_then(|path| names.get_key_value(&path)) {
            // The source is the last path of the item.
            for line in lines[item.line - 1..item.last_line].iter_mut().rev() {
                if let Some(at) = last_path(line, old) {
                    line.replace_range(at, &new.to_string_lossy());
                    break;
                }
            }
        }
    }
    lines.concat()
}

/// Where a line holds this path last, and not as a part of a longer one. A `/` in front of it stands
/// for the root of the store.
fn last_path(line: &str, path: &Path) -> Option<Range<usize>> {
    let is_path = |c: char| c.is_alphanumeric() || "-_/.%".contains(c);
    let path = path.to_string_lossy();
    line.rmatch_indices(&*path)
        .map(|(start, _)| start..start + path.len())
        .find(|at| {
            let before = &line[..at.start];
            let before = before.strip_suffix('/').unwrap_or(before);
            !before.ends_with(is_path) && !line[at.end..].starts_with(is_path)
        })
}

/// The text with the new names in the links of the body.
fn with_new_links(document: &Document, names: &Names) -> String {
    let Ok(fields) = &document.front_matter else {
        return document.text.clone();
    };
    let folder = link::folder_of(&document.path);
    let start = document
        .text
        .split_inclusive('\n')
        .take(fields.body_line - 1);
    let start: usize = start.map(str::len).sum();
    let body = &document.text[start..];
    let mut edits: BTreeMap<usize, (usize, String)> = BTreeMap::new();
    let mut rename = |target: &str, range: Range<usize>, address: Option<usize>| {
        let Some((old, new)) = link::resolve(folder, target)
            .as_ref()
            .and_then(|path| names.get_key_value(path))
        else {
            return;
        };
        let name = |path: &Path| git::text(path.file_name().unwrap_or_default().as_encoded_bytes());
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
            let (_, target) = body::link_of(&tag);
            // The last address in the text of a reference link can be that of an image in it.
            let is_inline = matches!(
                tag,
                Tag::Link {
                    link_type: LinkType::Inline,
                    ..
                } | Tag::Image {
                    link_type: LinkType::Inline,
                    ..
                }
            );
            if is_inline {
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
