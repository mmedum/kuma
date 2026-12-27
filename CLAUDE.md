# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this repository is

Kuma stores what a person tells Claude or hands over, and finds it again in a later session.
This repository holds only the `kuma` Rust program, its plugin and its gates.
What Kuma stores lies in a store: a separate private git repository that `kuma init` creates, found as `docs/architecture.md` describes.
This repository holds nothing about any user: no names, paths, emails or items.

`docs/architecture.md` is the design. Where the code and the design differ, ask the owner which one is right.
`docs/decisions.md` holds the decisions, D-01 and on. Add each new one there, and never rewrite the text of an accepted one. Only its status and a note about a newer entry may change.
`docs/security.md` holds the never rules, the trust boundaries and the known limits of the protection.
`docs/commands.md` holds the help of every command; never edit it by hand.
`docs/release.md` holds the steps of a release. Start one only after the owner's yes, and never push a `v*` tag by hand (D-53).
`docs/plans/` holds the plans for work that the code does not have, each named with its start date.
Add a line under "Unreleased" in `CHANGELOG.md` for each change that a user of the program sees.

## Commands

```sh
just setup             # Turn on the pre-commit hook; once per clone.
just check             # fmt, clippy, test, doc, rumdl and tombi; needs the Rust toolchain, rumdl, tombi and betterleaks.
just ci                # Adds typos, actionlint and cargo-deny; these run in CI, not locally.
just markdown          # rumdl check of the whole repository.
just commands          # Write docs/commands.md from the help in src/main.rs, after each change to the help.
cargo test <name>      # Run the tests whose name contains <name>.
cargo run -- --store <folder> check   # Kuma's own check of a store: exit 0 when clean, 1 on an error, 2 when it cannot run.
```

Every gate fails on a warning: the `justfile` sets `CARGO_BUILD_WARNINGS=deny`.
Run a cargo command outside `just` with that variable too, or a warning that CI rejects passes locally.

## Git

- Every change goes through a branch and a pull request, and is merged only after the owner approves that pull request in the conversation.

- Do code work on a branch in this checkout, and return to `main` after the merge:

  ```sh
  git switch -c <branch> main
  git switch main && git pull --ff-only && git branch -d <branch>
  ```

- The repository has no branch protection, so the pull request rule is a convention that only Claude keeps.

- The pre-commit hook checks a copy of the index, not the working tree.
  Do not use `--no-verify` to get past a failing check; fix the file.

## The Rust program

- One package at the root: `src/lib.rs` holds the logic and `src/main.rs` stays a thin entry point, so tests call the library directly.
- `src/location.rs` finds, opens and creates a store; `src/check.rs` and `src/rules.rs` hold `kuma check`; `src/save.rs` holds `kuma save` and the store's pre-commit hook; `src/pull.rs` holds the pull, the push and the undo of a move, `src/join.rs` the join of a page line by line, `src/settle.rs` the questions of a merge and their answers, `src/rename.rs` the new name of a file whose name another machine took, and `src/marks.rs` the rules for proposals in a merge; `src/answers.rs` checks the answers that a save names, and `src/words.rs` the words of the facts outside the dated lines; `src/compare.rs` compares changed text with its sources; `src/linked.rs` checks the links of a topic page; `src/web_page.rs` reads the text of a web page; `src/record.rs` derives `kuma log` from git; `src/links.rs` computes `kuma links`; `src/health.rs` finds what `kuma health` prints and whether a check is due; `src/start.rs` writes `kuma start`, and `src/refresh.rs` looks for the saves of other machines before it; `src/release.rs` looks for a newer release, and `build.rs` puts the commit into the version.
- `plugin/` is the Claude Code plugin, listed in `.claude-plugin/marketplace.json`. Keep its skill in step with the commands. Check a change with `claude plugin validate plugin` and a real session on a throwaway store.
- Lints live in `Cargo.toml`: `unsafe` is forbidden, `clippy::pedantic` warns, and `unwrap`, `expect`, `dbg!` and `todo!` are denied.
  `clippy.toml` allows `unwrap` and `expect` in test code: `#[test]` functions, `#[cfg(test)]` modules and the files in `tests/`.
- `rust-toolchain.toml` names the latest stable Rust, on this machine and in CI. A new release can bring a lint that fails code which nobody changed: run `rustup update stable`, and fix the code.
  `rust-version` in `Cargo.toml` is the oldest Rust that may build `kuma`. Raise it only when the code needs a newer one.
- When you raise the version of an action or a tool, read its release notes first, and name in the pull request what changes for this repository.
- `kuma` calls the `rumdl` command, not the `rumdl_lib` crate: rumdl's stability policy covers the command and excludes the Rust API.
  Run it with `--no-cache` and `--deny-config-warnings`, and gate on `rumdl check`, because `rumdl fmt` exits 0 with findings left.
- `kuma` drives git through the `git` command, not a git crate.
- `kuma check` calls the `betterleaks` command at the version that `src/betterleaks.rs` pins (D-19).
  Raise `VERSION` and `RULES_HASH` there together with the versions and checksums in `.github/scripts/install-checkers.sh`.
- Each rule of `kuma check` has a code from K001 in `src/finding.rs`. A code never changes meaning, so a new rule gets the next free code.
- Each rule has a test in `tests/check.rs` that breaks one valid store minimally and expects exactly one finding.
  The valid store itself must pass with no finding, so every rule has an accepted input and a rejected one.
- Watch each test or case that you add fail once, on the unfixed code or on a scratch copy with one planted fault.
- In each pull request's review, one reviewer plants about one fault per behavior that the change claims, at its guard or boundary, in the changed lines or the code they call.
  For a deleted check, the fault puts the check back. A review of fixes plants no faults.
- When a caller could observe a surviving fault, test the behavior that the fault broke, not the fault itself, and check that the test fails on that fault.
  The fault gets no test only when it behaves the same (say why), is unreachable, or changes wording outside the contract, log text or speed that the change does not claim.
  Add a case to an existing test when only the input and its expected value differ and the cases share no state.
- The reviewer tags each surviving fault; the builder follows the tag and brings a disagreement to the owner.
  The review report lists every surviving fault left without a test.
- Set no coverage or mutation-score target.
- CI runs every test on Linux and macOS. On Windows it runs the unit tests and `tests/platforms.rs`, because the other test files need Unix.
- The macOS tests run after a merge and once a week, not on a pull request, because GitHub can take longer than 15 minutes to start a Mac. Look at the run on `main` after each merge. Run a macOS job that got no machine again with `gh run rerun <run> --failed`, and fix a failing test in a new pull request.
- Make a path from the store root with `store::portable` or from text with `/`, so that every machine writes the same path.
- Tests that run the `kuma` binary clear the environment or pass `--store`, so that a developer's own store and settings never take part.
  They set `GIT_ALLOW_PROTOCOL=file:ssh`, so that no test asks GitHub for a release.
  Tests that commit set a git identity in the environment, because the cleared environment has none; this also keeps a developer's commit signing out.
- A workflow installs each tool at a pinned version; `.github/scripts/install-pinned.sh` also verifies a SHA-256 checksum.
  `.github/scripts/install-checkers.sh` holds the versions of rumdl and betterleaks for every system.
  Actions are pinned by commit hash, so a version bump changes the hash and the comment beside it.

## Items

- `kinds/` holds the default kinds that `kuma init` copies into a store, and `kinds/README.md` defines the keys of a kind.
  A default never changes once a store holds it: a change adds the next revision in `src/defaults.rs`.
- A path in a field is written from the store root, such as `people/jane-doe.md`.
  A link in a body is a relative markdown link, such as `[Jane Doe](../people/jane-doe.md)`.
- The path of an item is its identity: never rename or move an item.
- `sources/` in a store holds raw material byte for byte; never edit it.
- `rumdl fmt` may rewrite only the spacing rules listed in `.rumdl.toml`.
  Fix any other finding by hand, because some of rumdl's fixes change meaning: a line that starts with `#52` becomes a heading.
