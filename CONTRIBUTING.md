# Contributing

Bug reports are welcome.
Open an issue before you write a pull request, so that we agree on the change first.
Report a vulnerability as [SECURITY.md](SECURITY.md) says, not in an issue.

## Report a bug

Give the output of `kuma --version`, the command, its output and its exit code.
Use a made-up store and fake tokens, because issues are public and a store is private.

## Make a change

1. Read [the architecture](docs/architecture.md) and [the decisions](docs/decisions.md). When a change goes against a decision, say so in the issue.
2. Install the tools that the README lists under [Develop](README.md#develop), and run `just setup` once.
3. Add a test that fails without your change.
4. Update the doc that describes the changed behavior, and add a line to [CHANGELOG.md](CHANGELOG.md) when a user sees the change.
5. Run `just check`. Every gate fails on a warning.

A contribution is under the [Apache-2.0 license](LICENSE) of this repository.
