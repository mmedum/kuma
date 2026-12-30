//! What an item asks of the owner: the proposals that wait for a yes or no, and the checks whose day
//! has come. `kuma start` counts them and `kuma view` shows them, so both rest on this one reading.

use std::path::Path;

use crate::check::compare::Version;
use crate::page::front_matter::{self, FrontMatter};
use crate::page::kind::Status;
use crate::page::kinds::{Kind, STALE_AFTER};
use crate::page::line::Line;

/// What one item asks.
#[derive(Debug, Default)]
pub(crate) struct Waiting {
    /// The lines with the mark `proposed`.
    pub(crate) proposed: Vec<Line>,
    /// Whether the item itself is a proposal.
    pub(crate) is_draft: bool,
    /// The lines whose day to look again has come.
    pub(crate) due: Vec<Line>,
    /// Whether the whole item has to be looked at again.
    pub(crate) is_stale: bool,
}

impl Waiting {
    /// Reads the item at `path`. `today`, a date as YYYY-MM-DD, tells what is due; without it,
    /// nothing is.
    pub(crate) fn read(
        path: &Path,
        text: &str,
        fields: &FrontMatter,
        kind: Option<&Kind>,
        today: Option<&str>,
    ) -> Waiting {
        if is_out_of_use(fields) {
            return Waiting::default();
        }
        let is_stale = today.is_some_and(|today| is_stale(fields, today));
        if !can_propose(fields, kind) {
            return Waiting {
                is_stale,
                ..Waiting::default()
            };
        }
        let version = Version::read(path, text);
        let due = kind.zip(today);
        Waiting {
            proposed: version.proposed().cloned().collect(),
            is_draft: fields.status() == Some(Status::Draft),
            due: due.map_or_else(Vec::new, |(kind, today)| {
                version.due(kind, today).cloned().collect()
            }),
            is_stale,
        }
    }

    /// How many proposals wait.
    pub(crate) fn proposals(&self) -> usize {
        self.proposed.len() + usize::from(self.is_draft)
    }

    /// How many checks are due.
    pub(crate) fn checks(&self) -> usize {
        self.due.len() + usize::from(self.is_stale)
    }
}

/// Whether an answer about the item changes nothing.
fn is_out_of_use(fields: &FrontMatter) -> bool {
    matches!(fields.status(), Some(Status::Deprecated | Status::Rejected))
}

/// Whether a mark in the item waits for an answer. The text of a source item is raw material, so a
/// line in it proposes nothing.
pub(crate) fn can_propose(fields: &FrontMatter, kind: Option<&Kind>) -> bool {
    !is_out_of_use(fields) && !kind.is_some_and(Kind::is_source)
}

/// Whether an item came from outside and the owner has not confirmed it. An item of a kind without
/// a status cannot be confirmed, so it never waits.
pub(crate) fn is_unconfirmed_outside(fields: &FrontMatter, kind: Option<&Kind>) -> bool {
    kind.is_none_or(|kind| kind.status)
        && fields.text("origin") == Some("external")
        && fields.status() != Some(Status::Stable)
}

/// Whether the day has come from which the item has to be looked at again.
fn is_stale(fields: &FrontMatter, today: &str) -> bool {
    let time = fields
        .text(STALE_AFTER)
        .filter(|time| front_matter::is_time(time));
    time.is_some_and(|time| time.split('T').next() <= Some(today))
}
