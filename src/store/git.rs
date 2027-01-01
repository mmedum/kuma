//! Runs git, and reads what a store holds in its commits.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, BufRead, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;
use std::thread;

use tempfile::TempDir;

use crate::page::files::{self, STORE_FILE, real_path};
use crate::store::private;

/// Why a save or the hook could not run.
#[derive(Debug)]
pub(crate) enum Error {
    /// A git command failed or could not start.
    Git(String),
    /// A file could not be read or written.
    Io(PathBuf, io::Error),
    /// A path given to the save names no file of the store.
    BadPath(PathBuf, &'static str),
    /// Another command of kuma holds the lock.
    Locked,
    /// HEAD names no branch, so a commit would belong to none.
    Detached,
    /// Another git command made a commit in the meantime.
    Moved,
    /// `kuma check` could not run.
    Check(String),
    /// The `[never]` table that the change would commit cannot be read.
    Never(String),
    /// rumdl failed on the files or the settings of the store.
    Rumdl(String),
    /// A command that a check needs is missing or cannot scan, or the copy that it reads is out of
    /// reach.
    Tool(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Git(message)
            | Error::Rumdl(message)
            | Error::Check(message)
            | Error::Tool(message) => write!(f, "{message}"),
            Error::Io(path, error) => write!(f, "{}: {error}", path.display()),
            Error::BadPath(path, why) => write!(f, "{} {why}", path.display()),
            Error::Locked => write!(
                f,
                "another kuma command is saving or pulling in this store; run this again when it is done"
            ),
            Error::Detached => write!(
                f,
                "the store is on no branch; switch to its branch, such as main, and save again"
            ),
            Error::Moved => write!(
                f,
                "another git command made a commit during the save, so nothing was committed; run the save again"
            ),
            Error::Never(message) => write!(
                f,
                "cannot read the [never] table that the change would commit: {message}"
            ),
        }
    }
}

impl std::error::Error for Error {}

/// The files whose content the last commit lacks, deleted ones included.
pub(crate) fn unsaved(store: &Path) -> Result<Vec<PathBuf>, Error> {
    let output = git_command(store)
        // Without these two, `git status` can write to `.git`, also while a save runs.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.fsmonitor=false"])
        .args(["status", "--porcelain", "--untracked-files=all"])
        .args(["--no-renames", "-z", "--", "."])
        .output()
        .map_err(cannot_run)?;
    succeed("git status", &output)?;
    // Each entry is two letters, a space and the name.
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter_map(|entry| entry.get(3..))
        .map(path_of)
        .collect())
}

/// The markdown files, the kind files and the store file as the last commit holds them, with
/// their paths from the store root. A symlink and any other hidden file are left out.
pub(crate) fn committed(store: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    files_at(store, "HEAD", |path| {
        path == Path::new(STORE_FILE)
            || (!files::is_hidden(path) && (files::is_markdown(path) || files::is_kind_file(path)))
    })
}

/// Every file of a commit or a tree, with its mode, a space and its object.
pub(crate) fn entries(store: &Path, tree: &str) -> Result<Vec<(PathBuf, String)>, Error> {
    let list = git_bytes(store, ["ls-tree", "-r", "-z", tree])?;
    // Each entry is `<mode> <type> <object>`, a tab and the name.
    let read = |entry: &[u8]| {
        let tab = entry.iter().position(|byte| *byte == b'\t')?;
        let about = text(&entry[..tab]);
        let mut about = about.split(' ');
        let (mode, object) = (about.next()?, about.nth(1)?);
        Some((path_of(&entry[tab + 1..]), format!("{mode} {object}")))
    };
    Ok(list.split(|byte| *byte == 0).filter_map(read).collect())
}

/// Every file of `index`, or of the index that git uses, with its mode, a space and its object.
pub(crate) fn indexed(store: &Path, index: Option<&Path>) -> Result<Vec<(PathBuf, String)>, Error> {
    let output = git_with_index(store, index)
        .args(["ls-files", "--stage", "-z"])
        .output()
        .map_err(cannot_run)?;
    succeed("git ls-files", &output)?;
    // Each entry is `<mode> <object> <stage>`, a tab and the name.
    let read = |entry: &[u8]| {
        let tab = entry.iter().position(|byte| *byte == b'\t')?;
        let about = text(&entry[..tab]);
        let (entry_of, _) = about.rsplit_once(' ')?;
        Some((path_of(&entry[tab + 1..]), entry_of.to_owned()))
    };
    let entries = output.stdout.split(|byte| *byte == 0);
    Ok(entries.filter_map(read).collect())
}

/// The files of a commit or a tree that `wanted` takes, with their paths from the store root. A
/// symlink is left out.
pub(crate) fn files_at(
    store: &Path,
    tree: &str,
    wanted: impl Fn(&Path) -> bool,
) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    let mut paths = Vec::new();
    let mut objects = Vec::new();
    for (path, entry) in entries(store, tree)? {
        // A mode that starts with 100 is a file, not a symlink or a submodule.
        if entry.starts_with("100")
            && wanted(&path)
            && let Some((_, object)) = entry.split_once(' ')
        {
            paths.push(path);
            objects.push(object.to_owned());
        }
    }

    let mut files = Vec::new();
    for (path, bytes) in paths.into_iter().zip(blobs(store, &objects)?) {
        let Some(bytes) = bytes else {
            return Err(Error::Git(format!(
                "git cat-file gave no content for {}",
                path.display()
            )));
        };
        files.push((path, bytes));
    }
    Ok(files)
}

/// The content of each object, named by its id or as `<commit>:<path>`, in the same order; `None`
/// for one that git does not hold.
pub(crate) fn blobs(store: &Path, objects: &[String]) -> Result<Vec<Option<Vec<u8>>>, Error> {
    let mut found = Vec::new();
    each_blob(
        store,
        objects,
        |_, _| true,
        |_, blob| {
            found.push(match blob {
                Blob::Read(content) => Some(content),
                Blob::Missing | Blob::Unread(_) => None,
            });
            Ok(())
        },
    )?;
    Ok(found)
}

/// An object that git was asked for.
pub(crate) enum Blob {
    /// Git does not hold it.
    Missing,
    /// Its size, when the caller did not want its content.
    Unread(u64),
    /// Its content.
    Read(Vec<u8>),
}

/// Gives each object to `take`, one after the other, with its position in `objects`, so that large
/// files do not fill the memory together. `wanted` gets its size and says whether it is read.
pub(crate) fn each_blob(
    store: &Path,
    objects: &[String],
    wanted: impl Fn(usize, u64) -> bool,
    mut take: impl FnMut(usize, Blob) -> Result<(), Error>,
) -> Result<(), Error> {
    if objects.is_empty() {
        return Ok(());
    }
    let mut names = objects.join("\n");
    names.push('\n');
    let mut child = git_command(store)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot_run)?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let read = thread::scope(|scope| {
        // A thread of its own writes the names, because git stops reading them while its output
        // waits. When git stops early, its output tells it.
        scope.spawn(move || {
            if let Some(mut stdin) = stdin {
                let _ = stdin.write_all(names.as_bytes());
            }
        });
        let mut output = BufReader::new(
            stdout
                .ok_or(io::ErrorKind::BrokenPipe)
                .map_err(|kind| cannot_run(kind.into()))?,
        );
        for at in 0..objects.len() {
            take(at, next_blob(&mut output, |size| wanted(at, size))?)?;
        }
        Ok(())
    });
    let output = child.wait_with_output().map_err(cannot_run)?;
    match read {
        // Git says why it stopped, and the reader knows only that it did.
        Err(_) if !output.status.success() && !output.stderr.is_empty() => {
            Err(failed("git cat-file", &output))
        }
        read => read,
    }
}

/// The next object in the output of `git cat-file --batch`: a line that ends with its size, then its
/// bytes and a line break. For a missing one, the line ends with a word.
fn next_blob(output: &mut impl BufRead, wanted: impl Fn(u64) -> bool) -> Result<Blob, Error> {
    let stopped = || Error::Git("git cat-file stopped early".to_owned());
    let failed = |error: io::Error| Error::Git(format!("cannot read from git: {error}"));
    let mut line = Vec::new();
    output.read_until(b'\n', &mut line).map_err(failed)?;
    if line.pop() != Some(b'\n') {
        return Err(stopped());
    }
    let line = text(&line);
    let Some(size) = line.rsplit(' ').next().and_then(|size| size.parse().ok()) else {
        return Ok(Blob::Missing);
    };
    // The line break after the content is read with it.
    let mut rest = output.take(size + 1);
    let (blob, read) = if wanted(size) {
        let mut content = Vec::new();
        let read = rest.read_to_end(&mut content).map_err(failed)?;
        content.pop();
        (Blob::Read(content), read as u64)
    } else {
        let read = io::copy(&mut rest, &mut io::sink()).map_err(failed)?;
        (Blob::Unread(size), read)
    };
    if read == size + 1 {
        Ok(blob)
    } else {
        Err(stopped())
    }
}

/// Runs a git command with `input` on its stdin.
pub(crate) fn with_input(command: &mut Command, input: &[u8]) -> Result<Output, Error> {
    feed(command.stdout(Stdio::piped()), input)
}

/// Runs a git command with `input` on its stdin, and leaves its stdout as the caller set it.
pub(crate) fn feed(command: &mut Command, input: &[u8]) -> Result<Output, Error> {
    let mut child = command
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot_run)?;
    let stdin = child.stdin.take();
    // A thread of its own writes the input, because git stops reading it while its output waits.
    thread::scope(|scope| {
        scope.spawn(move || {
            // When git stops early, its exit code or its output tells it.
            if let Some(mut stdin) = stdin {
                let _ = stdin.write_all(input);
            }
        });
        child.wait_with_output()
    })
    .map_err(cannot_run)
}

/// The ones of `files` that git ignores.
pub(crate) fn ignored<'a>(
    store: &Path,
    files: impl IntoIterator<Item = &'a PathBuf>,
) -> Result<BTreeSet<PathBuf>, Error> {
    let mut names = Vec::new();
    for file in files {
        names.extend_from_slice(b"./");
        names.extend_from_slice(&listed([&files::portable(file)]));
    }
    if names.is_empty() {
        return Ok(BTreeSet::new());
    }
    let output = with_input(
        git_command(store)
            // This command refuses the variable. It matches a whole name, and no pattern starts
            // with `./`.
            .env_remove("GIT_LITERAL_PATHSPECS")
            .args(["check-ignore", "-z", "--stdin"]),
        &names,
    )?;
    // Git exits 1 when it ignores none of the files.
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(failed("git check-ignore", &output));
    }
    let names = output.stdout.split(|byte| *byte == 0);
    Ok(names
        .filter(|name| !name.is_empty())
        .map(|name| path_of(name.strip_prefix(b"./").unwrap_or(name)))
        .collect())
}

pub(crate) fn args(first: &[&str], files: &[PathBuf]) -> Vec<OsString> {
    first
        .iter()
        .map(OsString::from)
        .chain(files.iter().map(|file| file.as_os_str().to_owned()))
        .collect()
}

/// A git command without any `GIT_` variable.
fn bare_git() -> Command {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_uppercase().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command
}

/// A git command that finds its repository by the folder alone. In a hook of another repository,
/// variables such as `GIT_DIR` name that one.
pub(crate) fn plain_git() -> Command {
    static LOCAL: LazyLock<Vec<String>> = LazyLock::new(|| {
        let output = bare_git().args(["rev-parse", "--local-env-vars"]).output();
        // When this one cannot run, no other git command can.
        output.map_or_else(
            |_| Vec::new(),
            |output| text(&output.stdout).lines().map(str::to_owned).collect(),
        )
    });
    let mut command = Command::new("git");
    for name in LOCAL.iter() {
        // A person sets this one for every repository, such as an identity in a container. The
        // settings of one `git -c` come in GIT_CONFIG_PARAMETERS instead.
        if name != "GIT_CONFIG_COUNT" {
            command.env_remove(name);
        }
    }
    command
}

pub(crate) fn git_command(store: &Path) -> Command {
    let mut command = plain_git();
    // Without a repository of its own, the store would get the one of a folder above.
    if let Some(above) = real_path(store).parent() {
        command.env("GIT_CEILING_DIRECTORIES", above);
    }
    // A folder inside a clone can itself be a repository with settings that start a program.
    command.args(["-c", "safe.bareRepository=explicit"]);
    // A save runs without a person at the terminal, so git must fail rather than ask.
    command.arg("-C").arg(store).env("GIT_TERMINAL_PROMPT", "0");
    // Git would read a name such as `:(top)` or `.n*` as a pattern for other files.
    command.env("GIT_LITERAL_PATHSPECS", "1");
    command
}

/// A git command that reads and writes `index`, or the index of the store without one.
pub(crate) fn git_with_index(store: &Path, index: Option<&Path>) -> Command {
    let mut command = git_command(store);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    command
}

/// An index of its own that starts with the files of a commit, in a temporary folder that is removed
/// when it is dropped.
pub(crate) struct OwnIndex(TempDir);

impl OwnIndex {
    pub(crate) fn of_commit(store: &Path, commit: &str) -> Result<OwnIndex, Error> {
        let dir = private::folder().map_err(|error| Error::Io(std::env::temp_dir(), error))?;
        let index = OwnIndex(dir);
        git_ok_with_index(store, &index.path(), ["read-tree", commit])?;
        Ok(index)
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.0.path().join("index")
    }

    /// Stores the files of the index as a tree, and returns its id.
    pub(crate) fn write_tree(&self, store: &Path) -> Result<String, Error> {
        let tree = git_ok_with_index(store, &self.path(), ["write-tree"])?;
        Ok(tree.trim().to_owned())
    }
}

/// The files that `index`, or the index of the store, holds in another version than `commit`: the
/// ones that `files` names, or all of them without a name.
pub(crate) fn staged(
    store: &Path,
    index: Option<&Path>,
    commit: &str,
    files: &[PathBuf],
) -> Result<BTreeSet<PathBuf>, Error> {
    let output = git_with_index(store, index)
        .args(["diff-index", "--cached", "--name-only", "--no-renames"])
        .args(["-z", commit, "--"])
        .args(files)
        .output()
        .map_err(cannot_run)?;
    succeed("git diff-index", &output)?;
    Ok(paths_of(&output.stdout).collect())
}

/// A git command for the caller to share the lock with. A monitor of the file system that the
/// owner set up can live on, and git would hand it the lock.
pub(crate) fn git_with_lock(store: &Path) -> Command {
    let mut command = git_command(store);
    command.args(["-c", "core.fsmonitor=false"]);
    command
}

pub(crate) fn git<I, S>(store: &Path, arguments: I) -> Result<Output, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git_command(store)
        .args(arguments)
        .output()
        .map_err(cannot_run)
}

/// Runs git in the store and returns its output; a failure is an error that names the command.
pub(crate) fn git_ok<I, S>(store: &Path, arguments: I) -> Result<String, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git_bytes(store, arguments).map(|output| text(&output))
}

/// The output of `git_ok` as bytes, because a file name may not be UTF-8.
pub(crate) fn git_bytes<I, S>(store: &Path, arguments: I) -> Result<Vec<u8>, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let arguments: Vec<S> = arguments.into_iter().collect();
    let output = git(store, &arguments)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        // Settings such as `-c log.showRoot=true` can stand before the name of the command.
        let mut names = arguments.iter().map(|name| name.as_ref().to_string_lossy());
        let name = names.find(|name| !name.starts_with('-') && !name.contains('='));
        let name = name.unwrap_or_default();
        Err(failed(&format!("git {name}"), &output))
    }
}

/// Runs git with `GIT_INDEX_FILE` set, so that it reads and writes that index, not the store's.
pub(crate) fn git_ok_with_index<I, S>(
    store: &Path,
    index: &Path,
    arguments: I,
) -> Result<String, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = git_with_index(store, Some(index))
        .args(arguments)
        .output()
        .map_err(cannot_run)?;
    succeed("git", &output)?;
    Ok(text(&output.stdout))
}

pub(crate) fn git_dir(store: &Path) -> Result<PathBuf, Error> {
    // The second line is the way up to the top of the repository, and empty at the top.
    let found = git_ok(store, ["rev-parse", "--absolute-git-dir", "--show-cdup"])?;
    let mut lines = found.lines();
    let git_dir = lines.next().unwrap_or_default();
    if lines.next().is_some_and(|up| !up.is_empty()) {
        return Err(Error::Git(format!(
            "{} has no git repository of its own",
            store.display()
        )));
    }
    Ok(PathBuf::from(git_dir))
}

#[cfg(unix)]
pub(crate) fn path_of(name: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(name))
}

#[cfg(not(unix))]
pub(crate) fn path_of(name: &[u8]) -> PathBuf {
    PathBuf::from(text(name))
}

pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Git's message on one line, for a report of one line.
pub(crate) fn one_line(bytes: &[u8]) -> String {
    text(bytes)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The commits that a merge joins, as full ids.
pub(crate) struct Sides {
    /// The last commit that both sides share.
    pub(crate) ancestor: String,
    /// The last commit of this machine.
    pub(crate) this: String,
    /// The last commit of the remote.
    pub(crate) other: String,
}

pub(crate) fn commit_id(store: &Path, name: &str) -> Result<String, Error> {
    let name = format!("{name}^{{commit}}");
    Ok(git_ok(store, ["rev-parse", "--verify", &name])?
        .trim()
        .to_owned())
}

/// The full name of the branch that the store is on.
pub(crate) fn branch(store: &Path) -> Result<String, Error> {
    Ok(git_ok(store, ["symbolic-ref", "HEAD"])?.trim().to_owned())
}

/// The files that differ between two commits or trees. A renamed file counts under both names.
pub(crate) fn changed(store: &Path, from: &str, to: &str) -> Result<BTreeSet<PathBuf>, Error> {
    let names = git_bytes(
        store,
        [
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            from,
            to,
        ],
    )?;
    Ok(paths_of(&names).collect())
}

/// The paths in an output of git that ends each one with a zero byte.
pub(crate) fn paths_of(names: &[u8]) -> impl Iterator<Item = PathBuf> {
    names
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(path_of)
}

/// The paths as git reads them on stdin with `-z`.
pub(crate) fn listed<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> Vec<u8> {
    let mut list = Vec::new();
    for path in paths {
        list.extend_from_slice(path.as_os_str().as_encoded_bytes());
        list.push(0);
    }
    list
}

pub(crate) fn names<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> String {
    let names: Vec<String> = paths
        .into_iter()
        .map(|path| path.display().to_string())
        .collect();
    names.join(", ")
}

/// The remote and the branch there that `branch` pulls from.
pub(crate) fn upstream(store: &Path, branch: &str) -> Result<(String, String), Error> {
    let upstream = git_ok(
        store,
        [
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)",
            branch,
        ],
    )?;
    let (remote, name) = upstream.trim_end().split_once('\0').unwrap_or_default();
    Ok((remote.to_owned(), name.to_owned()))
}

/// The error when git itself does not start.
#[expect(clippy::needless_pass_by_value, reason = "`map_err` hands it over")]
pub(crate) fn cannot_run(error: io::Error) -> Error {
    Error::Git(format!("cannot run git: {error}"))
}

/// The error of a command that ran and failed, with the message of git.
pub(crate) fn failed(command: &str, output: &Output) -> Error {
    Error::Git(format!("{command} failed: {}", one_line(&output.stderr)))
}

pub(crate) fn succeed(command: &str, output: &Output) -> Result<(), Error> {
    if output.status.success() {
        Ok(())
    } else {
        Err(failed(command, output))
    }
}

pub(crate) fn has_upstream(store: &Path) -> bool {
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

/// The id of the last commit, or none in a store without a commit.
pub(crate) fn last_commit(store: &Path) -> Result<Option<String>, Error> {
    let head = git(store, ["rev-parse", "--quiet", "--verify", "HEAD"])?;
    match head.status.code() {
        Some(0) => Ok(Some(text(&head.stdout).trim().to_owned())),
        Some(1) => Ok(None),
        _ => Err(failed("git rev-parse", &head)),
    }
}
