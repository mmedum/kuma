//! The copy of the store that `kuma view` writes into the temporary folder of the system (D-33), and
//! the commit that it showed.

use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use crate::store::folder::remove;
use crate::store::git::Error;
use crate::store::unattended;

/// The file in the git folder that names the last copy.
const PLACE: &str = "kuma/view";
/// The file in the git folder that names the commit of the last view on this machine.
const SEEN: &str = "kuma/seen";
/// What the file name of each copy starts and ends with.
const NAME: (&str, &str) = ("kuma-view-", ".html");

/// Writes `text` into a new file that only the user can read, and deletes the copy before it.
pub(crate) fn write(git_dir: &Path, text: &str) -> Result<PathBuf, Error> {
    let folder = std::env::temp_dir();
    let error = |error| Error::Io(folder.clone(), error);
    let mut file = tempfile::Builder::new()
        .prefix(NAME.0)
        .suffix(NAME.1)
        .tempfile_in(&folder)
        .map_err(error)?;
    delete(git_dir)?;
    // The place is noted first, so that no copy is left behind that nobody knows.
    unattended::write(&git_dir.join(PLACE), &file.path().to_string_lossy())?;
    file.write_all(text.as_bytes()).map_err(error)?;
    let (_, path) = file.keep().map_err(|kept| error(kept.error))?;
    Ok(path)
}

/// Deletes the last copy, when there is one.
pub(crate) fn delete(git_dir: &Path) -> Result<(), Error> {
    let place = git_dir.join(PLACE);
    let path = match fs::read_to_string(&place) {
        Ok(path) => PathBuf::from(path),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(Error::Io(place, error)),
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Another program can have changed the note, and no other file may go.
    if name.starts_with(NAME.0) && name.ends_with(NAME.1) {
        remove(&path)?;
    }
    remove(&place)
}

/// The commit that the last view showed, if there was one.
pub(crate) fn seen(git_dir: &Path) -> Option<String> {
    let commit = fs::read_to_string(git_dir.join(SEEN)).ok()?;
    let commit = commit.trim();
    let is_id = !commit.is_empty() && commit.chars().all(|c| c.is_ascii_hexdigit());
    is_id.then(|| commit.to_owned())
}

/// Notes the commit that a view shows.
pub(crate) fn note_seen(git_dir: &Path, commit: &str) -> Result<(), Error> {
    unattended::write(&git_dir.join(SEEN), commit)
}
