//! Where the store lives, and what makes a folder a store.
//!
//! The store is found in this order: the `--store` flag, `KUMA_STORE`, the `store` key of the
//! settings file, and the default `~/.local/share/kuma`.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::page::files::{STORE_FILE, STORE_FORMAT, normalize};
use crate::store::git;
use crate::store::setup;

/// The parts of the environment that decide where the settings and the store are.
#[derive(Debug, Clone, Default)]
pub struct Env {
    /// The current folder, against which a relative path is read.
    pub cwd: PathBuf,
    /// `HOME`, else `USERPROFILE` on Windows.
    pub home: Option<PathBuf>,
    /// `XDG_CONFIG_HOME`.
    pub xdg_config_home: Option<PathBuf>,
    /// `XDG_DATA_HOME`.
    pub xdg_data_home: Option<PathBuf>,
    /// `KUMA_STORE`.
    pub kuma_store: Option<PathBuf>,
}

impl Env {
    /// The environment of this process. An empty variable counts as unset.
    pub(crate) fn from_process() -> io::Result<Env> {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Ok(Env {
            cwd: std::env::current_dir()?,
            home: var("HOME").or_else(|| {
                if cfg!(windows) {
                    var("USERPROFILE")
                } else {
                    None
                }
            }),
            xdg_config_home: var("XDG_CONFIG_HOME"),
            xdg_data_home: var("XDG_DATA_HOME"),
            kuma_store: var("KUMA_STORE"),
        })
    }

    /// The settings file: `$XDG_CONFIG_HOME/kuma/config.toml`, else `~/.config/kuma/config.toml`.
    pub fn settings_file(&self) -> Result<PathBuf, Error> {
        base(
            self.xdg_config_home.as_deref(),
            self.home.as_deref(),
            ".config",
        )
        .map(|dir| dir.join("kuma").join("config.toml"))
    }

    /// The default store: `$XDG_DATA_HOME/kuma`, else `~/.local/share/kuma`.
    pub fn default_store(&self) -> Result<PathBuf, Error> {
        base(
            self.xdg_data_home.as_deref(),
            self.home.as_deref(),
            ".local/share",
        )
        .map(|dir| dir.join("kuma"))
    }

    /// A path as given by a user, read from the current folder, without `.` and `..`.
    pub(crate) fn absolute(&self, path: &Path) -> PathBuf {
        normalize(&self.cwd.join(path))
    }
}

/// The XDG Base Directory Specification counts a relative value as invalid, so it is ignored.
fn base(xdg: Option<&Path>, home: Option<&Path>, fallback: &str) -> Result<PathBuf, Error> {
    match (
        xdg.filter(|dir| dir.is_absolute()),
        home.filter(|dir| dir.is_absolute()),
    ) {
        (Some(dir), _) => Ok(dir.to_path_buf()),
        (None, Some(home)) => Ok(home.join(fallback)),
        (None, None) => Err(Error::NoHome),
    }
}

/// Where the path of the store came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The `--store` flag.
    Flag,
    /// The `KUMA_STORE` variable.
    Variable,
    /// The folder given to `kuma use`.
    Argument,
    /// The `store` key of the settings file.
    Settings(PathBuf),
    /// The default place.
    Default,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Flag => write!(f, "--store"),
            Source::Variable => write!(f, "KUMA_STORE"),
            Source::Argument => write!(f, "the argument"),
            Source::Settings(file) => write!(f, "{}", file.display()),
            Source::Default => write!(f, "the default"),
        }
    }
}

/// The path of the store and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// The absolute path of the store folder.
    pub path: PathBuf,
    /// Where the path came from.
    pub source: Source,
}

/// Why kuma cannot find, read or create a store.
#[derive(Debug)]
pub enum Error {
    /// Neither the XDG variable nor `HOME` gives an absolute folder.
    NoHome,
    /// A file or folder could not be read or written.
    Io(PathBuf, io::Error),
    /// The settings file cannot be read as kuma's settings.
    Settings(PathBuf, String),
    /// A path cannot be written into a TOML file, because it is not UTF-8.
    NotUtf8(PathBuf),
    /// The store folder does not exist.
    Missing(Located),
    /// The path names a file, not a folder.
    NotAFolder(PathBuf),
    /// The folder exists but holds no `.kuma.toml`.
    NotAStore(PathBuf),
    /// `kuma init` was given a folder and `--store` as well.
    TwoFolders,
    /// `.kuma.toml` cannot be read as a store file.
    StoreFile(PathBuf, String),
    /// The store has a newer format than this kuma reads.
    NewerFormat(PathBuf, i64),
    /// The store has an older format than this kuma reads.
    OlderFormat(PathBuf, i64),
    /// `kuma init` was given a folder that already holds a store.
    AlreadyAStore(PathBuf),
    /// `kuma init` was given a folder that holds files.
    NotEmpty(PathBuf),
    /// `git init` failed.
    Git(PathBuf, String),
    /// `kuma use` was given a shallow clone, which lacks the history that the record reads.
    Shallow(PathBuf),
    /// `kuma use` was given the files of a store without its git repository.
    NoRepository(PathBuf),
    /// `kuma use` was given another working folder of a store.
    Worktree(PathBuf),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoHome => write!(
                f,
                "HOME is not set to an absolute folder, so kuma cannot find its settings or the default store"
            ),
            Error::Io(path, error) => write!(f, "cannot read or write {}: {error}", path.display()),
            Error::Settings(path, message) => {
                write!(
                    f,
                    "cannot use the settings in {}: {message}",
                    path.display()
                )
            }
            Error::NotUtf8(path) => write!(
                f,
                "{} is not valid UTF-8, so it cannot be written into a TOML file",
                path.display()
            ),
            Error::Missing(located) => write!(
                f,
                "no store at {} (from {}); run `kuma init` to create one or `kuma use <path>` to point at one",
                located.path.display(),
                located.source
            ),
            Error::NotAFolder(path) => {
                write!(f, "{} is a file, not a folder", path.display())
            }
            Error::TwoFolders => write!(
                f,
                "give the folder either to `kuma init` or to --store, not to both"
            ),
            Error::NotAStore(path) => write!(
                f,
                "{} is not a Kuma store: it holds no {STORE_FILE}; run `kuma init` to create one",
                path.display()
            ),
            Error::StoreFile(path, message) => {
                write!(f, "cannot read {}: {message}", path.display())
            }
            Error::NewerFormat(path, format) => write!(
                f,
                "the store at {} has format {format}, and this kuma reads format {STORE_FORMAT}; install a newer kuma",
                path.display()
            ),
            Error::OlderFormat(path, format) => write!(
                f,
                "the store at {} has format {format}, which is older than format {STORE_FORMAT} that this kuma reads",
                path.display()
            ),
            Error::AlreadyAStore(path) => write!(
                f,
                "{} is already a Kuma store; run `kuma use {}` to point at it, unless `kuma path` already prints it",
                path.display(),
                path.display()
            ),
            Error::NotEmpty(path) => write!(
                f,
                "{} is not empty; give `kuma init` a new or empty folder",
                path.display()
            ),
            Error::Git(path, message) => {
                write!(f, "git failed in {}: {message}", path.display())
            }
            Error::NoRepository(path) => write!(
                f,
                "{} holds the files of a store without its git repository; clone the whole repository of the store and use that folder",
                path.display()
            ),
            Error::Worktree(path) => write!(
                f,
                "{} is a second working folder of a store, made by `git worktree add`; use the first one",
                path.display()
            ),
            Error::Shallow(path) => write!(
                f,
                "{} is a shallow clone, and kuma needs the whole history; run `git -C {} fetch --unshallow` first",
                path.display(),
                path.display()
            ),
        }
    }
}

impl std::error::Error for Error {}

/// The settings that kuma keeps per machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    /// The store, an absolute path.
    pub store: Option<PathBuf>,
    /// Whether the start of a session looks for a newer release of kuma. By default, it does.
    pub look_for_releases: Option<bool>,
}

/// Reads the settings file. A missing file gives empty settings.
pub(crate) fn read_settings(file: &Path) -> Result<Settings, Error> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(error) => return Err(Error::Io(file.to_path_buf(), error)),
    };
    let bad = |message: String| Error::Settings(file.to_path_buf(), message);
    let table: toml::Table = text
        .parse()
        .map_err(|error: toml::de::Error| bad(error.to_string()))?;
    let mut settings = Settings::default();
    for (key, value) in table {
        match (key.as_str(), value) {
            ("store", toml::Value::String(path)) => {
                let path = PathBuf::from(path);
                if !path.is_absolute() {
                    return Err(bad(format!(
                        "`store` must be an absolute path, not {}",
                        path.display()
                    )));
                }
                settings.store = Some(path);
            }
            ("store", _) => return Err(bad("`store` must be a string".to_owned())),
            ("look_for_releases", toml::Value::Boolean(looks)) => {
                settings.look_for_releases = Some(looks);
            }
            ("look_for_releases", _) => {
                return Err(bad("`look_for_releases` must be true or false".to_owned()));
            }
            (other, _) => return Err(bad(format!("unknown key `{other}`"))),
        }
    }
    Ok(settings)
}

/// Writes `store` into the settings file, creating the file and its folder when missing.
///
/// Comments in the file stay. The new file replaces the old one in one rename, so a reader never
/// sees half a file.
pub fn write_store_setting(file: &Path, store: &Path) -> Result<(), Error> {
    read_settings(file)?;
    let text = store
        .to_str()
        .ok_or_else(|| Error::NotUtf8(store.to_path_buf()))?;
    let io_error = |error| Error::Io(file.to_path_buf(), error);
    let old = match fs::read_to_string(file) {
        Ok(old) => old,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(io_error(error)),
    };
    let mut document: toml_edit::DocumentMut =
        old.parse().map_err(|error: toml_edit::TomlError| {
            Error::Settings(file.to_path_buf(), error.to_string())
        })?;
    document["store"] = toml_edit::value(text);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(io_error)?;
    }
    // A settings file that is a symlink, as a dotfile manager keeps it, stays one: the new text
    // replaces the file that the link points to.
    let target = match fs::symlink_metadata(file) {
        Ok(meta) if meta.file_type().is_symlink() => fs::canonicalize(file).map_err(io_error)?,
        _ => file.to_path_buf(),
    };
    let mut temporary = target.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, document.to_string())
        .map_err(|error| Error::Io(temporary.clone(), error))?;
    if let Ok(meta) = fs::metadata(&target) {
        fs::set_permissions(&temporary, meta.permissions())
            .map_err(|error| Error::Io(temporary.clone(), error))?;
    }
    fs::rename(&temporary, &target).map_err(|error| {
        // The temporary file is ours, and a failed rename leaves it behind.
        let _ = fs::remove_file(&temporary);
        io_error(error)
    })
}

/// Finds the path of the store, without checking that it is one.
pub fn locate(flag: Option<&Path>, env: &Env) -> Result<Located, Error> {
    if let Some(path) = flag {
        return Ok(Located {
            path: env.absolute(path),
            source: Source::Flag,
        });
    }
    if let Some(path) = &env.kuma_store {
        return Ok(Located {
            path: env.absolute(path),
            source: Source::Variable,
        });
    }
    let file = env.settings_file()?;
    if let Some(path) = read_settings(&file)?.store {
        return Ok(Located {
            path: normalize(&path),
            source: Source::Settings(file),
        });
    }
    Ok(Located {
        path: env.default_store()?,
        source: Source::Default,
    })
}

/// Finds the store and checks that it is one that this kuma can read.
pub(crate) fn open(flag: Option<&Path>, env: &Env) -> Result<PathBuf, Error> {
    let located = locate(flag, env)?;
    if located.path.exists() && !located.path.is_dir() {
        return Err(Error::NotAFolder(located.path));
    }
    if !located.path.is_dir() {
        return Err(Error::Missing(located));
    }
    check_store(&located.path)?;
    Ok(located.path)
}

/// Checks that `folder` holds a `.kuma.toml` with a store format that this kuma reads.
pub(crate) fn check_store(folder: &Path) -> Result<(), Error> {
    let file = folder.join(STORE_FILE);
    let bad = |message: String| Error::StoreFile(file.clone(), message);
    let unread = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => Error::NotAStore(folder.to_path_buf()),
        _ => Error::Io(file.clone(), error),
    };
    // A push to the remote can plant a symlink, and a parse error quotes the text that it reads.
    let kind = fs::symlink_metadata(&file).map_err(unread)?.file_type();
    if kind.is_symlink() {
        return Err(bad(
            "it is a symlink, which kuma does not follow; put the file itself there".to_owned(),
        ));
    }
    if !kind.is_file() {
        return Err(bad("it is not a regular file".to_owned()));
    }
    let text = fs::read_to_string(&file).map_err(unread)?;
    let table: toml::Table = text
        .parse()
        .map_err(|error: toml::de::Error| bad(error.to_string()))?;
    // The format comes first, because another one can have other keys.
    match table.get("store_format") {
        None => Err(bad("`store_format` is missing".to_owned())),
        Some(toml::Value::Integer(format)) if *format > STORE_FORMAT => {
            Err(Error::NewerFormat(folder.to_path_buf(), *format))
        }
        Some(toml::Value::Integer(format)) if *format < STORE_FORMAT => {
            Err(Error::OlderFormat(folder.to_path_buf(), *format))
        }
        Some(toml::Value::Integer(_)) => Ok(()),
        Some(_) => Err(bad("`store_format` must be a whole number".to_owned())),
    }?;
    // The check reads `[never]`, so that a broken table stops a save but not a read (D-31).
    let is_known = |key: &str| ["store_format", "never"].contains(&key);
    match table.keys().find(|key| !is_known(key)) {
        Some(key) => Err(bad(format!("unknown key `{key}`"))),
        None => Ok(()),
    }
}

/// What `kuma init` or `kuma use` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// The store.
    pub store: PathBuf,
    /// The settings file that now names the store, if kuma wrote one.
    pub settings: Option<PathBuf>,
}

/// Points the settings at an existing store, such as a clone on a second machine.
pub(crate) fn use_store(path: &Path, env: &Env) -> Result<Outcome, Error> {
    let store = env.absolute(path);
    if store.exists() && !store.is_dir() {
        return Err(Error::NotAFolder(store));
    }
    if !store.is_dir() {
        return Err(Error::Missing(Located {
            path: store,
            source: Source::Argument,
        }));
    }
    check_store(&store)?;
    if !store.join(".git").exists() {
        return Err(Error::NoRepository(store));
    }
    let failed = |error: git::Error| Error::Git(store.clone(), error.to_string());
    // The setting for the hook would change for the first working folder too.
    if setup::is_linked_worktree(&store).map_err(failed)? {
        return Err(Error::Worktree(store));
    }
    // The answers of the owner stand in the history, so part of them would be missing (D-24).
    let shallow = git::plain_git()
        .arg("-C")
        .arg(&store)
        .args(["rev-parse", "--is-shallow-repository"])
        .output()
        .map_err(|error| Error::Git(store.clone(), error.to_string()))?;
    if String::from_utf8_lossy(&shallow.stdout).trim() == "true" {
        return Err(Error::Shallow(store));
    }
    setup::install_hook(&store).map_err(|error| Error::Git(store.clone(), error.to_string()))?;
    let settings_file = env.settings_file()?;
    write_store_setting(&settings_file, &store)?;
    Ok(Outcome {
        store,
        settings: Some(settings_file),
    })
}
