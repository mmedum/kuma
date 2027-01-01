//! Runs the rumdl command.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::page::files;
use crate::store::files::Files;
use crate::store::git::Error;
use crate::store::private;

/// Whether rumdl reads a file: a markdown file outside `sources/`, which holds raw material byte for
/// byte, and outside hidden folders.
fn is_linted(file: &Path) -> bool {
    files::is_markdown(file) && !file.starts_with("sources") && !files::is_hidden(file)
}

/// The ones of `files` that rumdl formats in the store.
pub(crate) fn linted(store: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    let linted = files.iter().filter(|file| is_linted(file));
    linted
        .filter(|file| is_own_file(store, file))
        .cloned()
        .collect()
}

/// Whether `file` is a file of the store that kuma may rewrite. A symlink, or a file in a folder that
/// is one, is not, because the text can stand outside the store.
pub(crate) fn is_own_file(store: &Path, file: &Path) -> bool {
    let mut parts = file.ancestors().filter(|part| !part.as_os_str().is_empty());
    store.join(file).is_file() && !parts.any(|part| store.join(part).is_symlink())
}

/// What `rumdl check` says about the ones of `changed` that it reads, or `None` when it reads none. It
/// gets no file that is not UTF-8 text, because the rules name that one.
pub(crate) fn check(files: &Files, changed: &[PathBuf]) -> Result<Option<Output>, Error> {
    let is_read = |file: &&PathBuf| is_linted(file) && files.text(file).is_some();
    let read: Vec<PathBuf> = changed.iter().filter(is_read).cloned().collect();
    if read.is_empty() {
        return Ok(None);
    }
    let folder = private::folder().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
    for (path, file) in files
        .paths()
        .filter_map(|path| Some((path, files.file(path)?)))
    {
        // A link only needs its file to be there, and the content of a raw file can be large.
        let text = file.text.as_deref().unwrap_or_default();
        let text = if files::is_raw_place(path) { "" } else { text };
        let full = folder.path().join(path);
        let parent = full.parent().unwrap_or(folder.path());
        fs::create_dir_all(parent)
            .and_then(|()| fs::write(&full, text))
            .map_err(|error| Error::Io(path.clone(), error))?;
    }
    rumdl(folder.path(), "check", &read).map(Some)
}

pub(crate) fn rumdl(store: &Path, command: &str, files: &[PathBuf]) -> Result<Output, Error> {
    Command::new("rumdl")
        .args([
            command,
            "--no-cache",
            "--deny-config-warnings",
            // The store's `.rumdl.toml` can name commands for rumdl to run on code blocks.
            "--no-code-block-tools",
            // `.rumdl.toml` can set another format, in which Kuma reads no finding.
            "--output-format",
            "text",
            "--",
        ])
        .env("NO_COLOR", "1")
        .env_remove("FORCE_COLOR")
        .env_remove("CLICOLOR_FORCE")
        .args(files)
        .current_dir(store)
        .output()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::Tool(
                    "the rumdl command is missing; install rumdl and run the save again".to_owned(),
                )
            } else {
                Error::Tool(format!("cannot run rumdl: {error}"))
            }
        })
}
