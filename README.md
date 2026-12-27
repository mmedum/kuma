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

Behind this stands a page, `decisions/2026-12-27-larch-boards-for-the-shed.md`. This is a part of it:

```markdown
## Decision

The shed gets larch boards.

## Options rejected

- Oak: it costs twice as much.
```

- Hand Claude a file of up to 50 MiB, and Kuma keeps it unchanged beside Claude's notes. Of a web page, it keeps the text.
- A fact or a decision that Claude only guesses, or takes from a mail or a web page, waits for your yes. Until then Claude marks it as open.
- Claude also writes pages about a topic. Their text links to what it rests on, and counts as a summary, not as a fact.
- Say "remember this", "forget this" or "wrap up" when you want to be sure.

## Set up

You need [git](https://git-scm.com), [Rust](https://rustup.rs) and Claude Code. Kuma runs on Linux, macOS and Windows.
Git writes your name and email into each save. When you never gave them to git, do it once:

```sh
git config --global user.name "Jane Doe"
git config --global user.email jane@example.com
```

1. Install `kuma` and [rumdl](https://github.com/rvben/rumdl) 0.2.72 or later, which checks the markdown. The second command can take several minutes:

   ```sh
   cargo install --git https://github.com/mmedum/kuma --locked
   cargo install rumdl --locked
   ```

2. Install [betterleaks 2.0.3](https://github.com/betterleaks/betterleaks/releases/tag/v2.0.3), which finds keys and tokens before they are saved. Kuma accepts only this version.
   Download the file for your system, such as `darwin_arm64` for a Mac with an Apple chip, `linux_x64` or `windows_x64`.
   Unpack it, and move the program `betterleaks` to the folder `.cargo/bin` in your home folder, where Rust also put `kuma`.
   With `pdftotext` of [Poppler](https://poppler.freedesktop.org), which you can leave out, Kuma also compares notes with a PDF.

3. Create your store, in `~/.local/share/kuma`, and check it. The check ends with "0 errors", or names a program that is missing:

   ```sh
   kuma init
   kuma check
   ```

4. Install the plugin, which tells Claude how to use Kuma:

   ```sh
   claude plugin marketplace add mmedum/kuma
   claude plugin install kuma@kuma
   ```

5. Add these lines to `~/.claude/settings.json`, the settings of Claude Code in your home folder. The file exists already: keep what it holds, and put the part `"permissions"` inside its outer braces. When it has such a part already, add the lines to its lists. They let Claude use the store from every folder without a question each time. When your store is in another folder, write its path in both places:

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

   On Windows, add each `Bash` line a second time with `PowerShell`, such as `"PowerShell(kuma check *)"`. The `ask` line opens a dialog before Claude loosens the rules for passwords and keys. Do not allow `curl` here, because it can send your store to any address. Claude Code then asks before Claude downloads a web page.

6. Start a new session, and tell Claude something worth keeping.

When a [release of `kuma`](https://github.com/mmedum/kuma/releases) exists, you can do without Rust: download `kuma` there and rumdl from [its releases](https://github.com/rvben/rumdl/releases), and put both in a folder on your `PATH`. macOS and Windows warn about `kuma`, because it is not signed for them. On macOS, allow it under Privacy & Security in the system settings.
`gh attestation verify <file> --repo mmedum/kuma` checks that the file comes from this repository.

## Backup and other machines

The store stays on your machine until you connect it to a repository somewhere else.
Create an empty **private** repository, for example on GitHub. Put its address in the place of `<address>`, and send the store there once:

```sh
cd ~/.local/share/kuma
git remote add origin <address>
git push --set-upstream origin HEAD
```

From then on, each save goes there too. On another machine, do the steps above with this in the place of `kuma init`. In PowerShell, write `$HOME` for `~`:

```sh
git clone --branch main <address> ~/.local/share/kuma
kuma use ~/.local/share/kuma
```

Kuma joins what you save on several machines. When two changes contradict each other, Claude asks you which one stays.
Cloud sessions of Claude Code do not reach the store, because it is on your machine.

## What is private

- The store holds plain text without encryption. Everyone who can read the folder or its remote can read it.
- What Claude reads from the store goes to the provider of the model, such as Anthropic, like the rest of your session.
- Kuma refuses the passwords and keys that it recognizes, and it does not recognize all of them.
- "Forget this" deletes a text from the pages. The git history still holds it.
- Once a day, a session asks GitHub whether a newer release exists. GitHub sees your network address, and nothing about your store. To turn that off, write the line `look_for_releases = false` into the file `~/.config/kuma/config.toml`, and create it when it does not exist.

[The security page](docs/security.md) lists the limits.

## Learn more

- [Commands](docs/commands.md): every command, with its options and examples.
- [Architecture](docs/architecture.md) and [decisions](docs/decisions.md): how Kuma works, and why.
- [Kinds](kinds/README.md): how to change the kinds of pages, or add your own.
- [Changelog](CHANGELOG.md): what changed.
- [Contributing](CONTRIBUTING.md): bug reports are welcome. [Report a vulnerability](SECURITY.md) privately.

Claude tells you when a newer release exists, and offers the update. Update the plugin with `claude plugin marketplace update kuma` and `claude plugin update kuma@kuma`.

Kuma has the [Apache-2.0](LICENSE) license.
