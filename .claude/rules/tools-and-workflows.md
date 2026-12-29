---
paths:
  - ".github/**"
  - "justfile"
  - "Cargo.toml"
  - "rust-toolchain.toml"
  - "src/check/betterleaks.rs"
---

# Tools and workflows

- A workflow installs each tool at a pinned version, and `.github/scripts/install-pinned.sh` also verifies a SHA-256 checksum.
  `.github/scripts/install-checkers.sh` holds the versions of rumdl and betterleaks for every system.
- Actions are pinned by commit hash, so a version bump changes the hash and the comment beside it.
- When you raise the version of an action or a tool, read its release notes first, and name in the pull request what changes for this repository.
- `kuma check` calls the `betterleaks` command at the version that `src/check/betterleaks.rs` pins (D-19).
  Raise `VERSION` and `RULES_HASH` there together with the versions and checksums in `.github/scripts/install-checkers.sh`.
- `rust-toolchain.toml` names the stable channel, and CI updates to the latest stable Rust before it runs.
- `rust-version` in `Cargo.toml` is the oldest Rust that may build `kuma`. Raise it only when the code needs a newer one.
