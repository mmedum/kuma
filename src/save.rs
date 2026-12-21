//! `kuma save` and the pre-commit hook of a store: format, check, commit, pull with a rebase and
//! push (D-15), with the guard on the never rules (D-32).

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::check;
use crate::finding::{Finding, Severity};
use crate::location::{STORE_FILE, normalize};
use crate::never;

/// The variable that `kuma save --confirm` sets for its commit, so that the hook lets the never
/// rules loosen (D-32). Anyone can set it, so the guard stops mistakes, not a determined agent.
pub const CONFIRM: &str = "KUMA_SAVE_CONFIRM";

/// The folder in the git folder of a store that holds the hook.
const HOOKS: &str = "kuma/hooks";

/// The file in the git folder of a store that lets one save run at a time.
const LOCK: &str = "kuma-save.lock";

/// Why a save or the hook could not run.
#[derive(Debug)]
pub enum Error {
    /// A git command failed or could not start.
    Git(String),
    /// A file could not be read or written.
    Io(PathBuf, io::Error),
    /// A path given to the save names no file of the store.
    BadPath(PathBuf, &'static str),
    /// Another save holds the lock.
    Locked(PathBuf),
    /// `kuma check` could not run.
    Check(check::Error),
    /// The `[never]` table that the change would commit cannot be read.
    Never(String),
    /// rumdl could not run.
    Rumdl(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Git(message) | Error::Rumdl(message) => write!(f, "{message}"),
            Error::Io(path, error) => write!(f, "{}: {error}", path.display()),
            Error::BadPath(path, why) => write!(f, "{} {why}", path.display()),
            Error::Locked(path) => write!(
                f,
                "another save is running; when none is, delete {}",
                path.display()
            ),
            Error::Check(error) => write!(f, "{error}"),
            Error::Never(message) => write!(
                f,
                "cannot read the [never] table that the change would commit: {message}"
            ),
        }
    }
}

impl std::error::Error for Error {}

/// What the checks of a change found.
#[derive(Debug, Default)]
pub struct Checked {
    /// The findings of `kuma check`, warnings included.
    pub findings: Vec<Finding>,
    /// The findings of `rumdl check`, one line each.
    pub markdown: Vec<String>,
    /// How the change loosens the never rules without `--confirm`.
    pub loosened: Vec<String>,
}

impl Checked {
    /// Whether the change may not be committed.
    pub fn refuses(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.severity == Severity::Error)
            || !self.markdown.is_empty()
            || !self.loosened.is_empty()
    }
}

/// What happened between the store and its remote.
#[derive(Debug, PartialEq, Eq)]
pub enum Sync {
    /// The pull and the push worked.
    Pushed,
    /// No commit waited for a push.
    UpToDate,
    /// The branch has no upstream, so nothing was pulled or pushed.
    NoRemote,
    /// The pull or the push failed; the commits stay local.
    Failed(String),
}

/// What a save did.
#[derive(Debug)]
pub enum Outcome {
    /// None of the files changed.
    Nothing(Sync),
    /// The files were committed.
    Saved {
        /// The short hash of the commit.
        commit: String,
        /// The files, as paths from the store root.
        files: Vec<PathBuf>,
        /// The checks, with any warnings.
        checked: Checked,
        /// The pull and the push.
        sync: Sync,
    },
    /// A check refused the change, and nothing was committed.
    Refused(Checked),
}

/// Formats, checks and commits the named files, then pulls with a rebase and pushes.
///
/// `paths` are read from the store root, as in fields; an absolute path inside the store works
/// too. A deleted file is named like any other. Only these files go into the commit, so another
/// session's unsaved edits stay out of it.
pub fn save(store: &Path, paths: &[PathBuf], confirm: bool) -> Result<Outcome, Error> {
    let git_dir = git_dir(store)?;
    let _lock = Lock::take(&git_dir)?;
    let files = resolve(store, paths)?;
    let status = git_ok(
        store,
        args(
            &["status", "--porcelain", "-z", "--untracked-files=all", "--"],
            &files,
        ),
    )?;
    if status.is_empty() {
        return Ok(Outcome::Nothing(push_waiting(store, &git_dir)?));
    }
    let markdown = linted(store, &files);
    if !markdown.is_empty() {
        let output = rumdl(store, "fmt", &markdown)?;
        if !output.status.success() {
            return Err(Error::Rumdl(format!(
                "rumdl fmt failed: {}",
                text(&output.stderr).trim()
            )));
        }
    }
    let store_file = store.join(STORE_FILE);
    let new_never = if files.iter().any(|file| file == Path::new(STORE_FILE)) && store_file.exists()
    {
        Some(fs::read_to_string(&store_file).map_err(|error| Error::Io(store_file, error))?)
    } else {
        None
    };
    let checked = check_changes(store, &files, new_never.as_deref(), confirm)?;
    if checked.refuses() {
        return Ok(Outcome::Refused(checked));
    }
    git_ok(store, args(&["add", "--all", "--"], &files))?;
    let message = message(&files);
    let mut commit = git_command(store);
    commit.args(args(&["commit", "--quiet", "-m", &message, "--"], &files));
    if confirm {
        commit.env(CONFIRM, "1");
    }
    let output = commit
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if !output.status.success() {
        return Err(Error::Git(format!(
            "the commit failed: {}",
            format!("{}\n{}", text(&output.stdout), text(&output.stderr)).trim()
        )));
    }
    let commit = git_ok(store, ["rev-parse", "--short", "HEAD"])?
        .trim()
        .to_owned();
    let sync = sync(store, &git_dir);
    Ok(Outcome::Saved {
        commit,
        files,
        checked,
        sync,
    })
}

/// The checks of the pre-commit hook: the staged files against Kuma's rules and rumdl, and the
/// staged `.kuma.toml` against the guard. `kuma check` reads the files from disk, so a file
/// staged in part is checked as it is on disk.
pub fn pre_commit(store: &Path, confirm: bool) -> Result<Checked, Error> {
    let staged = git_ok(
        store,
        ["diff", "--cached", "--name-only", "-z", "--no-renames"],
    )?;
    let changed: Vec<PathBuf> = staged
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(PathBuf::from)
        .collect();
    let new_never = if changed.iter().any(|file| file == Path::new(STORE_FILE)) {
        let output = git(store, ["show", ":.kuma.toml"])?;
        output.status.success().then(|| text(&output.stdout))
    } else {
        None
    };
    check_changes(store, &changed, new_never.as_deref(), confirm)
}

/// Runs `kuma check` and `rumdl check` on the changed files, and the guard on `new_never`, the
/// text of `.kuma.toml` that the change would commit.
fn check_changes(
    store: &Path,
    changed: &[PathBuf],
    new_never: Option<&str>,
    confirm: bool,
) -> Result<Checked, Error> {
    // A change to the never rules can make them stricter, so the whole store is checked (O-24).
    let whole = changed.iter().any(|file| file == Path::new(STORE_FILE));
    let items: Vec<PathBuf> = changed
        .iter()
        .filter(|file| !hidden(file) && fs::symlink_metadata(store.join(file)).is_ok())
        .cloned()
        .collect();
    let report = check::run(store, (!whole).then_some(items.as_slice())).map_err(Error::Check)?;
    let markdown = linted(store, &items);
    let markdown = if markdown.is_empty() {
        Vec::new()
    } else {
        rumdl_findings(store, &markdown)?
    };
    let loosened = match new_never {
        Some(new) if !confirm => {
            let new = never::parse(new).map_err(Error::Never)?;
            let old = git(store, ["show", "HEAD:.kuma.toml"])?;
            // A store file that HEAD lacks or cannot read guards nothing, so any change fixes it.
            match old
                .status
                .success()
                .then(|| never::parse(&text(&old.stdout)))
            {
                Some(Ok(old)) => never::loosened(&old, &new),
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    };
    Ok(Checked {
        findings: report.findings,
        markdown,
        loosened,
    })
}

/// Pulls with a rebase and pushes; a failure leaves the commits local, so the next save tries
/// again (D-15).
fn sync(store: &Path, git_dir: &Path) -> Sync {
    if !has_upstream(store) {
        return Sync::NoRemote;
    }
    if let Err(message) = pull(store, git_dir) {
        return Sync::Failed(message);
    }
    match git(store, ["push", "--quiet"]) {
        Ok(output) if output.status.success() => Sync::Pushed,
        Ok(output) => Sync::Failed(format!("the push failed: {}", one_line(&output.stderr))),
        Err(error) => Sync::Failed(error.to_string()),
    }
}

/// Pushes the commits that an earlier save left local, if any.
fn push_waiting(store: &Path, git_dir: &Path) -> Result<Sync, Error> {
    if !has_upstream(store) {
        return Ok(Sync::NoRemote);
    }
    let waiting = git_ok(store, ["rev-list", "--count", "@{upstream}..HEAD"])?;
    if waiting.trim() == "0" {
        Ok(Sync::UpToDate)
    } else {
        Ok(sync(store, git_dir))
    }
}

/// Pulls with a rebase when the branch has an upstream. Edits that no save took are stashed
/// and put back. A failed rebase is aborted, so the store is left as it was.
pub fn pull_if_tracked(store: &Path) -> Result<(), String> {
    if !has_upstream(store) {
        return Ok(());
    }
    let git_dir = git_dir(store).map_err(|error| error.to_string())?;
    pull(store, &git_dir)
}

fn pull(store: &Path, git_dir: &Path) -> Result<(), String> {
    match git(store, ["pull", "--rebase", "--autostash", "--quiet"]) {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            if git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists() {
                let _ = git(store, ["rebase", "--abort"]);
            }
            Err(format!("the pull failed: {}", one_line(&output.stderr)))
        }
        Err(error) => Err(error.to_string()),
    }
}

fn has_upstream(store: &Path) -> bool {
    git(
        store,
        [
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .is_ok_and(|output| output.status.success())
}

/// Writes the hook that runs this kuma on a plain `git commit`, and points the store's git
/// settings at it. The setting lives in the store, so a global `core.hooksPath` does not hide
/// the hook.
pub fn install_hook(store: &Path) -> Result<(), Error> {
    let git_dir = git_dir(store)?;
    let hooks = git_dir.join(HOOKS);
    fs::create_dir_all(&hooks).map_err(|error| Error::Io(hooks.clone(), error))?;
    let exe = std::env::current_exe().map_err(|error| Error::Io(PathBuf::from("kuma"), error))?;
    let exe = exe
        .to_str()
        .ok_or_else(|| Error::BadPath(exe.clone(), "is not UTF-8, so no hook can name it"))?;
    let hook = hooks.join("pre-commit");
    let script = format!(
        "#!/bin/sh\n# Runs the checks of kuma save on a plain git commit; kuma init and kuma use write it.\nexec '{}' hook pre-commit\n",
        exe.replace('\'', r"'\''")
    );
    fs::write(&hook, script).map_err(|error| Error::Io(hook.clone(), error))?;
    make_executable(&hook)?;
    // A relative path keeps working when the store moves; git reads it from the store root.
    let value = match (fs::canonicalize(&git_dir), fs::canonicalize(store)) {
        (Ok(git_dir), Ok(root)) if git_dir == root.join(".git") => {
            PathBuf::from(".git").join(HOOKS)
        }
        _ => hooks,
    };
    git_ok(
        store,
        [
            OsStr::new("config"),
            OsStr::new("core.hooksPath"),
            value.as_os_str(),
        ],
    )?;
    Ok(())
}

/// Installs the hook and commits every file of a new store, so the first commit passes the
/// checks too.
pub fn first_commit(store: &Path) -> Result<(), Error> {
    install_hook(store)?;
    git_ok(store, ["add", "--all"])?;
    git_ok(store, ["commit", "--quiet", "-m", "Create the Kuma store"])?;
    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|error| Error::Io(path.to_path_buf(), error))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), Error> {
    Ok(())
}

/// Turns the paths given to a save into paths from the store root.
fn resolve(store: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, Error> {
    let root = normalize(store);
    let mut files = Vec::new();
    for path in paths {
        let full = normalize(&root.join(path));
        let Ok(relative) = full.strip_prefix(&root) else {
            return Err(Error::BadPath(path.clone(), "is outside the store"));
        };
        if relative.as_os_str().is_empty() || relative.iter().any(|name| name == ".git") {
            return Err(Error::BadPath(path.clone(), "is not a file of the store"));
        }
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_dir() => {
                return Err(Error::BadPath(path.clone(), "is a folder; name its files"));
            }
            Ok(_) => {}
            Err(_) => {
                let known = git_ok(
                    store,
                    args(&["ls-files", "-z", "--"], &[relative.to_path_buf()]),
                )?;
                if known.is_empty() {
                    return Err(Error::BadPath(
                        path.clone(),
                        "names no file, and git has none",
                    ));
                }
            }
        }
        if !files.iter().any(|file| file == relative) {
            files.push(relative.to_path_buf());
        }
    }
    Ok(files)
}

/// The files that rumdl reads: markdown files that exist, outside `sources/`, which holds raw
/// material byte for byte, and outside hidden folders.
fn linted(store: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|file| {
            file.extension().is_some_and(|ext| ext == "md")
                && !file.starts_with("sources")
                && !hidden(file)
                && store.join(file).is_file()
        })
        .cloned()
        .collect()
}

fn hidden(file: &Path) -> bool {
    file.iter()
        .any(|name| name.as_encoded_bytes().starts_with(b"."))
}

fn rumdl(store: &Path, command: &str, files: &[PathBuf]) -> Result<Output, Error> {
    Command::new("rumdl")
        .args([command, "--no-cache", "--deny-config-warnings", "--"])
        .args(files)
        .current_dir(store)
        .output()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::Rumdl(
                    "the rumdl command is missing; install rumdl and run the save again".to_owned(),
                )
            } else {
                Error::Rumdl(format!("cannot run rumdl: {error}"))
            }
        })
}

/// The findings of `rumdl check`; it exits 1 when it finds any.
fn rumdl_findings(store: &Path, files: &[PathBuf]) -> Result<Vec<String>, Error> {
    let output = rumdl(store, "check", files)?;
    match output.status.code() {
        Some(0) => Ok(Vec::new()),
        Some(1) => Ok(text(&output.stdout)
            .lines()
            .filter(|line| line.contains(": [MD"))
            .map(str::to_owned)
            .collect()),
        _ => Err(Error::Rumdl(format!(
            "rumdl check failed: {}",
            format!("{}\n{}", text(&output.stdout), text(&output.stderr)).trim()
        ))),
    }
}

fn message(files: &[PathBuf]) -> String {
    if let [file] = files {
        return format!("Save {}", file.display());
    }
    let mut message = format!("Save {} files\n", files.len());
    for file in files {
        message.push_str("\n- ");
        message.push_str(&file.to_string_lossy());
    }
    message
}

fn args(first: &[&str], files: &[PathBuf]) -> Vec<std::ffi::OsString> {
    first
        .iter()
        .map(std::ffi::OsString::from)
        .chain(files.iter().map(|file| file.as_os_str().to_owned()))
        .collect()
}

fn git_command(store: &Path) -> Command {
    let mut command = Command::new("git");
    // A save runs without a person at the terminal, so git must fail rather than ask.
    command.arg("-C").arg(store).env("GIT_TERMINAL_PROMPT", "0");
    command
}

fn git<I, S>(store: &Path, arguments: I) -> Result<Output, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git_command(store)
        .args(arguments)
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))
}

fn git_ok<I, S>(store: &Path, arguments: I) -> Result<String, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let arguments: Vec<S> = arguments.into_iter().collect();
    let output = git(store, &arguments)?;
    if output.status.success() {
        Ok(text(&output.stdout))
    } else {
        let name = arguments.first().map_or_else(String::new, |first| {
            first.as_ref().to_string_lossy().into_owned()
        });
        Err(Error::Git(format!(
            "git {name} failed: {}",
            one_line(&output.stderr)
        )))
    }
}

fn git_dir(store: &Path) -> Result<PathBuf, Error> {
    Ok(PathBuf::from(
        git_ok(store, ["rev-parse", "--absolute-git-dir"])?.trim(),
    ))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Git's message on one line, for a report of one line.
fn one_line(bytes: &[u8]) -> String {
    text(bytes)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lock that lets one save run at a time; dropping it removes the file.
struct Lock(PathBuf);

impl Lock {
    fn take(git_dir: &Path) -> Result<Lock, Error> {
        let path = git_dir.join(LOCK);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => Ok(Lock(path)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(Error::Locked(path)),
            Err(error) => Err(Error::Io(path, error)),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
