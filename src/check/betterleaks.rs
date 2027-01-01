//! Runs the `betterleaks` command, which finds the keys and tokens of named services (D-19).

use std::fmt;
use std::fs;
use std::io;
use std::process::{Command, Output};

use serde::Deserialize;

use crate::store::private;

/// The version of betterleaks that kuma calls.
pub(crate) const VERSION: &str = "2.0.3";

/// Where the command that installs it stands.
const SETUP: &str = "https://github.com/mmedum/kuma/blob/main/docs/setup.md#install-betterleaks";

/// The hash of the rules built into betterleaks 2.0.3, as its report names them. Another hash
/// means that betterleaks read rules from somewhere else.
const RULES_HASH: &str = "1400576acd9e3d8d7b4f4c71d228fab765b7c10d8c39f0428aa988d4ca117627";

/// The rules left out because they match ordinary prose (D-19).
const LEFT_OUT: &str = "--disable-rule=generic-api-key,generic-password,generic-username";

/// The exit code for "secrets found". Betterleaks exits 1 both on findings and on an error, so
/// kuma asks for another code.
const FOUND: i32 = 3;

/// The folder inside the scan folder that holds the copies.
const FOLDER: &str = "files";

/// One secret that betterleaks found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hit {
    /// The position of the text in the slice given to [`scan`].
    pub text: usize,
    /// The line where the match starts, counted from 1.
    pub line: usize,
    /// The id of the rule, such as `github-pat`.
    pub rule: String,
    /// The matched secret. It is hashed and never shown.
    pub value: String,
}

/// Why betterleaks could not scan.
#[derive(Debug)]
pub enum Error {
    /// The command is not on PATH.
    Missing,
    /// The scan folder could not be written, or the command could not start.
    Io(io::Error),
    /// The command exited with an error.
    Failed(String),
    /// The report is not the JSON that kuma reads.
    Report(String),
    /// The command is another version.
    Version(String),
    /// The command used rules other than its built-in ones.
    Rules(String),
    /// The scan did not finish.
    Incomplete(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Missing => write!(
                f,
                "the `betterleaks` command is not on PATH; install betterleaks {VERSION}, which kuma calls to find keys and tokens, as <{SETUP}> says"
            ),
            Error::Io(error) => write!(f, "cannot run betterleaks: {error}"),
            Error::Failed(message) => write!(f, "betterleaks failed: {message}"),
            Error::Report(message) => write!(f, "cannot read the report of betterleaks: {message}"),
            Error::Version(found) => write!(
                f,
                "betterleaks {found} is installed, but kuma needs betterleaks {VERSION}; install that one, as <{SETUP}> says"
            ),
            Error::Rules(hash) => write!(
                f,
                "betterleaks used rules with the hash {hash}, not its built-in rules of {VERSION}"
            ),
            Error::Incomplete(state) => {
                write!(
                    f,
                    "betterleaks did not finish the scan: its state is {state:?}"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

#[derive(Deserialize)]
struct Report {
    findings: Vec<Found>,
    scan: Scan,
}

#[derive(Deserialize)]
struct Scan {
    state: String,
    config_hash: String,
}

#[derive(Deserialize)]
struct Found {
    rule_id: String,
    #[serde(rename = "match")]
    matched: Matched,
    location: Location,
}

#[derive(Deserialize)]
struct Matched {
    full: String,
    value: String,
}

#[derive(Deserialize)]
struct Location {
    path: String,
    start_line: usize,
}

/// Scans each text with the rules of betterleaks.
///
/// The texts are written to a temporary folder under neutral names, because betterleaks skips
/// some files by their path, such as an `.svg` file.
pub(crate) fn scan(texts: &[&str]) -> Result<Vec<Hit>, Error> {
    let dir = private::folder().map_err(Error::Io)?;
    let folder = dir.path().join(FOLDER);
    fs::create_dir(&folder).map_err(Error::Io)?;
    for (index, text) in texts.iter().enumerate() {
        fs::write(folder.join(format!("{index}.txt")), text).map_err(Error::Io)?;
    }
    let mut command = Command::new("betterleaks");
    // A BETTERLEAKS_* variable can load other rules or turn on live validation, which sends a
    // secret to its service, so betterleaks gets PATH only.
    command.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    let output = command
        .current_dir(dir.path())
        .args([
            "fs",
            FOLDER,
            "--output=-",
            // A marker such as `betterleaks:allow` on a line would turn a rule off (D-20).
            "--no-allow-signatures",
            LEFT_OUT,
            &format!("--exit-code={FOUND}"),
            "--no-banner",
            "--no-color",
            "--log-level=error",
        ])
        .output()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::Missing
            } else {
                Error::Io(error)
            }
        })?;
    let code = output.status.code();
    if !matches!(code, Some(0 | FOUND)) {
        return Err(Error::Failed(describe(&output)));
    }
    // A serde_json error can quote a value of the report, which may be a secret, so only its
    // position is kept, and the version is checked before the form.
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|error| {
        Error::Report(format!(
            "it is not JSON at line {} column {}",
            error.line(),
            error.column()
        ))
    })?;
    let version = report
        .pointer("/scan/betterleaks_version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("of an unknown version");
    if version != VERSION {
        return Err(Error::Version(version.to_owned()));
    }
    let report = Report::deserialize(report).map_err(|_| {
        Error::Report(format!(
            "it does not have the form of a report of betterleaks {VERSION}"
        ))
    })?;
    if report.scan.config_hash != RULES_HASH {
        return Err(Error::Rules(report.scan.config_hash));
    }
    if report.scan.state != "complete" {
        return Err(Error::Incomplete(report.scan.state));
    }
    if (code == Some(FOUND)) == report.findings.is_empty() {
        return Err(Error::Failed(format!(
            "it exited with {} but reported {} findings",
            output.status,
            report.findings.len()
        )));
    }
    report
        .findings
        .into_iter()
        .map(|found| {
            let text = found
                .location
                .path
                .strip_prefix(FOLDER)
                .and_then(|rest| rest.strip_prefix('/'))
                .and_then(|name| name.strip_suffix(".txt"))
                .and_then(|index| index.parse::<usize>().ok())
                .filter(|index| *index < texts.len())
                .ok_or_else(|| {
                    Error::Report(format!(
                        "a finding names an unknown file {:?}",
                        found.location.path
                    ))
                })?;
            let value = if found.matched.value.is_empty() {
                found.matched.full
            } else {
                found.matched.value
            };
            Ok(Hit {
                text,
                line: found.location.start_line,
                rule: found.rule_id,
                value,
            })
        })
        .collect()
}

/// The exit status and the last line that betterleaks wrote to stderr.
fn describe(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    match stderr.lines().rev().find(|line| !line.trim().is_empty()) {
        Some(line) => format!("{}: {}", output.status, line.trim()),
        None => output.status.to_string(),
    }
}
