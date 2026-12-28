//! `kuma health`: prints what the health check found.

use std::path::Path;
use std::process::ExitCode;

use crate::check::health;
use crate::commands::output::fail;
use crate::commands::today;
use crate::store::location::{self, Env};

/// Prints what to look at.
pub(crate) fn run(flag: Option<&Path>, env: &Env) -> ExitCode {
    let health = today()
        .and_then(|today| Ok((today, location::open(flag, env).map_err(|e| e.to_string())?)))
        .and_then(|(today, store)| health::health(&store, &today).map_err(|e| e.to_string()));
    let health = match health {
        Ok(health) => health,
        Err(message) => return fail("kuma health", &message),
    };
    for line in &health.found {
        println!("{line}");
    }
    for path in &health.changed {
        let path = path.display().to_string().replace(char::is_control, " ");
        match &health.last {
            Some(last) => println!("{path}: changed since the check of {last}"),
            None => println!("{path}: not checked yet"),
        }
    }
    eprintln!(
        "kuma health: {} to look at, {} to read; sources that no other item uses: {}",
        health.found.len(),
        health.changed.len(),
        health.unused_sources
    );
    eprintln!(
        "kuma health: record the finished check with `kuma save --health-done {}`",
        health.commit
    );
    ExitCode::SUCCESS
}
