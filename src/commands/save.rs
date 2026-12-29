//! `kuma save` and the pre-commit hook of a store: format, check, commit, then pull and push
//! (D-15), with the guard on the never rules (D-32).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::check;
use crate::check::answers::{self, Notes};
use crate::check::change::{Checked, DEAD_LINK, check_change, edits, look_again, rumdl_failed};
use crate::check::health;
use crate::check::rumdl::{is_own_file, linted, rumdl};
use crate::commands::output::{fail, name_undone, print_checked, print_pull, sync_code, sync_note};
use crate::commands::{from_store_root, now, stamp};
use crate::page::files::{self, normalize};
use crate::page::finding::{Finding, Rule};
use crate::page::kinds::{self, Kinds};
use crate::page::parts;
use crate::store::commit::{make_commit, move_with_index, tidy};
use crate::store::files::Files;
use crate::store::folder::{self, begin};
use crate::store::git::{
    Error, args, files_at, git, git_command, git_ok, ignored, one_line, path_of, text, unsaved,
};
use crate::store::location::{self, Env};
use crate::store::snapshot::Snapshot;
use crate::sync::pull::{self, Pull};

/// The variable with which the hook lets a plain `git commit` loosen the never rules (D-32). Anyone can set it, so the guard stops mistakes, not a determined agent.
pub(crate) const LOOSEN: &str = "KUMA_SAVE_LOOSEN";

/// What a save did.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// None of the files changed.
    Nothing(Pull),
    /// The files and the notes were committed.
    Saved {
        /// The short hash of the commit.
        commit: String,
        /// The files that changed, as paths from the store root; none when the commit holds
        /// only notes.
        files: Vec<PathBuf>,
        /// The checks, with any warnings.
        checked: Checked,
        /// The pull and the push.
        pull: Pull,
    },
    /// A check refused the change, and nothing was committed.
    Refused(Checked),
    /// The save names files that the undo of a stopped pull put back, and nothing was committed.
    PutBack {
        /// The ones whose other text was set aside.
        aside: Vec<PathBuf>,
        /// The ones that were missing.
        missing: Vec<PathBuf>,
    },
}

/// Formats, checks and commits the named files with the notes as trailers, then pulls and pushes.
///
/// `paths` are read from the store root, as in fields; an absolute path inside the store works
/// too. A deleted file is named like any other. Only these files go into the commit, so another
/// session's unsaved edits stay out of it. The answers in `notes` must agree with the change of
/// their items, and a change that answers a proposal must be named (D-24).
pub(crate) fn save(
    store: &Path,
    paths: &[PathBuf],
    loosen: bool,
    notes: &Notes,
    now: &str,
) -> Result<Outcome, Error> {
    let begun = begin(store)?;
    let root = normalize(store);
    let named: BTreeSet<PathBuf> = paths
        .iter()
        .filter_map(|path| relative(&root, path).ok())
        .collect();
    let of = |files: &BTreeSet<PathBuf>| -> Vec<PathBuf> {
        named.intersection(files).cloned().collect()
    };
    let (aside, mut missing) = (of(&begun.aside), of(&begun.missing));
    if !missing.is_empty() {
        // The list can come from a killed command, and somebody can have changed the file since.
        let changed = folder::unlike(store, &begun.missing, "HEAD")?;
        missing.retain(|file| !changed.contains(file));
    }
    if !aside.is_empty() || !missing.is_empty() {
        return Ok(Outcome::PutBack { aside, missing });
    }
    let files = resolve(store, paths)?;
    // The commit takes a whole index, which would end the merge without the files that wait in it.
    if ["MERGE_HEAD", "CHERRY_PICK_HEAD"]
        .iter()
        .any(|open| begun.git_dir.join(open).exists())
    {
        return Err(Error::Git(
            "a merge or a cherry-pick of a plain git command is open in the store; finish or abort it, and save again".to_owned(),
        ));
    }
    let status = if files.is_empty() {
        String::new()
    } else {
        git_ok(
            store,
            args(
                &["status", "--porcelain", "-z", "--untracked-files=all", "--"],
                &files,
            ),
        )?
    };
    if status.is_empty() && notes.is_empty() {
        return Ok(Outcome::Nothing(pull::catch_up(store, &begun)));
    }
    folder::free_index(&begun.git_dir).map_err(Error::Git)?;
    // Git can skip the changes of a file, and the commit then stores the text of the last one.
    let files = if status.is_empty() { Vec::new() } else { files };
    let markdown = linted(store, &files);
    if !markdown.is_empty() {
        let output = rumdl(store, "fmt", &markdown)?;
        if !output.status.success() {
            let message = text(&output.stderr);
            return Err(rumdl_failed("fmt", &message, check::run(store, None)));
        }
        sort_lines(store, &files, &markdown)?;
    }
    stamp_items(store, &files, now)?;
    let head = git_ok(store, ["rev-parse", "HEAD"])?.trim().to_owned();
    let snapshot = Snapshot::of_save(store, &head, &files)?;
    let differing = snapshot.named(store, &head, &files)?;
    if let Some(other) = snapshot
        .differing(store, &head, &[])?
        .difference(&differing)
        .next()
    {
        return Err(Error::BadPath(
            other.clone(),
            "would go too, because a named file takes its place; move that one out of the store, save the deletion alone, and move it back",
        ));
    }
    // The formatting can undo the only change, and git refuses a commit that changes nothing.
    let changed = !differing.is_empty();
    // Another staged version would stop the pull, or go into a later commit.
    let restage = !status.is_empty() && !changed;
    if !changed && notes.is_empty() {
        snapshot.stage(store, &files, &begun.lock, None)?;
        return Ok(Outcome::Nothing(pull::catch_up(store, &begun)));
    }
    let new = Files::of_index(store, Some(&snapshot.index()))?;
    let last = Files::of_tree(store, &head, Some(&new))?;
    let mut checked = check_change(&new, &last, &files, loosen)?;
    let edits = edits(store, &last, &new, &files)?;
    checked.answers =
        answers::disagreements(notes, &answers::changes(&edits), answers::forgets(&edits));
    if checked.refuses() {
        return refused(store, &new, checked);
    }
    checked.look_again = look_again(&last, &new, &files, &edits);
    let named = files;
    let files: Vec<PathBuf> = differing.into_iter().collect();
    let tree = snapshot.written(store)?;
    let input = || begun.lock.share();
    let message = message(&files, notes);
    let commit = make_commit(store, &tree, Some(&head), &message, &input)?;
    let staged: &[PathBuf] = if restage || changed { &named } else { &[] };
    move_with_index(store, &begun, &snapshot, staged, (&commit, &head), &message)?;
    tidy(store)?;
    let commit = git_ok(store, ["rev-parse", "--short", "HEAD"])?
        .trim()
        .to_owned();
    Ok(Outcome::Saved {
        commit,
        files,
        checked,
        pull: pull::sync(store, &begun),
    })
}

/// Puts the dated lines of `pages` in the order that their kinds declare. The kinds are those that the
/// commit will hold: the last ones, with the kind files among the named `files`. Another session can
/// have an unsaved edit in any other file.
fn sort_lines(store: &Path, files: &[PathBuf], pages: &[PathBuf]) -> Result<(), Error> {
    let kinds = kinds_of_save(store, files)?;
    for page in pages {
        let full = store.join(page);
        let error = |error| Error::Io(page.clone(), error);
        // The check names a page that is no UTF-8 text.
        let text = String::from_utf8(fs::read(&full).map_err(error)?).ok();
        let read = files::kind_of(page, &kinds).zip(text);
        if let Some(sorted) = read.and_then(|(kind, text)| parts::in_order(&text, kind)) {
            fs::write(&full, sorted).map_err(error)?;
        }
    }
    Ok(())
}

/// Writes into each named item when its text changed and when the owner confirmed it.
fn stamp_items(store: &Path, files: &[PathBuf], now: &str) -> Result<(), Error> {
    let is_named = |path: &Path| files::is_markdown(path) && files.iter().any(|file| file == path);
    let items: Vec<&PathBuf> = files
        .iter()
        .filter(|file| files::is_markdown(file) && is_own_file(store, file))
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    let kinds = kinds_of_save(store, files)?;
    let last: BTreeMap<PathBuf, Vec<u8>> = files_at(store, "HEAD", is_named)?.into_iter().collect();
    for item in items {
        let full = store.join(item);
        let error = |error| Error::Io(item.clone(), error);
        // The check names an item that is no UTF-8 text.
        let Ok(text) = String::from_utf8(fs::read(&full).map_err(error)?) else {
            continue;
        };
        let last = last.get(item).and_then(|last| str::from_utf8(last).ok());
        if let Some(stamped) = stamp::stamped(item, &text, last, &kinds, now) {
            fs::write(&full, stamped).map_err(error)?;
        }
    }
    Ok(())
}

/// The kinds that the commit of these named files will hold.
fn kinds_of_save(store: &Path, files: &[PathBuf]) -> Result<Kinds, Error> {
    let mut held: BTreeMap<PathBuf, Vec<u8>> = files_at(store, "HEAD", files::is_kind_file)?
        .into_iter()
        .collect();
    for file in files.iter().filter(|file| files::is_kind_file(file)) {
        // The save deletes a named file that is gone.
        match fs::read(store.join(file)) {
            Ok(content) => held.insert(file.clone(), content),
            Err(_) => held.remove(file),
        };
    }
    let texts = held.iter();
    Ok(kinds::load(texts.map(|(path, text)| {
        (path.as_path(), str::from_utf8(text).ok())
    })))
}

/// A refused save. When a finding misses a file, the new files that the save does not name are listed,
/// because one of them can be the missing one.
fn refused(store: &Path, new: &Files, mut checked: Checked) -> Result<Outcome, Error> {
    let misses_file = |finding: &Finding| {
        matches!(
            finding.rule,
            Rule::MissingPath
                | Rule::MissingSource
                | Rule::MissingNoteLink
                | Rule::UnlinkedText
                | Rule::MissingLink
        )
    };
    let is_dead_link = |line: &String| line.contains(DEAD_LINK);
    if !checked.findings.iter().any(misses_file) && !checked.markdown.iter().any(is_dead_link) {
        return Ok(Outcome::Refused(checked));
    }
    let files: Vec<String> = unsaved(store)?
        .iter()
        .filter(|file| !files::is_hidden(file))
        .filter(|file| store.join(file).exists() && new.file(file).is_none())
        .map(|file| file.display().to_string().replace(char::is_control, " "))
        .collect();
    if !files.is_empty() {
        checked.look_again.push(format!(
            "new files that this save does not name: {}; when a line above needs one of them, save it in the same command",
            files.join(", ")
        ));
    }
    Ok(Outcome::Refused(checked))
}

/// The checks of the pre-commit hook: what the commit stores, as the index holds it, against
/// Kuma's rules, rumdl and the guard on the never rules.
pub(crate) fn pre_commit(store: &Path, loosen: bool) -> Result<Checked, Error> {
    // For a commit of named files, git writes an index of its own and names it here.
    let index = std::env::var_os("GIT_INDEX_FILE").map(PathBuf::from);
    let mut diff = git_command(store);
    if let Some(index) = &index {
        diff.env("GIT_INDEX_FILE", index);
    }
    let staged = diff
        .args(["diff", "--cached", "--name-only", "-z", "--no-renames"])
        .output()
        .map_err(|error| Error::Git(format!("cannot run git: {error}")))?;
    if !staged.status.success() {
        return Err(Error::Git(format!(
            "git diff failed: {}",
            one_line(&staged.stderr)
        )));
    }
    let changed: Vec<PathBuf> = staged
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(path_of)
        .collect();
    let new = Files::of_index(store, index.as_deref())?;
    // The first commit of a store has none before it.
    let has_commit = git(store, ["rev-parse", "--verify", "--quiet", "HEAD"])?
        .status
        .success();
    let last = if has_commit {
        Files::of_tree(store, "HEAD", Some(&new))?
    } else {
        Files::default()
    };
    check_change(&new, &last, &changed, loosen)
}

/// The path given to a save as a path from `root`, the store root.
fn relative(root: &Path, path: &Path) -> Result<PathBuf, Error> {
    let Some(relative) = files::from_root(root, path) else {
        return Err(Error::BadPath(path.to_path_buf(), "is outside the store"));
    };
    // A line break in a name would write a line of its own into the commit message.
    if relative.to_string_lossy().contains(char::is_control) {
        let shown = relative.to_string_lossy().replace(char::is_control, " ");
        return Err(Error::BadPath(
            PathBuf::from(shown),
            "has a line break or another control character in its name",
        ));
    }
    if relative.as_os_str().is_empty() || relative.iter().any(|name| name == ".git") {
        return Err(Error::BadPath(
            path.to_path_buf(),
            "is not a file of the store",
        ));
    }
    Ok(relative)
}

/// Turns the paths given to a save into paths from the store root.
fn resolve(store: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, Error> {
    let root = normalize(store);
    let mut files = Vec::new();
    for path in paths {
        let relative = &relative(&root, path)?;
        match fs::symlink_metadata(root.join(relative)) {
            Ok(meta) if meta.is_dir() => {
                return Err(Error::BadPath(path.clone(), "is a folder; name its files"));
            }
            Ok(_) => {
                if !ignored(store, [relative])?.is_empty() {
                    return Err(Error::BadPath(
                        path.clone(),
                        "is ignored by git, so no save can take it",
                    ));
                }
            }
            Err(_) => {
                // A deletion is saved only for a file of the last commit, which the snapshot starts from.
                let known = git_ok(
                    store,
                    args(
                        &["ls-tree", "-z", "HEAD", "--"],
                        std::slice::from_ref(relative),
                    ),
                )?;
                // The entry is `<mode> <type> <object>`, a tab and the name.
                match known.split(' ').nth(1) {
                    None => {
                        return Err(Error::BadPath(
                            path.clone(),
                            "names no file, and the last commit has none",
                        ));
                    }
                    Some("tree") => {
                        return Err(Error::BadPath(
                            path.clone(),
                            "was a folder in the last commit; name its files",
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
        if !files.contains(relative) {
            files.push(relative.clone());
        }
    }
    Ok(files)
}

/// `Save <path>`, or `Save N files` with the list, then the trailers of the notes; a commit of
/// notes alone is `Save the record`.
pub(crate) fn message(files: &[PathBuf], notes: &Notes) -> String {
    let mut message = match files {
        [] => "Save the record".to_owned(),
        [file] => format!("Save {}", file.display()),
        _ => {
            let mut message = format!("Save {} files\n", files.len());
            for file in files {
                message.push_str("\n- ");
                message.push_str(&file.to_string_lossy());
            }
            message
        }
    };
    let trailers = notes.trailers();
    if !trailers.is_empty() {
        message.push_str("\n\n");
        message.push_str(&trailers.join("\n"));
    }
    message
}

/// Saves the files, and prints what became of them.
pub(crate) fn run(
    flag: Option<&Path>,
    env: &Env,
    paths: &[PathBuf],
    loosen: bool,
    notes: Notes,
) -> ExitCode {
    if paths.is_empty() && notes.checked.is_none() {
        return fail(
            "kuma save",
            "name the files to save, also a file that --yes, --no or --withdraw names; only a save with --health-done may name none",
        );
    }
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma save", &error.to_string()),
    };
    let notes = match notes_from_store_root(&store, notes) {
        Ok(notes) => notes,
        Err(message) => return fail("kuma save", &message),
    };
    let now = match now() {
        Ok(now) => now,
        Err(message) => return fail("kuma save", &message),
    };
    let code = match save(&store, paths, loosen, &notes, &now) {
        Ok(Outcome::Refused(checked)) => {
            print_checked(&checked);
            eprintln!("kuma save: refused, so nothing was committed");
            ExitCode::from(1)
        }
        Ok(Outcome::PutBack { aside, missing }) => {
            for file in &missing {
                let next = if store.join(file).exists() {
                    "it is back at the last commit; if it should go, delete it again and save"
                } else {
                    "the next pull brings it; if it should go, delete it after that and save"
                };
                eprintln!(
                    "kuma save: {} was missing after a pull that stopped halfway, and kuma cannot tell who deleted it, so nothing was committed; {next}",
                    file.display()
                );
            }
            for file in aside {
                eprintln!(
                    "kuma save: {} is back at the last commit, because a pull stopped halfway, and its other text was set aside; nothing was committed",
                    file.display()
                );
            }
            ExitCode::from(1)
        }
        Ok(Outcome::Nothing(pull)) => {
            print_pull(&pull);
            eprintln!("kuma save: nothing to do{}", sync_note(&pull.sync));
            sync_code(&pull.sync)
        }
        Ok(Outcome::Saved {
            commit,
            files,
            checked,
            pull,
        }) => {
            print_checked(&checked);
            print_pull(&pull);
            let what = match files.len() {
                0 => "the record".to_owned(),
                1 => "1 file".to_owned(),
                count => format!("{count} files"),
            };
            eprintln!(
                "kuma save: saved {what} in {commit}{}",
                sync_note(&pull.sync)
            );
            sync_code(&pull.sync)
        }
        Err(error) => fail("kuma save", &error.to_string()),
    };
    name_undone("kuma save", &store);
    code
}

/// The items of the notes as paths from the store root, as the paths of a save are read.
fn notes_from_store_root(store: &Path, notes: Notes) -> Result<Notes, String> {
    let relative = |path: PathBuf| from_store_root(store, &path);
    Ok(Notes {
        answers: notes
            .answers
            .into_iter()
            .map(|(answer, path)| relative(path).map(|path| (answer, path)))
            .collect::<Result<_, _>>()?,
        checked: notes
            .checked
            .map(|commit| health::checked_commit(store, &commit))
            .transpose()
            .map_err(|error| error.to_string())?,
    })
}
