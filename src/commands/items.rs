//! One line per item, which `kuma list`, `kuma links`, `kuma start` and `kuma new` share.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::check;
use crate::page::files::{self, Place};
use crate::page::front_matter;
use crate::page::kinds::{Kind, Kinds};

/// One item in `kuma list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    /// The path from the store root.
    pub path: PathBuf,
    /// The kind.
    pub kind: String,
    /// The status, `-` for a kind without one, `no kind` when no readable kind declares the
    /// folder, or `unreadable` when the field block cannot be read.
    pub status: String,
    /// The title.
    pub title: String,
    /// The one-line summary.
    pub summary: String,
}

/// The path, kind, status and title; `kuma list` puts the summary after them.
impl fmt::Display for Listed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}\t{}\t{}\t{}",
            // The field parser rejects tabs and line breaks in a title, but a file name can hold one.
            self.path
                .display()
                .to_string()
                .replace(char::is_control, " "),
            self.kind,
            self.status,
            self.title
        )
    }
}

/// The items of `list`; an unknown kind or status has none.
pub(crate) fn items_of(
    store_dir: &Path,
    kinds: &Kinds,
    kind: Option<&str>,
    status: Option<&str>,
) -> Result<Vec<Listed>, check::Error> {
    let all = files::files(store_dir)
        .map_err(|error| check::Error::Io(store_dir.to_path_buf(), error))?;
    let mut items = Vec::new();
    for path in all {
        // An item in a folder that no readable kind declares is listed, so the list stays whole.
        let found = match files::place(&path, kinds) {
            Place::Item(position) => kinds.kinds.get(position),
            Place::NoKind => None,
            _ => continue,
        };
        if kind.is_some_and(|kind| found.is_none_or(|found| kind != found.name)) {
            continue;
        }
        let full = store_dir.join(&path);
        if !fs::symlink_metadata(&full)
            .map_err(|error| check::Error::Io(full.clone(), error))?
            .is_file()
        {
            continue;
        }
        let bytes = fs::read(&full).map_err(|error| check::Error::Io(full.clone(), error))?;
        let text = String::from_utf8_lossy(&bytes);
        let item = listed(path, found.map(Rc::as_ref), &text);
        if status.is_some_and(|status| status != item.status) {
            continue;
        }
        items.push(item);
    }
    Ok(items)
}

/// The columns of the item at `path`, of a kind that a readable kind file declares or of none.
pub(crate) fn listed(path: PathBuf, kind: Option<&Kind>, text: &str) -> Listed {
    let fields = front_matter::parse(text).ok();
    let field = |key: &str| {
        let value = fields.as_ref().and_then(|fields| fields.text(key));
        value.unwrap_or("").to_owned()
    };
    let status = match kind {
        _ if fields.is_none() => "unreadable".to_owned(),
        None => "no kind".to_owned(),
        Some(kind) if kind.status => field("status"),
        Some(_) => "-".to_owned(),
    };
    Listed {
        path,
        kind: kind.map_or_else(|| "-".to_owned(), |kind| kind.name.clone()),
        status,
        title: field("title"),
        summary: field("summary"),
    }
}

/// The columns of a file that is no item, such as a raw file or the core.
pub(crate) fn no_item(path: PathBuf) -> Listed {
    Listed {
        path,
        kind: "-".to_owned(),
        status: "-".to_owned(),
        title: String::new(),
        summary: String::new(),
    }
}
