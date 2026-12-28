//! What several commands print: a failure, the result of a check and the state of a sync.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::check::change::Checked;
use crate::page::files::STORE_FILE;
use crate::store::folder;
use crate::sync::pull::Sync;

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
    for path in &checked.joined {
        println!(
            "{}: the changes of both machines were joined line by line; read the page, and ask the owner when two lines contradict each other",
            path.display()
        );
    }
    for change in &checked.loosened {
        println!(
            "{STORE_FILE}: the change loosens the never rules: {change}; it needs the owner's yes and kuma save --loosen"
        );
    }
}

pub(crate) fn print_pull(found: &Checked, renamed: &BTreeMap<PathBuf, PathBuf>, sync: &Sync) {
    print_checked(found);
    // Until then, the store folder holds the file under its old name.
    let next = if matches!(sync, Sync::Pushed | Sync::Held) {
        "read both, and when they are about the same, write everything on one page"
    } else {
        "it has that name once the changes of both machines are joined"
    };
    for (old, new) in renamed {
        println!(
            "{}: another machine saved another file under this name, so the one of this machine gets the name {}; {next}",
            old.display(),
            new.display()
        );
    }
}

/// What becomes of changes that need a decision.
const UNSETTLED: &str = "nothing was pushed, the commits stay local and the store folder did not change; run kuma sync to see and settle it";

/// What becomes of joined files that break a rule, once they are in the store.
pub(crate) const HELD: &str = "the store holds the joined files of two machines, which need the changes that the lines above name, so nothing was pushed; correct and save them";

pub(crate) fn sync_note(sync: &Sync) -> String {
    match sync {
        Sync::Pushed => ", and pushed".to_owned(),
        Sync::Pulled(remark) if remark.is_empty() => ", and pulled".to_owned(),
        Sync::Pulled(remark) => format!(", and pulled; {remark}"),
        Sync::UpToDate => String::new(),
        Sync::NoRemote => "; the store has no remote, so nothing was pushed".to_owned(),
        Sync::Failed(message) => format!(
            "; not pushed, because {message}; the commit stays local, and the next save tries again"
        ),
        Sync::Behind(message) => format!(
            "; every commit is pushed, but this machine lacks the newest changes, because {message}; the next save tries again"
        ),
        Sync::Unsettled(message) => format!("; {message}; {UNSETTLED}"),
        Sync::Held => format!("; {HELD}"),
    }
}

pub(crate) fn sync_code(sync: &Sync) -> ExitCode {
    match sync {
        Sync::Failed(_) | Sync::Behind(_) | Sync::Unsettled(_) | Sync::Held => ExitCode::from(3),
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
