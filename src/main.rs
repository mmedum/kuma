//! The `kuma` command.

use std::process::ExitCode;

fn main() -> ExitCode {
    kuma::commands::run(kuma::cli::parse())
}
