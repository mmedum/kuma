//! `kuma check`: runs every rule on the store.

pub(crate) mod answers;
pub(crate) mod betterleaks;
pub(crate) mod change;
pub(crate) mod compare;
pub(crate) mod health;
pub(crate) mod linked;
pub(crate) mod never;
pub(crate) mod relations;
pub mod rules;
pub(crate) mod rumdl;
pub(crate) mod waiting;
pub(crate) mod words;

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::page::document::{Document, Index, RawFile};
use crate::page::files::{self, FRONT_PAGE, STORE_FILE, normalize};
use crate::page::finding::{Finding, Severity};
use crate::page::front_matter::FrontMatter;
use crate::page::hidden;
use crate::page::kind::Status;
use crate::page::kinds::{self, Kinds};
use crate::store::files::{Files, Unreadable};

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
    Never(String),
    /// Betterleaks could not scan.
    Scan(betterleaks::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(path, error) => write!(f, "cannot read {}: {error}", path.display()),
            Error::OutsideStore(path) => write!(f, "{} is not a file in the store", path.display()),
            Error::NotFound(path) => write!(f, "{} names no file", path.display()),
            Error::Never(message) => write!(
                f,
                "cannot use the never rules in {STORE_FILE}, so nothing can be saved until it is fixed: {message}"
            ),
            Error::Scan(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<Unreadable> for Error {
    fn from(Unreadable(path, error): Unreadable) -> Error {
        Error::Io(path, error)
    }
}

/// Checks the store at `store_dir`.
///
/// `selected` names the files for the rules that read one file, as paths from the store root;
/// `None` means every file. A hidden file is read for the never rules only. Paths in fields, the
/// sources of dated lines, the links of linked text, the links between source items and raw files,
/// and two stable versions of one item are always checked in the whole store. So are links to a
/// selected file.
pub fn run(store_dir: &Path, selected: Option<&[PathBuf]>) -> Result<Report, Error> {
    run_on(&Files::in_folder(store_dir, |_| true)?, selected)
}

/// Checks these files as [`run`] does.
pub(crate) fn run_on(files: &Files, selected: Option<&[PathBuf]>) -> Result<Report, Error> {
    let settings = never::of(files).map_err(Error::Never)?;
    Found::by_rules(files, selected, selected).report(&settings)
}

/// What the rules find, before the look for secrets.
pub(crate) struct Found<'a> {
    pub(crate) findings: Vec<Finding>,
    files_checked: usize,
    /// The files that the look for secrets reads, with their text.
    texts: Vec<(&'a Path, &'a str)>,
    selected: Option<BTreeSet<PathBuf>>,
}

impl<'a> Found<'a> {
    /// Runs every rule on `files`. The rules for one file read the ones that `selected` names, or
    /// all of them. A dead link on a page that `links_of` does not name counts only when it leads
    /// to a file that it names, because it is no fault of a change to other files.
    pub(crate) fn by_rules(
        files: &'a Files,
        selected: Option<&[PathBuf]>,
        links_of: Option<&[PathBuf]>,
    ) -> Found<'a> {
        let kinds = files.kinds();
        let (documents, raws) = read_files(files, &kinds);
        let index = index(files, &documents, &raws, &kinds);
        let mut found = Found {
            // A kind file that cannot be read stops every save, so its findings always show (D-31).
            findings: kinds.findings.clone(),
            files_checked: 0,
            texts: Vec::new(),
            selected: selected.map(|paths| with_items_of_kinds(paths, &kinds, &documents)),
        };
        found.read_each(files);
        if found.is_selected(Path::new(FRONT_PAGE)) {
            found.findings.extend(rules::missing_front_page(&index));
        }
        for doc in &documents {
            if found.is_selected(&doc.path) {
                for rule in rules::DOCUMENT_RULES {
                    found.findings.extend(rule(doc));
                }
                found.findings.extend(relations::form(doc));
                let no_kind = rules::no_kind(doc, &kinds.unreadable);
                found.findings.extend(no_kind);
            }
            found.findings.extend(rules::missing_paths(doc, &index));
            let relations = relations::missing_targets(doc, &index);
            found.findings.extend(relations);
            found.findings.extend(rules::missing_sources(doc, &index));
            found
                .findings
                .extend(rules::claims_without_source(doc, &index));
            found.findings.extend(rules::unlinked_sources(doc, &index));
            found.findings.extend(relations::link_to_page(doc, &index));
            found
                .findings
                .extend(rules::missing_links(doc, &index, links_of));
            found.findings.extend(linked::unlinked_text(doc, &index));
            found.findings.extend(rules::history_origin(doc, &index));
        }
        for raw in &raws {
            if found.is_selected(&raw.path) {
                found.findings.extend(rules::raw_file(raw));
            }
        }
        found.findings.extend(rules::raw_links(&documents, &raws));
        found.findings.extend(rules::two_stable(&documents));
        found
    }

    fn is_selected(&self, path: &Path) -> bool {
        let selected = self.selected.as_ref();
        selected.is_none_or(|paths| paths.contains(path))
    }

    /// Counts the selected files, looks for hidden characters in them, and takes their texts.
    fn read_each(&mut self, files: &'a Files) {
        for (path, file) in files.visible() {
            let is_selected = self.is_selected(path);
            self.files_checked += usize::from(is_selected);
            let Some(file) = file else {
                if is_selected {
                    self.findings.push(rules::not_a_file(path));
                }
                continue;
            };
            let Some(text) = &file.text else { continue };
            if is_selected {
                self.findings.extend(hidden::finding(path, text));
            }
            // Every kind file is read, because the findings of a kind and of its items quote it.
            if is_selected || files::is_kind_file(path) {
                self.texts.push((path, text));
            }
        }
        // A hidden file is no item, but git commits it like any other file.
        for (path, file) in files.hidden() {
            if let Some(text) = &file.text
                && self.is_selected(path)
            {
                self.texts.push((path, text));
            }
        }
    }

    /// Looks for secrets, takes each one out of the messages, and sorts the findings.
    pub(crate) fn report(mut self, settings: &never::Settings) -> Result<Report, Error> {
        let mut findings = std::mem::take(&mut self.findings);
        let messages: Vec<&str> = findings.iter().map(|f| f.message.as_str()).collect();
        let (secrets, values) =
            never::findings(&self.texts, &messages, settings).map_err(Error::Scan)?;
        for finding in &mut findings {
            if values.hide(finding) {
                never::LEFT_OUT.clone_into(&mut finding.message);
            }
        }
        findings.extend(secrets.into_iter().filter(|f| self.is_selected(&f.path)));
        findings.sort_by(|a, b| {
            (&a.path, a.line, a.rule, &a.message).cmp(&(&b.path, b.line, b.rule, &b.message))
        });
        findings.dedup();
        Ok(Report {
            findings,
            files_checked: self.files_checked,
            values,
        })
    }
}

/// The files that the rules read: a markdown file as a document, any other file as a raw file.
fn read_files(files: &Files, kinds: &Kinds) -> (Vec<Document>, Vec<RawFile>) {
    let mut documents = Vec::new();
    let mut raws = Vec::new();
    for (path, file) in files.visible() {
        let Some(file) = file.filter(|_| !files::is_kind_file(path)) else {
            continue;
        };
        if files::is_markdown(path) {
            let text = file.text.clone().unwrap_or_default();
            documents.push(Document::new(path.clone(), text, file.utf8, kinds));
        } else {
            raws.push(RawFile {
                in_sources: files::is_raw_place(path),
                path: path.clone(),
                bytes: file.bytes,
                sha256: file.sha256.clone(),
            });
        }
    }
    (documents, raws)
}

/// The places, origins, raw files and kinds that the rules across files read.
fn index(files: &Files, documents: &[Document], raws: &[RawFile], kinds: &Kinds) -> Index {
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
                let status = fields.and_then(FrontMatter::status);
                status.is_some_and(|status| status.waits() || status == Status::Rejected)
            })
            .map(|doc| doc.path.clone())
            .collect(),
        raws: raws
            .iter()
            .filter(|raw| raw.in_sources)
            .map(|raw| raw.path.clone())
            .collect(),
        kinds: kinds.kinds.clone(),
        files: files.paths().cloned().collect(),
    }
}

/// The findings of the kinds in `files`, without the text of a secret that a kind file holds.
/// Without the never rules, no message shows.
pub(crate) fn kind_findings(files: &Files) -> Vec<Finding> {
    let mut findings = files.kinds().findings;
    if findings.is_empty() {
        return findings;
    }
    let checked = run_on(files, Some(&[]));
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

/// The selected paths, plus every item of a kind whose file is selected: a change to a kind can
/// break each of its items.
fn with_items_of_kinds(
    selected: &[PathBuf],
    kinds: &Kinds,
    documents: &[Document],
) -> BTreeSet<PathBuf> {
    let mut paths: BTreeSet<PathBuf> = selected.iter().cloned().collect();
    // A changed kind file can also leave items in a folder that no kind declares any more.
    if selected.iter().any(|path| files::is_kind_file(path)) {
        paths.extend(
            documents
                .iter()
                .filter(|doc| doc.place == files::Place::NoKind)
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

/// Turns the paths that a user gave into paths from the store root.
///
/// A relative path is read from the store root, as in `kuma save`. Each path must name a file in the store. The store and
/// the folder of each path are compared as real paths, so a store reached through a symlink
/// works.
pub(crate) fn resolve(store_dir: &Path, paths: &[PathBuf]) -> Result<Option<Vec<PathBuf>>, Error> {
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
                        Ok(files::portable(relative))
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
