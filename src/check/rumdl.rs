//! Runs the rumdl command.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::page::files;
use crate::store::git::Error;

/// The files that rumdl reads: markdown files that exist, outside `sources/`, which holds raw
/// material byte for byte, and outside hidden folders. A symlink, or a file in a folder that is
/// one, is left out, because `rumdl fmt` would rewrite a file outside the store.
pub(crate) fn linted(store: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|file| {
            file.extension().is_some_and(|ext| ext == "md")
                && !file.starts_with("sources")
                && !files::is_hidden(file)
                && store.join(file).is_file()
                && !file
                    .ancestors()
                    .filter(|part| !part.as_os_str().is_empty())
                    .any(|part| store.join(part).is_symlink())
        })
        .cloned()
        .collect()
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
