//! Creates a store: its files, its git repository, and the line in the settings that names it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::page::defaults;
use crate::page::files::{CORE, FRONT_PAGE, STORE_FILE, normalize};
use crate::page::kinds;
use crate::store::git;
use crate::store::location::{Env, Error, Outcome, locate, read_settings, write_store_setting};
use crate::store::setup;

/// The rumdl settings of a new store: the markdown rules that the items follow.
const STORE_RUMDL: &str = r##"[global]
# A dated line holds a date, a text and a source on one line.
disable = ["MD013"]
# Only spacing rules may rewrite a file. Every other finding is reported and fixed by hand,
# because some fixes change meaning: a line that starts with "#52" becomes a heading.
fixable = ["MD009", "MD012", "MD022", "MD031", "MD032", "MD047", "MD058", "MD071"]
# Raw material stays byte for byte as it was added.
exclude = ["sources/**"]

# One form for each construct, so that every file reads the same way.
[MD003]
style = "atx"

[MD004]
style = "dash"

[MD046]
style = "fenced"

[MD048]
style = "backtick"

[per-file-ignores]
# The Open Knowledge Format gives the front page both a title and level-1 headings.
"index.md" = ["MD025"]
"##;

/// The front page of a new store, for a reader that does not know Kuma.
const FRONT_PAGE_TEXT: &str = r#"---
okf_version: "0.3"
title: Kuma
description: What one person told Claude or handed over, kept to be found again in a later session
---

# Start here

- [Core](hot.md) - what Claude reads at the start of every session

# How to read an item

A folder holds the items of one kind, and `kinds/` describes each kind:

- `people/` - one page per person
- `projects/` - one page per project
- `concepts/` - one page per topic
- `decisions/` - one item per decision, with its reason
- `facts/` - one item per fact about the owner
- `sources/` - what the owner handed over, unchanged, with notes beside it
- `history/` - older lines of long pages

A heading such as "Rests on" says how the items below it belong together, and each link there can give a reason.

- A dated line reads `date | what is true | who or what says it`.
- A line that ends in `| proposed` is a guess of Claude that the owner has not confirmed.
- A line that ends in `| set-aside` is such a guess that nobody answered.
- A line that ends in `| claimed` is only what its source says.
- An item with `status: draft` waits for the owner, so nothing in it is a fact yet.
- `generated` says when the text last changed, and `verified` when the owner confirmed it.
- A field that starts with `x-kuma-` is one of Kuma. `x-kuma-origin` says who first supplied the item.
"#;

/// The store file of a new store: its format and the default level of the never rules (D-18).
const STORE_FILE_TEXT: &str = r#"store_format = 2

# The never rules: the level of secrets is "block", "warn" or "off".
[never]
secrets = "block"
# The SHA-256 of each matched text that the owner allowed as a false alarm.
allowed = []
"#;

/// The git attributes of a new store. Git for Windows can turn line ends into CRLF, but a raw file
/// must keep its bytes, and every machine must read the same text. The other three attributes also
/// change bytes, when a setting for every repository gives them to a type of file.
const STORE_ATTRIBUTES: &str = "* text=auto eol=lf\nsources/** -text -filter -ident -working-tree-encoding\nsources/*.md text eol=lf\n";

/// What git leaves out of a new store: the settings of Obsidian and a file that the Finder of macOS
/// writes, because somebody can look at the store with both.
const STORE_IGNORE: &str = ".obsidian/\n.DS_Store\n";

/// The text of a new core page.
const CORE_TEXT: &str = "---\ntitle: Core\n---\n";
/// What stands around the name of the owner in the core.
const OWNER: (&str, &str) = ("\nThe owner is ", ".\n");

/// The files that `kuma init` writes into a new store, as paths from the store root.
const STORE_FILES: [(&str, &str); 7] = [
    (STORE_FILE, STORE_FILE_TEXT),
    (".rumdl.toml", STORE_RUMDL),
    (".gitattributes", STORE_ATTRIBUTES),
    (".gitignore", STORE_IGNORE),
    (FRONT_PAGE, FRONT_PAGE_TEXT),
    (CORE, CORE_TEXT),
    ("erased.md", "---\ntitle: Erased\n---\n"),
];

/// Creates a store: a new git repository with a `.kuma.toml`, the markdown settings, the core
/// and the list of erased topics.
///
/// The core names the owner when `name` is given.
///
/// The store is `path`, else the store that kuma would use. Only a `path` is written into the
/// settings file, when kuma would not find it otherwise, because `--store` and `KUMA_STORE`
/// choose a store for one run. Everything that can fail before the store exists is checked
/// first; when a later step fails, `init` removes what it created.
pub(crate) fn init(
    path: Option<&Path>,
    name: Option<&str>,
    flag: Option<&Path>,
    env: &Env,
) -> Result<Outcome, Error> {
    let store = match (path, flag) {
        (Some(_), Some(_)) => return Err(Error::TwoFolders),
        (Some(path), None) => env.absolute(path),
        (None, _) => locate(flag, env)?.path,
    };
    let settings_file = match path {
        Some(_) => settings_to_change(&store, env)?,
        None => None,
    };
    let failed = |error: git::Error| Error::Git(store.clone(), error.to_string());
    if store.join(STORE_FILE).exists() {
        if !setup::is_prepared(&store) {
            return Err(Error::AlreadyAStore(store));
        }
        // An earlier run was killed right before the first commit.
        setup::first_commit(&store).map_err(failed)?;
        if let Some(file) = &settings_file {
            write_store_setting(file, &store)?;
        }
        return Ok(Outcome {
            store,
            settings: settings_file,
        });
    }
    // Without git no store can exist, so its absence is found before anything is created.
    git(&store, &["--version".as_ref()])?;
    let created = prepare_folder(&store)?;
    let made = if created.is_some() {
        create_aside(&store, name)
    } else {
        fill_store(&store, name).and_then(|()| setup::prepare(&store).map_err(failed))
    };
    let is_made = made.is_ok();
    if is_made {
        // Git can choose the identity by the folder, so the commit waits until the store is in its
        // place. Another run can finish the store meanwhile, so a failure here removes nothing.
        setup::first_commit(&store).map_err(|error| {
            let message = format!("{error}; when that is solved, run the same `kuma init` again");
            Error::Git(store.clone(), message)
        })?;
    }
    let result = made.and_then(|()| match &settings_file {
        Some(file) => write_store_setting(file, &store),
        None => Ok(()),
    });
    if let Err(error) = result {
        // AlreadyAStore here means that another run finished the store meanwhile; it stays.
        // A finished store stays too when somebody saved or wrote something in it.
        let is_used = is_made && !setup::is_new(&store);
        if !matches!(error, Error::AlreadyAStore(_)) && !is_used {
            undo_init(&store, created.as_deref(), is_made);
        }
        return Err(error);
    }
    Ok(Outcome {
        store,
        settings: settings_file,
    })
}

/// The name of the owner in the core of a store that `init` just made.
pub(crate) fn owner(store: &Path) -> Option<String> {
    let core = fs::read_to_string(store.join(CORE)).ok()?;
    let name = core.strip_prefix(CORE_TEXT)?.strip_prefix(OWNER.0)?;
    name.strip_suffix(OWNER.1).map(str::to_owned)
}

/// The name of the owner in the text of a core page, when one line of it says only that, as
/// `kuma init --name` writes it. A longer sentence can say anything after the name.
pub(crate) fn owner_in(core: &str) -> Option<&str> {
    core.lines().find_map(|line| {
        let name = line.strip_prefix(OWNER.0.trim_start())?;
        let name = name.strip_suffix(OWNER.1.trim_end())?;
        let is_name = !name.starts_with(char::is_lowercase) && !name.contains([',', ';', ':']);
        (is_name && !name.trim().is_empty()).then_some(name)
    })
}

/// The settings file, when kuma would not find `store` without a new line in it.
fn settings_to_change(store: &Path, env: &Env) -> Result<Option<PathBuf>, Error> {
    let file = env.settings_file()?;
    let named = read_settings(&file)?.store.map(|named| normalize(&named));
    let found = match named {
        Some(named) => named,
        None => normalize(&env.default_store()?),
    };
    if found == store {
        return Ok(None);
    }
    store
        .to_str()
        .ok_or_else(|| Error::NotUtf8(store.to_path_buf()))?;
    Ok(Some(file))
}

/// Builds the store in a folder beside its place and moves it there when it is complete, so that a
/// `kuma init` that is killed leaves no half store.
fn create_aside(store: &Path, owner: Option<&str>) -> Result<(), Error> {
    let around = store.parent().unwrap_or(store);
    let io_error = |error| Error::Io(store.to_path_buf(), error);
    let aside = tempfile::Builder::new()
        .prefix(".kuma-init-")
        .tempdir_in(around)
        .map_err(io_error)?;
    // The system chooses the rights of the temporary folder, and a store has the usual ones.
    let build = aside.path().join("store");
    fs::create_dir(&build).map_err(io_error)?;
    let named = |message: String| Error::Git(store.to_path_buf(), message);
    fill_store(&build, owner).map_err(|error| match error {
        Error::Git(_, message) => named(message),
        error => error,
    })?;
    setup::prepare(&build).map_err(|error| named(error.to_string()))?;
    fs::rename(&build, store).map_err(|error| {
        if store.join(STORE_FILE).exists() {
            Error::AlreadyAStore(store.to_path_buf())
        } else if store.exists() {
            Error::NotEmpty(store.to_path_buf())
        } else {
            io_error(error)
        }
    })
}

/// Makes sure that `store` is an empty folder, or that it is missing and the folder around it
/// exists. For a missing one, returns the topmost folder that was missing, so that a failed init can
/// remove it.
fn prepare_folder(store: &Path) -> Result<Option<PathBuf>, Error> {
    let io_error = |error| Error::Io(store.to_path_buf(), error);
    match fs::read_dir(store) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                Err(Error::NotEmpty(store.to_path_buf()))
            } else {
                Ok(None)
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let topmost = store
                .ancestors()
                .take_while(|folder| !folder.exists())
                .last()
                .unwrap_or(store)
                .to_path_buf();
            if let Some(parent) = store.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
            // A symlink to no folder reads as missing too.
            if store.is_symlink() {
                return Err(Error::NotEmpty(store.to_path_buf()));
            }
            Ok(Some(topmost))
        }
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
            Err(Error::NotAFolder(store.to_path_buf()))
        }
        Err(error) => Err(io_error(error)),
    }
}

/// Runs git init and writes the files of a new store. `.kuma.toml` comes last and only when it
/// does not exist, so a folder is a store only once everything else is in place.
fn fill_store(store: &Path, owner: Option<&str>) -> Result<(), Error> {
    git(
        store,
        &[
            "init".as_ref(),
            "--quiet".as_ref(),
            "--initial-branch=main".as_ref(),
            store.as_os_str(),
        ],
    )?;
    for (name, text) in STORE_FILES.iter().filter(|(name, _)| *name != STORE_FILE) {
        let file = store.join(name);
        fs::write(&file, text).map_err(|error| Error::Io(file, error))?;
    }
    if let Some(owner) = owner {
        let file = store.join(CORE);
        let text = [CORE_TEXT, OWNER.0, owner, OWNER.1].concat();
        fs::write(&file, text).map_err(|error| Error::Io(file, error))?;
    }
    let kinds_folder = store.join(kinds::FOLDER);
    fs::create_dir(&kinds_folder).map_err(|error| Error::Io(kinds_folder, error))?;
    for (name, bytes) in defaults::files() {
        let file = store.join(name);
        fs::write(&file, bytes).map_err(|error| Error::Io(file, error))?;
    }
    let file = store.join(STORE_FILE);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .and_then(|mut handle| io::Write::write_all(&mut handle, STORE_FILE_TEXT.as_bytes()))
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                Error::AlreadyAStore(store.to_path_buf())
            } else {
                Error::Io(file, error)
            }
        })
}

/// Removes what a failed init created: the store when `is_made` says that it exists, with the empty
/// folders up to `created`, or else the entries it wrote into a folder that was empty before.
fn undo_init(store: &Path, created: Option<&Path>, is_made: bool) {
    if let Some(topmost) = created {
        if is_made {
            let _ = fs::remove_dir_all(store);
        }
        // Another run can have put its own store there, and `remove_dir` takes only an empty folder.
        for folder in store.ancestors().skip(1) {
            if !folder.starts_with(topmost) || fs::remove_dir(folder).is_err() {
                break;
            }
        }
    } else {
        let _ = fs::remove_dir_all(store.join(".git"));
        let _ = fs::remove_dir_all(store.join(kinds::FOLDER));
        for (name, _) in STORE_FILES {
            let _ = fs::remove_file(store.join(name));
        }
    }
}

/// Runs git with `args`, and turns a failure into an error that names `store`.
fn git(store: &Path, args: &[&std::ffi::OsStr]) -> Result<(), Error> {
    let output = git::plain_git()
        .args(args)
        .output()
        .map_err(|error| Error::Git(store.to_path_buf(), error.to_string()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Git(
            store.to_path_buf(),
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}
