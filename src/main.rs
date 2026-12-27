//! The `kuma` command.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::{self, Write as _};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, ExitCode};

use clap::error::{ContextKind, ContextValue};
use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use kuma::answers::{Answer, Notes};
use kuma::check;
use kuma::finding::Severity;
use kuma::health;
use kuma::items::{self, Handed, NewError, NewItem};
use kuma::join::Side;
use kuma::kind::is_date;
use kuma::links;
use kuma::location::{self, Env, STORE_FILE, normalize};
use kuma::pull::{self, Pull, Sync};
use kuma::record;
use kuma::refresh;
use kuma::release;
use kuma::save::{self, Checked, Outcome};
use kuma::settle::Question;
use kuma::start::{self, Start};
use kuma::store;

// These take the place of the macros of the standard library, which panic when the reader of the
// output has stopped, as in `kuma list | head -1`. The exit code must still tell the result.
macro_rules! print {
    ($($arg:tt)*) => { to_stdout(format_args!($($arg)*)) };
}
macro_rules! println {
    () => { to_stdout(format_args!("\n")) };
    ($($arg:tt)*) => { to_stdout(format_args!("{}\n", format_args!($($arg)*))) };
}
macro_rules! eprintln {
    ($($arg:tt)*) => { to_stderr(format_args!("{}\n", format_args!($($arg)*))) };
}

fn to_stdout(text: fmt::Arguments<'_>) {
    check_write(io::stdout().write_fmt(text), "stdout");
}

fn to_stderr(text: fmt::Arguments<'_>) {
    check_write(io::stderr().write_fmt(text), "stderr");
}

/// Panics on any error but a closed pipe, as the standard macros do.
fn check_write(result: io::Result<()>, stream: &str) {
    if let Err(error) = result {
        assert!(
            error.kind() == io::ErrorKind::BrokenPipe,
            "failed printing to {stream}: {error}"
        );
    }
}

/// Stores information as markdown files in git, and finds it again.
#[derive(Parser)]
#[command(version = release::VERSION, about, after_help = "\
Examples:
  kuma init
  kuma new person --title \"Jane Doe\" --summary \"The carpenter.\" --origin owner
  kuma save people/jane-doe.md
  kuma list

'kuma new' prints the path of a file, which starts at the folder that 'kuma path' prints.
Write in that file, then save it.
'kuma <command> --help' says more about a command.

A command exits 0 when it did its work and 2 when it cannot run.
The help of a command names any other exit code.")]
struct Cli {
    /// The store folder. By default, `KUMA_STORE`, then the `store` key of the settings file, then `$XDG_DATA_HOME/kuma`, else `~/.local/share/kuma`.
    #[arg(long, global = true)]
    store: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check files against the rules of the store.
    ///
    /// Exit 0 when no error is found, 1 when one is, 2 when the check cannot run.
    ///
    /// Paths in fields and as the source of a dated line are checked in the whole store, because a deletion breaks paths in files that did not change. Without PATHS, so are the links on every page.
    #[command(after_help = "Examples:\n  kuma check\n  kuma check people/jane-doe.md")]
    Check {
        /// The files to check, items or raw files, as paths from the store root, such as `people/jane-doe.md`. By default, every file in the store.
        paths: Vec<PathBuf>,
    },
    /// Create a store in a new or empty folder.
    ///
    /// The store is a git repository with the default kinds and a pre-commit hook, which runs the checks. A folder that holds files is refused. Without PATH, it is made in the folder that `--store`, `KUMA_STORE` or the settings file names, else in the default folder.
    ///
    /// When neither the settings file nor the default leads to the folder given as PATH, its path is written into the settings file. A folder chosen with `--store` or `KUMA_STORE` is not written there.
    ///
    /// For a backup, or to use the store on another machine too, add an empty private repository as the remote with `git remote add origin <address>` in the store, and push once with `git push --set-upstream origin HEAD`. From then on, each save pushes.
    #[command(after_help = "Examples:\n  kuma init\n  kuma init ~/brain")]
    Init {
        /// The folder of the new store.
        path: Option<PathBuf>,
    },
    /// Use a store that exists, such as a clone of your repository.
    ///
    /// It writes the folder into the settings file, and installs the pre-commit hook of the store. It refuses a folder that is not a store, one without a git repository of its own, one that `git worktree add` made, and a shallow clone.
    #[command(after_help = "Example:\n  kuma use ~/brain")]
    Use {
        /// The folder of the store.
        path: PathBuf,
    },
    /// Print the folder of the store.
    #[command(after_help = "Example:\n  kuma path")]
    Path,
    /// Open the store in your editor, after a pull and a push.
    ///
    /// The editor is $VISUAL, else $EDITOR. When the pull or the push fails, it says why, opens the store as it is and still exits 0. It exits 2 when the editor fails.
    #[command(after_help = "Example:\n  kuma edit")]
    Edit,
    /// Join the saves of other machines, and settle what both sides changed.
    ///
    /// It pulls, joins and pushes. It prints each question with a key and both versions. When every
    /// question has an answer, the result is checked and pushed. Exit 0 when that is done or nothing
    /// was to do, 1 when a question is open or the joined files break a rule, 2 when it cannot run,
    /// and 3 when the pull or the push failed.
    #[command(
        after_help = "Examples:\n  kuma sync\n  kuma sync --this 1a2b3c4d5e\n  kuma sync --correct"
    )]
    Sync {
        /// Keep the version of this machine for the question with this key. May repeat.
        #[arg(long = "this", value_name = "KEY")]
        this: Vec<String>,
        /// Keep the version of the other machine for the question with this key. May repeat.
        #[arg(long = "other", value_name = "KEY")]
        other: Vec<String>,
        /// Bring joined files that break a rule into the store, without a push, to correct them there.
        ///
        /// Claude corrects them, and the save of the corrected files pushes. Without such files, the sync runs as it does without this option.
        #[arg(long)]
        correct: bool,
    },
    /// Print every kind of item, with its fields and sections.
    ///
    /// It also says how each kind relates to the default of the program. Exit 0, or 1 when a kind file breaks a rule; the readable kinds print either way.
    #[command(after_help = "Example:\n  kuma kinds")]
    Kinds,
    /// Create an item from the template of its kind.
    ///
    /// It prints the path of the item and the texts of the kind. Write in that file, then save it. With `--file` or `--web-page`, the second line is the path of the copy. Save both files.
    ///
    /// The item starts `current` when the owner supplied it or when it is a topic page of Claude, else `proposed`. A kind without a status, such as `source`, gets none. The item is checked
    /// at once and not kept when it breaks a rule (exit 1). When a page of the same kind has the
    /// same title or alias, the item is made all the same, and stderr names that page.
    #[command(after_help = "\
Examples:
  kuma new person --title \"Jane Doe\" --summary \"The carpenter.\" --origin owner
  kuma new decision --title \"Use larch\" --summary \"Larch for the shed.\" --origin owner --field decided=2026-12-20
  kuma new source --title \"Shed plan\" --summary \"The drawing.\" --origin external --file ~/plan.pdf
  kuma new source --title \"Larch\" --summary \"How long it lasts.\" --origin external --field location=https://example.com/larch --web-page page.html")]
    New {
        /// The kind, such as `person`. `kuma kinds` prints them.
        kind: String,
        /// The title.
        #[arg(long)]
        title: String,
        /// One line that names what is inside.
        #[arg(long)]
        summary: String,
        /// Who supplied it: owner, claude or external.
        #[arg(long)]
        origin: String,
        /// A field that the kind adds, as key=value, such as `decided=2026-12-20`. May repeat.
        #[arg(long = "field", value_name = "KEY=VALUE")]
        fields: Vec<String>,
        /// The short name of the file, without the date that kuma puts first for a dated kind. By default, made from the title.
        #[arg(long)]
        name: Option<String>,
        /// A file that a source keeps unchanged. kuma copies it beside the item and fills `file` and `sha256`. A markdown file is kept as `.txt`.
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// An HTML file that Claude downloaded, of which a source keeps the text that a person sees. Needs `--field location=<address>`, and does not go together with `--file`.
        #[arg(long, value_name = "PATH", conflicts_with = "file")]
        web_page: Option<PathBuf>,
    },
    /// Check, commit and push the named files.
    ///
    /// It formats and checks the files, commits them, pulls, joins the saves of other machines and pushes.
    /// Without a remote, the commit stays on this machine and is no backup; `kuma init --help` says how to add one.
    ///
    /// Exit 0 when saved or when nothing changed, 1 when a check refuses the change or a stopped pull
    /// put a named file back, 2 when the save cannot run, and 3 when the pull or the push failed or
    /// the changes of two machines do not fit together. After exit 3 the commit is kept, and the next
    /// save tries again.
    #[command(after_help = "\
Examples:
  kuma save people/jane-doe.md
  kuma save projects/shed.md people/jane-doe.md --used facts/workshop-hours.md
  kuma save facts/shoe-size.md --yes facts/shoe-size.md")]
    Save {
        /// The files to save, as paths from the store root, such as `people/jane-doe.md`. Each ITEM
        /// below is such a path too. A
        /// deleted file is named too. Only these files go into the commit. None are needed when
        /// the save carries only `--used`, `--missed` or `--health-done`.
        paths: Vec<PathBuf>,
        /// Let the change loosen the rules for secrets in `.kuma.toml`; only with the owner's yes.
        #[arg(long)]
        loosen: bool,
        /// An item in which the owner said yes to a proposal, to a new fact that the owner did not
        /// state, to other words of a fact or its removal, or to a rejected or replaced item that is
        /// current again. Name its file in the save too. May repeat.
        #[arg(long = "yes", value_name = "ITEM")]
        yes: Vec<PathBuf>,
        /// An item in which the owner said no to a proposal, a deleted one included. Name its file in the save too. May repeat.
        #[arg(long = "no", value_name = "ITEM")]
        no: Vec<PathBuf>,
        /// An item from which Claude takes back its own proposal, by deleting it or with the status
        /// `replaced`. Name its file in the save too. May repeat.
        #[arg(long = "withdraw", value_name = "ITEM")]
        withdraw: Vec<PathBuf>,
        /// An item that an answer relied on. May repeat.
        #[arg(long = "used", value_name = "ITEM")]
        used: Vec<PathBuf>,
        /// An item that Claude created after the owner pointed out a miss. May repeat.
        #[arg(long = "missed", value_name = "ITEM")]
        missed: Vec<PathBuf>,
        /// Record that Claude finished a health check, and name the commit that `kuma health` printed.
        /// What came after that commit stays on the list of the next check.
        #[arg(long, value_name = "COMMIT")]
        health_done: Option<String>,
    },
    /// Print what was saved and answered, newest first.
    ///
    /// It reads the git history of the store. An answer of the owner shows only when the change of its commit agrees.
    #[command(after_help = "Examples:\n  kuma log\n  kuma log --days 7")]
    Log {
        /// Only the last N days, today included.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        days: Option<u32>,
    },
    /// Run the checks of a save on a plain `git commit`; the store's pre-commit hook calls it.
    #[command(hide = true)]
    Hook {
        /// The hook that git runs.
        #[arg(value_parser = ["pre-commit"])]
        name: String,
    },
    /// Print what a file points to, and what points to it.
    ///
    /// Each line is one relation. The columns, separated by tabs, are: `in` when the other file points to this one or `out`
    /// when this one points to it; where the relation is written, which is a field such as
    /// `project`, a section such as `## People`, `link` for a link outside every section, or
    /// `source` for a dated line; then the path, kind, status and title of the other file. The
    /// status is `missing` when the store does not hold that file.
    #[command(after_help = "Example:\n  kuma links people/jane-doe.md")]
    Links {
        /// The file, as a path from the store root, such as `projects/kitchen-renovation.md`.
        path: PathBuf,
    },
    /// Print what to look at in the whole store.
    ///
    /// It prints what a program can find for Claude to look at, and each item that changed since the last health check.
    /// It reads the last commit and changes nothing. It exits 0 also when it finds something,
    /// because each line is a hint, and 2 when it cannot run.
    #[command(after_help = "Example:\n  kuma health")]
    Health,
    /// Print what a session reads first: the core page, what needs attention, and the pages.
    ///
    /// The core page is `hot.md`, which holds what every session needs.
    ///
    /// It first brings the store to the newest save of the other machines, unless that needs a
    /// join, which the next save makes. A hook of Claude Code runs it, so it exits 0 also when the
    /// store cannot be read, because Claude sees the text of a hook only then.
    #[command(after_help = "Examples:\n  kuma start\n  kuma start core")]
    Start {
        /// Only `core`, the core page and what needs attention, or only `index`, the kinds and
        /// the pages. Each part is at most 10,000 characters, the limit of one hook.
        #[arg(value_parser = ["core", "index"])]
        part: Option<String>,
    },
    /// Print the version, and look for a newer release.
    ///
    /// Exit 2 when the look fails. `kuma --version` prints the version only.
    #[command(after_help = "Example:\n  kuma version")]
    Version,
    /// Print every item, one per line.
    ///
    /// The columns, separated by tabs, are the path, kind, status, title and summary.
    #[command(
        after_help = "Examples:\n  kuma list\n  kuma list --kind person\n  kuma list --status proposed"
    )]
    List {
        /// Only items of this kind.
        #[arg(long)]
        kind: Option<String>,
        /// Only items with this status.
        #[arg(long)]
        status: Option<String>,
    },
}

/// The groups of the commands in `kuma --help`, because clap prints one long list.
const GROUPS: [(&str, &[&str]); 4] = [
    (
        "Set up and look (for you)",
        &["init", "use", "path", "edit", "version"],
    ),
    ("Find (for Claude)", &["start", "list", "links", "log"]),
    ("Write (for Claude)", &["kinds", "new", "check", "save"]),
    ("Keep in order (for Claude)", &["health", "sync"]),
];

/// Who types the commands, for the help and for its page.
const WHO: &str = "You talk to Claude, and Claude runs most of the commands.";

/// The command line, with the commands of the help in their groups.
fn command_line() -> clap::Command {
    let command = Cli::command();
    let mut groups = String::new();
    for (title, names) in GROUPS {
        let _ = writeln!(groups, "{title}:");
        let found = names
            .iter()
            .filter_map(|name| command.find_subcommand(name));
        for found in found {
            let about = found.get_about().map(ToString::to_string);
            let _ = writeln!(
                groups,
                "  {:<8} {}",
                found.get_name(),
                about.unwrap_or_default()
            );
        }
        groups.push('\n');
    }
    command.help_template(format!(
        "{{about}}\n{WHO}\n\n{{usage-heading}} {{usage}}\n\n{groups}Options:\n{{options}}{{after-help}}"
    ))
}

fn main() -> ExitCode {
    let cli = command_line()
        .try_get_matches()
        .and_then(|matches| Cli::from_arg_matches(&matches))
        .unwrap_or_else(|error| with_own_tip(error).exit());
    let env = match Env::from_process() {
        Ok(env) => env,
        Err(error) => {
            let message = format!("cannot read the current folder: {error}");
            if let Command::Start { part } = cli.command {
                return start_without_store(part.as_deref(), &message);
            }
            return fail("kuma", &message);
        }
    };
    let flag = cli.store.as_deref();
    match cli.command {
        Command::Check { paths } => run_check(flag, &env, &paths),
        Command::Init { path } => report(
            "kuma init",
            &env,
            location::init(path.as_deref(), flag, &env),
            "Created the Kuma store at",
        ),
        Command::Use { path } => report(
            "kuma use",
            &env,
            location::use_store(&path, &env),
            "Kuma now uses the store at",
        ),
        Command::Path => match location::open(flag, &env) {
            Ok(store) => {
                println!("{}", store.display());
                ExitCode::SUCCESS
            }
            Err(error) => fail("kuma path", &error.to_string()),
        },
        Command::Edit => run_edit(flag, &env),
        Command::Sync {
            this,
            other,
            correct,
        } => run_sync(flag, &env, this, other, correct),
        Command::Kinds => run_kinds(flag, &env),
        Command::New {
            kind,
            title,
            summary,
            origin,
            fields,
            name,
            file,
            web_page,
        } => run_new(
            flag,
            &env,
            &kind,
            &title,
            &summary,
            &origin,
            &fields,
            name.as_deref(),
            file.as_deref()
                .map(Handed::File)
                .or(web_page.as_deref().map(Handed::WebPage)),
        ),
        Command::Links { path } => run_links(flag, &env, &path),
        Command::List { kind, status } => run_list(flag, &env, kind.as_deref(), status.as_deref()),
        Command::Save {
            paths,
            loosen,
            yes,
            no,
            withdraw,
            used,
            missed,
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
                used,
                missed,
                checked: health_done,
            };
            run_save(flag, &env, &paths, loosen, notes)
        }
        Command::Health => run_health(flag, &env),
        Command::Start { part } => run_start(flag, &env, part.as_deref()),
        Command::Version => run_version(),
        Command::Log { days } => run_log(flag, &env, days),
        Command::Hook { name: _ } => run_hook(&env),
    }
}

/// What to run instead of a command that other programs have and kuma does not.
fn tip(command: &str) -> Option<&'static str> {
    Some(match command {
        "search" | "find" | "grep" => {
            "search the text of the files in the folder that 'kuma path' prints, or read 'kuma list'"
        }
        "add" | "create" => "'kuma new' creates an item, and 'kuma save' saves it",
        "show" | "cat" | "open" | "view" | "get" => {
            "read the file in the folder that 'kuma path' prints; 'kuma links' prints what points to it"
        }
        "delete" | "remove" | "rm" => {
            "delete the file and the links to it, then name all of these files to 'kuma save'"
        }
        "commit" => "'kuma save' checks and commits files",
        "push" | "pull" | "fetch" | "merge" => "'kuma sync' pulls, joins and pushes",
        "status" => {
            "'kuma start core' prints what needs attention, and 'kuma check' checks the files"
        }
        _ => return None,
    })
}

/// The error with our tip for a known word, because clap suggests the command that is spelled most
/// alike, such as `start` for `search`.
fn with_own_tip(mut error: clap::Error) -> clap::Error {
    if let Some(ContextValue::String(command)) = error.get(ContextKind::InvalidSubcommand)
        && let Some(tip) = tip(command)
    {
        error.remove(ContextKind::SuggestedSubcommand);
        error.insert(
            ContextKind::Suggested,
            ContextValue::StyledStrs(vec![tip.into()]),
        );
    }
    error
}

fn fail(command: &str, message: &str) -> ExitCode {
    eprintln!("{command}: {message}");
    ExitCode::from(2)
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

/// The command that opens the current folder in the editor. The editor value may hold arguments,
/// such as `code --wait`, so a shell splits it, as git does.
#[cfg(not(windows))]
fn editor_command(editor: OsString) -> Process {
    let mut script = editor;
    script.push(r#" "$@""#);
    let mut command = Process::new("sh");
    command.arg("-c").arg(script).arg("kuma").arg(".");
    command
}

/// The command that opens the current folder in the editor, through the shell that every Windows
/// has: `sh` is on `PATH` in Git Bash only.
#[cfg(windows)]
fn editor_command(editor: OsString) -> Process {
    use std::os::windows::process::CommandExt as _;
    let mut line = OsString::from("\"");
    line.push(editor);
    line.push(" .\"");
    let mut command = Process::new("cmd");
    // With `/s`, cmd removes the outer quotes only, so quotes in the editor value stay.
    command.args(["/d", "/s", "/c"]).raw_arg(line);
    command
}

fn run_edit(flag: Option<&Path>, env: &Env) -> ExitCode {
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma edit", &error.to_string()),
    };
    let Some(editor) = ["VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
    else {
        return fail("kuma edit", "set VISUAL or EDITOR to the editor to open");
    };
    let problem = match pull::pull(&store) {
        Ok(pull) => {
            print_pull(&pull.found, &pull.renamed, &pull.sync);
            match pull.sync {
                Sync::Failed(message) | Sync::Behind(message) => Some(message),
                Sync::Unsettled(message) => Some(format!("{message}; {UNSETTLED}")),
                Sync::Held => {
                    eprintln!("kuma edit: {HELD}");
                    None
                }
                Sync::Pulled(remark) if !remark.is_empty() => {
                    eprintln!("kuma edit: {remark}");
                    None
                }
                Sync::Pulled(_) | Sync::Pushed | Sync::UpToDate | Sync::NoRemote => None,
            }
        }
        Err(error) => Some(error.to_string()),
    };
    if let Some(problem) = problem {
        eprintln!("kuma edit: {problem}; the store opens without the newest changes");
    }
    name_undone("kuma edit", &store);
    match editor_command(editor).current_dir(&store).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        // Exit 1 means a check found an error, so any failure of the editor is 2.
        Ok(status) => fail("kuma edit", &format!("the editor failed: {status}")),
        Err(error) => fail("kuma edit", &format!("cannot start the editor: {error}")),
    }
}

fn run_sync(
    flag: Option<&Path>,
    env: &Env,
    this: Vec<String>,
    other: Vec<String>,
    correct: bool,
) -> ExitCode {
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma sync", &error.to_string()),
    };
    if let Some(key) = this.iter().find(|key| other.contains(key)) {
        return fail("kuma sync", &format!("{key} has two answers; give one"));
    }
    let answers: Vec<(Side, String)> = this
        .into_iter()
        .map(|key| (Side::This, key))
        .chain(other.into_iter().map(|key| (Side::Other, key)))
        .collect();
    let code = match pull::settle(&store, &answers, correct) {
        Ok(Pull {
            sync,
            found,
            questions,
            renamed,
            can_hold,
        }) => {
            print_pull(&found, &renamed, &sync);
            if let Sync::Unsettled(message) = &sync {
                print_questions(&questions);
                let next = if can_hold {
                    // The join forgot the answers, because it broke a rule.
                    let answers = questions.iter().filter_map(|question| {
                        Some(format!(" {} {}", question.answer?.option(), question.key))
                    });
                    format!(
                        "; run kuma sync{} --correct to correct the joined files in the store",
                        answers.collect::<String>()
                    )
                } else {
                    String::new()
                };
                eprintln!(
                    "kuma sync: {message}; nothing was pushed, the commits stay local and the store folder did not change{next}"
                );
                ExitCode::from(1)
            } else if sync == Sync::Held {
                eprintln!("kuma sync: {HELD}");
                ExitCode::from(1)
            } else {
                eprintln!("kuma sync: done{}", sync_note(&sync));
                sync_code(&sync)
            }
        }
        Err(error) => fail("kuma sync", &error.to_string()),
    };
    name_undone("kuma sync", &store);
    code
}

/// Prints each question of a merge that waits for an answer.
fn print_questions(questions: &[Question]) {
    for question in questions.iter().filter(|q| q.answer.is_none()) {
        println!(
            "{}: both machines changed {}; keep one version with kuma sync --this {key} or kuma sync --other {key}",
            question.path.display(),
            question.part,
            key = question.key
        );
        for note in &question.notes {
            println!("  {note}");
        }
        for (whose, text) in [("this", &question.this), ("the other", &question.other)] {
            println!("  The version of {whose} machine:");
            if text.is_empty() {
                println!("    (nothing)");
            }
            // The indent keeps a line of the text from looking like a line of kuma.
            for line in text.lines() {
                println!("    {line}");
            }
        }
    }
}

fn run_check(flag: Option<&Path>, env: &Env, paths: &[PathBuf]) -> ExitCode {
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

fn run_kinds(flag: Option<&Path>, env: &Env) -> ExitCode {
    let (store, kinds) = match location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| match check::load_kinds(&store) {
            Ok(kinds) => Ok((store, kinds)),
            Err(error) => Err(error.to_string()),
        }) {
        Ok(opened) => opened,
        Err(message) => return fail("kuma kinds", &message),
    };
    for kind in &kinds.kinds {
        println!("{}", items::describe(kind));
    }
    for finding in check::kind_findings(&store, &kinds) {
        eprintln!("{finding}");
    }
    if kinds.findings.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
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

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one option of the command"
)]
fn run_new(
    flag: Option<&Path>,
    env: &Env,
    kind: &str,
    title: &str,
    summary: &str,
    origin: &str,
    fields: &[String],
    name: Option<&str>,
    file: Option<Handed<'_>>,
) -> ExitCode {
    let mut pairs = Vec::new();
    for field in fields {
        let Some((key, value)) = field.split_once('=') else {
            return fail(
                "kuma new",
                &format!("give a field as key=value, not {field:?}"),
            );
        };
        pairs.push((key.to_owned(), value.to_owned()));
    }
    let today = match today() {
        Ok(today) => today,
        Err(message) => return fail("kuma new", &message),
    };
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma new", &error.to_string()),
    };
    let request = NewItem {
        kind,
        title,
        summary,
        origin,
        fields: &pairs,
        name,
        file,
        today: &today,
    };
    match items::new_item(&store, &request) {
        Ok(created) => {
            let path = created.item;
            println!("{}", path.display());
            if let Some(raw) = created.raw {
                println!("{}", raw.display());
                if created.unread {
                    eprintln!(
                        "kuma new: the check cannot read all that {} holds, so it can miss a secret or a hidden text in it",
                        raw.display()
                    );
                }
            }
            if created.hidden > 0 {
                eprintln!(
                    "kuma new: the page hides {} characters from a person, and the copy leaves them out; when text is missing, ask the owner for a PDF",
                    created.hidden
                );
            }
            for warning in created.warnings {
                eprintln!("kuma new: {warning}");
            }
            if let Ok(kinds) = check::load_kinds(&store)
                && let Some(found) = kinds.by_name(kind)
            {
                println!();
                print!("{}", items::describe(found));
            }
            match items::namesakes(&store, &path) {
                Ok(others) => {
                    for other in others {
                        eprintln!(
                            "kuma new: {} has the same title or alias; if it is about the same, write there and delete {}",
                            other.display(),
                            path.display()
                        );
                    }
                }
                Err(error) => {
                    eprintln!("kuma new: cannot look for pages of the same name: {error}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(NewError::Refused(findings)) => {
            for finding in &findings {
                println!("{finding}");
            }
            eprintln!(
                "kuma new: the new item breaks {} rules, so it was not kept",
                findings.len()
            );
            ExitCode::from(1)
        }
        Err(error) => fail("kuma new", &error.to_string()),
    }
}

fn run_save(
    flag: Option<&Path>,
    env: &Env,
    paths: &[PathBuf],
    loosen: bool,
    notes: Notes,
) -> ExitCode {
    if paths.is_empty()
        && notes.used.is_empty()
        && notes.missed.is_empty()
        && notes.checked.is_none()
    {
        return fail(
            "kuma save",
            "name the files to save, also a file that --yes, --no or --withdraw names; only a save with --used, --missed or --health-done may name none",
        );
    }
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma save", &error.to_string()),
    };
    let notes = match notes_from_store_root(&store, notes) {
        Ok(notes) => notes,
        Err(message) => return fail("kuma save", &message),
    };
    let code = match save::save(&store, paths, loosen, &notes) {
        Ok(Outcome::Refused(checked)) => {
            print_checked(&checked);
            eprintln!("kuma save: refused, so nothing was committed");
            ExitCode::from(1)
        }
        Ok(Outcome::PutBack { aside, missing }) => {
            for file in &missing {
                let next = if store.join(file).exists() {
                    "it is back at the last commit; if it should go, delete it again and save"
                } else {
                    "the next pull brings it; if it should go, delete it after that and save"
                };
                eprintln!(
                    "kuma save: {} was missing after a pull that stopped halfway, and kuma cannot tell who deleted it, so nothing was committed; {next}",
                    file.display()
                );
            }
            for file in aside {
                eprintln!(
                    "kuma save: {} is back at the last commit, because a pull stopped halfway, and its other text was set aside; nothing was committed",
                    file.display()
                );
            }
            ExitCode::from(1)
        }
        Ok(Outcome::Nothing(Pull {
            sync,
            found,
            renamed,
            ..
        })) => {
            print_pull(&found, &renamed, &sync);
            eprintln!("kuma save: nothing to do{}", sync_note(&sync));
            sync_code(&sync)
        }
        Ok(Outcome::Saved {
            commit,
            files,
            checked,
            pull:
                Pull {
                    sync,
                    found,
                    renamed,
                    ..
                },
        }) => {
            print_checked(&checked);
            print_pull(&found, &renamed, &sync);
            let what = match files.len() {
                0 => "the record".to_owned(),
                1 => "1 file".to_owned(),
                count => format!("{count} files"),
            };
            eprintln!("kuma save: saved {what} in {commit}{}", sync_note(&sync));
            sync_code(&sync)
        }
        Err(error) => fail("kuma save", &error.to_string()),
    };
    name_undone("kuma save", &store);
    code
}

/// Names once the files that were missing when a stopped pull was undone, and each file that the
/// undo set aside, until somebody removes it.
fn name_undone(command: &str, store: &Path) {
    match pull::take_missing(store) {
        Ok(files) if files.is_empty() => {}
        Ok(files) => {
            let files: Vec<String> = files
                .iter()
                .map(|file| file.display().to_string())
                .collect();
            eprintln!(
                "{command}: a pull that stopped halfway was undone, and these files were missing: {}; if you deleted one, look whether it is back, and delete it again",
                files.join(", ")
            );
        }
        Err(error) => eprintln!("{command}: cannot list the files that were missing: {error}"),
    }
    match pull::aside(store) {
        Ok(files) => {
            for file in files {
                eprintln!(
                    "{command}: a pull that stopped halfway left {}; take over what the store lacks, then delete this file",
                    file.display()
                );
            }
        }
        Err(error) => eprintln!("{command}: cannot list the files that were set aside: {error}"),
    }
}

/// `path`, read from the store root, as a plain path from there.
fn from_store_root(store: &Path, path: &Path) -> Result<PathBuf, String> {
    let root = normalize(store);
    let full = normalize(&root.join(path));
    match full.strip_prefix(&root) {
        Ok(relative) if !relative.as_os_str().is_empty() => Ok(store::portable(relative)),
        _ => Err(format!("{} names no item of the store", path.display())),
    }
}

/// The items of the notes as paths from the store root, as the paths of a save are read.
fn notes_from_store_root(store: &Path, notes: Notes) -> Result<Notes, String> {
    let relative = |path: PathBuf| from_store_root(store, &path);
    Ok(Notes {
        answers: notes
            .answers
            .into_iter()
            .map(|(answer, path)| relative(path).map(|path| (answer, path)))
            .collect::<Result<_, _>>()?,
        used: notes
            .used
            .into_iter()
            .map(relative)
            .collect::<Result<_, _>>()?,
        missed: notes
            .missed
            .into_iter()
            .map(relative)
            .collect::<Result<_, _>>()?,
        checked: notes
            .checked
            .map(|commit| health::checked_commit(store, &commit))
            .transpose()
            .map_err(|error| error.to_string())?,
    })
}

fn run_log(flag: Option<&Path>, env: &Env, days: Option<u32>) -> ExitCode {
    let since = match days.map(since).transpose() {
        Ok(since) => since,
        Err(message) => return fail("kuma log", &message),
    };
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma log", &error.to_string()),
    };
    match record::events(&store, since.as_deref()) {
        Ok(events) => {
            for event in events {
                println!("{event}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => fail("kuma log", &error.to_string()),
    }
}

/// The first day of the last `days` days, today included.
fn since(days: u32) -> Result<String, String> {
    let today: jiff::civil::Date = today()?
        .parse()
        .map_err(|error| format!("cannot read today's date: {error}"))?;
    jiff::Span::new()
        .try_days(i64::from(days) - 1)
        .and_then(|span| today.checked_sub(span))
        .map(|date| date.to_string())
        .map_err(|error| format!("cannot count back {days} days: {error}"))
}

fn run_hook(env: &Env) -> ExitCode {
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

fn print_checked(checked: &Checked) {
    for finding in &checked.findings {
        println!("{finding}");
    }
    for line in &checked.markdown {
        println!("{line}");
    }
    for line in &checked.answers {
        println!("{line}");
    }
    for line in &checked.compared {
        println!("{line}");
    }
    for path in &checked.joined {
        println!(
            "{}: the changes of both machines were joined line by line; read the page, and ask the owner when two lines contradict each other",
            path.display()
        );
    }
    for change in &checked.loosened {
        println!(
            "{STORE_FILE}: the change loosens the never rules: {change}; it needs the owner's yes and kuma save --loosen"
        );
    }
}

fn print_pull(found: &Checked, renamed: &BTreeMap<PathBuf, PathBuf>, sync: &Sync) {
    print_checked(found);
    // Until then, the store folder holds the file under its old name.
    let next = if matches!(sync, Sync::Pushed | Sync::Held) {
        "read both, and when they are about the same, write everything on one page"
    } else {
        "it has that name once the changes of both machines are joined"
    };
    for (old, new) in renamed {
        println!(
            "{}: another machine saved another file under this name, so the one of this machine gets the name {}; {next}",
            old.display(),
            new.display()
        );
    }
}

/// What becomes of changes that need a decision.
const UNSETTLED: &str = "nothing was pushed, the commits stay local and the store folder did not change; run kuma sync to see and settle it";

/// What becomes of joined files that break a rule, once they are in the store.
const HELD: &str = "the store holds the joined files of two machines, which need the changes that the lines above name, so nothing was pushed; correct and save them";

fn sync_note(sync: &Sync) -> String {
    match sync {
        Sync::Pushed => ", and pushed".to_owned(),
        Sync::Pulled(remark) if remark.is_empty() => ", and pulled".to_owned(),
        Sync::Pulled(remark) => format!(", and pulled; {remark}"),
        Sync::UpToDate => String::new(),
        Sync::NoRemote => "; the store has no remote, so nothing was pushed".to_owned(),
        Sync::Failed(message) => format!(
            "; not pushed, because {message}; the commit stays local, and the next save tries again"
        ),
        Sync::Behind(message) => format!(
            "; every commit is pushed, but this machine lacks the newest changes, because {message}; the next save tries again"
        ),
        Sync::Unsettled(message) => format!("; {message}; {UNSETTLED}"),
        Sync::Held => format!("; {HELD}"),
    }
}

fn sync_code(sync: &Sync) -> ExitCode {
    match sync {
        Sync::Failed(_) | Sync::Behind(_) | Sync::Unsettled(_) | Sync::Held => ExitCode::from(3),
        Sync::Pushed | Sync::Pulled(_) | Sync::UpToDate | Sync::NoRemote => ExitCode::SUCCESS,
    }
}

fn run_start(flag: Option<&Path>, env: &Env, part: Option<&str>) -> ExitCode {
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return start_without_store(part, &error.to_string()),
    };
    let tells = part != Some("index");
    let today = today().ok();
    // Settings that cannot be read may turn the look off.
    let looks = tells
        && env
            .settings_file()
            .and_then(|file| location::read_settings(&file))
            .is_ok_and(|settings| settings.look_for_releases != Some(false));
    // Both wait for the network, and the hook ends after 10 seconds.
    let (refreshed, newer) = std::thread::scope(|scope| {
        let newer = scope.spawn(|| {
            let today = today.as_deref().filter(|_| looks)?;
            release::note(&store, today)
        });
        let refreshed = refresh::refresh(&store, tells);
        (refreshed, newer.join().ok().flatten())
    });
    let start = match Start::read(&store) {
        Ok(start) => start,
        Err(error) => return start_without_store(part, &error.to_string()),
    };
    if tells {
        print!(
            "{}",
            start.core(today.as_deref(), refreshed.text.clone(), newer)
        );
    }
    if part.is_none() {
        println!();
    }
    if part != Some("core") {
        print!("{}", start.index());
    }
    refreshed.told();
    ExitCode::SUCCESS
}

fn run_version() -> ExitCode {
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

/// Each hook would print the same problem, so the one for the index prints nothing.
fn start_without_store(part: Option<&str>, error: &str) -> ExitCode {
    if part != Some("index") {
        print!("{}", start::unavailable(error));
    }
    ExitCode::SUCCESS
}

fn run_health(flag: Option<&Path>, env: &Env) -> ExitCode {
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
        "kuma health: {} to look at, {} to read; sources that no other item uses: {}; texts whose source kuma cannot read: {}",
        health.found.len(),
        health.changed.len(),
        health.unused_sources,
        health.not_compared
    );
    eprintln!(
        "kuma health: record the finished check with `kuma save --health-done {}`",
        health.commit
    );
    ExitCode::SUCCESS
}

fn run_links(flag: Option<&Path>, env: &Env, path: &Path) -> ExitCode {
    let found = location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| {
            let path = from_store_root(&store, path)?;
            links::links(&store, &path)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("the store holds no file {}", path.display()))
        });
    match found {
        Ok(found) => {
            for relation in &found.relations {
                println!("{relation}");
            }
            for message in &found.unread {
                eprintln!("kuma links: {message}");
            }
            ExitCode::SUCCESS
        }
        Err(message) => fail("kuma links", &message),
    }
}

fn run_list(flag: Option<&Path>, env: &Env, kind: Option<&str>, status: Option<&str>) -> ExitCode {
    let listed = location::open(flag, env)
        .map_err(|error| error.to_string())
        .and_then(|store| items::list(&store, kind, status).map_err(|error| error.to_string()));
    match listed {
        Ok(listed) => {
            for item in listed {
                println!("{item}\t{}", item.summary);
            }
            ExitCode::SUCCESS
        }
        Err(message) => fail("kuma list", &message),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fmt::Write as _;

    use super::{GROUPS, WHO, command_line};

    #[test]
    fn each_command_stands_once_in_the_groups_of_the_help() {
        let mut grouped: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, names)| *names)
            .copied()
            .collect();
        grouped.sort_unstable();
        let command = command_line();
        let mut visible: Vec<&str> = command
            .get_subcommands()
            .filter(|found| !found.is_hide_set())
            .map(clap::Command::get_name)
            .collect();
        visible.sort_unstable();
        assert_eq!(grouped, visible);
    }

    /// The words of a command line, with quote marks around those that hold a space.
    fn words(line: &str) -> Vec<String> {
        let mut words = vec![String::new()];
        let mut quoted = false;
        for c in line.trim().chars() {
            match c {
                '"' => quoted = !quoted,
                ' ' if !quoted => words.push(String::new()),
                _ => words.last_mut().unwrap().push(c),
            }
        }
        words
    }

    #[test]
    fn each_command_has_an_example_that_it_accepts() {
        let command = command_line();
        let examples = |command: &clap::Command| -> Vec<String> {
            let text = command.get_after_help().map(ToString::to_string);
            text.unwrap_or_default()
                .lines()
                .filter(|line| line.starts_with("  kuma "))
                .map(str::to_owned)
                .collect()
        };
        let mut lines = examples(&command);
        assert_eq!(lines.len(), 4);
        for found in command.get_subcommands().filter(|c| !c.is_hide_set()) {
            let own = examples(found);
            let prefix = format!("  kuma {}", found.get_name());
            assert!(!own.is_empty(), "{prefix}");
            assert!(own.iter().all(|line| line.starts_with(&prefix)), "{own:?}");
            lines.extend(own);
        }
        let lines: BTreeSet<String> = lines.into_iter().collect();
        for line in lines {
            if let Err(error) = command_line().try_get_matches_from(words(&line)) {
                panic!("{line}: {error}");
            }
        }
    }

    /// A help text as markdown. clap drops the last period of a text with one paragraph.
    fn sentences(text: Option<&clap::builder::StyledStr>) -> String {
        let text = text.map_or_default(ToString::to_string);
        let text = text.trim();
        if text.ends_with(['.', ':']) {
            text.to_owned()
        } else {
            format!("{text}.")
        }
    }

    /// The examples of a command as a code block, and the text after them.
    fn examples(command: &clap::Command) -> String {
        let text = command.get_after_help().unwrap().to_string();
        let (list, rest) = text.split_once("\n\n").unwrap_or((&text, ""));
        let lines: Vec<&str> = list.lines().skip(1).map(str::trim).collect();
        let mut block = format!("```sh\n{}\n```\n", lines.join("\n"));
        if !rest.is_empty() {
            let _ = write!(block, "\n{rest}\n");
        }
        block
    }

    /// The arguments of a command as a list, without those that every command takes.
    fn arguments(command: &clap::Command, global: bool) -> String {
        let mut list = String::new();
        for arg in command.get_arguments() {
            let common = ["help", "version"].contains(&arg.get_id().as_str());
            if common || arg.is_hide_set() || arg.is_global_set() != global {
                continue;
            }
            let text = sentences(arg.get_long_help().or(arg.get_help()));
            let text = text.replace("\n\n", " ");
            let _ = write!(list, "- `{arg}`: {text}");
            let values = arg.get_possible_values();
            if arg.get_action().takes_values() && !values.is_empty() {
                let names: Vec<&str> = values
                    .iter()
                    .map(clap::builder::PossibleValue::get_name)
                    .collect();
                let _ = write!(list, " [possible values: {}]", names.join(", "));
            }
            list.push('\n');
        }
        list
    }

    /// The usage line of a command as a code block.
    fn usage(command: &mut clap::Command) -> String {
        let usage = command.render_usage().to_string();
        let usage = usage.trim_start_matches("Usage: ");
        format!("```text\n{usage}\n```\n")
    }

    /// `docs/commands.md`, made from the same texts as the help.
    fn command_reference() -> String {
        let mut command = command_line();
        command.build();
        let mut page = String::from(
            "# Commands\n\n\
             This page holds the help of every `kuma` command.\n\
             `just commands` writes it from `src/main.rs`, so change the text there.\n\n",
        );
        let about = sentences(command.get_about());
        let _ = write!(page, "{about}\n{WHO}\n\n{}\n", usage(&mut command));
        let _ = write!(page, "{}\n## For every command\n\n", examples(&command));
        let _ = writeln!(page, "{}", arguments(&command, true));
        page.push_str(
            "`-h` prints a short help, `--help` prints all of it, and `kuma --version` prints the version.\n",
        );
        for (title, names) in GROUPS {
            let _ = write!(page, "\n## {title}\n");
            for name in names {
                let found = command.find_subcommand_mut(name).unwrap();
                let about = sentences(found.get_long_about().or(found.get_about()));
                let usage = usage(found);
                let _ = write!(page, "\n### `kuma {name}`\n\n{about}\n\n{usage}\n");
                let list = arguments(found, false);
                if !list.is_empty() {
                    let _ = writeln!(page, "{list}");
                }
                page.push_str(&examples(found));
            }
        }
        page
    }

    #[test]
    fn the_command_page_holds_the_help_of_every_command() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/commands.md");
        let expected = command_reference();
        if std::env::var_os("KUMA_WRITE_DOCS").is_some() {
            std::fs::write(file, &expected).unwrap();
        }
        let found = std::fs::read_to_string(file).unwrap_or_default();
        let differs = expected.lines().zip(found.lines()).find(|(a, b)| a != b);
        assert!(
            found == expected,
            "docs/commands.md is not the help; run `just commands`. The first line of the help that differs: {differs:?}"
        );
    }

    #[test]
    fn the_command_page_leaves_out_no_line_of_the_help_of_a_command() {
        let page = command_reference();
        let mut command = command_line();
        command.build();
        for name in GROUPS.iter().flat_map(|(_, names)| *names) {
            let found = command.find_subcommand_mut(name).unwrap();
            let help = found.render_long_help().to_string();
            let mut seen = 0;
            for line in help.lines().map(str::trim) {
                let line = line.trim_start_matches("Usage: ");
                let own = [
                    "Arguments:",
                    "Options:",
                    "Example:",
                    "Examples:",
                    "-h, --help",
                ];
                if own.contains(&line) || line.starts_with("Print help") {
                    continue;
                }
                assert!(page.contains(line), "{name}: the page lacks {line:?}");
                seen += usize::from(!line.is_empty());
            }
            assert!(seen >= 4, "{name}: only {seen} lines of help");
        }
    }
}
