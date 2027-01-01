//! `kuma init`, `kuma use` and `kuma path`: make, choose and name the store.

use std::path::Path;
use std::process::ExitCode;

use crate::commands::output::fail;
use crate::store::create;
use crate::store::location::{self, Env};

/// Creates a store.
pub(crate) fn init(
    flag: Option<&Path>,
    env: &Env,
    path: Option<&Path>,
    name: Option<&str>,
) -> ExitCode {
    let result = create::init(path, name, flag, env);
    // A run that finishes a stopped one keeps the name of the first, so the store tells the name.
    let named = result.as_ref().ok().map(|made| create::owner(&made.store));
    let code = report("kuma init", env, result, "Created the Kuma store at");
    if let Some(named) = named {
        let named = named.as_deref().unwrap_or("the owner");
        println!("Claude calls you \"{named}\" on its pages. To change that later, tell Claude.");
    }
    code
}

/// Uses a store that exists.
pub(crate) fn use_store(env: &Env, path: &Path) -> ExitCode {
    report(
        "kuma use",
        env,
        location::use_store(path, env),
        "Kuma now uses the store at",
    )
}

/// Prints the folder of the store.
pub(crate) fn path(flag: Option<&Path>, env: &Env) -> ExitCode {
    match location::open(flag, env) {
        Ok(store) => {
            println!("{}", store.display());
            ExitCode::SUCCESS
        }
        Err(error) => fail("kuma path", &error.to_string()),
    }
}

fn report(
    command: &str,
    env: &Env,
    result: Result<location::Outcome, location::Error>,
    done: &str,
) -> ExitCode {
    match result {
        Ok(outcome) => {
            println!("{done} {}", outcome.store.display());
            if let Some(settings) = outcome.settings {
                println!("The settings in {} name it.", settings.display());
            }
            // KUMA_STORE wins over the settings file, so a different value hides this store.
            if let Some(variable) = &env.kuma_store
                && env.absolute(variable) != outcome.store
            {
                eprintln!(
                    "{command}: KUMA_STORE names {}, so kuma uses that store while it is set",
                    variable.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => fail(command, &error.to_string()),
    }
}
