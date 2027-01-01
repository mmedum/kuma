//! `kuma view`: writes the page of the whole store into the temporary folder and opens it (D-33).

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::commands::output::fail;
use crate::commands::today;
use crate::page::files;
use crate::page::kinds;
use crate::store::location::{self, Env};
use crate::store::{copy, git};
use crate::sync::refresh;
use crate::view::{self, Input};

/// How long a program that opens the page may take to say that it cannot. One that still runs then
/// shows the page.
const WAIT: Duration = Duration::from_secs(3);

/// Writes the page, prints its path and opens it.
pub(crate) fn run(flag: Option<&Path>, env: &Env) -> ExitCode {
    let page = location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| write(&store));
    match page {
        Ok(page) => {
            println!("{}", page.display());
            if !open(&page) {
                eprintln!("kuma view: no browser opened the page; open this file in one");
            }
            ExitCode::SUCCESS
        }
        Err(message) => fail("kuma view", &message),
    }
}

/// Writes the page of the last commit, after a look for the saves of other machines.
fn write(store: &Path) -> Result<PathBuf, String> {
    let today = today()?;
    let refreshed = refresh::refresh(store, false);
    // The commit comes first. A save between the two reads is then new again at the next view, and
    // not missed.
    let commit = git::last_commit(store).map_err(|error| error.to_string())?;
    let files = git::committed(store).map_err(|error| error.to_string())?;
    let kind_files = files.iter().filter(|(path, _)| files::is_kind_file(path));
    let kinds =
        kinds::load(kind_files.map(|(path, bytes)| (path.as_path(), str::from_utf8(bytes).ok())));
    let git_dir = git::git_dir(store).map_err(|error| error.to_string())?;
    // A commit that git no longer has, such as after a new clone, says nothing about what is new.
    let changed = copy::seen(&git_dir)
        .zip(commit.as_deref())
        .and_then(|(seen, commit)| git::changed(store, &seen, commit).ok())
        .unwrap_or_default();
    let page = view::render(&Input {
        store,
        files: &files,
        kinds: &kinds,
        today: Some(&today),
        problem: refreshed.text.as_deref(),
        changed: &changed,
    })
    .map_err(|error| format!("cannot write the data of the page: {error}"))?;
    let page = copy::write(&git_dir, &page).map_err(|error| error.to_string())?;
    if let Some(commit) = commit {
        copy::note_seen(&git_dir, &commit).map_err(|error| error.to_string())?;
    }
    Ok(page)
}

/// Opens the page with the program that the system uses for it, and says whether one did.
fn open(page: &Path) -> bool {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    command.arg(page);
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    // The browser goes on when the session that ran kuma ends.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        match child.try_wait() {
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Ok(Some(status)) => return status.success(),
            Err(_) => return false,
        }
    }
    true
}
