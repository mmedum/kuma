//! A break of a rule, found at one line of one file.

use std::fmt;
use std::path::{Path, PathBuf};

/// How much a finding matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The commit is refused.
    Error,
    /// The commit goes ahead, and the finding is shown.
    Warning,
}

/// The rules of Kuma's own check. Each has a code that never changes. K011 stays unused,
/// because it stands for a personal number, which Kuma does not look for (D-35).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// K001: the field block is missing or cannot be read.
    FieldBlock,
    /// K002: the body has a level-1 heading; the title lives in the `title` field.
    LevelOneHeading,
    /// K003: a required field is missing or empty.
    MissingField,
    /// K004: a field holds a value outside its fixed set, or a date that does not exist.
    UnknownValue,
    /// K005: the file is not where the store keeps its kind, such as an item outside its folder.
    WrongFolder,
    /// K006: a path in a field names no item.
    MissingPath,
    /// K007: a link in double-bracket form.
    DoubleBracketLink,
    /// K008: more than three links under "Related".
    TooManyRelated,
    /// K009: a list line in a dated section is not a valid dated line.
    InvalidDatedLine,
    /// K010: a key, a token or a password.
    Secret,
    /// K012: a page over 500 lines or 40,000 characters.
    PageTooLong,
    /// K013: the core over 200 lines.
    CoreTooLong,
    /// K014: a field that the kind does not have.
    UnknownField,
    /// K015: a raw file breaks a rule: no source item names it, its extension has another
    /// form, it is too large, or its SHA-256 differs from the one in its item.
    RawFile,
    /// K016: a markdown file is not UTF-8 text.
    NotUtf8,
    /// K017: a file name does not follow the naming rule of its folder.
    FileName,
    /// K018: an item in a folder that no kind declares.
    NoKind,
    /// K019: a kind file cannot be read, or breaks a rule of kinds.
    KindFile,
    /// K020: the template of a kind does not fit the kind.
    Template,
    /// K021: a section of dated lines or a history item holds a block that is not a list, such as
    /// a paragraph.
    DatedSectionContent,
    /// K022: the dated lines of a section are not in the order that its kind declares.
    LineOrder,
    /// K023: a path in `rests_on` has no link in the section that the kind declares for it.
    UnlistedRestsOn,
    /// K024: a proposed line repeats another proposed line of the same item word for word.
    DuplicateProposal,
    /// K025: the source of a dated line is the path of a file that the store does not hold.
    MissingSource,
    /// K026: a text holds characters that a person does not see, which can hide an instruction.
    HiddenCharacters,
    /// K027: a link in the notes of a source names a file that the store does not hold.
    MissingNoteLink,
    /// K028: a paragraph or a list item of linked text links to no other item that can support it,
    /// or to a file that the store does not hold.
    UnlinkedText,
    /// K029: a `##` heading names no section that the kind declares.
    UnknownSection,
    /// K030: `status`, `replaces` and `replaced_by` contradict each other.
    Replacement,
    /// K031: `updated` lies before `created` or `verified`.
    DateOrder,
    /// K032: a link on a page names a file that the store does not hold.
    MissingLink,
}

impl Rule {
    /// The stable code of the rule, such as `K001`.
    pub fn code(self) -> &'static str {
        match self {
            Rule::FieldBlock => "K001",
            Rule::LevelOneHeading => "K002",
            Rule::MissingField => "K003",
            Rule::UnknownValue => "K004",
            Rule::WrongFolder => "K005",
            Rule::MissingPath => "K006",
            Rule::DoubleBracketLink => "K007",
            Rule::TooManyRelated => "K008",
            Rule::InvalidDatedLine => "K009",
            Rule::Secret => "K010",
            Rule::PageTooLong => "K012",
            Rule::CoreTooLong => "K013",
            Rule::UnknownField => "K014",
            Rule::RawFile => "K015",
            Rule::NotUtf8 => "K016",
            Rule::FileName => "K017",
            Rule::NoKind => "K018",
            Rule::KindFile => "K019",
            Rule::Template => "K020",
            Rule::DatedSectionContent => "K021",
            Rule::LineOrder => "K022",
            Rule::UnlistedRestsOn => "K023",
            Rule::DuplicateProposal => "K024",
            Rule::MissingSource => "K025",
            Rule::HiddenCharacters => "K026",
            Rule::MissingNoteLink => "K027",
            Rule::UnlinkedText => "K028",
            Rule::UnknownSection => "K029",
            Rule::Replacement => "K030",
            Rule::DateOrder => "K031",
            Rule::MissingLink => "K032",
        }
    }
}

/// One break of one rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The path from the store root, such as `people/jane-doe.md`.
    pub path: PathBuf,
    /// The line, counted from 1.
    pub line: usize,
    /// The rule that the line breaks.
    pub rule: Rule,
    /// Whether the finding refuses a commit. The never rules warn at the level that the store sets,
    /// and hidden characters warn in the raw text of a source.
    pub severity: Severity,
    /// What is wrong, and what to do.
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefix = match self.severity {
            Severity::Error => "",
            Severity::Warning => "warning: ",
        };
        write!(
            f,
            "{}:{}: [{}] {prefix}{}",
            self.path.display(),
            self.line,
            self.rule.code(),
            self.message
        )
    }
}

/// A finding with the severity of an error.
pub(crate) fn finding_at(path: &Path, line: usize, rule: Rule, message: String) -> Finding {
    Finding {
        severity: Severity::Error,
        path: path.to_path_buf(),
        line,
        rule,
        message,
    }
}
