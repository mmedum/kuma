# Kuma

Kuma stores what you tell Claude, and finds it again in a later session.
It is for people who use [Claude Code](https://code.claude.com/docs). You talk to Claude as usual, and Claude runs the `kuma` commands.

Everything lies in a folder on your machine: markdown files that you can read, in a private git repository with its whole history.
People, projects, decisions, facts, documents and web pages each get a file, and links connect them.

## What it looks like

You mention something while you work:

> **You:** The shed gets larch boards. Oak costs twice as much. Ann Lee delivers them on January 10.
>
> **Claude:** Larch it is. I saved the decision with its reason, and Ann's delivery on January 10.

A week later, in another session and another folder:

> **You:** Why did we not take oak again?
>
> **Claude:** Oak costs twice as much, so you chose larch on December 27. Ann Lee delivers the boards on January 10.

Behind this stands a page such as `decisions/2026-12-27-larch-boards-for-the-shed.md`:

```markdown
## Decision

The shed gets larch boards.

## Options rejected

- Oak: it costs twice as much.
```

- Hand Claude a file, and Kuma keeps it unchanged beside Claude's notes. Of a web page, it keeps the text.
- What Claude only guesses, or reads in a mail or on a web page, is marked as such until you say yes.
- Say "remember this", "forget this" or "wrap up" when you want to be sure.

## Set up

You need [git](https://git-scm.com) with your name and email, [Rust](https://rustup.rs) and Claude Code. Kuma runs on Linux, macOS and Windows.

1. Install `kuma` and [rumdl](https://github.com/rvben/rumdl) 0.2.72 or later, which checks the markdown:

   ```sh
   cargo install --git https://github.com/mmedum/kuma --locked
   cargo install rumdl --locked
   ```

2. Download [betterleaks 2.0.3](https://github.com/betterleaks/betterleaks/releases/tag/v2.0.3), and put the program in a folder on your `PATH`. It finds passwords and keys before they are saved, and Kuma accepts only this version.
   With `pdftotext` of [Poppler](https://poppler.freedesktop.org), which you can leave out, Kuma also compares notes with a PDF.

3. Create your store, in `~/.local/share/kuma`:

   ```sh
   kuma init
   ```

4. Install the plugin, which tells Claude how to use Kuma:

   ```sh
   claude plugin marketplace add mmedum/kuma
   claude plugin install kuma@kuma
   ```

5. Add these lines to `~/.claude/settings.json`. They let Claude use the store from every folder without a question each time:

   ```json
   {
     "permissions": {
       "additionalDirectories": ["~/.local/share/kuma"],
       "allow": [
         "Edit(~/.local/share/kuma/**)",
         "Bash(kuma check *)",
         "Bash(kuma health *)",
         "Bash(kuma kinds *)",
         "Bash(kuma links *)",
         "Bash(kuma list *)",
         "Bash(kuma log *)",
         "Bash(kuma new *)",
         "Bash(kuma path *)",
         "Bash(kuma save *)",
         "Bash(kuma start *)",
         "Bash(kuma sync *)",
         "Bash(kuma version *)"
       ],
       "ask": ["Bash(kuma *--loosen*)"]
     }
   }
   ```

   On Windows, add each `Bash` line a second time with `PowerShell`. Leave `curl` out, because it can send your store to any address.

6. Start a new session, and tell Claude something worth keeping.

Without Rust, download `kuma` from the [releases](https://github.com/mmedum/kuma/releases). macOS and Windows warn about it, because it is not signed.
`gh attestation verify <file> --repo mmedum/kuma` checks that the file comes from this repository.

## Backup and other machines

The store stays on your machine until you give it a remote.
Create an empty **private** repository, for example on GitHub, and push the store to it once:

```sh
cd ~/.local/share/kuma
git remote add origin <address>
git push --set-upstream origin HEAD
```

From then on, each save pushes. On another machine, do the steps above with this in the place of `kuma init`:

```sh
git clone <address> ~/.local/share/kuma
kuma use ~/.local/share/kuma
```

Kuma joins what you save on several machines. When both changed the same line, Claude asks you which one stays.
Cloud sessions of Claude Code do not reach the store, because it is on your machine.

## What is private

- The store holds plain text without encryption. Everyone who can read the folder or its remote can read it.
- What Claude reads from the store goes to the provider of the model, such as Anthropic, like the rest of your session.
- Kuma refuses the passwords and keys that it recognizes, and it does not recognize all of them.
- "Forget this" deletes a text from the pages. The git history still holds it.
- Once a day, Kuma asks GitHub whether a newer release exists. The question says nothing about you or your store. Write `look_for_releases = false` into `~/.config/kuma/config.toml` to turn it off.

[The security page](docs/security.md) lists the limits.

## Learn more

- [Commands](docs/commands.md): every command, with its options and examples.
- [Architecture](docs/architecture.md) and [decisions](docs/decisions.md): how Kuma works, and why.
- [Kinds](kinds/README.md): how to change the kinds of pages, or add your own.
- [Changelog](CHANGELOG.md): what changed.
- [Contributing](CONTRIBUTING.md): bug reports are welcome. [Report a vulnerability](SECURITY.md) privately.

Claude tells you when a newer release exists, and offers the update. Update the plugin with `claude plugin marketplace update kuma` and `claude plugin update kuma@kuma`.

Kuma has the [Apache-2.0](LICENSE) license.
