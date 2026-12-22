# Kuma

Kuma is a persistent memory that Claude keeps for one person.
The memory is a store: a private git repository of markdown files, one file per item.
The `kuma` program guards the store. It creates the store, checks the items against Kuma's rules and saves each change.

The program holds nothing about the person who uses it. Each user creates a store of their own with `kuma init`.

## Install

`kuma` runs on Linux, macOS and Windows.

```sh
cargo install --path .
```

`kuma init` needs git with a name and an email for commits, and `kuma edit` needs `VISUAL` or `EDITOR` set.
`kuma save` needs [rumdl](https://github.com/rvben/rumdl) 0.2.65 or later on `PATH`.
`kuma check` needs [betterleaks](https://github.com/betterleaks/betterleaks) 2.0.3 on `PATH`, which finds the keys and tokens of named services. A store that sets `secrets = "off"` does not need it.

## Use

```sh
kuma init              # Create a store in ~/.local/share/kuma.
kuma init ~/brain      # Create it elsewhere; the settings file then names it.
kuma use ~/brain       # Point the settings at an existing store, such as a clone on a second machine.
kuma path              # Print the path of the store.
kuma edit              # Pull, then open the store in $VISUAL, else $EDITOR.
kuma check             # Check every item. Exit 0 when clean, 1 on an error, 2 when the check cannot run.
kuma save people/jane-doe.md   # Format, check and commit the named files, then pull with a rebase and push.
kuma links people/jane-doe.md  # Print what points to a file of the store, and what it points to.
kuma log --days 7              # Print the running record of the last 7 days, derived from git.
kuma start             # Print what Claude reads when a session starts. It changes nothing.
```

`kuma save` exits 0 when it saved or when nothing changed, 1 when a check refuses the change, 2 when it cannot run, and 3 when the commit stays local because the pull or the push failed.
The next save pushes a commit that stayed local.
Claude names the owner's answers to proposals with `--yes`, `--no` and `--withdraw`, and what a session used and missed with `--used` and `--missed`; the save checks the answers against the change and writes all five as trailers of the commit.
A change that loosens the never rules in `.kuma.toml` needs `kuma save --confirm`. Add that command to Claude Code's ask list, so that a dialog shows you the change before it runs.

`kuma init` and `kuma use` install a pre-commit hook in the store, so a plain `git commit` runs the same checks.

kuma finds the store in this order:

1. The `--store` flag.
2. The `KUMA_STORE` variable.
3. The `store` key in `~/.config/kuma/config.toml`, or in `$XDG_CONFIG_HOME/kuma/config.toml` when that variable is set.
4. The default, `~/.local/share/kuma`, or `$XDG_DATA_HOME/kuma` when that variable is set.

A folder is a store when it holds a `.kuma.toml` with `store_format = 1`.
kuma refuses a store of another format, and names the version that it needs.

## A store

| Path | Content |
|---|---|
| `kinds/` | The kinds: one definition and one template per kind. |
| `people/`, `projects/`, `concepts/`, `decisions/`, `facts/`, `sources/`, `history/` | The items of the default kinds. One item is one file, and the folder is the kind of the item. |
| `hot.md` | The core that every session reads first. |
| `erased.md` | The topics that the owner asked Claude to forget. A line names the topic, not the content. |
| `.kuma.toml` | The store format, and the level and the allowance list of the never rules. |
| `.rumdl.toml` | The markdown rules of the items. |
| `.gitattributes` | The line ends: LF for text on every system, and raw files byte for byte. |

`kinds/` in this repository holds the default kinds, and `kinds/README.md` defines the keys of a kind.

## Develop

Requirements:

- [rustup](https://rustup.rs). It installs the Rust version that `rust-toolchain.toml` names.
- [rumdl](https://github.com/rvben/rumdl), which lints the markdown files and the links between them.
- [betterleaks](https://github.com/betterleaks/betterleaks) 2.0.3, which the tests of `kuma check` run.
- [just](https://github.com/casey/just), which runs the checks.
- [tombi](https://github.com/tombi-toml/tombi), which formats and lints the TOML files.

```sh
just setup    # Turn on the pre-commit hook. Run it once per clone.
just check    # Run the checks that need the tools above.
just --list   # Show every recipe.
```

The pre-commit hook runs the markdown check on every commit, the TOML check when a TOML file is staged, and the Rust checks when a Rust file is staged.
GitHub Actions runs every check again, including typos, actionlint and cargo-deny.

## Contribute

Bug reports are welcome. Open an issue before you write a pull request; see [CONTRIBUTING.md](CONTRIBUTING.md).
Report a vulnerability privately, as [SECURITY.md](SECURITY.md) says.
[CHANGELOG.md](CHANGELOG.md) lists what changed.

## License

Apache-2.0. See [LICENSE](LICENSE).
