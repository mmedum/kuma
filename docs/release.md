# Release kuma

A release is a version number in `Cargo.toml`, a part in the changelog, and a tag such as `v0.2.0` on GitHub with a finished program for each system.
The workflow `release` tests and builds the programs, and makes the tag last (D-53).
Every machine compares its number with the tags (D-52), so make no release tag by hand, and never move or delete one.

## Make a release

1. Choose the number with [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Below 1.0.0, raise the second number when an owner has to act, such as for a changed command, and the third one otherwise.

2. On a branch, set `version` in `Cargo.toml` and run `cargo check`, which also changes `Cargo.lock`.

3. In `CHANGELOG.md`, put the heading `## [0.2.0] - YYYY-MM-DD` under `## [Unreleased]`, above the entries of the release. Point its link to `https://github.com/mmedum/kuma/releases/tag/v0.2.0`.

   For the first release, also name the supported version in `SECURITY.md`, which says that `kuma` has no release.

4. Open a pull request, and merge it after the owner's yes to the release. The pull request also runs the workflow without the Mac programs, and publishes nothing.

5. Check that immutable releases are on. This prints `true`:

   ```sh
   gh api repos/mmedum/kuma/immutable-releases --jq .enabled
   ```

   The workflow cannot look this up itself. Without it, the release is published without a lock, and its number is used up.

6. Start the workflow on `main`. The command prints the address of the run, which ends with its number. Wait for the end, and merge nothing until then. The Mac tests take about 20 minutes:

   ```sh
   gh workflow run release.yml --ref main -f publish=true
   gh run watch <run> --exit-status
   ```

7. Check the release, install it, and check that `kuma version` prints the number and "No newer release exists.":

   ```sh
   gh release verify v0.2.0 --repo mmedum/kuma
   cargo install --git https://github.com/mmedum/kuma --tag v0.2.0 --locked
   kuma version
   ```

## When a run fails

- Before the job `publish`, no release and no tag exists, and the number stays free. The programs of a run are no secret: anyone with an account on GitHub can download them from it.
- When GitHub had no free machine, run the rest again with `gh run rerun <run> --failed`, unless a higher release came out since. Fix anything else in a pull request, and start a new run.
- When a workflow file on `main` changed during the run, start a new run too, because GitHub then refuses to publish the older commit.
- In the job `publish`, look first with `gh release view v0.2.0 --repo mmedum/kuma`. A draft is not public, and a new run replaces it. A published release stays as it is.
- A published release with a fault gets no other files. Make a release with a higher number.

## The setting on GitHub

Immutable releases lock the files and the tag of each published release. No file here can hold this setting. Turn it on once:

```sh
gh api --method PUT repos/mmedum/kuma/immutable-releases
```

A run without `-f publish=true` tests and builds everything, the Mac programs too, and publishes nothing.
