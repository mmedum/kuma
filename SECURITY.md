# Security policy

## Report a vulnerability

Report it privately through [GitHub's form for this repository](https://github.com/mmedum/kuma/security/advisories/new).
Do not open a public issue for it.

Include the version or the commit of `kuma`, the steps that show the problem, and what an attacker gains.
Use a made-up store and fake tokens: never send the content of your own store or a real secret.

## What counts

- `kuma` saves a secret that a rule at the level `block` finds.
- `kuma` prints the text of a secret that it found.
- A file in a store makes `kuma` run a command, or read or write outside the store. Known exceptions are the `extends` key of `.rumdl.toml`, a settings file of rumdl that is a symlink, and the git settings of a folder that somebody else made.

A secret in a form that no rule knows is an ordinary bug: open an issue with a fake example.
[docs/security.md](docs/security.md) lists the known limits.

## Supported versions

Only the newest release is supported. A fix goes to the `main` branch and into the next release.
