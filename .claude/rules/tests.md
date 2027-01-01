---
paths:
  - "tests/**"
  - "src/**/*.rs"
---

# Tests

- Each rule of `kuma check` has a test in `tests/check.rs` that breaks one valid store minimally and expects exactly one finding.
  The valid store itself must pass with no finding, so every rule has an accepted input and a rejected one.
- A test file takes its folder, its way to start a program and the reading of a run from `tests/common/mod.rs`, which clears the environment and sets what the next three rules ask for. `tests/platforms.rs` has its own, because Windows needs most of its environment.
- A test that runs the `kuma` binary clears the environment, passes `--store` or sets `HOME` to a folder of its own, so that a developer's own store and settings never take part.
- A test of a command that can look for a release sets `GIT_ALLOW_PROTOCOL=file:ssh`, so that no test asks GitHub.
- A test that commits sets a git identity in the environment, because the cleared environment has none. This also keeps a developer's commit signing out.
- CI runs every test on Linux and macOS. On Windows it runs the unit tests and `tests/platforms.rs`, because the other test files need Unix.
