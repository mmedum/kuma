//! `kuma check`: checks files against the rules of the store.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::check;
use crate::commands::output::fail;
use crate::page::finding::Severity;
use crate::store::location::{self, Env};

/// Prints the findings.
pub(crate) fn run(flag: Option<&Path>, env: &Env, paths: &[PathBuf]) -> ExitCode {
    let result = location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| {
            let selected = check::resolve(&store, paths).map_err(|error| error.to_string())?;
            check::run(&store, selected.as_deref()).map_err(|error| error.to_string())
        });
    match result {
        Ok(report) => {
            for finding in &report.findings {
                println!("{finding}");
            }
            let warnings = report
                .findings
                .iter()
                .filter(|finding| finding.severity == Severity::Warning)
                .count();
            eprintln!(
                "kuma check: {} files, {} errors, {warnings} warnings",
                report.files_checked,
                report.findings.len() - warnings
            );
            if report.has_errors() {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(message) => fail("kuma check", &message),
    }
}
