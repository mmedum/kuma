//! The values that the program fixes for every kind: status, origin, commitment states and dates.

use jiff::civil::Date;

/// The values of `status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    /// Waits for the owner's answer.
    Draft,
    /// Confirmed; Claude uses it as a fact.
    Stable,
    /// A newer item replaces it.
    Deprecated,
    /// The owner said no.
    Rejected,
    /// Nobody answered within a month.
    SetAside,
}

impl Status {
    /// The status that this field value names.
    pub(crate) fn parse(value: &str) -> Option<Status> {
        match value {
            "draft" => Some(Status::Draft),
            "stable" => Some(Status::Stable),
            "deprecated" => Some(Status::Deprecated),
            "rejected" => Some(Status::Rejected),
            "set-aside" => Some(Status::SetAside),
            _ => None,
        }
    }

    /// Whether an item with this status waits for the owner's answer.
    pub(crate) fn waits(self) -> bool {
        matches!(self, Status::Draft | Status::SetAside)
    }
}

/// The values of `origin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The owner supplied it.
    Owner,
    /// Claude inferred it.
    Claude,
    /// It came from outside, such as mail or the web.
    External,
}

impl Origin {
    /// The origin that this field value names.
    pub(crate) fn parse(value: &str) -> Option<Origin> {
        match value {
            "owner" => Some(Origin::Owner),
            "claude" => Some(Origin::Claude),
            "external" => Some(Origin::External),
            _ => None,
        }
    }
}

/// The states of a commitment on a dated line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommitmentState {
    /// Not done yet.
    Open,
    /// Done.
    Done,
    /// Given up.
    Dropped,
}

impl CommitmentState {
    /// The state that this part of a dated line names.
    pub(crate) fn parse(value: &str) -> Option<CommitmentState> {
        match value {
            "open" => Some(CommitmentState::Open),
            "done" => Some(CommitmentState::Done),
            "dropped" => Some(CommitmentState::Dropped),
            _ => None,
        }
    }
}

/// Whether `value` is a date in the form `YYYY-MM-DD` that exists in the calendar.
pub(crate) fn is_date(value: &str) -> bool {
    // jiff also reads other forms, such as `20261220`, and writes only this one in 10 characters.
    value.len() == 10
        && value
            .parse::<Date>()
            .is_ok_and(|date| date.to_string() == value)
}

#[cfg(test)]
mod tests {
    use super::is_date;

    #[test]
    fn dates_exist_in_the_calendar() {
        for good in ["2026-12-20", "2024-02-29", "2000-02-29", "2026-01-31"] {
            assert!(is_date(good), "{good} should be a date");
        }
        for bad in [
            "2026-13-01",
            "2026-02-29",
            "1900-02-29",
            "2026-04-31",
            "2026-00-10",
            "2026-1-01",
            "26-12-20",
            "2026-12-20T10:00",
            "2026/12/20",
            "",
        ] {
            assert!(!is_date(bad), "{bad} should not be a date");
        }
    }
}
