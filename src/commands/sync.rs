//! `kuma sync`: joins the saves of this machine with those on the remote.

use std::path::Path;
use std::process::ExitCode;

use crate::commands::output::{fail, name_undone, print_pull, sync_code, sync_note};
use crate::store::folder;
use crate::store::location::{self, Env};
use crate::sync::pull;

/// Pulls, joins and pushes, and prints what became of it.
pub(crate) fn run(flag: Option<&Path>, env: &Env) -> ExitCode {
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma sync", &error.to_string()),
    };
    let code = match folder::begin(&store) {
        Ok(begun) => {
            let pull = pull::sync(&store, &begun);
            print_pull(&pull);
            eprintln!("kuma sync: done{}", sync_note(&pull.sync));
            sync_code(&pull.sync)
        }
        Err(error) => fail("kuma sync", &error.to_string()),
    };
    name_undone("kuma sync", &store);
    code
}
