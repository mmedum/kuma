//! The kinds of a store: a TOML definition and a markdown template per kind, in `kinds/`.
//!
//! A kind chooses among behaviors that the program defines (D-07). The kinds `history` and
//! `source` keep a fixed form, because the size limit and the raw files depend on them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use toml::Spanned;

use crate::page::body;
use crate::page::finding::{Finding, Rule, Severity};
use crate::page::front_matter::{self, Value};
use crate::page::kind::{Origin, Status, is_date};

/// The folder of the kind files, at the store root.
pub(crate) const FOLDER: &str = "kinds";
/// The fields of every item, which no kind declares.
pub(crate) const COMMON_FIELDS: [&str; 6] =
    ["type", "title", "summary", "created", "updated", "origin"];
/// The folders that the store uses itself, which no kind may take.
const RESERVED_FOLDERS: [&str; 1] = [FOLDER];
/// The kinds that every store needs.
pub(crate) const REQUIRED: [&str; 2] = ["history", "source"];

#[expect(
    clippy::expect_used,
    reason = "the pattern is a literal, and the tests run it"
)]
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("a valid pattern"));

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FieldType {
    /// Plain text, limited to `values` when the kind lists them.
    Text,
    /// A date written YYYY-MM-DD.
    Date,
    /// The path of a file in the store, written from the store root.
    Path,
    /// A SHA-256 as 64 lowercase hexadecimal digits.
    Sha256,
}

/// The lines of a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Lines {
    /// Any markdown.
    Free,
    /// Text that links to the items that it rests on, and that states no fact itself.
    Linked,
    /// Only dated lines.
    Dated,
    /// Only commitments.
    Commitments,
}

/// The order of the lines in a dated section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Order {
    /// The newest date on top.
    NewestFirst,
    /// The oldest date on top.
    OldestFirst,
}

/// The rule for the file name of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FileName {
    /// `short-name.md`.
    ShortName,
    /// `YYYY-MM-DD-short-name.md`, with the date of `date_field`.
    Dated,
    /// `<folder>-<name>-<number>.md` after the page; only the kind `history`.
    Numbered,
}

/// What a path in a field may name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// Any item.
    Item,
    /// An item of the same kind.
    Same,
    /// An item of a page kind.
    Page,
    /// A raw file in `sources/`.
    Raw,
    /// An item of the named kind.
    Kind(String),
}

/// The stamp of a kind that was copied from a default.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stamp {
    /// The name of the default kind.
    pub default: String,
    /// The revision of the default that was copied.
    pub revision: u32,
}

/// One field that a kind declares.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_field_names, reason = "`type` is a keyword")]
pub(crate) struct Field {
    /// What it holds.
    pub field_type: FieldType,
    /// Whether it holds a list, such as `[a, b]`, rather than one value.
    pub list: bool,
    /// Whether an item must give it a value.
    pub required: bool,
    /// The values that a text field allows; empty allows any text.
    pub values: Vec<String>,
    /// What a path may name.
    pub target: Target,
}

/// One section that a kind declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Section {
    /// The text of its `##` heading.
    pub name: String,
    /// What its lines hold.
    pub lines: Lines,
    /// The order of its dated lines.
    pub order: Order,
    /// The most links that it may hold.
    pub links: Option<usize>,
    /// What goes in it, for Claude.
    pub about: String,
    /// Whether it links to every path in `rests_on`, such as "Sources" on a concept page.
    pub lists_rests_on: bool,
    /// The section that a line moves to when it stops being true.
    pub moves_to: Option<String>,
    /// Whether the date of a line is the day on which to look at something again.
    pub due: bool,
}

/// One kind of item, read from its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kind {
    /// The name, which is the file name and the value of `type`.
    pub name: String,
    /// The default that the kind was copied from, if any.
    pub stamp: Option<Stamp>,
    /// What the kind is, naming the neighboring kind to use instead.
    pub what: String,
    /// When Claude creates one.
    pub when: String,
    /// The file name rule, in words.
    pub name_rule: String,
    /// The folder of its items.
    pub folder: String,
    /// Whether it is a page: a short current part on top and dated lines below.
    pub page: bool,
    /// Whether its items carry `status`.
    pub status: bool,
    /// Whether its items carry `verified`.
    pub verified: bool,
    /// The file name rule.
    pub file_name: FileName,
    /// The field whose date starts a dated file name.
    pub date_field: Option<String>,
    /// The fields that it adds to the common ones.
    pub fields: BTreeMap<String, Field>,
    /// Its sections, in order.
    pub sections: Vec<Section>,
    /// The text of the definition.
    pub definition: String,
    /// The text of the template, if the template can be read.
    pub template: Option<String>,
}

impl Kind {
    /// Whether an item of this kind may hold the field `key`.
    pub(crate) fn allows(&self, key: &str) -> bool {
        COMMON_FIELDS.contains(&key)
            || (key == "status" && self.status)
            || (key == "verified" && self.verified)
            || self.fields.contains_key(key)
    }

    /// The declared field `key`, if the kind has one.
    pub(crate) fn field(&self, key: &str) -> Option<&Field> {
        self.fields.get(key)
    }

    /// The section with this heading, if the kind declares one.
    pub(crate) fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|section| section.name == name)
    }

    /// Whether a section holds linked text.
    pub(crate) fn has_linked_text(&self) -> bool {
        let mut sections = self.sections.iter();
        sections.any(|section| section.lines == Lines::Linked)
    }

    /// Whether its items are topic pages: they hold linked text, and no free text and no field
    /// with words, so that only their dated lines state facts.
    pub(crate) fn is_topic(&self) -> bool {
        let is_free = |section: &Section| section.lines == Lines::Free;
        let has_words = |field: &Field| {
            !field.list && matches!(field.field_type, FieldType::Text | FieldType::Date)
        };
        self.page
            && self.has_linked_text()
            && !self.sections.iter().any(is_free)
            && !self.fields.values().any(has_words)
    }

    /// The sections that take the lines that are no longer true.
    pub(crate) fn earlier(&self) -> BTreeSet<String> {
        let sections = self.sections.iter();
        sections.filter_map(|s| s.moves_to.clone()).collect()
    }

    /// Whether this is the kind `history`, whose items hold lines moved out of a page.
    pub(crate) fn is_history(&self) -> bool {
        self.name == "history"
    }

    /// Whether this is the kind `source`, whose items hold raw material.
    pub(crate) fn is_source(&self) -> bool {
        self.name == "source"
    }
}

/// The kinds of a store, and the findings on its kind files.
#[derive(Debug, Clone, Default)]
#[expect(
    clippy::struct_field_names,
    reason = "the field is the list that the struct is named for"
)]
pub(crate) struct Kinds {
    /// Every kind that could be read, sorted by name.
    pub kinds: Vec<Rc<Kind>>,
    /// The findings on the files in `kinds/`.
    pub findings: Vec<Finding>,
    /// The kind files that could not be read, so their items cannot be checked.
    pub unreadable: Vec<PathBuf>,
}

impl Kinds {
    /// The kind whose folder this is.
    pub(crate) fn by_folder(&self, folder: &str) -> Option<&Rc<Kind>> {
        self.kinds.iter().find(|kind| kind.folder == folder)
    }

    /// The kind with this name.
    pub(crate) fn by_name(&self, name: &str) -> Option<&Rc<Kind>> {
        self.kinds.iter().find(|kind| kind.name == name)
    }

    /// The names of every kind, for messages.
    pub(crate) fn names(&self) -> String {
        let names: Vec<&str> = self.kinds.iter().map(|kind| kind.name.as_str()).collect();
        names.join(", ")
    }
}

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
    links: Option<usize>,
    about: String,
    #[serde(default)]
    lists_rests_on: bool,
    moves_to: Option<String>,
    #[serde(default)]
    due: bool,
}

fn free() -> Lines {
    Lines::Free
}

/// The line, counted from 1, of a byte offset in `text`.
fn line_at(text: &str, offset: usize) -> usize {
    text.get(..offset)
        .map_or(1, |head| head.bytes().filter(|&b| b == b'\n').count() + 1)
}

/// One file in `kinds/`: its path from the store root and its bytes.
pub(crate) type KindFile = (PathBuf, Vec<u8>);

const ONLY_KIND_FILES: &str = "the kinds folder holds only `<kind>.toml` and `<kind>.md` files";

/// Reads the kinds from the files in `kinds/`.
///
/// The caller supplies the files, so that the kinds can come from the disk or from git.
pub(crate) fn load(files: &[KindFile]) -> Kinds {
    let mut findings = Vec::new();
    let mut unreadable = Vec::new();
    let mut pairs: BTreeMap<String, (Option<&KindFile>, Option<&KindFile>)> = BTreeMap::new();
    for file in files {
        let path = &file.0;
        let at = |message: &str| finding(path, 1, Rule::KindFile, message.to_owned());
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
        let entry = pairs.entry(stem.to_owned()).or_default();
        if extension == "toml" {
            entry.0 = Some(file);
        } else {
            entry.1 = Some(file);
        }
    }
    let mut kinds = Vec::new();
    for (name, pair) in &pairs {
        let (definition, template) = match *pair {
            (Some(definition), template) => (definition, template),
            (None, Some((path, _))) => {
                findings.push(finding(
                    path,
                    1,
                    Rule::KindFile,
                    format!("the template has no definition `kinds/{name}.toml`"),
                ));
                continue;
            }
            (None, None) => continue,
        };
        let (path, bytes) = definition;
        if template.is_none() {
            findings.push(finding(
                path,
                1,
                Rule::KindFile,
                format!("the kind has no template `kinds/{name}.md`"),
            ));
        }
        match read_kind(name, bytes) {
            Ok(mut kind) => {
                if let Some((template_path, bytes)) = template {
                    match String::from_utf8(bytes.clone()) {
                        Ok(text) => kind.template = Some(text),
                        Err(_) => findings.push(finding(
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
                unreadable.push(path.clone());
                findings.extend(
                    problems
                        .into_iter()
                        .map(|(line, message)| finding(path, line, Rule::KindFile, message)),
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

/// The rules across kinds: one folder per kind, targets that exist, the fixed kinds, the
/// templates, and the kinds that every store needs.
fn check_across(
    pairs: &BTreeMap<String, (Option<&KindFile>, Option<&KindFile>)>,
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
            findings.push(finding(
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
    let known: BTreeSet<&str> = pairs
        .iter()
        .filter(|(_, (definition, _))| definition.is_some())
        .map(|(name, _)| name.as_str())
        .collect();
    for kind in kinds.iter() {
        for (key, field) in &kind.fields {
            if let Target::Kind(target) = &field.target
                && !known.contains(target.as_str())
            {
                findings.push(finding(
                    &definition_path(&kind.name),
                    line_of_key(&kind.definition, key),
                    Rule::KindFile,
                    format!(
                        "the field `{key}` points to the kind `{target}`, which the store does not have"
                    ),
                ));
            }
        }
        findings.extend(fixed_form(kind));
        findings.extend(template_findings(kind));
    }
    for name in REQUIRED {
        if !known.contains(name) {
            findings.push(finding(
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

/// The path of the definition of a kind, from the store root.
pub(crate) fn definition_path(name: &str) -> PathBuf {
    PathBuf::from(format!("{FOLDER}/{name}.toml"))
}

/// The path of the template of a kind, from the store root.
pub(crate) fn template_path(name: &str) -> PathBuf {
    PathBuf::from(format!("{FOLDER}/{name}.md"))
}

fn finding(path: &Path, line: usize, rule: Rule, message: String) -> Finding {
    Finding {
        severity: Severity::Error,
        path: path.to_path_buf(),
        line,
        rule,
        message,
    }
}

/// The line of the table `[fields.<key>]`, or 1.
fn line_of_key(definition: &str, key: &str) -> usize {
    let header = format!("[fields.{key}]");
    definition
        .lines()
        .position(|line| line.trim() == header)
        .map_or(1, |index| index + 1)
}

/// Reads one definition, or returns each problem with its line.
fn read_kind(name: &str, bytes: &[u8]) -> Result<Kind, Vec<(usize, String)>> {
    let Ok(text) = std::str::from_utf8(bytes) else {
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
    let has_rests_on = raw.fields.contains_key("rests_on");
    let sections = read_sections(text, &raw.sections, has_rests_on, &mut problems);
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
    has_rests_on: bool,
    problems: &mut Vec<(usize, String)>,
) -> Vec<Section> {
    let line = |span: std::ops::Range<usize>| line_at(text, span.start);
    let mut sections = Vec::new();
    let mut seen = BTreeSet::new();
    let mut listed = false;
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
            (Lines::Free | Lines::Linked, Some(_)) => {
                problems.push((
                    at,
                    "`order` applies only to a section of dated lines or commitments".to_owned(),
                ));
                Order::NewestFirst
            }
            (_, Some(order)) => order,
            (_, None) => Order::NewestFirst,
        };
        if section.lists_rests_on {
            if section.lines != Lines::Free {
                problems.push((
                    at,
                    "`lists_rests_on` applies to a section of links, not of dated lines".to_owned(),
                ));
            }
            if !has_rests_on {
                problems.push((
                    at,
                    "`lists_rests_on` needs a field `rests_on` in the kind".to_owned(),
                ));
            }
            if listed {
                problems.push((at, "only one section lists `rests_on`".to_owned()));
            }
            listed = true;
        }
        if section.due && section.lines != Lines::Dated {
            problems.push((
                at,
                "`due` applies only to a section of dated lines".to_owned(),
            ));
        }
        if section.links == Some(0) {
            problems.push((
                at,
                "`links` is at least 1; leave it out for no limit".to_owned(),
            ));
        }
        sections.push(Section {
            name: section.name.clone(),
            lines: section.lines,
            order,
            links: section.links,
            about: section.about.clone(),
            lists_rests_on: section.lists_rests_on,
            moves_to: section.moves_to.clone(),
            due: section.due,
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

/// Reads one declared field, with the problems in its declaration.
fn read_field(key: &str, field: &RawField) -> (Field, Vec<String>) {
    let mut problems = Vec::new();
    if !front_matter::is_key(key) {
        problems.push(format!(
            "the field name `{key}` is lowercase letters, digits and `_`, starting with a letter"
        ));
    }
    if COMMON_FIELDS.contains(&key) || key == "status" || key == "verified" {
        problems.push(format!(
            "`{key}` is a field that the program defines; a kind does not declare it"
        ));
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
    let target = match field.target.as_deref() {
        None | Some("item") => Target::Item,
        Some("same") => Target::Same,
        Some("page") => Target::Page,
        Some("raw") => Target::Raw,
        Some(other) if NAME.is_match(other) => Target::Kind(other.to_owned()),
        Some(_) => {
            problems.push(format!(
                "`target` of `{key}` is `item`, `same`, `page`, `raw` or the name of a kind"
            ));
            Target::Item
        }
    };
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
                ("file", field(FieldType::Path, false, Target::Raw)),
                ("sha256", field(FieldType::Sha256, false, Target::Item)),
            ],
        ),
        _ => {
            return kind
                .fields
                .iter()
                .filter(|(_, field)| raw_like(field))
                .map(|(key, _)| {
                    finding(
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
    vec![finding(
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

/// The findings on the template of a kind: what it holds must fit the kind, so that an item made
/// from it can pass the check.
fn template_findings(kind: &Kind) -> Vec<Finding> {
    let Some(template) = &kind.template else {
        return Vec::new();
    };
    let path = template_path(&kind.name);
    let at = |line: usize, message: String| finding(&path, line, Rule::Template, message);
    let mut findings = Vec::new();
    let fm = match front_matter::parse(template) {
        Ok(fm) => fm,
        Err(error) => return vec![at(error.line, error.message)],
    };
    if fm.text("type") != Some(kind.name.as_str()) {
        let line = fm.get("type").map_or(1, |field| field.line);
        findings.push(at(line, format!("the template sets `type: {}`", kind.name)));
    }
    for field in &fm.fields {
        let key = field.key.as_str();
        if !kind.allows(key) {
            findings.push(at(
                field.line,
                format!("the kind `{}` has no field `{key}`", kind.name),
            ));
            continue;
        }
        if let Some(problem) = template_value_problem(kind, key, &field.value) {
            findings.push(at(field.line, problem));
        }
    }
    for (index, line) in template.lines().enumerate() {
        if line.contains("<!--") {
            findings.push(at(
                index + 1,
                "a template holds no comments, because each item would copy them; put the guidance in the texts of the kind".to_owned(),
            ));
        }
    }
    let start = template
        .split_inclusive('\n')
        .take(fm.body_line - 1)
        .map(str::len)
        .sum();
    for heading in body::read(template, start).headings {
        if heading.level == pulldown_cmark::HeadingLevel::H1 {
            findings.push(at(
                heading.line,
                "the title belongs in the `title` field; use `##` for a section".to_owned(),
            ));
        } else if heading.level == pulldown_cmark::HeadingLevel::H2
            && kind.section(&heading.text).is_none()
        {
            findings.push(at(
                heading.line,
                format!(
                    "the kind `{}` declares no section `{}`",
                    kind.name, heading.text
                ),
            ));
        }
    }
    findings
}

/// Why a value that a template fills in would break the check in every item, if it would.
fn template_value_problem(kind: &Kind, key: &str, value: &Value) -> Option<String> {
    let declared = kind.field(key);
    let values: Vec<&String> = match value {
        Value::Empty => return None,
        Value::Text(text) => vec![text],
        Value::List(items) => items.iter().collect(),
    };
    let fits = |text: &str| match key {
        "type" | "title" | "summary" => true,
        "status" => Status::parse(text).is_some(),
        "origin" => Origin::parse(text).is_some(),
        "created" | "updated" | "verified" => is_date(text),
        _ => declared.is_none_or(|declared| {
            (declared.field_type != FieldType::Date || is_date(text))
                && (declared.values.is_empty() || declared.values.iter().any(|v| v == text))
        }),
    };
    values.into_iter().find(|text| !fits(text)).map(|text| {
        format!("the template fills `{key}` with `{text}`, which the kind does not allow")
    })
}
