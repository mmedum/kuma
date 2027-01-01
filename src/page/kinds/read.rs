//! Reads the kinds from their files, and checks that each definition can work.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::template::template_findings;
use super::{
    COMMON_FIELDS, FOLDER, Field, FieldType, FileName, Kind, Kinds, Lines, OPTIONAL_FIELDS, Order,
    RESOURCE, Relations, SET_BY_NEW, SUPERSEDED_BY, Section, Stamp, Target, definition_path,
};
use crate::page::files::RESERVED_NAMES;
use crate::page::finding::{Finding, Rule, finding_at};
use crate::page::front_matter::{self, VERIFIED};

/// The fields of the Open Knowledge Format for an item that a program computes, which Kuma, as it
/// runs nothing, does not write.
const COMPUTED_FIELDS: [&str; 5] = [
    "attester",
    "computation",
    "executor",
    "parameters",
    "runtime",
];
/// The folders that the store uses itself, which no kind may take.
const RESERVED_FOLDERS: [&str; 1] = [FOLDER];
/// The kinds that every store needs.
const REQUIRED: [&str; 2] = ["history", "source"];

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("a valid pattern"));

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKind {
    stamp: Option<Spanned<Stamp>>,
    texts: RawTexts,
    kind: RawSettings,
    #[serde(default)]
    fields: BTreeMap<String, Spanned<RawField>>,
    #[serde(default)]
    sections: Vec<Spanned<RawSection>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTexts {
    what: Spanned<String>,
    when: Spanned<String>,
    name: Spanned<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSettings {
    folder: Spanned<String>,
    page: bool,
    status: bool,
    verified: bool,
    file_name: Spanned<FileName>,
    date_field: Option<Spanned<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawField {
    #[serde(rename = "type", default = "text")]
    field_type: FieldType,
    #[serde(default)]
    list: bool,
    #[serde(default)]
    required: bool,
    values: Option<Vec<String>>,
    target: Option<String>,
}

fn text() -> FieldType {
    FieldType::Text
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSection {
    name: String,
    #[serde(default = "free")]
    lines: Lines,
    order: Option<Order>,
    /// Kinds of older stores hold this key and the next one, and no rule reads them (D-63).
    #[serde(default, rename = "links")]
    _links: IgnoredAny,
    #[serde(default, rename = "lists_rests_on")]
    _lists_rests_on: IgnoredAny,
    about: String,
    moves_to: Option<String>,
    #[serde(default)]
    due: bool,
    target: Option<String>,
    list: Option<bool>,
    required: Option<bool>,
}

fn free() -> Lines {
    Lines::Free
}

/// The line, counted from 1, of a byte offset in `text`.
fn line_at(text: &str, offset: usize) -> usize {
    text.get(..offset)
        .map_or(1, |head| head.bytes().filter(|&b| b == b'\n').count() + 1)
}

/// One file in `kinds/`: its path from the store root and its text, or `None` when it is not UTF-8.
type KindFile<'a> = (&'a Path, Option<&'a str>);

const ONLY_KIND_FILES: &str = "the kinds folder holds only `<kind>.toml` and `<kind>.md` files";

/// The definition and the template of each kind, by its name.
type Pairs<'a> = BTreeMap<String, (Option<KindFile<'a>>, Option<KindFile<'a>>)>;

/// Reads the kinds from the files in `kinds/`.
///
/// The caller supplies the files, so that the kinds can come from the disk or from git.
pub(crate) fn load<'a>(files: impl IntoIterator<Item = KindFile<'a>>) -> Kinds {
    let mut findings = Vec::new();
    let mut unreadable = Vec::new();
    let pairs = pair_files(files, &mut findings);
    let mut kinds = Vec::new();
    for (name, pair) in &pairs {
        let (definition, template) = match *pair {
            (Some(definition), template) => (definition, template),
            (None, Some((path, _))) => {
                findings.push(finding_at(
                    path,
                    1,
                    Rule::KindFile,
                    format!("the template has no definition `kinds/{name}.toml`"),
                ));
                continue;
            }
            (None, None) => continue,
        };
        let (path, text) = definition;
        if template.is_none() {
            findings.push(finding_at(
                path,
                1,
                Rule::KindFile,
                format!("the kind has no template `kinds/{name}.md`"),
            ));
        }
        match read_kind(name, text) {
            Ok(mut kind) => {
                if let Some((template_path, text)) = template {
                    match text {
                        Some(text) => kind.template = Some(text.to_owned()),
                        None => findings.push(finding_at(
                            template_path,
                            1,
                            Rule::Template,
                            "the template is not UTF-8 text".to_owned(),
                        )),
                    }
                }
                kinds.push(kind);
            }
            Err(problems) => {
                unreadable.push(path.to_path_buf());
                findings.extend(
                    problems
                        .into_iter()
                        .map(|(line, message)| finding_at(path, line, Rule::KindFile, message)),
                );
            }
        }
    }
    check_across(&pairs, &mut kinds, &mut findings, &mut unreadable);
    unreadable.sort();
    unreadable.dedup();
    Kinds {
        kinds: kinds.into_iter().map(Rc::new).collect(),
        findings,
        unreadable,
    }
}

/// Puts the files of each kind together, with a finding on each file that belongs to none.
fn pair_files<'a>(
    files: impl IntoIterator<Item = KindFile<'a>>,
    findings: &mut Vec<Finding>,
) -> Pairs<'a> {
    let mut pairs = Pairs::new();
    for file in files {
        let path = file.0;
        let at = |message: &str| finding_at(path, 1, Rule::KindFile, message.to_owned());
        let parts: Vec<&str> = path.iter().filter_map(|part| part.to_str()).collect();
        let split = match parts.as_slice() {
            [FOLDER, name] => match name.rsplit_once('.') {
                Some((stem, ext @ ("toml" | "md"))) => Some((stem, ext)),
                _ => None,
            },
            _ => None,
        };
        let Some((stem, extension)) = split else {
            findings.push(at(ONLY_KIND_FILES));
            continue;
        };
        if !NAME.is_match(stem) {
            findings.push(at("a kind name is lowercase letters, digits and hyphens"));
            continue;
        }
        if RESERVED_NAMES.contains(&stem) {
            findings.push(at(
                "the Open Knowledge Format keeps this name for a file that is no template; choose another name for the kind",
            ));
            continue;
        }
        let entry = pairs.entry(stem.to_owned()).or_default();
        if extension == "toml" {
            entry.0 = Some(file);
        } else {
            entry.1 = Some(file);
        }
    }
    pairs
}

/// The rules across kinds: one folder per kind, targets that exist, the fixed kinds, the
/// templates, and the kinds that every store needs.
fn check_across(
    pairs: &Pairs,
    kinds: &mut Vec<Kind>,
    findings: &mut Vec<Finding>,
    unreadable: &mut Vec<PathBuf>,
) {
    drop_shared_folders(kinds, findings, unreadable);
    let known: BTreeSet<&str> = pairs
        .iter()
        .filter(|(_, (definition, _))| definition.is_some())
        .map(|(name, _)| name.as_str())
        .collect();
    for kind in kinds.iter() {
        findings.extend(unknown_targets(kind, &known));
        findings.extend(path_fields(kind));
        findings.extend(taken_names(kind));
        findings.extend(fixed_form(kind));
        findings.extend(template_findings(kind));
    }
    for name in REQUIRED {
        if !known.contains(name) {
            findings.push(finding_at(
                &definition_path(name),
                1,
                Rule::KindFile,
                format!(
                    "every store has the kind `{name}`; restore `kinds/{name}.toml` and `kinds/{name}.md`"
                ),
            ));
        }
    }
}

/// Takes out the kinds that share a folder, with a finding on each.
fn drop_shared_folders(
    kinds: &mut Vec<Kind>,
    findings: &mut Vec<Finding>,
    unreadable: &mut Vec<PathBuf>,
) {
    // Two kinds in one folder would make the kind of an item ambiguous, so neither counts.
    let mut by_folder: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for kind in kinds.iter() {
        by_folder
            .entry(kind.folder.clone())
            .or_default()
            .push(kind.name.clone());
    }
    for (folder, names) in by_folder.iter().filter(|(_, names)| names.len() > 1) {
        for name in names {
            findings.push(finding_at(
                &definition_path(name),
                1,
                Rule::KindFile,
                format!(
                    "the kinds {} take the same folder `{folder}/`; give each kind its own folder",
                    names.join(" and ")
                ),
            ));
            unreadable.push(definition_path(name));
        }
        kinds.retain(|kind| !names.contains(&kind.name));
    }
}

/// The findings on the fields and the sections of a kind that point to a kind which is not `known`.
fn unknown_targets(kind: &Kind, known: &BTreeSet<&str>) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (key, field) in &kind.fields {
        if let Target::Kind(target) = &field.target
            && !known.contains(target.as_str())
        {
            findings.push(finding_at(
                &definition_path(&kind.name),
                line_of_key(&kind.definition, key),
                Rule::KindFile,
                format!(
                    "the field `{key}` points to the kind `{target}`, which the store does not have"
                ),
            ));
        }
    }
    for section in &kind.sections {
        if let Some(Relations {
            target: Target::Kind(target),
            ..
        }) = &section.relations
            && !known.contains(target.as_str())
        {
            findings.push(finding_at(
                &definition_path(&kind.name),
                line_of_section(&kind.definition, &section.name),
                Rule::KindFile,
                format!(
                    "the section `{}` points to the kind `{target}`, which the store does not have",
                    section.name
                ),
            ));
        }
    }
    findings
}

/// The line of the table `[fields.<key>]`, or 1.
fn line_of_key(definition: &str, key: &str) -> usize {
    let header = format!("[fields.{key}]");
    definition
        .lines()
        .position(|line| line.trim() == header)
        .map_or(1, |index| index + 1)
}

/// The line that names the section, or 1.
fn line_of_section(definition: &str, name: &str) -> usize {
    let is_name = |line: &str| {
        let value = line.trim().strip_prefix("name");
        let value = value.and_then(|rest| rest.trim_start().strip_prefix('='));
        value.is_some_and(|value| value.trim().trim_matches('"') == name)
    };
    definition
        .lines()
        .position(is_name)
        .map_or(1, |index| index + 1)
}

/// Reads one definition, or returns each problem with its line.
fn read_kind(name: &str, text: Option<&str>) -> Result<Kind, Vec<(usize, String)>> {
    let Some(text) = text else {
        return Err(vec![(1, "the file is not UTF-8 text".to_owned())]);
    };
    let raw: RawKind = toml::from_str(text).map_err(|error| {
        let line = error.span().map_or(1, |span| line_at(text, span.start));
        vec![(line, error.message().trim().to_owned())]
    })?;
    let mut problems = Vec::new();
    let line = |span: std::ops::Range<usize>| line_at(text, span.start);
    if let Some(stamp) = &raw.stamp
        && stamp.get_ref().default != name
    {
        problems.push((
            line(stamp.span()),
            format!(
                "the stamp names the default `{}`, but this is the kind `{name}`; remove the stamp of a kind that is no copy of that default",
                stamp.get_ref().default
            ),
        ));
    }
    for text_field in [&raw.texts.what, &raw.texts.when, &raw.texts.name] {
        if text_field.get_ref().trim().is_empty() {
            problems.push((
                line(text_field.span()),
                "the texts of a kind are not empty".to_owned(),
            ));
        }
    }
    let folder = raw.kind.folder.get_ref();
    if !NAME.is_match(folder) {
        problems.push((
            line(raw.kind.folder.span()),
            "a folder name is lowercase letters, digits and hyphens".to_owned(),
        ));
    } else if RESERVED_FOLDERS.contains(&folder.as_str()) {
        problems.push((
            line(raw.kind.folder.span()),
            format!("the store uses the folder `{folder}/` itself; choose another"),
        ));
    }
    let mut fields = BTreeMap::new();
    for (key, spanned) in &raw.fields {
        let at = line(spanned.span());
        let (field, problem) = read_field(key, spanned.get_ref());
        problems.extend(problem.into_iter().map(|message| (at, message)));
        fields.insert(key.clone(), field);
    }
    let file_name = *raw.kind.file_name.get_ref();
    let date_field = raw
        .kind
        .date_field
        .as_ref()
        .map(|field| field.get_ref().clone());
    let file_line = line(raw.kind.file_name.span());
    if let Some(problem) = file_name_problem(name, file_name, date_field.as_deref(), &fields) {
        problems.push((file_line, problem));
    }
    let sections = read_sections(text, &raw.sections, &mut problems);
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(Kind {
        name: name.to_owned(),
        stamp: raw.stamp.map(Spanned::into_inner),
        what: raw.texts.what.into_inner(),
        when: raw.texts.when.into_inner(),
        name_rule: raw.texts.name.into_inner(),
        folder: raw.kind.folder.into_inner(),
        page: raw.kind.page,
        status: raw.kind.status,
        verified: raw.kind.verified,
        file_name,
        date_field,
        fields,
        sections,
        definition: text.to_owned(),
        template: None,
    })
}

/// Reads the declared sections, and adds the problems in them to `problems`.
fn read_sections(
    text: &str,
    raw: &[Spanned<RawSection>],
    problems: &mut Vec<(usize, String)>,
) -> Vec<Section> {
    let line = |span: std::ops::Range<usize>| line_at(text, span.start);
    let mut sections = Vec::new();
    let mut seen = BTreeSet::new();
    for spanned in raw {
        let at = line(spanned.span());
        let section = spanned.get_ref();
        if section.name.trim().is_empty() || section.name.trim() != section.name {
            problems.push((
                at,
                "a section name is the heading text, without spaces around it".to_owned(),
            ));
        }
        if !seen.insert(section.name.clone()) {
            problems.push((at, format!("the section `{}` appears twice", section.name)));
        }
        let order = match (section.lines, section.order) {
            (Lines::Free | Lines::Linked | Lines::Relation, Some(_)) => {
                problems.push((
                    at,
                    "`order` applies only to a section of dated lines or commitments".to_owned(),
                ));
                Order::NewestFirst
            }
            (_, Some(order)) => order,
            (_, None) => Order::NewestFirst,
        };
        if section.due && section.lines != Lines::Dated {
            problems.push((
                at,
                "`due` applies only to a section of dated lines".to_owned(),
            ));
        }
        let (relations, problem) = read_relations(section);
        problems.extend(problem.map(|message| (at, message)));
        sections.push(Section {
            name: section.name.clone(),
            lines: section.lines,
            order,
            about: section.about.clone(),
            moves_to: section.moves_to.clone(),
            due: section.due,
            relations,
        });
    }
    for (spanned, section) in raw.iter().zip(&sections) {
        let Some(target) = &section.moves_to else {
            continue;
        };
        let dated = |other: &&Section| other.name == *target && other.lines == Lines::Dated;
        if section.lines != Lines::Dated
            || *target == section.name
            || !sections.iter().any(|other| dated(&other))
        {
            problems.push((
                line(spanned.span()),
                "`moves_to` names another section of dated lines, and only a section of dated lines has it"
                    .to_owned(),
            ));
        }
    }
    sections
}

/// Reads what the links of a section point to, with the problem in its declaration.
fn read_relations(section: &RawSection) -> (Option<Relations>, Option<String>) {
    if section.lines != Lines::Relation {
        let has_key =
            section.target.is_some() || section.list.is_some() || section.required.is_some();
        let problem =
            "`target`, `list` and `required` apply only to a section with `lines = \"relation\"`";
        return (None, has_key.then(|| problem.to_owned()));
    }
    let target = read_target(section.target.as_deref()).filter(|target| *target != Target::Raw);
    let problem = target.is_none().then(|| {
        format!(
            "`target` of the section `{}` is `item`, `same`, `page` or the name of a kind",
            section.name
        )
    });
    let relations = Relations {
        target: target.unwrap_or(Target::Item),
        list: section.list.unwrap_or(false),
        required: section.required.unwrap_or(false),
    };
    (Some(relations), problem)
}

/// What the key `target` of a field or a section names; `None` for a text that names nothing.
fn read_target(name: Option<&str>) -> Option<Target> {
    match name {
        None | Some("item") => Some(Target::Item),
        Some("same") => Some(Target::Same),
        Some("page") => Some(Target::Page),
        Some("raw") => Some(Target::Raw),
        Some(other) => NAME.is_match(other).then(|| Target::Kind(other.to_owned())),
    }
}

/// Reads one declared field, with the problems in its declaration.
fn read_field(key: &str, field: &RawField) -> (Field, Vec<String>) {
    let mut problems = Vec::new();
    if !front_matter::is_key(key) {
        problems.push(format!(
            "the field name `{key}` is lowercase letters, digits and `_`, starting with a letter"
        ));
    }
    if COMMON_FIELDS.contains(&key)
        || OPTIONAL_FIELDS.contains(&key)
        || key == "status"
        || key == VERIFIED
    {
        problems.push(format!(
            "`{key}` is a field that the program defines; a kind does not declare it"
        ));
    }
    if COMPUTED_FIELDS.contains(&key) {
        problems.push(format!(
            "the Open Knowledge Format gives `{key}` a form of its own; choose another name"
        ));
    }
    if key == SUPERSEDED_BY && (field.field_type != FieldType::Path || field.list) {
        problems.push(format!("`{key}` holds one path"));
    }
    if field.values.is_some() && field.field_type != FieldType::Text {
        problems.push(format!(
            "`values` applies only to a text field, not to `{key}`"
        ));
    }
    if field.values.as_ref().is_some_and(Vec::is_empty) {
        problems.push(format!("`values` of `{key}` lists at least one value"));
    }
    if field.target.is_some() && field.field_type != FieldType::Path {
        problems.push(format!(
            "`target` applies only to a path field, not to `{key}`"
        ));
    }
    if field.list && matches!(field.field_type, FieldType::Date | FieldType::Sha256) {
        problems.push(format!("`{key}` holds one value, not a list"));
    }
    let target = read_target(field.target.as_deref()).unwrap_or_else(|| {
        problems.push(format!(
            "`target` of `{key}` is `item`, `same`, `page`, `raw` or the name of a kind"
        ));
        Target::Item
    });
    let declared = Field {
        field_type: field.field_type,
        list: field.list,
        required: field.required,
        values: field.values.clone().unwrap_or_default(),
        target,
    };
    (declared, problems)
}

/// Why the file name rule of a kind cannot work, if it cannot.
fn file_name_problem(
    name: &str,
    file_name: FileName,
    date_field: Option<&str>,
    fields: &BTreeMap<String, Field>,
) -> Option<String> {
    match (file_name, date_field) {
        (FileName::Dated, None) => {
            Some("a dated file name names its date in `date_field`".to_owned())
        }
        (FileName::Dated, Some(field))
            if field != "created"
                && fields.get(field).is_none_or(|declared| {
                    declared.field_type != FieldType::Date || !declared.required
                }) =>
        {
            Some(format!(
                "`date_field` names `created` or a required date field of the kind, not `{field}`"
            ))
        }
        (FileName::ShortName | FileName::Numbered, Some(_)) => {
            Some("`date_field` applies only to a dated file name".to_owned())
        }
        (FileName::Numbered, None) if name != "history" => {
            Some("only the kind `history` has numbered file names".to_owned())
        }
        _ => None,
    }
}

/// The findings on the path fields of a kind. Every relation is a link in the text, so a field names
/// a file only where the Open Knowledge Format defines it, and in a history item, which holds no text.
fn path_fields(kind: &Kind) -> Vec<Finding> {
    let is_allowed = |key: &str| key == SUPERSEDED_BY || (kind.is_history() && key == "page");
    let fields = kind.fields.iter();
    let paths = fields.filter(|(key, field)| {
        field.field_type == FieldType::Path && field.target != Target::Raw && !is_allowed(key)
    });
    paths
        .map(|(key, _)| {
            finding_at(
                &definition_path(&kind.name),
                line_of_key(&kind.definition, key),
                Rule::KindFile,
                format!(
                    "a relation is a link in the text, so replace the field `{key}` by a section with `lines = \"relation\"`"
                ),
            )
        })
        .collect()
}

/// The findings on the sections of relations whose key names a field, because `kuma new --field`
/// would then set the field, or nothing, and never fill the section.
fn taken_names(kind: &Kind) -> Vec<Finding> {
    let sections = kind.sections.iter();
    let taken = sections.filter(|section| {
        let key = section.key();
        section.relations.is_some()
            && (SET_BY_NEW.contains(&key.as_str()) || kind.field(&key).is_some())
    });
    taken
        .map(|section| {
            finding_at(
                &definition_path(&kind.name),
                line_of_section(&kind.definition, &section.name),
                Rule::KindFile,
                format!(
                    "the section `{}` has the name of the field `{}`, so `kuma new` cannot fill it; give the section another name",
                    section.name,
                    section.key()
                ),
            )
        })
        .collect()
}

/// The findings on a kind whose form the program fixes: `history` and `source`. No other kind
/// may name raw files or hold a SHA-256.
fn fixed_form(kind: &Kind) -> Vec<Finding> {
    let path = definition_path(&kind.name);
    let field = |field_type, required, target| Field {
        field_type,
        list: false,
        required,
        values: Vec::new(),
        target,
    };
    let raw_like =
        |field: &Field| field.target == Target::Raw || field.field_type == FieldType::Sha256;
    let (folder, file_name, date_field, fixed) = match kind.name.as_str() {
        "history" => (
            "history",
            FileName::Numbered,
            None,
            vec![("page", field(FieldType::Path, true, Target::Page))],
        ),
        "source" => (
            "sources",
            FileName::Dated,
            Some("created"),
            vec![
                (RESOURCE, field(FieldType::Path, false, Target::Raw)),
                ("sha256", field(FieldType::Sha256, false, Target::Item)),
            ],
        ),
        _ => {
            return kind
                .fields
                .iter()
                .filter(|(_, field)| raw_like(field))
                .map(|(key, _)| {
                    finding_at(
                        &path,
                        line_of_key(&kind.definition, key),
                        Rule::KindFile,
                        format!(
                            "only the kind `source` names raw files and holds a SHA-256, so `{key}` cannot"
                        ),
                    )
                })
                .collect();
        }
    };
    let keeps_form = kind.folder == folder
        && !kind.page
        && !kind.status
        && !kind.verified
        && kind.file_name == file_name
        && kind.date_field.as_deref() == date_field
        && fixed
            .iter()
            .all(|(key, expected)| kind.field(key) == Some(expected))
        && kind.fields.iter().all(|(key, field)| {
            fixed.iter().any(|(fixed_key, _)| fixed_key == key) || !raw_like(field)
        });
    if keeps_form {
        return Vec::new();
    }
    let keys: Vec<&str> = fixed.iter().map(|(key, _)| *key).collect();
    vec![finding_at(
        &path,
        1,
        Rule::KindFile,
        format!(
            "the kind `{}` keeps the form of its default: the folder `{folder}/`, no page, `status` or `verified`, its file name rule, and the fields {}; it may add other fields",
            kind.name,
            keys.join(" and ")
        ),
    )]
}
