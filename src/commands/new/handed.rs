//! The file or the web page that a source keeps: read once, and refused when the store cannot keep it
//! or holds it already.

use std::fs;
use std::io::{self, Read as _};
use std::path::Path;
use std::time::Duration;

use crate::commands::items::items_of;
use crate::commands::new::{Handed, NewError, fields_of};
use crate::page::document::{self, RAW_BYTES, RawFile};
use crate::page::files;
use crate::page::front_matter::SOURCES;
use crate::page::kinds::{Kind, RESOURCE};
use crate::page::link;
use crate::page::web_page;
use crate::store::files::Files;

/// Reads the file or the web page that the request names, for a source that keeps it.
pub(crate) fn handed_over(
    store_dir: &Path,
    kind: &Kind,
    file: Option<Handed<'_>>,
    values: &[(String, String)],
) -> Result<Option<Raw>, NewError> {
    let Some(file) = file else {
        return Ok(None);
    };
    if !kind.is_source() {
        return Err(NewError::File(format!(
            "a {} keeps no file; make a source with `--file`, and name it in the item that uses it",
            kind.name
        )));
    }
    let is_given = |(key, value): &(String, String)| key == SOURCES && !value.trim().is_empty();
    let raw = match file {
        Handed::File(file) => read_raw(store_dir, file)?,
        Handed::WebPage(_) if !values.iter().any(is_given) => {
            return Err(NewError::Field(
                "give the address of the page with `--field 'sources=https://…'`".to_owned(),
            ));
        }
        Handed::WebPage(file) => read_web_page(store_dir, file)?,
    };
    Ok(Some(raw))
}

/// A file that the owner handed over, read once, so that the copy and its SHA-256 agree.
pub(crate) struct Raw {
    pub(crate) bytes: Vec<u8>,
    pub(crate) extension: String,
    /// The number of characters that a web page hides.
    pub(crate) hidden: usize,
}

/// Reads the file at `path`, and refuses one that the store cannot keep or holds already.
fn read_raw(store_dir: &Path, path: &Path) -> Result<Raw, NewError> {
    let bytes = read_bytes(path)?;
    if bytes.is_empty() {
        return Err(NewError::File(format!(
            "{} is empty; look whether its download or its copy ended",
            path.display()
        )));
    }
    let extension = path
        .extension()
        .map_or_default(|extension| extension.to_string_lossy().to_lowercase());
    // In the store, a file that ends in `.md` is an item, so a raw markdown file is kept as text.
    let extension = match extension.as_str() {
        "md" | "markdown" => "txt".to_owned(),
        "htm" => "html".to_owned(),
        _ => extension,
    };
    let extension = if document::is_raw_extension(&extension) {
        extension
    } else if RawFile::is_readable("", &bytes) {
        "txt".to_owned()
    } else {
        "bin".to_owned()
    };
    refuse_held(store_dir, &bytes)?;
    Ok(Raw {
        bytes,
        extension,
        hidden: 0,
    })
}

/// How long the reading of a web page can take; a common one takes far less than a second.
const PAGE_TIME: Duration = Duration::from_secs(20);

/// Reads the text of the web page in the file at `path`, and refuses one without text.
fn read_web_page(store_dir: &Path, path: &Path) -> Result<Raw, NewError> {
    let html = String::from_utf8(read_bytes(path)?).map_err(|_| {
        NewError::File(format!(
            "{} is not UTF-8 text; keep the page as a PDF or as pasted text instead",
            path.display()
        ))
    })?;
    let page = web_page::read_within(html, PAGE_TIME).ok_or_else(|| {
        NewError::File(format!(
            "{} cannot be read, or takes too long; keep the page as a PDF or as pasted text instead",
            path.display()
        ))
    })?;
    if !page.text.contains(char::is_alphanumeric) {
        return Err(NewError::File(format!(
            "{} holds no text that a person sees; keep the page as a PDF or as pasted text instead",
            path.display()
        )));
    }
    let bytes = page.text.into_bytes();
    refuse_held(store_dir, &bytes)?;
    Ok(Raw {
        bytes,
        extension: "txt".to_owned(),
        hidden: page.hidden,
    })
}

/// The content of a file that the store can keep.
fn read_bytes(path: &Path) -> Result<Vec<u8>, NewError> {
    let shown = path.display();
    let unread = |error: io::Error| NewError::File(format!("cannot read {shown}: {error}"));
    // The type comes first, because reading a pipe waits for its other end.
    if !fs::metadata(path).map_err(unread)?.is_file() {
        return Err(NewError::File(format!("{shown} is not a file")));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(RAW_BYTES + 1).read_to_end(&mut bytes))
        .map_err(unread)?;
    if bytes.len() as u64 > RAW_BYTES {
        return Err(NewError::File(format!(
            "{shown} is over the limit of {RAW_BYTES} bytes; keep its text instead, such as a transcript, and put into `sources` where the file is"
        )));
    }
    Ok(bytes)
}

fn refuse_held(store_dir: &Path, bytes: &[u8]) -> Result<(), NewError> {
    match find_held(store_dir, bytes)? {
        Some(held) => Err(NewError::File(format!(
            "the store already holds this file as {held}; use the source item that names it"
        ))),
        None => Ok(()),
    }
}

/// The raw file with exactly these bytes that a source item names. One that no item names is no
/// part of the memory yet, so it does not count.
fn find_held(store_dir: &Path, bytes: &[u8]) -> Result<Option<String>, NewError> {
    let files = Files::pages(store_dir)?;
    for item in items_of(&files, &files.kinds(), Some("source"), None) {
        let Some(fields) = fields_of(&files, &item.path) else {
            continue;
        };
        let Some(raw) = fields.text(RESOURCE).and_then(link::in_field) else {
            continue;
        };
        if !files::is_raw_place(&raw) {
            continue;
        }
        let held = files.file(&raw);
        if held.is_none_or(|held| held.bytes != bytes.len() as u64) {
            continue;
        }
        let full = store_dir.join(&raw);
        if fs::read(&full).map_err(|error| NewError::Io(full, error))? == bytes {
            return Ok(Some(raw.display().to_string()));
        }
    }
    Ok(None)
}
