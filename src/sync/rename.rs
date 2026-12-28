//! Gives a new file of this machine the next free name when another machine pushed a different file
//! under the same one (D-50).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pulldown_cmark::{Event, LinkType, Parser, Tag};

use crate::page::body;
use crate::page::document::{self, Document};
use crate::page::files::{self, Place};
use crate::page::kinds::{self, FieldType, FileName, Kinds};
use crate::store::commit;
use crate::store::folder::Stop;
use crate::store::git::{self, Error, Sides};

/// The message of the commit that gives the files their names.
pub(crate) const MESSAGE: &str = "Give a file another name, because another machine took it first";

/// The old name of each file, with the new one.
pub(crate) type Names = BTreeMap<PathBuf, PathBuf>;

/// Puts a commit on top of this side that renames each new item whose name the other side gave to
/// a different file. Its raw file, its history items and every link follow, and a link that cannot
/// follow stops the pull.
pub(crate) fn free(store: &Path, sides: &mut Sides) -> Result<Names, Stop> {
    let mut known = follow(store, sides)?;
    let taken = clashes(store, sides)?;
    if taken.is_empty() {
        return Ok(known);
    }
    let kinds = kinds::load(&git::files_at(store, &sides.this, files::is_kind_file)?);
    let documents = documents(store, &sides.this, &kinds)?;
    let names = names(store, sides, &documents, &taken, Names::new())?;
    if names.is_empty() {
        return Ok(known);
    }
    rename(store, sides, (&kinds, &documents), &names, None)?;
    known.extend(names);
    Ok(known)
}

/// A commit that gave files another name.
pub(crate) struct Renaming {
    pub(crate) commit: String,
    /// The commit whose files got the names, and the one that joined them, if any.
    pub(crate) parents: Vec<String>,
    pub(crate) names: Names,
}

/// The commits of `range` that gave files another name, the oldest first.
pub(crate) fn renamings(store: &Path, range: &str) -> Result<Vec<Renaming>, Error> {
    let log = git::git_ok(
        store,
        [
            "log",
            "--topo-order",
            "--reverse",
            "--no-color",
            "--no-show-signature",
            "--diff-merges=off",
            "--format=%H%x00%P%x00%s%x00%b%x01",
            range,
        ],
    )?;
    let read = |entry: &str| {
        let mut parts = entry.trim_start().split('\0');
        let (commit, parents, subject) = (parts.next()?, parts.next()?, parts.next()?);
        let pairs = parts
            .next()?
            .lines()
            .filter_map(|line| line.split_once('\t'));
        let names: Names = pairs.map(|(old, new)| (old.into(), new.into())).collect();
        (subject == MESSAGE && !names.is_empty()).then(|| Renaming {
            commit: commit.to_owned(),
            parents: parents.split(' ').map(str::to_owned).collect(),
            names,
        })
    };
    Ok(log.split('\u{1}').filter_map(read).collect())
}

/// Joins this side with each commit that gave files of this side another name and that the remote
/// holds already, because the folder did not move after the push. An edit since then goes to the
/// file under its new name, and not to the one of the other machine.
fn follow(store: &Path, sides: &mut Sides) -> Result<Names, Stop> {
    let range = format!("{}..{}", sides.ancestor, sides.other);
    let mut known = Names::new();
    for renaming in renamings(store, &range)? {
        // The names were given on top of the last commit that this side shares with the remote.
        if renaming.parents[0] != sides.ancestor {
            continue;
        }
        let here = git::listing(store, &sides.this)?;
        // A file of this side can have one of the new names meanwhile, so it gets another one.
        let given = renaming.names;
        let taken = given.values().filter(|new| here.contains(*new)).cloned();
        for (taken, given, with) in [
            (taken.collect(), Names::new(), None),
            (BTreeSet::new(), given, Some(renaming.commit.as_str())),
        ] {
            if taken.is_empty() && given.is_empty() {
                continue;
            }
            let kinds = kinds::load(&git::files_at(store, &sides.this, files::is_kind_file)?);
            let documents = documents(store, &sides.this, &kinds)?;
            let names = names(store, sides, &documents, &taken, given)?;
            rename(store, sides, (&kinds, &documents), &names, with)?;
            // This side can have deleted the file meanwhile.
            known.extend(names.into_iter().filter(|(old, _)| here.contains(old)));
        }
        sides.ancestor = renaming.commit;
    }
    Ok(known)
}

/// Puts a commit on this side that gives the files their `names`, and joins `with` when that
/// commit gave them the same ones.
fn rename(
    store: &Path,
    sides: &mut Sides,
    (kinds, documents): (&Kinds, &[Document]),
    names: &Names,
    with: Option<&str>,
) -> Result<(), Stop> {
    let texts = relinked(documents, names)?;
    refuse_unsaved(store, kinds, names, &texts)?;
    let mut files: BTreeMap<&PathBuf, Option<Vec<u8>>> = BTreeMap::new();
    for (path, bytes) in git::files_at(store, &sides.this, |path| names.contains_key(path))? {
        if let Some((old, new)) = names.get_key_value(&path) {
            files.insert(new, Some(bytes));
            files.insert(old, None);
        }
    }
    for (&path, text) in &texts {
        files.insert(names.get(path).unwrap_or(path), Some(text.clone().into()));
    }
    let files: Vec<_> = files.into_iter().collect();
    let tree = commit::write_tree(store, &sides.this, &files)?;
    // The names stand in the message, because git only guesses which file became which.
    let pair = |(old, new): (&PathBuf, &PathBuf)| format!("{}\t{}", old.display(), new.display());
    let pairs: Vec<String> = names.iter().map(pair).collect();
    let pairs = pairs.join("\n");
    let mut command = git::git_command(store);
    command.args(["commit-tree", &tree, "-p", &sides.this, "-F", "-"]);
    command.args(with.iter().flat_map(|commit| ["-p", commit]));
    // A command line has a limit that many names pass.
    let commit = git::with_input(&mut command, format!("{MESSAGE}\n\n{pairs}\n").as_bytes())?;
    git::succeed("git commit-tree", &commit)?;
    git::text(&commit.stdout).trim().clone_into(&mut sides.this);
    Ok(())
}

/// The files that both sides added under one name with another content.
fn clashes(store: &Path, sides: &Sides) -> Result<BTreeSet<PathBuf>, Error> {
    let mut files = git::changed(store, &sides.ancestor, &sides.this)?;
    for (from, to) in [(&sides.ancestor, &sides.other), (&sides.this, &sides.other)] {
        let changed = git::changed(store, from, to)?;
        files.retain(|file| changed.contains(file));
    }
    if files.is_empty() {
        return Ok(files);
    }
    let old = git::listing(store, &sides.ancestor)?;
    let (this, other) = (
        git::listing(store, &sides.this)?,
        git::listing(store, &sides.other)?,
    );
    files.retain(|file| !old.contains(file) && this.contains(file) && other.contains(file));
    Ok(files)
}

/// The items, the core and the erased list of a commit.
fn documents(store: &Path, commit: &str, kinds: &Kinds) -> Result<Vec<Document>, Error> {
    let kind_names = Rc::new(kinds.kinds.iter().map(|kind| kind.name.clone()).collect());
    let files = git::files_at(store, commit, is_document)?;
    // A file that is no text has no link that kuma reads, and no save takes it.
    let read = |(path, bytes)| {
        let text = String::from_utf8(bytes).ok()?;
        Some(document(path, text, kinds, &kind_names))
    };
    Ok(files.into_iter().filter_map(read).collect())
}

fn is_document(path: &Path) -> bool {
    files::is_markdown(path) && !files::is_hidden(path) && !files::is_kind_file(path)
}

fn document(path: PathBuf, text: String, kinds: &Kinds, names: &Rc<Vec<String>>) -> Document {
    let place = files::place(&path, kinds);
    let kind = match place {
        Place::Item(position) => kinds.kinds.get(position).cloned(),
        _ => None,
    };
    Document::new(path, place, text, true, kind, Rc::clone(names))
}

/// The raw file that a source item names.
fn raw_of(document: &Document) -> Option<PathBuf> {
    let fields = document.front_matter.as_ref().ok()?;
    let is_source = document.kind.as_ref().is_some_and(|kind| kind.is_source());
    let raw = PathBuf::from(fields.text("file").filter(|_| is_source)?);
    files::is_raw_place(&raw).then_some(raw)
}

/// A free name for each file in `taken` that is an item or the raw file of one. An item and its raw
/// file get the same number, as `kuma new` gives them. A history item is named after its page, so it
/// follows the page, also one of the files that have a `given` name.
fn names(
    store: &Path,
    sides: &Sides,
    documents: &[Document],
    taken: &BTreeSet<PathBuf>,
    given: Names,
) -> Result<Names, Error> {
    let old = git::listing(store, &sides.ancestor)?;
    let mut used = git::listing(store, &sides.this)?;
    let is_new = |raw: &PathBuf| used.contains(raw) && !old.contains(raw);
    let mut groups: Vec<Vec<PathBuf>> = Vec::new();
    let mut histories: Vec<&Document> = Vec::new();
    for document in documents {
        let Some(kind) = &document.kind else {
            continue;
        };
        if kind.file_name == FileName::Numbered {
            histories.push(document);
            continue;
        }
        let raw = raw_of(document).filter(is_new);
        if taken.contains(&document.path) {
            groups.push(std::iter::once(document.path.clone()).chain(raw).collect());
        } else {
            groups.extend(raw.filter(|raw| taken.contains(raw)).map(|raw| vec![raw]));
        }
    }
    used.extend(old);
    used.extend(given.values().cloned());
    used.extend(git::listing(store, &sides.other)?);
    // The first numbers from `from` on that nobody holds, also in no file that no save took.
    let mut free = |stems: &[(PathBuf, String)], from: usize| -> Vec<PathBuf> {
        let mut number = from;
        loop {
            let new: Vec<PathBuf> = stems
                .iter()
                .map(|(path, stem)| numbered(path, stem, number))
                .collect();
            let is_free = |path: &PathBuf| {
                !used.contains(path) && std::fs::symlink_metadata(store.join(path)).is_err()
            };
            if new.iter().all(is_free) {
                used.extend(new.iter().cloned());
                return new;
            }
            number += 1;
        }
    };
    let mut names = given;
    for mut group in groups {
        // Two items can name one raw file.
        group.retain(|path| !names.contains_key(path));
        let stem =
            |path: &PathBuf| git::text(path.file_stem().unwrap_or_default().as_encoded_bytes());
        let stems: Vec<_> = group
            .iter()
            .map(|path| (path.clone(), stem(path)))
            .collect();
        names.extend(group.into_iter().zip(free(&stems, 2)));
    }
    // As text, 10 comes before 2.
    histories.sort_by_key(|document| (document.path.as_os_str().len(), &document.path));
    for document in histories {
        let fields = document.front_matter.as_ref().ok();
        let Some(page) = fields.and_then(|fields| fields.text("page")) else {
            continue;
        };
        let new_page = names.get(Path::new(page));
        if names.contains_key(&document.path)
            || (new_page.is_none() && !taken.contains(&document.path))
        {
            continue;
        }
        let page = new_page.map_or_else(|| page.to_owned(), |page| page.display().to_string());
        let stems = [(document.path.clone(), document::history_stem(&page))];
        names.extend(
            free(&stems, 1)
                .into_iter()
                .map(|new| (document.path.clone(), new)),
        );
    }
    Ok(names)
}

/// The path with another stem and a number behind it.
fn numbered(path: &Path, stem: &str, number: usize) -> PathBuf {
    let extension = path
        .extension()
        .map_or_else(String::new, |part| format!(".{}", part.to_string_lossy()));
    files::portable(&path.with_file_name(format!("{stem}-{number}{extension}")))
}

/// Stops when a file with an edit that no save took names a file that gets another name, because
/// its link would then lead to the file of the other machine.
fn refuse_unsaved(
    store: &Path,
    kinds: &Kinds,
    names: &Names,
    texts: &BTreeMap<&PathBuf, String>,
) -> Result<(), Stop> {
    let mut found = BTreeSet::new();
    for path in git::unsaved(store)? {
        let text = std::fs::read(store.join(&path)).unwrap_or_default();
        let text = git::text(&text);
        let is_naming = |old: &PathBuf| {
            let name = old.file_name().unwrap_or_default();
            text.contains(&*name.to_string_lossy())
        };
        // A link can write the name with coded letters.
        let is_linking = || {
            let document = document(path.clone(), text.clone(), kinds, &Rc::default());
            is_document(&path) && !renamed_targets(&document, names).is_empty()
        };
        if names.contains_key(&path)
            || texts.contains_key(&path)
            || names.keys().any(is_naming)
            || is_linking()
        {
            found.insert(path);
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    Err(Stop::Retry(format!(
        "another machine has another file under the name {}, so the one here gets a new name, and an edit that no save took can link to it; save {} first",
        git::names(names.keys()),
        git::names(&found)
    )))
}

/// The renamed files that a document points to under their old names.
fn renamed_targets(document: &Document, names: &Names) -> BTreeSet<PathBuf> {
    let targets = document::targets(document)
        .into_iter()
        .map(|(_, path)| path);
    targets.filter(|path| names.contains_key(path)).collect()
}

/// The text of each document that points to a renamed file, with the new names.
fn relinked<'a>(
    documents: &'a [Document],
    names: &Names,
) -> Result<BTreeMap<&'a PathBuf, String>, Stop> {
    let mut texts = BTreeMap::new();
    for document in documents {
        if renamed_targets(document, names).is_empty() {
            continue;
        }
        let read = |text: String| {
            let (path, kind) = (document.path.clone(), document.kind.clone());
            let kind_names = Rc::clone(&document.kind_names);
            Document::new(path, document.place, text, true, kind, kind_names)
        };
        let paths = read(with_new_paths(document, names));
        let text = if document::holds_raw_text(&paths) {
            paths.text
        } else {
            with_new_links(&paths, names)
        };
        let result = read(text);
        // A link in a rare form, such as one with a coded letter, does not follow.
        let left = renamed_targets(&result, names);
        if !left.is_empty() {
            return Err(Stop::Unsettled(format!(
                "both machines have another file under the name {}, and kuma cannot change the link to it in {}; write that link in its plain form and save",
                git::names(&left),
                document.path.display()
            )));
        }
        texts.insert(&document.path, result.text);
    }
    Ok(texts)
}

/// The text with the new paths in the fields and in the sources of the dated lines. The words of a
/// line stay, also when they hold a path.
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
        let source = document::source_of(item);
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

/// Where a line holds this path last, and not as a part of a longer one.
fn last_path(line: &str, path: &Path) -> Option<Range<usize>> {
    let is_path = |c: char| c.is_alphanumeric() || "-_/.%".contains(c);
    let path = path.to_string_lossy();
    line.rmatch_indices(&*path)
        .map(|(start, _)| start..start + path.len())
        .find(|at| !line[..at.start].ends_with(is_path) && !line[at.end..].starts_with(is_path))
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
        let Some((old, new)) = document::resolve_link(folder, target)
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
