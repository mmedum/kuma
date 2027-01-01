//! What the checks say about a change to the store, before it is committed.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::rc::Rc;

use crate::check::compare::{self, Change, Edit, Version};
use crate::check::linked;
use crate::check::never;
use crate::check::relations;
use crate::check::rumdl;
use crate::check::{self, Found};
use crate::page::body;
use crate::page::files::{self, CORE, STORE_FILE};
use crate::page::finding::{Finding, Rule, Severity};
use crate::page::front_matter;
use crate::page::kinds::{Kind, Kinds};
use crate::store::files::Files;
use crate::store::git::{Error, blobs, git_ok, text};
use crate::text::count;

/// What the checks of a change found.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    /// The findings of `kuma check`, warnings included.
    pub findings: Vec<Finding>,
    /// The findings of `rumdl check`, one line each.
    pub markdown: Vec<String>,
    /// How the change loosens the never rules without `--loosen`.
    pub loosened: Vec<String>,
    /// Where the answers that Claude named disagree with the change, or a change answers a
    /// proposal that no answer names.
    pub answers: Vec<String>,
    /// What Claude looks at again, such as a source that a topic page no longer links to; this
    /// refuses nothing.
    pub look_again: Vec<String>,
}

impl Checked {
    /// Whether the change may not be committed.
    pub(crate) fn refuses(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.severity == Severity::Error)
            || !self.markdown.is_empty()
            || !self.loosened.is_empty()
            || !self.answers.is_empty()
    }
}

/// What a line of rumdl holds that reports a relative link to no file.
pub(crate) const DEAD_LINK: &str = ": [MD057] ";

/// Checks the changed files in `files`, which a commit would store, and compares the never rules with
/// those in `last`, the files of the last commit. A finding that `last` already has in a file that the
/// change leaves alone, such as a dead path after a join, is left out.
pub(crate) fn check_change(
    files: &Files,
    last: &Files,
    changed: &[PathBuf],
    loosen: bool,
) -> Result<Checked, Error> {
    let store_file = Path::new(STORE_FILE);
    let (new_never, old_never) = (files.text(store_file), last.text(store_file));
    let whole = new_never != old_never;
    let mut checked = check_files(files, Some(last), changed, whole)?;
    if let Some(new) = new_never
        && whole
        && !loosen
    {
        let new = never::parse(new).map_err(Error::Never)?;
        checked.loosened = match old_never.map(never::parse) {
            Some(Ok(old)) => never::loosened(&old, &new),
            // The rules of the last commit are unknown, so the strictest ones stand in for them.
            _ => never::loosened(&never::Settings::strictest(), &new)
                .into_iter()
                .map(|change| {
                    format!("kuma cannot read the rules of the last commit; against the strictest rules, {change}")
                })
                .collect(),
        };
    }
    Ok(checked)
}

/// Takes out the findings that `last` already has in files that the change leaves alone, because this
/// change did not cause them.
fn leave_known(
    found: &mut Vec<Finding>,
    last: &Files,
    changed: &[PathBuf],
    selected: Option<&[PathBuf]>,
) {
    // A kind file that cannot be read stops every save (D-31), and so does a hidden character.
    let can_be_known = |finding: &Finding| {
        !changed.contains(&finding.path)
            && !matches!(finding.rule, Rule::KindFile | Rule::HiddenCharacters)
    };
    if found.iter().any(can_be_known) {
        let known = Found::by_rules(last, selected, Some(changed)).findings;
        found.retain(|finding| !can_be_known(finding) || !known.contains(finding));
    }
}

/// Runs the rules, the look for secrets and `rumdl check` on the changed files in `files`, which a
/// commit stores. `whole` says that the never rules changed: the change can make them stricter, so
/// the rules read the whole store.
pub(crate) fn check_files(
    files: &Files,
    last: Option<&Files>,
    changed: &[PathBuf],
    whole: bool,
) -> Result<Checked, Error> {
    let settings = never::of(files).map_err(|error| check_failed(&check::Error::Never(error)))?;
    // A deleted file stays in the list, because the items of a deleted kind need a check.
    let selected = (!whole).then_some(changed);
    let mut found = Found::by_rules(files, selected, Some(changed));
    if let Some(last) = last {
        leave_known(&mut found.findings, last, changed, selected);
    }
    let mut report = found
        .report(&settings)
        .map_err(|error| check_failed(&error))?;
    let markdown = match rumdl::check(files, changed)? {
        Some(output) => rumdl_findings(files, &output, changed, &report)?,
        None => Vec::new(),
    };
    // rumdl names the target of the same dead link, so its line stays and ours goes.
    report.findings.retain(|finding| {
        let place = format!("{}:{}:", finding.path.display(), finding.line);
        finding.rule != Rule::MissingLink
            || !markdown
                .iter()
                .any(|line| line.starts_with(&place) && line.contains(DEAD_LINK))
    });
    Ok(Checked {
        findings: report.findings,
        markdown,
        ..Checked::default()
    })
}

/// Why the check could not run on the files of a commit.
pub(crate) fn check_failed(error: &check::Error) -> Error {
    let message = error.to_string();
    match error {
        check::Error::Never(_) => Error::Check(message),
        _ => Error::Tool(message),
    }
}

/// The change of each markdown file from `last` to `files`, as the answers read it. Kind files and
/// hidden files propose nothing.
pub(crate) fn edits(
    store: &Path,
    last: &Files,
    files: &Files,
    changed: &[PathBuf],
) -> Result<Vec<Edit>, Error> {
    // The old version of a file has the kind that the last commit held, and so have the items of a
    // kind that this commit deletes.
    let (mut kinds, earlier) = (files.kinds(), last.kinds());
    let gone = |kind: &&Rc<Kind>| kinds.by_folder(&kind.folder).is_none();
    let gone: Vec<Rc<Kind>> = earlier.kinds.iter().filter(gone).cloned().collect();
    kinds.kinds.extend(gone);
    let version = |files: &Files, path: &Path, kinds: &Kinds| {
        let text = files.file(path)?.text.as_deref()?;
        Some(Version::of_file(path, text, Some(kinds)))
    };
    let pages = changed.iter().filter(|file| {
        files::is_markdown(file) && !files::is_kind_file(file) && !files::is_hidden(file)
    });
    let mut edits: Vec<Edit> = pages
        .map(|path| Edit {
            path: path.clone(),
            old: version(last, path, &earlier),
            new: version(files, path, &kinds),
            earlier: Vec::new(),
        })
        .collect();
    let found = compare::changes(&edits);
    for (edit, (_, change)) in edits.iter_mut().zip(&found) {
        if change.altered > 0 {
            edit.earlier = earlier_versions(store, &edit.path)?;
        }
    }
    Ok(edits)
}

/// What the save took away, one line for each file. An answer and a "forget this" cover a whole file,
/// so what left by mistake shows only here. The words stay out, because they can be what the owner
/// wants forgotten.
fn taken(
    last: &Files,
    files: &Files,
    changed: &[PathBuf],
    edits: &[Edit],
    per_file: &[(PathBuf, Change)],
) -> Vec<String> {
    let forgets = compare::forgets(edits);
    let is_deleted = |path: &PathBuf| last.file(path).is_some() && files.file(path).is_none();
    let deleted = changed
        .iter()
        .filter(|path| is_deleted(path))
        .map(|path| format!("{}: this save deleted the file", path.display()));
    let counted = per_file.iter().filter_map(|(path, change)| {
        let taken = change.gone + if forgets { change.dropped } else { 0 };
        let check = if taken == 1 {
            "check that the owner wanted it, or put it back"
        } else {
            "check that the owner wanted each of them, and put back the rest"
        };
        (taken > 0).then(|| {
            format!(
                "{}: {} went away, got other words or got a mark; {check}",
                path.display(),
                count(taken, "statement", "statements")
            )
        })
    });
    let over = per_file.iter().flat_map(|(path, change)| {
        change.over.iter().map(|section| {
            format!(
                "{}: something under `{section}` counts as no longer true, and this save adds nothing new there; check that the owner said so",
                path.display()
            )
        })
    });
    let core = core_lost_text(last, files).then(|| {
        format!("{CORE}: text went away or got other words; check that the owner wanted it, or put it back")
    });
    deleted.chain(counted).chain(over).chain(core).collect()
}

/// Whether a line left the text of the core page. No kind says which of its words are facts, so every
/// line counts.
fn core_lost_text(last: &Files, files: &Files) -> bool {
    let lines = |files: &Files| -> BTreeSet<String> {
        let text = files.text(Path::new(CORE)).unwrap_or_default();
        let body = front_matter::parse(text)
            .map_or(text, |fields| body::after_fields(text, fields.body_line));
        let lines = body.lines().map(str::trim).filter(|line| !line.is_empty());
        lines.map(str::to_owned).collect()
    };
    !lines(last).is_subset(&lines(files))
}

/// What Claude looks at again after the save: how much it takes away, the relations among that, the
/// sources that a topic page no longer links to, and the lines beside a new one. `per_file` holds
/// the change of each of the `edits`.
pub(crate) fn look_again(
    last: &Files,
    files: &Files,
    changed: &[PathBuf],
    edits: &[Edit],
    per_file: &[(PathBuf, Change)],
) -> Vec<String> {
    let mut notes = taken(last, files, changed, edits, per_file);
    // A secret refuses the save only under these settings, so with others the text can hold one.
    let strictest = never::of(files).is_ok_and(|settings| {
        settings.secrets == never::Level::Block && settings.allowed.is_empty()
    });
    let relations = relations::left(last, files, changed);
    notes.extend(relations.iter().map(|left| {
        format!(
            "{}: the section `{}` no longer links to {}",
            left.path.display(),
            left.section,
            left.target.display()
        )
    }));
    let kinds = files.kinds();
    for file in changed {
        let kind = files::kind_of(file, &kinds);
        let texts = (last.text(file), files.text(file));
        if let (true, (Some(old), Some(new))) =
            (kind.is_some_and(|kind| kind.has_linked_text()), texts)
        {
            let left = linked::sources_left(file, old, new);
            let is_named = |source: &PathBuf| {
                let mut relations = relations.iter();
                relations.any(|left| left.path == *file && left.target == *source)
            };
            let left = left.iter();
            let left = left.filter(|source| files.file(source).is_some() && !is_named(source));
            notes.extend(left.map(|source| {
                format!(
                    "{}: no longer links to {}",
                    file.display(),
                    source.display()
                )
            }));
        }
    }
    notes.extend(compare::beside(edits, !strictest));
    notes
}

/// The versions of a file in the history of HEAD, newest first.
pub(crate) fn earlier_versions(store: &Path, file: &Path) -> Result<Vec<Version>, Error> {
    let arguments = ["rev-list", "HEAD", "--"].map(OsStr::new);
    let commits = git_ok(store, arguments.into_iter().chain([file.as_os_str()]))?;
    let objects: Vec<String> = commits
        .lines()
        .map(|commit| format!("{commit}:{}", file.display()))
        .collect();
    let versions = blobs(store, &objects)?.into_iter().flatten();
    Ok(versions
        .map(|bytes| Version::read(file, &text(&bytes)))
        .collect())
}

/// The findings of `rumdl check`; it exits 1 when it finds any. Rumdl quotes the text of a file, so
/// a finding shows only its place and rule when its file holds a secret, or when the finding
/// repeats one of another file.
fn rumdl_findings(
    files: &Files,
    output: &Output,
    changed: &[PathBuf],
    report: &check::Report,
) -> Result<Vec<String>, Error> {
    let holders: Vec<&Path> = report
        .findings
        .iter()
        .filter(|finding| finding.rule == Rule::Secret)
        .map(|finding| finding.path.as_path())
        .collect();
    let shown = |line: &str| {
        let Some((place, message)) = line.split_once(": [MD") else {
            return line.to_owned();
        };
        let mut parts = place.rsplitn(3, ':');
        let file = Path::new(parts.nth(2).unwrap_or(place));
        // With a `.rumdl.toml` in a folder, rumdl names a file from that folder.
        let holds = |holder: &&Path| {
            *holder == file
                || (holder.ends_with(file) && !changed.iter().any(|named| named == file))
        };
        if holders.iter().any(holds) || report.values.are_in(message) {
            let rule = message.split(']').next().unwrap_or_default();
            format!("{place}: [MD{rule}] {}", never::LEFT_OUT)
        } else {
            line.to_owned()
        }
    };
    let hinted = |line: String| {
        if line.contains(": [MD034] ") {
            format!("{line}; write an address as `<https://…>`, also as the source of a dated line")
        } else if line.contains(": [MD025] ") {
            format!("{line}; the field `title` counts as one, so write `##` for a heading")
        } else {
            line
        }
    };
    match output.status.code() {
        Some(0) => Ok(Vec::new()),
        Some(1) => Ok(text(&output.stdout)
            .lines()
            .filter(|line| line.contains(": [MD"))
            .map(shown)
            .map(hinted)
            .collect()),
        _ => {
            let message = format!("{}\n{}", text(&output.stdout), text(&output.stderr));
            Err(rumdl_failed("check", &message, check::run_on(files, None)))
        }
    }
}

/// The failure of a rumdl command, without its message when that repeats a secret.
/// The message can quote any settings file of the store, so `whole` is a check of the whole store.
pub(crate) fn rumdl_failed(
    command: &str,
    message: &str,
    whole: Result<check::Report, check::Error>,
) -> Error {
    let message = match whole {
        Ok(report) if report.values.are_in(message) => never::LEFT_OUT.to_owned(),
        Ok(_) => message.trim().to_owned(),
        Err(error) => format!(
            "its message is left out, because the never rules cannot check it for secrets: {error}"
        ),
    };
    Error::Rumdl(format!("rumdl {command} failed: {message}"))
}
