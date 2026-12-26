# Kuma

Kuma is a persistent memory that Claude keeps for one person.
The memory is a store: a private git repository of markdown files, one file per item.
The `kuma` program guards the store. It creates the store, checks the items against Kuma's rules and saves each change.

The program holds nothing about the person who uses it. Each user creates a store of their own with `kuma init`.

## Install

`kuma` runs on Linux, macOS and Windows.

With [Rust](https://rustup.rs):

```sh
cargo install --git https://github.com/mmedum/kuma --locked
```

Without Rust, download the program for your system from the [releases](https://github.com/mmedum/kuma/releases), and put it in a folder on `PATH`.
macOS and Windows warn about it when a browser downloaded it, because it is not signed. On macOS, allow it under Privacy & Security in the system settings.
This command of the [GitHub command line](https://cli.github.com) checks that the file comes from this repository:

```sh
gh attestation verify <file> --repo mmedum/kuma
```

`kuma init` needs git with a name and an email for commits, and `kuma edit` needs `VISUAL` or `EDITOR` set.
`kuma save` needs [rumdl](https://github.com/rvben/rumdl) 0.2.72 or later on `PATH`.
`kuma check` needs [betterleaks](https://github.com/betterleaks/betterleaks) 2.0.3 on `PATH`, which finds the keys and tokens of named services. A store that sets `secrets = "off"` does not need it.
`kuma save` uses `pdftotext` of [Poppler](https://poppler.freedesktop.org), when it is installed, to compare notes with a PDF.

## Use

```sh
kuma init              # Create a store in ~/.local/share/kuma.
kuma init ~/brain      # Create it elsewhere; the settings file then names it.
kuma use ~/brain       # Point the settings at an existing store, such as a clone on a second machine.
kuma path              # Print the path of the store.
kuma edit              # Pull and push, then open the store in $VISUAL, else $EDITOR.
kuma check             # Check every item. Exit 0 when clean, 1 on an error, 2 when the check cannot run.
kuma save people/jane-doe.md   # Format, check and commit the named files, then pull and push.
kuma links people/jane-doe.md  # Print what points to a file of the store, and what it points to.
kuma new source --title "Larch" --summary "How long it lasts." --origin external --field 'location=https://example.com/larch' --web-page page.html   # Keep the text of a downloaded page.
kuma new source --title "Shed plan" --summary "The drawing." --origin external --file ~/plan.pdf   # Keep a file unchanged.
kuma list              # Print every item with its title and summary.
kuma log --days 7              # Print the running record of the last 7 days, derived from git.
kuma health            # Print what to look at in the whole store, and what changed since the last health check.
kuma start             # Print what Claude reads when a session starts, after it fetched the newest saves of your other machines.
kuma version           # Print the version, and look whether a newer release exists.
```

`kuma save` exits 0 when it saved or when nothing changed, 1 when a check refuses the change, 2 when it cannot run, and 3 when the pull or the push failed or the changes of two machines do not fit together.
After exit 3 the commit is kept. The next save tries again, and a commit that stayed local is pushed then.

Two machines can each save without the other: the next save joins both in one merge commit and checks the joined files.
Two changes to one page are joined line by line, and `kuma` names each such page.
When both changed the same line, field or text, `kuma` names the file and pushes nothing. `kuma sync` then prints both versions with a key, and an answer keeps one of them:

```sh
kuma sync                  # Pull, join and push, and print each open question.
kuma sync --this <key>     # Keep the version of this machine.
kuma sync --other <key>    # Keep the version of the other machine.
kuma sync --join           # Bring joined files that break a rule into the store, to correct them.
```

`kuma sync` exits 0 when it is done, 1 when a question is open or the joined files break a rule, 2 when it cannot run, and 3 when the pull or the push failed.
When the joined files break a rule, such as the size limit of a page, `kuma sync --join` brings them into the store without a push. Correct and save them there, and the save pushes.
When both machines made a new item under one name, the one that is not pushed gets the next free name, such as `jane-doe-2.md`, and the links to it follow.

Claude names the owner's answers to proposals with `--yes`, `--no` and `--withdraw`, and what a session used and missed with `--used` and `--missed`; the save checks the answers against the change and writes all five as trailers of the commit.
It refuses a change that states as a fact, without an answer, what Claude inferred or took from outside, and one that changes the words of a fact.
A change that loosens the never rules in `.kuma.toml` needs `kuma save --confirm`.

`kuma init` and `kuma use` install a pre-commit hook in the store, so a plain `git commit` runs the same checks.

kuma finds the store in this order:

1. The `--store` flag.
2. The `KUMA_STORE` variable.
3. The `store` key in `~/.config/kuma/config.toml`, or in `$XDG_CONFIG_HOME/kuma/config.toml` when that variable is set.
4. The default, `~/.local/share/kuma`, or `$XDG_DATA_HOME/kuma` when that variable is set.

A folder is a store when it holds a `.kuma.toml` with `store_format = 1`.
kuma refuses a store of another format, and names the version that it needs.

## Set up Claude Code

The plugin in this repository gives every session the memory, and tells Claude how to look things up and save them.
Install `kuma` and create the store first. Then run these commands on each machine:

```sh
claude plugin marketplace add mmedum/kuma
claude plugin install kuma@kuma
```

A plugin cannot set permissions for a whole session, so add these lines to `~/.claude/settings.json` yourself.
They let Claude read and change the store from any folder, and run the `kuma` commands of daily use without a question.
Name your own path when the store is not in the default place.

```json
{
  "permissions": {
    "additionalDirectories": ["~/.local/share/kuma"],
    "allow": [
      "Edit(~/.local/share/kuma/**)",
      "Bash(kuma check *)",
      "Bash(kuma health *)",
      "Bash(kuma kinds *)",
      "Bash(kuma links *)",
      "Bash(kuma list *)",
      "Bash(kuma log *)",
      "Bash(kuma new *)",
      "Bash(kuma path *)",
      "Bash(kuma save *)",
      "Bash(kuma start *)",
      "Bash(kuma sync *)",
      "Bash(kuma version *)"
    ],
    "ask": ["Bash(kuma *--confirm*)"]
  }
}
```

Leave `curl` out of the allowed commands, because it can send content of the store to any address. Claude uses it to download a web page that you hand over, and Claude Code then asks once for each page.

Claude asks for your yes before it forgets something. In Claude Code's default permission mode, deleting a page also opens a dialog.
The `ask` line opens a dialog before Claude runs `kuma save --confirm`, wherever `--confirm` stands after `kuma`.
It guards against a mistake and does not cover every way to write the command: `echo --confirm .kuma.toml | xargs kuma save` runs without a dialog.
On Windows, add the same lines with `PowerShell` in the place of `Bash`, because Claude Code can use either shell there.

Start a new session and talk to Claude as usual. You can say "remember this", "forget this" and "wrap up".
Update the plugin with `claude plugin marketplace update kuma` and `claude plugin update kuma@kuma`.
When a newer release of `kuma` exists, Claude says so at the start of a session and offers the update. `kuma` asks GitHub for it once a day, without your account. To turn that off, write `look_for_releases = false` into the settings file, `~/.config/kuma/config.toml`.
The plugin does not reach cloud sessions, because the store is on your machine.

## A store

| Path | Content |
|---|---|
| `kinds/` | The kinds: one definition and one template per kind. |
| `people/`, `projects/`, `concepts/`, `decisions/`, `facts/`, `sources/`, `history/` | The items of the default kinds. One item is one file, and the folder is the kind of the item. |
| `hot.md` | The core that every session reads first. |
| `erased.md` | The topics that the owner asked Claude to forget. A line names the topic, not the content. |
| `.kuma.toml` | The store format, and the level and the allowance list of the never rules. |
| `.rumdl.toml` | The markdown rules of the items. |
| `.gitattributes` | LF line ends for text on every system, and raw files byte for byte. |

`kinds/` in this repository holds the default kinds, and `kinds/README.md` defines the keys of a kind.

## Develop

Requirements:

- [rustup](https://rustup.rs). It installs the latest stable Rust, and `rustup update stable` raises it.
- [rumdl](https://github.com/rvben/rumdl), which lints the markdown files and the links between them.
- [betterleaks](https://github.com/betterleaks/betterleaks) 2.0.3, which the tests of `kuma check` run.
- [just](https://github.com/casey/just), which runs the checks.
- [tombi](https://github.com/tombi-toml/tombi), which formats and lints the TOML files.

```sh
just setup    # Turn on the pre-commit hook. Run it once per clone.
just check    # Run the checks that need the tools above.
just --list   # Show every recipe.
```

[docs/release.md](docs/release.md) holds the steps of a release.
The pre-commit hook runs the markdown check on every commit, the TOML check when a TOML file is staged, and the Rust checks when a Rust file is staged.
GitHub Actions runs every check again, including typos, actionlint and cargo-deny.

## Contribute

Bug reports are welcome. Open an issue before you write a pull request; see [CONTRIBUTING.md](CONTRIBUTING.md).
Report a vulnerability privately, as [SECURITY.md](SECURITY.md) says.
[CHANGELOG.md](CHANGELOG.md) lists what changed.

## License

Apache-2.0. See [LICENSE](LICENSE).
