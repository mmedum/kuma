//! `kuma list`: prints the items.

use std::fmt;
use std::path::Path;
use std::process::ExitCode;

use crate::commands::items::{Listed, items_of};
use crate::commands::new::{NewError, find_kind};
use crate::commands::output::fail;
use crate::page::kind::Status;
use crate::store::files::{Files, Unreadable};
use crate::store::location::{self, Env};

/// Why `kuma list` printed nothing.
#[derive(Debug)]
pub(crate) enum ListError {
    /// The store could not be read.
    Check(Unreadable),
    /// The store has no readable kind of the given name.
    Kind(NewError),
    /// The given status does not exist, and no item has it.
    Status(String),
}

impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ListError::Check(error) => write!(f, "{error}"),
            ListError::Kind(error) => write!(f, "{error}"),
            ListError::Status(status) => write!(
                f,
                "no item has the status `{status}`; the statuses are draft, stable, deprecated, rejected and set-aside"
            ),
        }
    }
}

impl From<Unreadable> for ListError {
    fn from(error: Unreadable) -> Self {
        ListError::Check(error)
    }
}

/// Every item of the store, sorted by path, limited to a kind and a status when given.
pub(crate) fn list(
    store_dir: &Path,
    kind: Option<&str>,
    status: Option<&str>,
) -> Result<Vec<Listed>, ListError> {
    let files = Files::pages(store_dir)?;
    let kinds = files.kinds();
    if let Some(kind) = kind {
        find_kind(&kinds, kind).map_err(ListError::Kind)?;
    }
    let items = items_of(&files, &kinds, kind, status);
    // The column prints the field as it stands, so an item can have a status that does not exist.
    match status {
        Some(status)
            if items.is_empty()
                && Status::parse(status).is_none()
                && items_of(&files, &kinds, None, Some(status)).is_empty() =>
        {
            Err(ListError::Status(status.to_owned()))
        }
        _ => Ok(items),
    }
}

/// Prints one line per item.
pub(crate) fn run(
    flag: Option<&Path>,
    env: &Env,
    kind: Option<&str>,
    status: Option<&str>,
) -> ExitCode {
    let listed = location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| list(&store, kind, status).map_err(|error| error.to_string()));
    match listed {
        Ok(listed) => {
            for item in listed {
                println!("{item}\t{}", item.description);
            }
            ExitCode::SUCCESS
        }
        Err(message) => fail("kuma list", &message),
    }
}
