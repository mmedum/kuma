//! The library behind the `kuma` command.
//!
//! The folders `commands`, `sync`, `check`, `store` and `page` each use only the ones that stand
//! after them in this list (D-60).

pub mod check;
pub mod cli;
pub mod commands;
pub mod page;
mod release;
pub mod store;
mod sync;
mod text;
