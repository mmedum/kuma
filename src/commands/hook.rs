//! `kuma hook`: runs the checks of a save on a plain `git commit`.

use std::process::ExitCode;

use crate::commands::output::{fail, print_checked};
use crate::commands::save;
use crate::store::location::Env;

/// Prints what stops the commit.
pub(crate) fn run(env: &Env) -> ExitCode {
    let loosen = std::env::var_os(save::LOOSEN).is_some_and(|value| value == "1");
    match save::pre_commit(&env.cwd, loosen) {
        Ok(checked) => {
            print_checked(&checked);
            if checked.refuses() {
                eprintln!("kuma hook: the commit breaks Kuma's rules, so git stops it");
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => fail("kuma hook", &error.to_string()),
    }
}
