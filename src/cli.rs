//! The command line: the commands, their options and their help.

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand, ValueEnum};

use crate::release;

/// Stores information as markdown files in git, and finds it again.
#[derive(Parser)]
#[command(version = release::VERSION, about, after_help = "\
Examples:
  kuma init --name Sam
  kuma new person --title \"Jane Doe\" --description \"The carpenter.\" --origin owner
  kuma save people/jane-doe.md
  kuma list

'kuma new' prints the path of a file, which starts at the folder that 'kuma path' prints.
Write in that file, then save it.
'kuma <command> --help' says more about a command.

A command exits 0 when it did its work and 2 when it cannot run.
The help of a command names any other exit code.")]
pub struct Cli {
    /// The store folder. By default, `KUMA_STORE`, then the `store` key of the settings file, then `$XDG_DATA_HOME/kuma`, else `~/.local/share/kuma`.
    #[arg(long, global = true)]
    pub(crate) store: Option<PathBuf>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

/// The hooks that call `kuma`.
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Hook {
    /// Git runs it before a plain `git commit` in the store.
    PreCommit,
    /// Claude Code runs it after Claude wrote a note of its own.
    OwnNote,
}

#[derive(Subcommand)]
pub(crate) enum Command {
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
    #[command(after_help = "Examples:\n  kuma init --name Sam\n  kuma init --name Sam ~/brain")]
    Init {
        /// The folder of the new store.
        path: Option<PathBuf>,
        /// What Claude calls you on the pages, such as your first name. It goes into the core page, `hot.md`. Without it, Claude writes "the owner".
        #[arg(long, value_parser = name)]
        name: Option<String>,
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
    /// Join the saves of other machines with those of this one.
    ///
    /// It pulls, joins and pushes, as each save does. When both sides changed one thing, both
    /// versions stay, and `unsettled.md` says where. Exit 0 when that is done or nothing was to do,
    /// 2 when it cannot run, and 3 when the pull or the push failed.
    #[command(after_help = "Example:\n  kuma sync")]
    Sync,
    /// Print every kind of item, with its fields and sections.
    ///
    /// It also says how each kind relates to the default of the program. Exit 0, or 1 when a kind file breaks a rule; the readable kinds print either way.
    #[command(after_help = "Example:\n  kuma kinds")]
    Kinds,
    /// Create an item from the template of its kind.
    ///
    /// It prints the path of the item and the texts of the kind. Write in that file, then save it. With `--file` or `--web-page`, the second line is the path of the copy. Save both files.
    ///
    /// The item starts `stable` when the owner supplied it or when it is a topic page of Claude, else `draft`. A kind without a status, such as `source`, gets none. The item is checked
    /// at once and not kept when it breaks a rule (exit 1). When a page of the same kind has the
    /// same title or alias, the item is made all the same, and stderr names that page.
    #[command(after_help = "\
Examples:
  kuma new person --title \"Jane Doe\" --description \"The carpenter.\" --origin owner
  kuma new decision --title \"Use larch\" --description \"Larch for the shed.\" --origin owner --field decided=2026-12-20 --field project=projects/shed.md
  kuma new source --title \"Shed plan\" --description \"The drawing.\" --origin external --file ~/plan.pdf
  kuma new source --title \"Larch\" --description \"How long it lasts.\" --origin external --field sources=https://example.com/larch --web-page page.html")]
    New {
        /// The kind, such as `person`. `kuma kinds` prints them.
        kind: String,
        /// The title.
        #[arg(long, allow_hyphen_values = true)]
        title: String,
        /// One line that names what is inside.
        #[arg(long, allow_hyphen_values = true)]
        description: String,
        /// Who supplied it: owner, claude or external.
        #[arg(long)]
        origin: String,
        /// A field that the kind adds, as key=value, such as `decided=2026-12-20`. May repeat, with each key once; a list is one value, as in `aliases=[Al, Bo]`. A section of relations takes paths, as in `rests_on=[facts/size.md, sources/2026-12-20-plan.md]`, and kuma writes a link for each.
        #[arg(long = "field", value_name = "KEY=VALUE")]
        fields: Vec<String>,
        /// The short name of the file, without the date that kuma puts first for a dated kind. It holds lowercase Latin letters, digits and hyphens. By default, made from the title; needed when that would leave out a letter of the title, such as one of another script.
        #[arg(long)]
        name: Option<String>,
        /// A file that a source keeps unchanged. kuma copies it beside the item and fills `resource` and `x-kuma-sha256`. A markdown file is kept as `.txt`.
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// An HTML file that Claude downloaded, of which a source keeps the text that a person sees. Needs `--field sources=<address>`, and does not go together with `--file`.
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
    /// the changes of two machines do not fit together. After exit 3 the commit is kept, and
    /// `kuma sync` or the next save tries again.
    #[command(after_help = "\
Examples:
  kuma save people/jane-doe.md
  kuma save projects/shed.md people/jane-doe.md
  kuma save facts/shoe-size.md --yes facts/shoe-size.md")]
    Save {
        /// The files to save, as paths from the store root, such as `people/jane-doe.md`. Each ITEM
        /// below is such a path too. A
        /// deleted file is named too. Only these files go into the commit. None are needed when
        /// the save carries only `--health-done`.
        paths: Vec<PathBuf>,
        /// Let the change loosen the rules for secrets in `.kuma.toml`; only with the owner's yes.
        #[arg(long)]
        loosen: bool,
        /// An item in which the owner said yes to a proposal, to a new fact that the owner did not
        /// state, to other words of a fact or its removal, or to a rejected or deprecated item that is
        /// stable again. Name its file in the save too. May repeat.
        #[arg(long = "yes", value_name = "ITEM")]
        yes: Vec<PathBuf>,
        /// An item in which the owner said no to a proposal, a deleted one included. Name its file in the save too. May repeat.
        #[arg(long = "no", value_name = "ITEM")]
        no: Vec<PathBuf>,
        /// An item from which Claude takes back its own proposal, by deleting it or with the status
        /// `deprecated`. Name its file in the save too. May repeat.
        #[arg(long = "withdraw", value_name = "ITEM")]
        withdraw: Vec<PathBuf>,
        /// Record that Claude finished a health check, and name the commit that `kuma health` printed.
        /// What came after that commit stays on the list of the next check.
        #[arg(long, value_name = "COMMIT")]
        health_done: Option<String>,
    },
    /// Do the work of a hook, which git or Claude Code runs.
    #[command(hide = true)]
    Hook {
        /// The hook that runs.
        name: Hook,
    },
    /// Print what a file points to, and what points to it.
    ///
    /// Each line is one relation. The columns, separated by tabs, are: `in` when the other file points to this one or `out`
    /// when this one points to it; where the relation is written, which is a section such as
    /// `## Rests on`, a field such as `superseded_by`, `link` for a link outside every section, or
    /// `source` for a dated line; then the path, kind, status and title of the other file; and last
    /// the text around the link, which says why the two belong together. The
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
    /// join, which `kuma sync` or the next save makes. A hook of Claude Code runs it, so it exits 0
    /// also when the store cannot be read, because Claude sees the text of a hook only then.
    #[command(after_help = "Examples:\n  kuma start\n  kuma start core")]
    Start {
        /// Only `core`, the core page and what needs attention, or only `index`, the kinds and
        /// the pages. Each part is at most 10,000 characters, the limit of one hook.
        #[arg(value_parser = ["core", "index"])]
        part: Option<String>,
    },
    /// Open the whole store in the browser.
    ///
    /// The page has a map of your items around you, a list of all items with a search, and a page for
    /// each item.
    ///
    /// It writes one page into the temporary folder of the system, prints its path and opens it. The
    /// page shows the last commit, so run the command again after a save. On Linux
    /// and macOS, only you can read the file. It loads nothing from the network. The next run deletes
    /// it, and so does "forget this".
    ///
    /// It first brings the store to the newest save of the other machines, as `kuma start` does. When
    /// that fails, the page says so. Exit 0 also when no browser opens the page.
    #[command(after_help = "Example:\n  kuma view")]
    View,
    /// Print the version, and look for a newer release.
    ///
    /// Exit 2 when the look fails. `kuma --version` prints the version only.
    #[command(after_help = "Example:\n  kuma version")]
    Version,
    /// Print every item, one per line.
    ///
    /// The columns, separated by tabs, are the path, kind, status, title and description.
    #[command(
        after_help = "Examples:\n  kuma list\n  kuma list --kind person\n  kuma list --status draft"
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
        &["view", "init", "use", "path", "version"],
    ),
    ("Find (for Claude)", &["start", "list", "links"]),
    ("Write (for Claude)", &["kinds", "new", "check", "save"]),
    ("Keep in order (for Claude)", &["health", "sync"]),
];

/// Who types the commands, for the help and for its page.
const WHO: &str = "You talk to Claude, and Claude runs most of the commands.";

/// The name of the owner, as one line of the core page.
fn name(text: &str) -> Result<String, &'static str> {
    let name = text.trim();
    if name.is_empty() {
        return Err("leave --name out to give no name");
    }
    if name.contains(char::is_control) {
        return Err("a name stands on one line");
    }
    Ok(name.to_owned())
}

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

/// Reads the command line. It prints the help or a wrong usage itself, and ends the program then.
pub fn parse() -> Cli {
    command_line()
        .try_get_matches()
        .and_then(|matches| Cli::from_arg_matches(&matches))
        .unwrap_or_else(|error| error.exit())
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

    /// The long names of the options of a command and its subcommands that hold `--loosen`, each after
    /// the name of its command. Aliases and hidden options count.
    fn loosening(command: &clap::Command) -> Vec<String> {
        let own = command
            .get_arguments()
            .flat_map(|arg| {
                let aliases = arg.get_all_aliases().unwrap_or_default();
                arg.get_long().into_iter().chain(aliases)
            })
            .filter(|name| format!("--{name}").contains("--loosen"))
            .map(|name| format!("{} --{name}", command.get_name()));
        own.chain(command.get_subcommands().flat_map(loosening))
            .collect()
    }

    /// The owner's ask rule `Bash(kuma *--loosen*)` opens a dialog for this option alone.
    #[test]
    fn only_the_option_loosen_of_save_matches_the_ask_rule_for_it() {
        let mut command = command_line();
        command.build();
        assert_eq!(loosening(&command), ["save --loosen"]);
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
             This page holds the help of every `kuma` command that a person or Claude runs.\n\
             It leaves out `kuma hook`, which only git and the plugin call.\n\
             `just commands` writes it from `src/cli.rs`, so change the text there.\n\n",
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
