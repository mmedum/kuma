# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this repository is

Kuma stores what a person tells Claude or hands over, and finds it again in a later session.
This repository holds only the `kuma` Rust program, its plugin and its gates.
What Kuma stores lies in a store: a separate private git repository that `kuma init` creates.
This repository holds nothing about any user: no names, paths, emails or items.

## Docs

- `docs/architecture.md` is the design in short, and says which file holds which job. Change its table when you add or move a file.
- `docs/format.md` holds the format of a store, and `docs/sync.md` how saves reach the remote and are joined.
- Where the code and one of these three differ, ask the owner which one is right.
- `docs/decisions.md` holds the decisions, D-01 and on. Add each new one there, and never rewrite the text of an accepted one. Only its status and a note about a newer entry may change.
- `docs/security.md` holds the never rules, the trust boundaries and the known limits of the protection.
- `docs/commands.md` holds the help of every command that a person or Claude runs. Write it with `just commands`, never by hand.
- `docs/release.md` holds the steps of a release. Start one only after the owner's yes, and never push a `v*` tag by hand (D-53).
- `docs/plans/` holds the plans for work that the code does not have, each named with its start date.
- `CHANGELOG.md` gets a line under "Unreleased" for each change that a user of the program sees.
- `.claude/rules/` holds the rules for tests, for tools and workflows, and for the plugin and the kinds. Each file loads when you open a file that it is about.

## Commands

```sh
just setup             # Turn on the pre-commit hook; once per clone.
just check             # fmt, clippy, test, doc, rumdl and tombi. Run it once before each push.
just ci                # Adds browser, okf, typos, actionlint and cargo-deny; CI runs all of it.
just browser           # Tests of the page of `kuma view`, in Chromium or Chrome.
just okf               # The official checker of the Open Knowledge Format on a made-up store; run it after a change to the format of a store.
just commands          # Write docs/commands.md from the help in src/cli.rs, after each change to the help.
cargo test <name>      # Run the tests whose name contains <name>.
cargo run -- --store <folder> check   # Kuma's own check of a store: exit 0 when clean, 1 on an error, 2 when it cannot run.
```

Every gate fails on a warning. Outside `just`, set `CARGO_BUILD_WARNINGS=deny`, or a warning that CI rejects passes locally.
A release of Rust can bring a lint that fails code which nobody changed: run `rustup update stable`, and fix the code.

## Git

- Every change goes through a branch and a pull request, and is merged only after the owner approves that pull request in the conversation. GitHub does not enforce this.

- Work on a branch in this checkout, and return to `main` after the merge:

  ```sh
  git switch -c <branch> main
  git switch main && git pull --ff-only && git branch -d <branch>
  ```

- The pre-commit hook checks a copy of the index, not the working tree.
  Do not use `--no-verify` to get past a failing check; fix the file.

- The macOS tests run after a merge and once a week, not on a pull request, because GitHub can take longer than 15 minutes to start a Mac.
  Look at the run on `main` after each merge. Run a macOS job that got no machine again with `gh run rerun <run> --failed`, and fix a failing test in a new pull request.

## The Rust program

- Keep the skill in `plugin/` in step with what the commands do and print.
- The folders `commands`, `sync`, `view`, `check`, `store` and `page` in `src/` each use only the ones after them in this list (D-60, D-69), and only `commands` prints, apart from the help. Check both when you add a `use` line.
- Keep an item `pub(crate)` or private, unless `src/main.rs` or a file in `tests/` calls it, because the compiler finds unused code only then.
- Call the `git` and the `rumdl` command, not a crate. The stability policy of rumdl covers its command and excludes its Rust API.
- Gate on `rumdl check`, because `rumdl fmt` exits 0 with findings left.
- A code of a rule in `src/page/finding.rs`, such as K001, never changes meaning, so a new rule gets the next free code.
- Make a path from the store root with `files::portable` or from text with `/`, so that every machine writes the same path.
- A change to saving, joining or the search for secrets is risky. When it is reviewed, one reviewer tries the program on a made-up store.
