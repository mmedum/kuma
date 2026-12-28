//! The version of this program, and whether a newer release exists (D-52).

use std::fmt;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::store::git::{self, Error};
use crate::store::unattended;

/// The version with the commit that the program is built from, when the build knew it.
pub(crate) const VERSION: &str = env!("KUMA_VERSION");

/// Where the releases are. Each one is a tag such as `v0.2.0`.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// How long the look may take when a session starts. It runs beside the fetch, which has as long.
const START_LIMIT: Duration = Duration::from_secs(3);

/// How long the look may take when somebody waits for the answer.
const ASKED_LIMIT: Duration = Duration::from_secs(15);

/// The file in the git folder of the store with the day of the last look and the newest release that
/// a look found, each on a line.
const NOTE: &str = "kuma/release";

/// The number of a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Release(u64, u64, u64);

impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Release {
    /// Reads a number such as `0.2.0`. A version before a release, such as `0.2.0-rc.1`, is none.
    fn read(text: &str) -> Option<Release> {
        let mut parts = text.split('.').map(str::parse);
        let release = Release(
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        );
        // Another form, such as `+1.02.0`, would name a tag that does not exist.
        (release.to_string() == text).then_some(release)
    }

    /// What brings this release to a machine.
    pub(crate) fn update(self) -> String {
        format!(
            "`cargo install --git {REPOSITORY} --tag v{self} --locked`, or put the program from {REPOSITORY}/releases/tag/v{self} in the place of the old one when it came as a download, then `claude plugin marketplace update kuma` and `claude plugin update kuma@kuma`"
        )
    }
}

/// The newest release, when it is newer than this program.
pub(crate) fn newer() -> Result<Option<Release>, Error> {
    Ok(look(ASKED_LIMIT)?.filter(|release| is_newer(*release)))
}

/// One line for the start of a session when a newer release exists. It looks at most once a day, and
/// a look that fails says nothing, because the session loses nothing by it.
pub(crate) fn note(store: &Path, today: &str) -> Option<String> {
    let path = git::git_dir(store).ok()?.join(NOTE);
    let text = fs::read_to_string(&path).unwrap_or_default();
    let (day, known) = text.split_once('\n').unwrap_or_default();
    let mut newest = Release::read(known);
    // The day is written first, because every session would look again without it.
    if day != today && unattended::write(&path, &format!("{today}\n{known}")).is_ok() {
        newest = look(START_LIMIT).ok().flatten().or(newest);
        if let Some(release) = newest {
            let _ = unattended::write(&path, &format!("{today}\n{release}"));
        }
    }
    let newest = newest.filter(|release| is_newer(*release))?;
    Some(format!(
        "Kuma {newest} is out, and this machine has {}. Tell the owner in one line and offer to update. After the yes, run {}, and say that Claude Code needs a restart.",
        env!("CARGO_PKG_VERSION"),
        newest.update()
    ))
}

fn is_newer(release: Release) -> bool {
    Release::read(env!("CARGO_PKG_VERSION")).is_some_and(|this| release > this)
}

/// The newest release in the repository of `kuma`.
fn look(limit: Duration) -> Result<Option<Release>, Error> {
    let end = Instant::now() + limit;
    let io_error = |error| Error::Io(std::env::temp_dir(), error);
    // An empty variable gives an empty path, which has no absolute form.
    let temp = std::path::absolute(Path::new(".").join(std::env::temp_dir())).map_err(io_error)?;
    let folder = tempfile::tempdir_in(&temp).map_err(io_error)?;
    let file = tempfile::NamedTempFile::new_in(&temp).map_err(io_error)?;
    let mut command = git::git_command(folder.path());
    command
        // The question needs no account, and the owner's settings and `.netrc` can add one. The
        // settings of the system stay, because Git for Windows keeps its certificates there.
        .env("HOME", folder.path())
        .env("XDG_CONFIG_HOME", folder.path())
        .env_remove("GIT_CONFIG_GLOBAL")
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("NETRC")
        // A repository around the folder can add settings too.
        .env("GIT_CEILING_DIRECTORIES", &temp)
        // On macOS, the settings of the system name the keychain.
        .args(["-c", "credential.helper="])
        .args(["ls-remote", "--tags", "--refs", REPOSITORY, "v*"])
        .stdout(Stdio::from(file.reopen().map_err(io_error)?));
    if let Some(problem) = unattended::run_unattended(folder.path(), command, end)? {
        return Err(Error::Git(unattended::short(&problem)));
    }
    let list = fs::read(file.path()).map_err(io_error)?;
    let list = git::text(&list);
    let tags = list
        .lines()
        .filter_map(|line| line.split_once("refs/tags/v"));
    Ok(tags.filter_map(|(_, number)| Release::read(number)).max())
}

#[cfg(test)]
mod tests {
    use super::Release;

    #[test]
    fn only_three_plain_numbers_are_a_release() {
        for text in [
            "",
            "1",
            "0.2",
            "0.2.0.1",
            "0.2.0-rc.1",
            "0.02.0",
            "+1.2.0",
            "0.2.x",
            " 0.2.0",
            "99999999999999999999.0.0",
        ] {
            assert_eq!(Release::read(text), None, "{text}");
        }
        assert_eq!(Release::read("0.2.0"), Some(Release(0, 2, 0)));
    }
}
