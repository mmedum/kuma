# The gates for the kuma program.
# `just check` needs the Rust toolchain, rumdl, tombi and betterleaks. `just ci` needs every tool.

set shell := ["sh", "-eu", "-c"]

export CARGO_BUILD_WARNINGS := "deny"
export RUSTDOCFLAGS := "-D warnings"

# List the recipes.
default:
    @just --list

# Run the gates that need the Rust toolchain, rumdl, tombi and betterleaks.
check: hooks fmt lint test doc markdown toml

# Turn on the pre-commit hook in .githooks/ for this clone and its worktrees.
setup:
    git config core.hooksPath .githooks

# Warn when the pre-commit hook is off, because git does not copy the setting with a clone.
hooks:
    @if [ "$(git config --get core.hooksPath)" != ".githooks" ]; then echo "warning: the pre-commit hook is off; run 'just setup'" >&2; fi

# Run every gate, as the code workflow does.
ci: check browser okf typos workflows deny

# Check the formatting of the Rust code.
fmt:
    cargo fmt --all --check

# Lint the Rust code.
lint:
    cargo clippy --workspace --all-targets --all-features --locked

# Run the unit, integration and doc tests.
test:
    cargo test --workspace --all-features --locked

# Read the page of `kuma view` in a browser. Needs Chromium or Chrome.
browser:
    cargo test --test view --locked -- --ignored

# Write docs/commands.md from the help of the program.
commands:
    KUMA_WRITE_DOCS=1 cargo test --lib the_command_page --locked

# Build the documentation.
doc:
    cargo doc --workspace --no-deps --document-private-items --locked

# Lint the markdown files and the links between them.
markdown:
    rumdl check --no-cache --deny-config-warnings .

# Check the formatting and the syntax of the TOML files.
# --error-on-warnings also fails when tombi cannot fetch a schema, so this needs the network.
toml:
    tombi format --check --error-on-warnings
    tombi lint --error-on-warnings

# Check a made-up store with the official checker of the Open Knowledge Format. Needs uv and the network.
okf:
    cargo build --locked
    .github/scripts/check-okf.sh target/debug/kuma

# Check the spelling in the program and its setup.
typos:
    typos

# Lint the workflow files.
workflows:
    actionlint

# Check the dependencies for advisories, duplicates and unknown sources.
deny:
    cargo deny check advisories bans sources
