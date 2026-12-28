//! `kuma links`: the relations of one file of the store, in both directions.
//!
//! Each relation is stored once, on the item that points (D-26), so the direction toward an item
//! is computed from the whole store on each call.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;

use crate::check;
use crate::commands::from_store_root;
use crate::commands::items::{self, Listed};
use crate::commands::output::fail;
use crate::page::document::{Document, targets};
use crate::page::files::{self, Place};
use crate::store::location::{self, Env};

/// Which of the two files points to the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Direction {
    /// The other file points to the one that was asked for.
    In,
    /// The one that was asked for points to the other file.
    Out,
}

/// One relation of the file that was asked for.
#[derive(Debug)]
pub(crate) struct Relation {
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
pub(crate) struct Links {
    /// The relations: those toward the file first, then by place and path.
    pub relations: Vec<Relation>,
    /// One message per item whose relations are missing here, or missing in part.
    pub unread: Vec<String>,
}

/// The relations of `path`, a path from the store root; `None` when the store holds no such file.
pub(crate) fn links(store_dir: &Path, path: &Path) -> Result<Option<Links>, check::Error> {
    let kinds = check::load_kinds(store_dir)?;
    let kind_names = Rc::new(kinds.kinds.iter().map(|kind| kind.name.clone()).collect());
    let mut files = BTreeMap::new();
    let mut found = BTreeSet::new();
    let mut unread = Vec::new();
    let all = files::files(store_dir)
        .map_err(|error| check::Error::Io(store_dir.to_path_buf(), error))?;
    for file in all {
        let full = store_dir.join(&file);
        if !fs::symlink_metadata(&full)
            .map_err(|error| check::Error::Io(full.clone(), error))?
            .is_file()
        {
            continue;
        }
        let place = files::place(&file, &kinds);
        if place == Place::KindFile || !files::is_markdown(&file) {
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

/// Prints the relations.
pub(crate) fn run(flag: Option<&Path>, env: &Env, path: &Path) -> ExitCode {
    let found = location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| {
            let path = from_store_root(&store, path)?;
            links(&store, &path)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("the store holds no file {}", path.display()))
        });
    match found {
        Ok(found) => {
            for relation in &found.relations {
                println!("{relation}");
            }
            for message in &found.unread {
                eprintln!("kuma links: {message}");
            }
            ExitCode::SUCCESS
        }
        Err(message) => fail("kuma links", &message),
    }
}
