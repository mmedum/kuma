# Contributing

Bug reports are welcome.
Open an issue before you write a pull request, so that we agree on the change first.
Report a vulnerability as [SECURITY.md](SECURITY.md) says, not in an issue.

## Report a bug

Give the output of `kuma --version`, the command, its output and its exit code.
Use a made-up store and fake tokens, because issues are public and a store is private.

## Make a change

1. Read [the architecture](docs/architecture.md) and [the decisions](docs/decisions.md). When a change goes against a decision, say so in the issue.
2. Install the [tools](#tools), and run `just setup` once.
3. Add a test that fails without your change.
4. Update the doc that describes the changed behavior, and add a line to [CHANGELOG.md](CHANGELOG.md) when a user sees the change.
5. Run `just check`. Every gate fails on a warning.

## Tools

- [rustup](https://rustup.rs). It installs the latest stable Rust, and `rustup update stable` raises it.
- [rumdl](https://github.com/rvben/rumdl), which lints the markdown files and the links between them.
- [betterleaks](https://github.com/betterleaks/betterleaks) 2.0.3, which the tests of `kuma check` run.
- [just](https://github.com/casey/just), which runs the checks.
- [tombi](https://github.com/tombi-toml/tombi), which formats and lints the TOML files.

```sh
just setup      # Turn on the pre-commit hook. Run it once per clone.
just check      # Run the checks that need the tools above.
just commands   # Write docs/commands.md from the help of the program.
just --list     # Show every recipe.
```

The pre-commit hook runs the markdown check on every commit, the TOML check when a TOML file is staged, and the Rust checks when a Rust file is staged.
GitHub Actions runs every check again, including typos, actionlint and cargo-deny.
[docs/release.md](docs/release.md) holds the steps of a release.

## License

A contribution is under the [Apache-2.0 license](LICENSE) of this repository.
