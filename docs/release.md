# Release kuma

A release is a version number in `Cargo.toml`, a part in the changelog and a tag such as `v0.2.0` on GitHub.
Every machine compares its number with these tags (D-52), so never move or delete a tag.

1. Choose the number with [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Below 1.0.0, raise the second number when an owner has to act, such as for a changed command, and the third one otherwise.

2. On a branch, set `version` in `Cargo.toml` and run `cargo check`, which also changes `Cargo.lock`.

3. In `CHANGELOG.md`, put the heading `## [0.2.0] - YYYY-MM-DD` under `## [Unreleased]`, above the entries of the release. Point its link to `https://github.com/mmedum/kuma/releases/tag/v0.2.0`.

   For the first release, also name the supported version in `SECURITY.md`, which says that `kuma` has no release.

4. Open a pull request, and merge it after the owner's yes.

5. Tag the merge, and publish the part of the changelog as the notes:

   ```sh
   git switch main && git pull --ff-only
   git tag -a v0.2.0 -m "kuma 0.2.0"
   git push origin v0.2.0
   gh release create v0.2.0 --verify-tag --title "kuma 0.2.0" --notes-file <file>
   ```

6. Install it, and check that `kuma version` prints the number and "No newer release exists.":

   ```sh
   cargo install --git https://github.com/mmedum/kuma --tag v0.2.0 --locked
   kuma version
   ```
