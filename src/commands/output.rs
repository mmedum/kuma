//! What several commands print: a failure, the result of a check and the state of a sync.

use std::fmt;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use crate::check::change::Checked;
use crate::page::files::{STORE_FILE, UNSETTLED};
use crate::store::folder;
use crate::sync::pull::{Pull, Sync};

pub(crate) fn to_stdout(text: fmt::Arguments<'_>) {
    check_write(io::stdout().write_fmt(text), "stdout");
}

pub(crate) fn to_stderr(text: fmt::Arguments<'_>) {
    check_write(io::stderr().write_fmt(text), "stderr");
}

/// Panics on any error but a closed pipe, as the standard macros do.
fn check_write(result: io::Result<()>, stream: &str) {
    if let Err(error) = result {
        assert!(
            error.kind() == io::ErrorKind::BrokenPipe,
            "failed printing to {stream}: {error}"
        );
    }
}

pub(crate) fn fail(command: &str, message: &str) -> ExitCode {
    eprintln!("{command}: {message}");
    ExitCode::from(2)
}

pub(crate) fn print_checked(checked: &Checked) {
    for finding in &checked.findings {
        println!("{finding}");
    }
    for line in &checked.markdown {
        println!("{line}");
    }
    for line in &checked.answers {
        println!("{line}");
    }
    for line in &checked.look_again {
        println!("{line}");
    }
    for change in &checked.loosened {
        println!(
            "{STORE_FILE}: the change loosens the never rules: {change}; it needs the owner's yes and kuma save --loosen"
        );
    }
}

/// Prints what a pull found and what a join leaves for Claude.
pub(crate) fn print_pull(pull: &Pull) {
    print_checked(&pull.found);
    if pull.sync == Sync::Pushed && pull.found.refuses() {
        println!(
            "the joined files break the rules that the lines above name; correct them with a save"
        );
    }
    for (path, reason) in &pull.notes {
        println!("{}: {reason}", path.display());
    }
    if !pull.notes.is_empty() {
        println!(
            "{UNSETTLED} holds these lines; read each page, settle it with the owner, and delete its line"
        );
    }
    for path in &pull.both {
        println!(
            "{}: both sides changed this page, and it holds both changes; read it, and ask the owner when two lines contradict each other",
            path.display()
        );
    }
}

pub(crate) fn sync_note(sync: &Sync) -> String {
    match sync {
        Sync::Pushed => ", and pushed".to_owned(),
        Sync::Pulled(remark) if remark.is_empty() => ", and pulled".to_owned(),
        Sync::Pulled(remark) => format!(", and pulled; {remark}"),
        Sync::UpToDate => String::new(),
        Sync::NoRemote => "; the store has no remote, so nothing was pushed".to_owned(),
        Sync::Failed(message) => format!(
            "; not pushed, because {message}; the commit stays local, and `kuma sync` or the next save tries again"
        ),
        Sync::Behind(message) => format!(
            "; every commit is pushed, but this machine lacks the newest changes, because {message}; `kuma sync` or the next save tries again"
        ),
    }
}

pub(crate) fn sync_code(sync: &Sync) -> ExitCode {
    match sync {
        Sync::Failed(_) | Sync::Behind(_) => ExitCode::from(3),
        Sync::Pushed | Sync::Pulled(_) | Sync::UpToDate | Sync::NoRemote => ExitCode::SUCCESS,
    }
}

/// Names once the files that were missing when a stopped pull was undone, and each file that the
/// undo set aside, until somebody removes it.
pub(crate) fn name_undone(command: &str, store: &Path) {
    match folder::take_missing(store) {
        Ok(files) if files.is_empty() => {}
        Ok(files) => {
            let files: Vec<String> = files
                .iter()
                .map(|file| file.display().to_string())
                .collect();
            eprintln!(
                "{command}: a pull that stopped halfway was undone, and these files were missing: {}; if you deleted one, look whether it is back, and delete it again",
                files.join(", ")
            );
        }
        Err(error) => eprintln!("{command}: cannot list the files that were missing: {error}"),
    }
    match folder::aside(store) {
        Ok(files) => {
            for file in files {
                eprintln!(
                    "{command}: a pull that stopped halfway left {}; take over what the store lacks, then delete this file",
                    file.display()
                );
            }
        }
        Err(error) => eprintln!("{command}: cannot list the files that were set aside: {error}"),
    }
}
