//! `kuma links`: the relations of one file of the store, in both directions.
//!
//! Each relation is stored once, on the item that points (D-26), so the direction toward an item
//! is computed from the whole store on each call.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::body::LinkForm;
use crate::check;
use crate::front_matter::Value;
use crate::items::{self, Listed};
use crate::kinds::{FieldType, Kind};
use crate::location::normalize;
use crate::rules::{self, Document};
use crate::store::{self, Place};

/// Which of the two files points to the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Direction {
    /// The other file points to the one that was asked for.
    In,
    /// The one that was asked for points to the other file.
    Out,
}

/// One relation of the file that was asked for.
#[derive(Debug)]
pub struct Relation {
    /// Which file points.
    pub direction: Direction,
    /// Where the relation is written: the name of a field, `## ` and the section of a link,
    /// `link` for a link outside every section, or `source` for the source of a dated line.
    pub place: String,
    /// The other file. Its status is `missing` when the store does not hold it.
    pub other: Listed,
}

impl fmt::Display for Relation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let direction = match self.direction {
            Direction::In => "in",
            Direction::Out => "out",
        };
        write!(f, "{direction}\t{}\t{}", self.place, self.other)
    }
}

/// The relations of a file, and what could not be read.
#[derive(Debug)]
pub struct Links {
    /// The relations: those toward the file first, then by place and path.
    pub relations: Vec<Relation>,
    /// One message per item whose relations are missing here, or missing in part.
    pub unread: Vec<String>,
}

/// The relations of `path`, a path from the store root; `None` when the store holds no such file.
pub fn links(store_dir: &Path, path: &Path) -> Result<Option<Links>, check::Error> {
    let kinds = check::load_kinds(store_dir)?;
    let kind_names = Rc::new(kinds.kinds.iter().map(|kind| kind.name.clone()).collect());
    let mut files = BTreeMap::new();
    let mut found = BTreeSet::new();
    let mut unread = Vec::new();
    let all = store::files(store_dir)
        .map_err(|error| check::Error::Io(store_dir.to_path_buf(), error))?;
    for file in all {
        let full = store_dir.join(&file);
        if !fs::symlink_metadata(&full)
            .map_err(|error| check::Error::Io(full.clone(), error))?
            .is_file()
        {
            continue;
        }
        let place = store::place(&file, &kinds);
        if place == Place::KindFile || !store::is_markdown(&file) {
            files.insert(file.clone(), items::no_item(file));
            continue;
        }
        let kind = match place {
            Place::Item(position) => kinds.kinds.get(position).cloned(),
            _ => None,
        };
        let bytes = fs::read(&full).map_err(|error| check::Error::Io(full.clone(), error))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let listed = match place {
            Place::Core | Place::Erased => items::no_item(file.clone()),
            _ => items::listed(file.clone(), kind.as_deref(), &text),
        };
        files.insert(file.clone(), listed);
        let doc = Document::new(file, place, text, true, kind, Rc::clone(&kind_names));
        if doc.front_matter.is_err() {
            unread.push(format!(
                "the field block of {} cannot be read, so its links are left out",
                doc.path.display()
            ));
        } else if matches!(place, Place::NoKind | Place::Misplaced) {
            unread.push(format!(
                "no readable kind declares the folder of {}, so its fields are left out",
                doc.path.display()
            ));
        }
        for (place, target) in targets(&doc) {
            if target == doc.path {
                continue;
            }
            if target == path {
                found.insert((Direction::In, place, doc.path.clone()));
            } else if doc.path == path {
                found.insert((Direction::Out, place, target));
            }
        }
    }
    if !files.contains_key(path) {
        return Ok(None);
    }
    let relations = found
        .into_iter()
        .map(|(direction, place, other)| Relation {
            direction,
            place,
            other: files.get(&other).cloned().unwrap_or_else(|| Listed {
                status: "missing".to_owned(),
                ..items::no_item(other)
            }),
        })
        .collect();
    Ok(Some(Links { relations, unread }))
}

/// Whether the body is the raw text of a source, which is no writing of Claude, so a link in it is
/// no relation.
pub(crate) fn holds_raw_text(doc: &Document) -> bool {
    !doc.holds_notes()
        && (doc.kind().is_some_and(Kind::is_source) || store::is_raw_place(&doc.path))
}

/// Every file that `doc` points to, with the place where it does.
pub(crate) fn targets(doc: &Document) -> Vec<(String, PathBuf)> {
    let mut targets = Vec::new();
    if let (Some(kind), Ok(fm)) = (doc.kind(), &doc.front_matter) {
        for field in &fm.fields {
            if kind
                .field(&field.key)
                .is_none_or(|declared| declared.field_type != FieldType::Path)
            {
                continue;
            }
            let values = match &field.value {
                Value::Empty => &[],
                Value::Text(value) => std::slice::from_ref(value),
                Value::List(values) => values.as_slice(),
            };
            targets.extend(values.iter().map(|value| {
                (
                    field.key.clone(),
                    store::portable(&normalize(Path::new(value))),
                )
            }));
        }
    }
    if let Some(body) = doc.body.as_ref().filter(|_| !holds_raw_text(doc)) {
        let folder = doc.path.parent().unwrap_or_else(|| Path::new(""));
        for link in &body.links {
            if link.form == LinkForm::DoubleBracket {
                continue;
            }
            if let Some(target) = rules::resolve_link(folder, &link.target) {
                let place = if link.section.is_empty() {
                    "link".to_owned()
                } else {
                    // A tab or a line break in a heading would split the line.
                    let words: Vec<&str> = link.section.split_whitespace().collect();
                    format!("## {}", words.join(" "))
                };
                targets.push((place, target));
            }
        }
        targets.extend(
            rules::sources(body)
                .into_iter()
                .map(|path| ("source".to_owned(), path)),
        );
    }
    targets
}
