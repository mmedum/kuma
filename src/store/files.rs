//! The files of a store, read once from its folder or from git, so that the checks open no file.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::page::document::{RAW_BYTES, RawFile};
use crate::page::files::{is_hidden, is_kind_file, is_markdown, portable};
use crate::page::kinds::{self, Kinds};
use crate::store::git::{self, Blob, Error};
use crate::text::{decode_text, hex, is_text};

/// What the store holds under each path from its root. A path without a file is a symlink, a
/// submodule or a special file, such as a pipe, which nothing reads.
#[derive(Debug, Default)]
pub(crate) struct Files(BTreeMap<PathBuf, Option<File>>);

/// One file. It never holds the bytes of a raw file, which can be large.
#[derive(Debug, Clone, Default)]
pub(crate) struct File {
    /// The size in bytes.
    pub(crate) bytes: u64,
    /// The text, with bytes that are not UTF-8 as U+FFFD; `None` when the file holds no text, is
    /// over [`RAW_BYTES`] or was not read.
    pub(crate) text: Option<String>,
    /// Whether the text is the exact text of the file.
    pub(crate) utf8: bool,
    /// The SHA-256 of a raw file that was read, as lowercase hexadecimal digits.
    pub(crate) sha256: Option<String>,
    /// The mode and the object of git, for a file that came from there.
    entry: Option<String>,
}

/// A file or a folder of the store that cannot be read.
#[derive(Debug)]
pub(crate) struct Unreadable(pub(crate) PathBuf, pub(crate) io::Error);

impl File {
    fn read(path: &Path, content: Vec<u8>) -> File {
        let bytes = content.len() as u64;
        let is_raw = is_raw(path);
        let extension = path.extension().and_then(|ext| ext.to_str());
        let holds_text = if is_raw {
            RawFile::holds_text(extension.unwrap_or(""), &content)
        } else {
            !is_hidden(path) || is_text(&content)
        };
        let sha256 = is_raw.then(|| hex(&Sha256::digest(&content)));
        // Most raw files are not text, and turning a large one into text takes long.
        let text = holds_text.then(|| match String::from_utf8(content) {
            Ok(text) => (text, true),
            // A page is UTF-8 or wrong; any other file can be UTF-16.
            Err(error) if is_raw || is_hidden(path) => (decode_text(error.as_bytes()), false),
            Err(error) => (git::text(error.as_bytes()), false),
        });
        let (text, utf8) = text.map_or((None, false), |(text, utf8)| (Some(text), utf8));
        File {
            bytes,
            text,
            utf8,
            sha256,
            entry: None,
        }
    }

    fn unread(bytes: u64) -> File {
        File {
            bytes,
            ..File::default()
        }
    }
}

/// Whether nothing but the size, the hash and the text of a file counts.
fn is_raw(path: &Path) -> bool {
    !is_hidden(path) && !is_markdown(path) && !is_kind_file(path)
}

/// Whether a file of this size is read. The check names a larger raw file by its size.
fn fits(path: &Path, bytes: u64) -> bool {
    !is_raw(path) || bytes <= RAW_BYTES
}

impl Files {
    /// The files in the folder of a store, without `.git`. `is_read` says which ones are read; of
    /// the others, only the size counts.
    pub(crate) fn in_folder(
        store: &Path,
        is_read: impl Fn(&Path) -> bool,
    ) -> Result<Files, Unreadable> {
        let mut files = BTreeMap::new();
        for path in walk(store).map_err(|error| Unreadable(store.to_path_buf(), error))? {
            let full = store.join(&path);
            let read = fs::symlink_metadata(&full).and_then(|meta| {
                // Reading could follow a link out of the store, or wait forever at a pipe.
                if !meta.is_file() {
                    Ok(None)
                } else if is_read(&path) && fits(&path, meta.len()) {
                    fs::read(&full).map(|content| Some(File::read(&path, content)))
                } else {
                    Ok(Some(File::unread(meta.len())))
                }
            });
            let file = match read {
                Ok(file) => file,
                // Git cannot commit this one, and a save checks what git holds.
                Err(error) if is_hidden(&path) && is_out_of_reach(&error) => Some(File::unread(0)),
                Err(error) => return Err(Unreadable(full, error)),
            };
            files.insert(path, file);
        }
        Ok(Files(files))
    }

    /// The files in the folder of a store, of which the markdown and the kind files are read.
    pub(crate) fn pages(store: &Path) -> Result<Files, Unreadable> {
        Files::in_folder(store, |path| is_markdown(path) || is_kind_file(path))
    }

    /// The files of a commit or a tree, with the bytes that git stores. A file that `known` holds
    /// in the same version comes from there.
    pub(crate) fn of_tree(store: &Path, tree: &str, known: Option<&Files>) -> Result<Files, Error> {
        Files::of_entries(store, git::entries(store, tree)?, known)
    }

    /// The files of `index`, or of the index that git uses.
    pub(crate) fn of_index(store: &Path, index: Option<&Path>) -> Result<Files, Error> {
        Files::of_entries(store, git::indexed(store, index)?, None)
    }

    fn of_entries(
        store: &Path,
        entries: Vec<(PathBuf, String)>,
        known: Option<&Files>,
    ) -> Result<Files, Error> {
        let mut files = BTreeMap::new();
        let mut wanted = Vec::new();
        let mut objects = Vec::new();
        for (path, entry) in entries {
            let object = entry.split_once(' ').map(|(_, object)| object.to_owned());
            let same = known.and_then(|known| known.file(&path));
            let same = same.filter(|file| file.entry.as_ref() == Some(&entry));
            // A mode that starts with 100 is a file, not a symlink or a submodule.
            match object.filter(|_| entry.starts_with("100")) {
                None => _ = files.insert(path, None),
                Some(_) if same.is_some() => _ = files.insert(path, same.cloned()),
                Some(object) => {
                    objects.push(object);
                    wanted.push((path, entry));
                }
            }
        }
        let fits = |at: usize, bytes| wanted.get(at).is_some_and(|(path, _)| fits(path, bytes));
        git::each_blob(store, &objects, fits, |at, blob| {
            let (path, entry) = &wanted[at];
            let file = match blob {
                Blob::Read(content) => File::read(path, content),
                Blob::Unread(bytes) => File::unread(bytes),
                Blob::Missing => {
                    return Err(Error::Git(format!(
                        "git cat-file gave no content for {}",
                        path.display()
                    )));
                }
            };
            let entry = Some(entry.clone());
            files.insert(path.clone(), Some(File { entry, ..file }));
            Ok(())
        })?;
        Ok(Files(files))
    }

    /// The file at a path from the store root.
    pub(crate) fn file(&self, path: &Path) -> Option<&File> {
        self.0.get(path)?.as_ref()
    }

    /// The text of a file, when it is UTF-8.
    pub(crate) fn text(&self, path: &Path) -> Option<&str> {
        let file = self.file(path).filter(|file| file.utf8)?;
        file.text.as_deref()
    }

    /// Every path, sorted, hidden files and symlinks included.
    pub(crate) fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.0.keys()
    }

    /// Every path that is not hidden, sorted, with its file.
    pub(crate) fn visible(&self) -> impl Iterator<Item = (&PathBuf, Option<&File>)> {
        let all = self.0.iter().map(|(path, file)| (path, file.as_ref()));
        all.filter(|(path, _)| !is_hidden(path))
    }

    /// Every hidden file, sorted.
    pub(crate) fn hidden(&self) -> impl Iterator<Item = (&PathBuf, &File)> {
        let all = self.0.iter().filter(|(path, _)| is_hidden(path));
        all.filter_map(|(path, file)| Some((path, file.as_ref()?)))
    }

    /// The kinds that the store declares.
    pub(crate) fn kinds(&self) -> Kinds {
        let files = self.visible().filter(|(path, _)| is_kind_file(path));
        kinds::load(files.filter_map(|(path, file)| {
            let file = file?;
            let text = file.text.as_deref().filter(|_| file.utf8);
            Some((path.as_path(), text))
        }))
    }
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot read {}: {}", self.0.display(), self.1)
    }
}

/// Whether a hidden file or folder is gone or refuses to be read.
fn is_out_of_reach(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
    )
}

/// Every file in the folder, as paths from there. `.git` is left out, because git commits nothing
/// under that name.
pub(crate) fn walk(store: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![(store.to_path_buf(), false)];
    while let Some((folder, is_hidden_folder)) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Err(error) if is_hidden_folder && is_out_of_reach(&error) => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            // The type of the entry itself: a symlink to a folder is not followed.
            let is_dir = entry.file_type()?.is_dir();
            let path = entry.path();
            let relative = portable(path.strip_prefix(store).unwrap_or(&path));
            if entry.file_name() == ".git" {
                continue;
            }
            if is_dir {
                folders.push((path, is_hidden(&relative)));
            } else {
                files.push(relative);
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::git::git_command;

    /// Runs git in the throwaway repository at `store`, with no settings of the machine.
    fn git(store: &Path, args: &[&str]) -> String {
        let output = git_command(store)
            .env("GIT_CONFIG_GLOBAL", store.join("none"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        git::text(&output.stdout).trim().to_owned()
    }

    fn commit(store: &Path, files: &[(&str, &[u8])]) -> String {
        for (path, content) in files {
            fs::write(store.join(path), content).unwrap();
        }
        git(store, &["add", "--all"]);
        git(store, &["commit", "--quiet", "--message=x"]);
        git(store, &["rev-parse", "HEAD"])
    }

    #[test]
    fn a_folder_and_its_commit_hold_the_same_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path();
        git(store, &["init", "--quiet"]);
        let large = vec![0; usize::try_from(RAW_BYTES).unwrap() + 1];
        let commit = commit(
            store,
            &[
                ("page.md", b"A page.\n"),
                ("broken.md", b"The \xE9\n"),
                ("raw.txt", b"abc"),
                ("raw.bin", b"a\0b"),
                ("large.bin", &large),
                (".hidden", b"A setting.\n"),
            ],
        );
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        for files in [
            Files::in_folder(store, |_| true).unwrap(),
            Files::of_tree(store, &commit, None).unwrap(),
            Files::of_index(store, None).unwrap(),
        ] {
            let paths: Vec<&str> = files.paths().filter_map(|path| path.to_str()).collect();
            let all = [
                ".hidden",
                "broken.md",
                "large.bin",
                "page.md",
                "raw.bin",
                "raw.txt",
            ];
            assert_eq!(paths, all);
            let file = |path: &str| files.file(Path::new(path)).unwrap();
            assert_eq!(files.text(Path::new("page.md")), Some("A page.\n"));
            assert_eq!(files.text(Path::new("broken.md")), None);
            assert_eq!(file("broken.md").text.as_deref(), Some("The \u{FFFD}\n"));
            assert_eq!(file("raw.txt").text.as_deref(), Some("abc"));
            assert_eq!(file("raw.txt").sha256.as_deref(), Some(hash));
            assert_eq!((file("raw.bin").bytes, &file("raw.bin").text), (3, &None));
            // A file over the limit is not read, and the check names it by its size.
            let large = file("large.bin");
            assert_eq!((large.bytes, &large.sha256), (RAW_BYTES + 1, &None));
            assert_eq!(files.hidden().count(), 1);
            assert_eq!(files.visible().count(), 5);
        }
    }

    #[test]
    fn a_tree_takes_from_a_known_one_only_what_did_not_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path();
        git(store, &["init", "--quiet"]);
        let first = commit(store, &[("same.md", b"Same.\n"), ("other.md", b"One.\n")]);
        let known = Files::of_tree(store, &first, None).unwrap();
        fs::remove_file(store.join("same.md")).unwrap();
        let second = commit(store, &[("moved.md", b"Same.\n"), ("other.md", b"Two.\n")]);
        let files = Files::of_tree(store, &second, Some(&known)).unwrap();
        let texts: Vec<_> = files
            .visible()
            .filter_map(|(_, file)| file?.text.as_deref())
            .collect();
        assert_eq!(texts, ["Same.\n", "Two.\n"]);
        assert!(files.file(Path::new("same.md")).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_a_path_without_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path();
        git(store, &["init", "--quiet"]);
        std::os::unix::fs::symlink("/etc/hosts", store.join("link.md")).unwrap();
        let commit = commit(store, &[]);
        for files in [
            Files::in_folder(store, |_| true).unwrap(),
            Files::of_tree(store, &commit, None).unwrap(),
        ] {
            let all: Vec<_> = files
                .visible()
                .map(|(path, file)| (path, file.is_some()))
                .collect();
            assert_eq!(all, [(&PathBuf::from("link.md"), false)]);
        }
    }
}
