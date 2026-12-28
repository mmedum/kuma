//! `kuma version`: prints the version, and looks for a newer release.

use std::process::ExitCode;

use crate::commands::output::fail;
use crate::release;

/// Prints both.
pub(crate) fn run() -> ExitCode {
    println!("kuma {}", release::VERSION);
    match release::newer() {
        Ok(Some(release)) => println!(
            "Kuma {release} is out. To update, run {}.",
            release.update()
        ),
        Ok(None) => println!("No newer release exists."),
        Err(error) => {
            return fail(
                "kuma version",
                &format!("cannot look for a newer release: {error}"),
            );
        }
    }
    ExitCode::SUCCESS
}
