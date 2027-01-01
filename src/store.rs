//! The folder of the store and its git repository: finds, creates, locks, commits and moves them.

pub(crate) mod commit;
pub(crate) mod copy;
pub(crate) mod create;
pub(crate) mod files;
pub(crate) mod folder;
pub(crate) mod git;
pub mod location;
pub(crate) mod lock;
pub(crate) mod private;
pub(crate) mod setup;
pub(crate) mod snapshot;
pub(crate) mod unattended;
