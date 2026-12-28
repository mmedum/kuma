//! Runs a command that must end by itself, because nobody waits for it.

use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::page::hidden;
use crate::store::git::{self, Error};

/// Why a command stopped at its limit.
pub(crate) const TOO_LONG: &str = "git took too long";

/// The most characters of a message or a list of names, which can come from the remote. A longer
/// note takes the place of the core.
pub(crate) const SHORT_LIMIT: usize = 300;

/// The start of a message on one line, without characters that nobody sees.
pub(crate) fn short(message: &str) -> String {
    let mut seen = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !hidden::is_invisible(*c) && !hidden::changes_order(*c));
    let mut short: String = seen.by_ref().take(SHORT_LIMIT).collect();
    if seen.next().is_some() {
        short.push('…');
    }
    short
}

pub(crate) fn write(path: &Path, text: &str) -> Result<(), Error> {
    let draft = path.with_extension("draft");
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        // A stop halfway leaves the old file whole.
        .and_then(|()| fs::write(&draft, text))
        .and_then(|()| fs::rename(&draft, path))
        .map_err(|error| Error::Io(path.to_path_buf(), error))
}

/// Gives the ssh of a git command these options, unless the owner has an ssh command of their own.
fn set_ssh(folder: &Path, command: &mut Command, options: &str) -> Result<(), Error> {
    let own_ssh = ["GIT_SSH_COMMAND", "GIT_SSH"]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
        || git::git(folder, ["config", "core.sshCommand"])?
            .status
            .success();
    if !own_ssh {
        command.env("GIT_SSH_COMMAND", format!("ssh {options}"));
    }
    Ok(())
}

/// Runs the git command `name` of the store, which needs the network. It takes as long as data
/// flows, and gives up on an open connection that stays silent for a minute (D-61).
pub(crate) fn over_network(store: &Path, name: &str, arguments: &[&str]) -> Result<(), Error> {
    let mut command = git::git_command(store);
    set_ssh(
        store,
        &mut command,
        "-o ConnectTimeout=30 -o ServerAliveInterval=15 -o ServerAliveCountMax=4",
    )?;
    let output = command
        // Less than one byte per second for 60 seconds.
        .env("GIT_HTTP_LOW_SPEED_LIMIT", "1")
        .env("GIT_HTTP_LOW_SPEED_TIME", "60")
        .arg(name)
        .args(arguments)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if output.status.success() {
        Ok(())
    } else {
        let reason = git::one_line(&output.stderr);
        Err(Error::Git(format!("git {name} failed: {reason}")))
    }
}

/// Runs a git command of `folder` that needs the network until `end`, and returns why it failed.
pub(crate) fn run_unattended(
    folder: &Path,
    mut command: Command,
    end: Instant,
) -> Result<Option<String>, Error> {
    let errors =
        tempfile::NamedTempFile::new().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
    let output = errors
        .reopen()
        .map_err(|error| Error::Io(errors.path().to_path_buf(), error))?;
    set_ssh(folder, &mut command, "-o BatchMode=yes")?;
    command
        // Nobody sits at a hook, so no window and no prompt may ask for a password.
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GCM_INTERACTIVE", "never")
        .stdin(Stdio::null())
        // The ssh of a stopped git can live on, and kuma would wait for the end of a pipe.
        .stderr(output);
    // Outside the group of the terminal, an ssh of the owner cannot read what the owner types, and
    // `stop` reaches it too.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .spawn()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    loop {
        let status = child
            .try_wait()
            .map_err(|error| Error::Git(format!("cannot wait for git: {error}")))?;
        if let Some(status) = status {
            if status.success() {
                return Ok(None);
            }
            let message = fs::read(errors.path()).unwrap_or_default();
            let message = git::one_line(&message);
            // With `--quiet`, git names no reference that it refuses to change.
            return Ok(Some(if message.is_empty() {
                "git gave no reason".to_owned()
            } else {
                message
            }));
        }
        if Instant::now() >= end {
            stop(&mut child);
            return Ok(Some(TOO_LONG.to_owned()));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Ends git and the programs that it started. Git first gets the time to remove its lock files.
pub(crate) fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let signal = |name: &str| {
            let _ = Command::new("sh")
                .args(["-c", "kill -s \"$1\" -- \"$2\"", "sh", name, &group])
                .stderr(Stdio::null())
                .status();
        };
        signal("TERM");
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end && !matches!(child.try_wait(), Ok(Some(_))) {
            thread::sleep(Duration::from_millis(20));
        }
        signal("KILL");
    }
    // Either one fails only when git ended meanwhile.
    let _ = child.kill();
    let _ = child.wait();
}
