//! One file for each command; `init`, `use` and `path` share one. Only this part and the help print.

// These take the place of the macros of the standard library, which panic when the reader of the
// output has stopped, as in `kuma list | head -1`. The exit code must still tell the result.
macro_rules! print {
    ($($arg:tt)*) => { $crate::commands::output::to_stdout(format_args!($($arg)*)) };
}
macro_rules! println {
    () => { $crate::commands::output::to_stdout(format_args!("\n")) };
    ($($arg:tt)*) => { $crate::commands::output::to_stdout(format_args!("{}\n", format_args!($($arg)*))) };
}
macro_rules! eprintln {
    ($($arg:tt)*) => { $crate::commands::output::to_stderr(format_args!("{}\n", format_args!($($arg)*))) };
}

mod check;
mod health;
mod hook;
mod init;
mod items;
mod kinds;
mod links;
mod list;
mod new;
mod output;
mod remind;
mod save;
mod stamp;
mod start;
mod sync;
mod version;
mod view;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::check::answers::{Answer, Notes};
use crate::cli::{Cli, Command, Hook};
use crate::commands::new::Handed;
use crate::page::files;
use crate::page::kind::is_date;
use crate::store::location::Env;

/// Runs the command that the command line names.
pub fn run(cli: Cli) -> ExitCode {
    let env = match Env::from_process() {
        Ok(env) => env,
        Err(error) => {
            let message = format!("cannot read the current folder: {error}");
            if let Command::Start { part } = cli.command {
                return start::without_store(part.as_deref(), &message);
            }
            return output::fail("kuma", &message);
        }
    };
    let flag = cli.store.as_deref();
    match cli.command {
        Command::Check { paths } => check::run(flag, &env, &paths),
        Command::Init { path, name } => init::init(flag, &env, path.as_deref(), name.as_deref()),
        Command::Use { path } => init::use_store(&env, &path),
        Command::Path => init::path(flag, &env),
        Command::Sync => sync::run(flag, &env),
        Command::Kinds => kinds::run(flag, &env),
        Command::New {
            kind,
            title,
            description,
            origin,
            fields,
            name,
            file,
            web_page,
        } => new::run(
            flag,
            &env,
            &kind,
            &title,
            &description,
            &origin,
            &fields,
            name.as_deref(),
            file.as_deref()
                .map(Handed::File)
                .or(web_page.as_deref().map(Handed::WebPage)),
        ),
        Command::Links { path } => links::run(flag, &env, &path),
        Command::List { kind, status } => list::run(flag, &env, kind.as_deref(), status.as_deref()),
        Command::Save {
            paths,
            loosen,
            yes,
            no,
            withdraw,
            health_done,
        } => {
            let answers = [
                (Answer::Yes, yes),
                (Answer::No, no),
                (Answer::Withdraw, withdraw),
            ]
            .into_iter()
            .flat_map(|(answer, paths)| paths.into_iter().map(move |path| (answer, path)))
            .collect();
            let notes = Notes {
                answers,
                checked: health_done,
            };
            save::run(flag, &env, &paths, loosen, notes)
        }
        Command::Health => health::run(flag, &env),
        Command::Start { part } => start::run(flag, &env, part.as_deref()),
        Command::Version => version::run(),
        Command::View => view::run(flag, &env),
        Command::Hook { name } => match name {
            Hook::PreCommit => hook::run(&env),
            Hook::OwnNote => remind::run(flag, &env),
        },
    }
}

/// Today's date: `KUMA_TODAY` when set, so that tests can fix it, else the local date.
fn today() -> Result<String, String> {
    match std::env::var("KUMA_TODAY") {
        Ok(value) if is_date(&value) => Ok(value),
        Ok(value) => Err(format!("KUMA_TODAY is {value:?}, not a date as YYYY-MM-DD")),
        Err(_) => Ok(jiff::ZonedDateTime::now().date().to_string()),
    }
}

/// The time in UTC, or noon of the day in `KUMA_TODAY` when it is set.
fn now() -> Result<String, String> {
    if std::env::var_os("KUMA_TODAY").is_some() {
        return Ok(format!("{}T12:00:00Z", today()?));
    }
    Ok(jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string())
}

/// `path`, read from the store root, as a plain path from there.
fn from_store_root(store: &Path, path: &Path) -> Result<PathBuf, String> {
    files::from_root(store, path)
        .filter(|relative| !relative.as_os_str().is_empty())
        .ok_or_else(|| format!("{} names no item of the store", path.display()))
}
