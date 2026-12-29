//! One line per item, which `kuma list`, `kuma links`, `kuma start` and `kuma new` share.

use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

use crate::page::files::{self, Place};
use crate::page::front_matter;
use crate::page::kinds::{Kind, Kinds};
use crate::store::files::Files;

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
    /// The one-line description.
    pub description: String,
}

/// The path, kind, status and title; `kuma list` puts the description after them.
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
    files: &Files,
    kinds: &Kinds,
    kind: Option<&str>,
    status: Option<&str>,
) -> Vec<Listed> {
    let mut items = Vec::new();
    for (path, file) in files.visible() {
        // An item in a folder that no readable kind declares is listed, so the list stays whole.
        let found = files::kind_of(path, kinds);
        if found.is_none() && files::place(path, kinds) != Place::NoKind {
            continue;
        }
        if kind.is_some_and(|kind| found.is_none_or(|found| kind != found.name)) {
            continue;
        }
        let Some(text) = file.and_then(|file| file.text.as_deref()) else {
            continue;
        };
        let item = listed(path.clone(), found.map(Rc::as_ref), text);
        if status.is_some_and(|status| status != item.status) {
            continue;
        }
        items.push(item);
    }
    items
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
        // Only a source that something newer replaces has one.
        Some(_) => Some(field("status"))
            .filter(|status| !status.is_empty())
            .unwrap_or_else(|| "-".to_owned()),
    };
    Listed {
        path,
        kind: kind.map_or_else(|| "-".to_owned(), |kind| kind.name.clone()),
        status,
        title: field("title"),
        description: field("description"),
    }
}

/// The columns of a file that is no item, such as a raw file or the core.
pub(crate) fn no_item(path: PathBuf) -> Listed {
    Listed {
        path,
        kind: "-".to_owned(),
        status: "-".to_owned(),
        title: String::new(),
        description: String::new(),
    }
}
