//! The look for saves of other machines when a session starts. It moves the store folder forward and
//! joins nothing, and it never stops the session (D-48).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::hidden;
use crate::location::STORE_FILE;
use crate::pull::{self, Sides, Stop};
use crate::rename;
use crate::save::{self, Checked, Error};
use crate::start::{count, named};
use crate::store;

/// How long the remote may take. The first message of the owner waits for it.
const FETCH_LIMIT: Duration = Duration::from_secs(3);

/// How long the wait for the lock and the fetch may take together. A hook of Claude Code ends after
/// 10 seconds, and needs the rest for the check, the move and the text.
const LOOK_LIMIT: Duration = Duration::from_secs(7);

/// How long the result of one look counts for the other part of `kuma start`.
const SAME_START: Duration = Duration::from_secs(5);

/// Why a command stopped at its limit.
const TOO_LONG: &str = "git took too long";

/// The most changed files for the check here, because the check has to end before the hook.
const CHECKED_FILES: usize = 200;

/// The most bytes in the changed files for the check here.
const CHECKED_BYTES: u64 = 10 * 1024 * 1024;

/// The largest store for the check here, in bytes, because the check copies all of it.
const CHECKED_STORE: u64 = 200 * 1024 * 1024;

/// The most characters of a message or a list of names, which can come from the remote. A longer
/// note takes the place of the core.
const SHORT_LIMIT: usize = 300;

/// The end of the news until the check of the files ended.
const UNCHECKED: &str =
    " Nothing looked for secrets and hidden characters in them, so run `kuma check`.";

/// The file in the git folder with what each move brought, until a session is told. A line holds the
/// commit that the move went to, a space and the text.
const NEWS: &str = "kuma/news";

/// What Claude has to know when a session starts.
#[derive(Debug, Default)]
pub struct Refreshed {
    /// One line for the notes of the start, if there is anything to say.
    pub text: Option<String>,
    /// The file with the news in the text, and its content.
    news: Option<(PathBuf, String)>,
}

impl Refreshed {
    /// Deletes the news after the text was printed, because a hook can be stopped before.
    pub fn told(self) {
        // News that stay are told twice, which is better than an error after the text.
        if let Some((path, content)) = self.news
            && fs::read_to_string(&path).is_ok_and(|now| now == content)
        {
            let _ = fs::remove_file(path);
        }
    }
}

/// Brings the store folder to the newest save of the other machines when this one has no save of its
/// own to join. The part of `kuma start` that does not print the text passes `tells` as false, and
/// the news then wait for the other one.
pub fn refresh(store: &Path, tells: bool) -> Refreshed {
    // The text of a session start names a missing upstream or branch itself.
    if !pull::has_upstream(store) {
        return Refreshed::default();
    }
    look(store, tells).unwrap_or_else(|error| missing(&error.to_string()).into())
}

impl From<String> for Refreshed {
    fn from(text: String) -> Refreshed {
        Refreshed {
            text: Some(text),
            news: None,
        }
    }
}

fn missing(reason: &str) -> String {
    format!(
        "New saves of another machine can be missing here: {}.",
        short(reason)
    )
}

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

fn look(store: &Path, tells: bool) -> Result<Refreshed, Error> {
    let end = Instant::now() + LOOK_LIMIT;
    let begun = match save::begin_waiting(store) {
        Err(Error::Locked) => {
            return Ok(missing("another kuma command is at work in the store").into());
        }
        begun => begun?,
    };
    let last = begun.git_dir.join(save::LAST_LOOK);
    let age = fs::metadata(&last).and_then(|meta| meta.modified());
    let is_new = age.is_ok_and(|time| time.elapsed().is_ok_and(|age| age < SAME_START));
    let known = fs::read_to_string(&last).ok().filter(|_| is_new);
    let problem = if let Some(problem) = known {
        problem
    } else {
        let problem = match fetch(store, end)? {
            Some(problem) => missing(&problem),
            None => match forward(store, &begun) {
                Ok(()) => String::new(),
                Err(Stop::Retry(message) | Stop::Unsettled(message)) => missing(
                    // Another session may be at work on the file, as the text of the start says.
                    &message
                        .replace("; save it first", "")
                        .replace("; save them first", ""),
                ),
            },
        };
        write(&last, &problem)?;
        problem
    };
    if !tells {
        return Ok(Refreshed::default());
    }
    let path = begun.git_dir.join(NEWS);
    let content = fs::read_to_string(&path).unwrap_or_default();
    let mut texts: Vec<String> = held(store, &content)
        .filter_map(|line| line.split_once(' '))
        .map(|(_, text)| text.to_owned())
        .collect();
    texts.push(problem);
    match pull::aside(store) {
        Ok(files) if files.is_empty() => {}
        Ok(files) => texts.push(format!(
            "A pull that stopped halfway left {}. Take over what the store lacks, then delete them.",
            short(&named(&files.iter().collect::<Vec<_>>()))
        )),
        Err(error) => texts.push(format!(
            "Kuma cannot list the files that a stopped pull left: {}.",
            short(&error.to_string())
        )),
    }
    texts.retain(|text| !text.is_empty());
    Ok(Refreshed {
        text: Some(texts.join(" ")).filter(|text| !text.is_empty()),
        news: Some((path, content)),
    })
}

/// The lines of the news whose commit the branch holds. A move that stopped leaves a line of a
/// commit that never came.
fn held<'a>(store: &Path, content: &'a str) -> impl Iterator<Item = &'a str> {
    content
        .lines()
        .filter(move |line| !lacks(store, line.split(' ').next().unwrap_or_default()))
}

/// Whether the branch is known not to hold `commit`. When git cannot tell, the news stay, because
/// nothing brings lost news back.
fn lacks(store: &Path, commit: &str) -> bool {
    save::git(store, ["merge-base", "--is-ancestor", commit, "HEAD"])
        .is_ok_and(|output| output.status.code() == Some(1))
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

/// Moves the store folder to the last commit of the remote when that one descends from its own.
fn forward(store: &Path, begun: &save::Begun) -> Result<(), Stop> {
    let branch = pull::branch(store)?;
    let this = pull::commit_id(store, "HEAD")?;
    let other = pull::commit_id(store, "@{upstream}")?;
    let ancestor = pull::ancestor(store, &this, &other)?;
    if ancestor == other {
        // The text names the saves that wait for a push.
        return Ok(());
    }
    let sides = Sides {
        ancestor,
        this,
        other,
        followed: rename::Names::new(),
    };
    if sides.ancestor != sides.this {
        return Err(Stop::Retry(
            "this machine has commits that the remote lacks, and the next save tries to join both sides"
                .to_owned(),
        ));
    }
    // Every later session would lose its memory to a format that this program cannot read.
    pull::refuse_other_format(store, &sides)?;
    let files = pull::changed(store, &sides.this, &sides.other)?;
    let path = begun.git_dir.join(NEWS);
    let waiting = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = held(store, &waiting).map(str::to_owned).collect();
    let write_with = |lines: &mut Vec<String>, end: &str| {
        lines.push(format!("{} {}{end}", sides.other, news(&files)));
        write(&path, &lines.join("\n"))
    };
    // The news are on disk before the move and the check comes after both, so a hook that is
    // stopped in between neither loses the news nor makes every later start repeat the check.
    if !files.is_empty() {
        write_with(&mut lines, UNCHECKED)?;
    }
    let moved = pull::move_to(store, begun, &branch, &sides.this, &sides.other);
    if !files.is_empty() {
        lines.pop();
        if moved.is_err() {
            // Git can fail after it moved the branch, and the news then hold.
            if lacks(store, &sides.other) {
                write(&path, &lines.join("\n"))?;
            }
        } else if is_small(store, &sides.other, &files) {
            write_with(&mut lines, &checked(store, &sides))?;
        }
    }
    moved
}

/// What comes from the other machine. It names no page, because somebody else can have written the
/// name of one from outside, and every session reads this text.
fn news(files: &BTreeSet<PathBuf>) -> String {
    let mut text = format!(
        "Another machine changed {}. Read a page again before you rely on what this session read earlier.",
        count(files.len(), "file", "files")
    );
    let shared: Vec<&PathBuf> = files
        .iter()
        .filter(|path| {
            store::is_kind_file(path)
                || [Path::new("hot.md"), Path::new(STORE_FILE)].contains(&path.as_path())
        })
        .collect();
    if !shared.is_empty() {
        let _ = write!(
            text,
            " Tell the owner what changed in {}, because it counts in every session.",
            short(&named(&shared))
        );
    }
    text
}

/// What the never rules say about the files that a move brought.
fn checked(store: &Path, sides: &Sides) -> String {
    let mut found = Checked::default();
    let remark = pull::look_at_pulled(store, &sides.this, &sides.other, &mut found);
    if !found.findings.is_empty() {
        " A secret or hidden characters came with them. Run `kuma check` and tell the owner."
            .to_owned()
    } else if remark.is_empty() {
        String::new()
    } else {
        format!(" But {}.", short(&remark))
    }
}

/// Whether the check of `files` ends well before the hook does.
fn is_small(store: &Path, commit: &str, files: &BTreeSet<PathBuf>) -> bool {
    if files.len() > CHECKED_FILES {
        return false;
    }
    let format = "--format=%(objectsize) %(path)";
    let Ok(list) = save::git_bytes(store, ["ls-tree", "-r", "-z", format, commit]) else {
        return false;
    };
    let (mut all, mut changed) = (0, 0);
    for entry in list.split(|byte| *byte == 0) {
        let mut parts = entry.splitn(2, |byte| *byte == b' ');
        let size = parts
            .next()
            .map(save::text)
            .and_then(|size| size.parse::<u64>().ok());
        if let (Some(size), Some(name)) = (size, parts.next()) {
            all += size;
            if files.contains(&save::path_of(name)) {
                changed += size;
            }
        }
    }
    all <= CHECKED_STORE && changed <= CHECKED_BYTES
}

/// Fetches from the remote, and returns why that failed.
fn fetch(store: &Path, end: Instant) -> Result<Option<String>, Error> {
    let (remote, name) = pull::upstream(store, &pull::branch(store)?)?;
    let mut command = save::git_command(store);
    command
        .args(["fetch", "--quiet", "--no-auto-maintenance"])
        // By name, git reports a branch that is gone and asks no other remote.
        .args([&remote, &name])
        .stdout(Stdio::null());
    let end = end.min(Instant::now() + FETCH_LIMIT);
    let problem = run_unattended(store, command, end)?;
    Ok(problem.map(|problem| match problem.as_str() {
        TOO_LONG => {
            "the fetch took too long, and the next save of a change fetches without a limit"
                .to_owned()
        }
        problem => format!("the fetch failed: {problem}"),
    }))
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
    command
        // Nobody sits at a hook, so no window and no prompt may ask for a password.
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GCM_INTERACTIVE", "never")
        .stdin(Stdio::null())
        // The ssh of a stopped git can live on, and kuma would wait for the end of a pipe.
        .stderr(output);
    let own_ssh = ["GIT_SSH_COMMAND", "GIT_SSH"]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
        || save::git(folder, ["config", "core.sshCommand"])?
            .status
            .success();
    if !own_ssh {
        command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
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
            let message = save::one_line(&message);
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
fn stop(child: &mut Child) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_that_came_after_the_text_was_built_stay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("news");
        for (now, stays) in [("One.", false), ("One.\nTwo.", true)] {
            fs::write(&path, now).unwrap();
            let news = Some((path.clone(), "One.".to_owned()));
            Refreshed { text: None, news }.told();
            assert_eq!(path.exists(), stays, "{now}");
        }
    }
}
