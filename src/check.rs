//! `kuma check`: runs every rule on the store.

use std::collections::BTreeSet;
use std::fmt;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use sha2::{Digest, Sha256};

use crate::betterleaks;
use crate::finding::{Finding, Severity};
use crate::hidden;
use crate::kinds::{self, KindFile, Kinds};
use crate::linked;
use crate::location::{STORE_FILE, normalize};
use crate::never;
use crate::rules::{self, Document, Index, RawFile};
use crate::store;

/// The result of a check.
#[derive(Debug)]
pub struct Report {
    /// Every finding, each once, sorted by path, line, rule and message.
    pub findings: Vec<Finding>,
    /// How many files the rules for one file read, without the hidden files.
    pub files_checked: usize,
    /// The secrets that the findings are about.
    pub values: never::Values,
}

impl Report {
    /// Whether any finding refuses a commit.
    pub fn has_errors(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.severity == Severity::Error)
    }
}

/// Why a check could not run.
#[derive(Debug)]
pub enum Error {
    /// A file or folder could not be read.
    Io(PathBuf, io::Error),
    /// A path given to the check is outside the store.
    OutsideStore(PathBuf),
    /// A path given to the check names no file.
    NotFound(PathBuf),
    /// The `[never]` table of `.kuma.toml` cannot be read (D-31).
    Never(PathBuf, String),
    /// Betterleaks could not scan.
    Scan(betterleaks::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(path, error) => write!(f, "cannot read {}: {error}", path.display()),
            Error::OutsideStore(path) => write!(f, "{} is not a file in the store", path.display()),
            Error::NotFound(path) => write!(f, "{} names no file", path.display()),
            Error::Never(path, message) => write!(
                f,
                "cannot use the never rules in {}, so nothing can be saved until it is fixed: {message}",
                path.display()
            ),
            Error::Scan(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Error {}

/// Checks the store at `store_dir`.
///
/// `selected` names the files for the rules that read one file, as paths from the store root;
/// `None` means every file. A hidden file is read for the never rules only. Paths in fields, the
/// sources of dated lines, the links of linked text, the links between source items and raw files,
/// and two current versions of one item are always checked in the whole store. So are links to a
/// selected file.
pub fn run(store_dir: &Path, selected: Option<&[PathBuf]>) -> Result<Report, Error> {
    run_with(store_dir, selected, selected)
}

/// Checks a change of the files `changed` in the store at `store_dir`; `whole` says that the rules
/// for one file read every file. A dead link on a page that did not change is no fault of the change.
pub(crate) fn run_change(
    store_dir: &Path,
    changed: &[PathBuf],
    whole: bool,
) -> Result<Report, Error> {
    run_with(store_dir, (!whole).then_some(changed), Some(changed))
}

fn run_with(
    store_dir: &Path,
    selected: Option<&[PathBuf]>,
    links_of: Option<&[PathBuf]>,
) -> Result<Report, Error> {
    let never_settings = never::read(store_dir)
        .map_err(|message| Error::Never(store_dir.join(STORE_FILE), message))?;
    let Sorted {
        files,
        kind_files,
        not_files,
    } = sort_files(store_dir)?;
    let kinds = kinds::load(&kind_files);
    let kind_names: Rc<Vec<String>> =
        Rc::new(kinds.kinds.iter().map(|kind| kind.name.clone()).collect());
    let (documents, raws) = read_files(store_dir, files, &kinds, &kind_names)?;
    let mut index = index(&documents, &raws, &kinds);
    for list in [store::files, store::hidden_files] {
        let files = list(store_dir).map_err(|error| Error::Io(store_dir.to_path_buf(), error))?;
        index.files.extend(files);
    }
    let selected = selected.map(|paths| with_items_of_kinds(paths, &kinds, &documents));
    let is_selected = |path: &PathBuf| selected.as_ref().is_none_or(|paths| paths.contains(path));
    // A kind file that cannot be read stops every save, so its findings always show (D-31).
    let mut findings = kinds.findings.clone();
    let mut files_checked = 0;
    // Every selected file is read for the never rules, kind files and raw files included. Every
    // kind file is read too, because the findings of a kind and of its items quote it.
    let kind_texts: Vec<(&PathBuf, String)> = kind_files
        .iter()
        .map(|(path, bytes)| (path, String::from_utf8_lossy(bytes).into_owned()))
        .collect();
    files_checked += kind_files
        .iter()
        .filter(|(path, _)| is_selected(path))
        .count();
    let mut texts: Vec<(&Path, &str)> = kind_texts
        .iter()
        .map(|(p, t)| (p.as_path(), t.as_str()))
        .collect();
    for path in not_files.iter().filter(|path| is_selected(path)) {
        files_checked += 1;
        findings.push(rules::not_a_file(path));
    }
    for doc in &documents {
        if is_selected(&doc.path) {
            files_checked += 1;
            for rule in rules::DOCUMENT_RULES {
                findings.extend(rule(doc));
            }
            texts.push((&doc.path, &doc.text));
            findings.extend(rules::no_kind(doc, &kinds.unreadable));
            findings.extend(rules::unlisted_rests_on(doc, &index));
        }
        findings.extend(rules::missing_paths(doc, &index));
        findings.extend(rules::missing_sources(doc, &index));
        findings.extend(rules::claims_without_source(doc, &index));
        findings.extend(rules::missing_note_links(doc, &index));
        findings.extend(rules::missing_links(doc, &index, links_of));
        findings.extend(linked::unlinked_text(doc, &index));
        findings.extend(rules::history_origin(doc, &index));
    }
    for raw in raws.iter().filter(|raw| is_selected(&raw.path)) {
        files_checked += 1;
        findings.extend(rules::raw_file(raw));
        if let Some(text) = &raw.text {
            texts.push((&raw.path, text));
        }
    }
    findings.extend(rules::raw_links(&documents, &raws));
    findings.extend(rules::two_current(&documents));
    findings.extend(
        texts
            .iter()
            .filter(|(path, _)| is_selected(&path.to_path_buf()))
            .filter_map(|(path, text)| hidden::finding(path, text)),
    );
    // A hidden file is no item, but git commits it like any other file.
    let hidden = hidden_texts(store_dir, is_selected)?;
    texts.extend(hidden.iter().map(|(p, t)| (p.as_path(), t.as_str())));
    let messages: Vec<&str> = findings.iter().map(|f| f.message.as_str()).collect();
    let (never_findings, values) =
        never::findings(&texts, &messages, &never_settings).map_err(Error::Scan)?;
    for finding in &mut findings {
        if values.hide(finding) {
            never::LEFT_OUT.clone_into(&mut finding.message);
        }
    }
    findings.extend(never_findings.into_iter().filter(|f| is_selected(&f.path)));
    findings.sort_by(|a, b| {
        (&a.path, a.line, a.rule, &a.message).cmp(&(&b.path, b.line, b.rule, &b.message))
    });
    findings.dedup();
    Ok(Report {
        findings,
        files_checked,
        values,
    })
}

/// The text of each selected hidden file, for the never rules. The text of a symlink is the path in
/// it, which is what git stores, and no symlink is followed. A file with a zero byte holds no text,
/// unless it is UTF-16 with a byte order mark.
fn hidden_texts(
    store_dir: &Path,
    is_selected: impl Fn(&PathBuf) -> bool,
) -> Result<Vec<(PathBuf, String)>, Error> {
    let mut texts = Vec::new();
    let all = store::hidden_files(store_dir)
        .map_err(|error| Error::Io(store_dir.to_path_buf(), error))?;
    for path in all.into_iter().filter(is_selected) {
        let full = store_dir.join(&path);
        let read = fs::symlink_metadata(&full).and_then(|meta| {
            if meta.is_symlink() {
                fs::read_link(&full).map(|to| Some(to.to_string_lossy().into_owned().into_bytes()))
            } else {
                meta.is_file().then(|| fs::read(&full)).transpose()
            }
        });
        let content = match read {
            Ok(Some(content)) => content,
            Ok(None) => continue,
            Err(error) if store::is_out_of_reach(&error) => continue,
            Err(error) => return Err(Error::Io(full, error)),
        };
        if rules::is_text(&content) {
            texts.push((path, decode_text(&content)));
        }
    }
    Ok(texts)
}

/// Reads each file to check: a markdown file as a document, any other file as a raw file.
fn read_files(
    store_dir: &Path,
    files: Vec<PathBuf>,
    kinds: &Kinds,
    kind_names: &Rc<Vec<String>>,
) -> Result<(Vec<Document>, Vec<RawFile>), Error> {
    let mut documents = Vec::new();
    let mut raws = Vec::new();
    for path in files {
        let full = store_dir.join(&path);
        let io_error = |error| Error::Io(full.clone(), error);
        if store::is_markdown(&path) {
            let (text, utf8) = match String::from_utf8(fs::read(&full).map_err(io_error)?) {
                Ok(text) => (text, true),
                Err(error) => (
                    String::from_utf8_lossy(error.as_bytes()).into_owned(),
                    false,
                ),
            };
            let place = store::place(&path, kinds);
            let kind = match place {
                store::Place::Item(position) => kinds.kinds.get(position).cloned(),
                _ => None,
            };
            documents.push(Document::new(
                path,
                place,
                text,
                utf8,
                kind,
                Rc::clone(kind_names),
            ));
        } else {
            let bytes = fs::metadata(&full).map_err(io_error)?.len();
            // A file over the limit is reported by its size and not read.
            let (sha256, text) = if bytes <= rules::RAW_BYTES {
                let content = fs::read(&full).map_err(io_error)?;
                let extension = path.extension().and_then(|ext| ext.to_str());
                let text = RawFile::holds_text(extension.unwrap_or(""), &content)
                    .then(|| decode_text(&content));
                (Some(hex(&Sha256::digest(&content))), text)
            } else {
                (None, None)
            };
            raws.push(RawFile {
                in_sources: store::is_raw_place(&path),
                path,
                bytes,
                sha256,
                text,
            });
        }
    }
    Ok((documents, raws))
}

/// The files of the store in three groups: the files to check, the kind files with their
/// bytes, and the symlinks and special files, which are reported and never read.
fn sort_files(store_dir: &Path) -> Result<Sorted, Error> {
    let all = store::files(store_dir).map_err(|error| Error::Io(store_dir.to_path_buf(), error))?;
    let mut files = Vec::new();
    let mut kind_files = Vec::new();
    let mut not_files = Vec::new();
    for path in all {
        let full = store_dir.join(&path);
        let io_error = |error| Error::Io(full.clone(), error);
        // A symlink or a special file, such as a pipe, is reported and never read: reading
        // could follow a link out of the store or wait forever.
        if !fs::symlink_metadata(&full).map_err(io_error)?.is_file() {
            not_files.push(path);
        } else if store::is_kind_file(&path) {
            let bytes = fs::read(&full).map_err(io_error)?;
            kind_files.push((path, bytes));
        } else {
            files.push(path);
        }
    }
    Ok(Sorted {
        files,
        kind_files,
        not_files,
    })
}

struct Sorted {
    files: Vec<PathBuf>,
    kind_files: Vec<KindFile>,
    not_files: Vec<PathBuf>,
}

/// The places, origins, raw files and kinds that the rules across files read.
fn index(documents: &[Document], raws: &[RawFile], kinds: &Kinds) -> Index {
    Index {
        places: documents
            .iter()
            .map(|doc| (doc.path.clone(), doc.place))
            .collect(),
        origins: documents
            .iter()
            .filter_map(|doc| {
                let origin = doc.front_matter.as_ref().ok()?.text("origin")?;
                Some((doc.path.clone(), origin.to_owned()))
            })
            .collect(),
        unconfirmed: documents
            .iter()
            .filter(|doc| {
                let fields = doc.front_matter.as_ref().ok();
                let status = fields.and_then(|fields| fields.text("status"));
                matches!(status, Some("proposed" | "set-aside" | "rejected"))
            })
            .map(|doc| doc.path.clone())
            .collect(),
        raws: raws
            .iter()
            .filter(|raw| raw.in_sources)
            .map(|raw| raw.path.clone())
            .collect(),
        kinds: kinds.kinds.clone(),
        files: BTreeSet::new(),
    }
}

/// The findings of `kinds`, the kinds of the store at `store_dir`, without the text of a secret
/// that a kind file holds. Without the never rules, no message shows.
pub fn kind_findings(store_dir: &Path, kinds: &Kinds) -> Vec<Finding> {
    if kinds.findings.is_empty() {
        return Vec::new();
    }
    let checked = run(store_dir, Some(&[]));
    let mut findings = kinds.findings.clone();
    for finding in &mut findings {
        match &checked {
            Ok(report) if report.values.hide(finding) => {
                never::LEFT_OUT.clone_into(&mut finding.message);
            }
            Ok(_) => {}
            Err(_) => {
                "its message is left out, because the never rules cannot check it for secrets; run kuma check"
                    .clone_into(&mut finding.message);
            }
        }
    }
    findings
}

/// Reads the kinds of the store at `store_dir` from the disk.
pub fn load_kinds(store_dir: &Path) -> Result<Kinds, Error> {
    let all = store::files(store_dir).map_err(|error| Error::Io(store_dir.to_path_buf(), error))?;
    let mut kind_files = Vec::new();
    for path in all.into_iter().filter(|path| store::is_kind_file(path)) {
        let full = store_dir.join(&path);
        let io_error = |error| Error::Io(full.clone(), error);
        if fs::symlink_metadata(&full).map_err(io_error)?.is_file() {
            let bytes = fs::read(&full).map_err(io_error)?;
            kind_files.push((path, bytes));
        }
    }
    Ok(kinds::load(&kind_files))
}

/// The selected paths, plus every item of a kind whose file is selected: a change to a kind can
/// break each of its items.
fn with_items_of_kinds(
    selected: &[PathBuf],
    kinds: &Kinds,
    documents: &[Document],
) -> Vec<PathBuf> {
    let mut paths = selected.to_vec();
    // A changed kind file can also leave items in a folder that no kind declares any more.
    if selected.iter().any(|path| store::is_kind_file(path)) {
        paths.extend(
            documents
                .iter()
                .filter(|doc| doc.place == store::Place::NoKind)
                .map(|doc| doc.path.clone()),
        );
    }
    for kind in &kinds.kinds {
        let files = [
            kinds::definition_path(&kind.name),
            kinds::template_path(&kind.name),
        ];
        if files.iter().any(|file| selected.contains(file)) {
            paths.extend(
                documents
                    .iter()
                    .filter(|doc| {
                        doc.kind
                            .as_ref()
                            .is_some_and(|found| Rc::ptr_eq(found, kind))
                    })
                    .map(|doc| doc.path.clone()),
            );
        }
    }
    paths
}

/// The text of a raw file: UTF-16 when it starts with a byte order mark for it, else UTF-8 with
/// U+FFFD for bytes that are not.
pub(crate) fn decode_text(content: &[u8]) -> String {
    let utf16 = |big_endian: bool| {
        let units = content[2..].as_chunks::<2>().0.iter().map(|&pair| {
            if big_endian {
                u16::from_be_bytes(pair)
            } else {
                u16::from_le_bytes(pair)
            }
        });
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match content {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8_lossy(content).into_owned(),
    }
}

/// The bytes as lowercase hex, such as a SHA-256.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Turns the paths that a user gave into paths from the store root.
///
/// A relative path is read from the store root, as in `kuma save`. Each path must name a file in the store. The store and
/// the folder of each path are compared as real paths, so a store reached through a symlink
/// works.
pub fn resolve(store_dir: &Path, paths: &[PathBuf]) -> Result<Option<Vec<PathBuf>>, Error> {
    if paths.is_empty() {
        return Ok(None);
    }
    let store_dir = real(&normalize(store_dir));
    paths
        .iter()
        .map(|path| {
            let full = normalize(&store_dir.join(path));
            // The folder is made real, not the file, so that a symlink in the store stays a
            // file of the store and is reported, not followed out of it.
            let full = match (full.parent(), full.file_name()) {
                (Some(folder), Some(name)) => real(folder).join(name),
                _ => full,
            };
            match full.strip_prefix(&store_dir) {
                // A hidden entry, such as `.kuma.toml` or `.git/`, is no part of the items.
                Ok(relative)
                    if relative.components().next().is_some()
                        && !relative
                            .iter()
                            .any(|name| name.as_encoded_bytes().starts_with(b".")) =>
                {
                    if fs::symlink_metadata(&full).is_ok_and(|meta| !meta.is_dir()) {
                        Ok(store::portable(relative))
                    } else {
                        Err(Error::NotFound(path.clone()))
                    }
                }
                _ => Err(Error::OutsideStore(path.clone())),
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// The path with every symlink resolved, or the path itself when it cannot be read.
fn real(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
