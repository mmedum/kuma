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

You need [git](https://git-scm.com), [Rust](https://rustup.rs) and Claude Code. Kuma runs on Linux, macOS and Windows. In PowerShell, write `$HOME` for `~` in each command.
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
   Unpack it, and move the program `betterleaks`, on Windows `betterleaks.exe`, to the folder `.cargo/bin` in your home folder, where Rust also put `kuma`. A file manager can hide that folder, because its name starts with a period.
   When macOS blocks the program, allow it under Privacy & Security in the system settings.
   With `pdftotext` of [Poppler](https://poppler.freedesktop.org), which you can leave out, Kuma also compares notes with a PDF.

3. Create your store, in `~/.local/share/kuma`, and check it. The check ends with "0 errors", and the last command prints a version. When a program is missing, the message names it:

   ```sh
   kuma init
   kuma check
   rumdl --version
   ```

4. Install the plugin, which tells Claude how to use Kuma:

   ```sh
   claude plugin marketplace add mmedum/kuma
   claude plugin install kuma@kuma
   ```

5. Let Claude use the store from every folder without a question each time. Copy this block, and ask Claude Code to add it to `~/.claude/settings.json` and to keep what the file holds. Look at the change before you allow it:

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

   On Windows, add each `Bash` line a second time with `PowerShell`, such as `"PowerShell(kuma check *)"`. The `ask` line opens a dialog before Claude loosens the rules for passwords and keys. Do not allow `curl` here, because it can send your store to any address.

6. Start a new session, and tell Claude something worth keeping.

To keep the store in another folder, run `kuma init ~/brain` in step 3, and write `~/brain` wherever this page says `~/.local/share/kuma`.

When a [release of `kuma`](https://github.com/mmedum/kuma/releases) exists, you can do without Rust: download `kuma` there and rumdl from [its releases](https://github.com/rvben/rumdl/releases), and put them and betterleaks in a folder on your `PATH`. macOS and Windows warn about `kuma`, because it is not signed for them.
`gh attestation verify <file> --repo mmedum/kuma` checks that a downloaded file comes from this repository. Name the file as you downloaded it, before you unpack it.

## Backup and other machines

The store stays on your machine until you connect it to a repository somewhere else.
Create an empty **private** repository, for example on GitHub. Put its address in the place of `<address>`, and send the store there once:

```sh
git -C "$(kuma path)" remote add origin <address>
git -C "$(kuma path)" push --set-upstream origin HEAD
```

From then on, each save goes there too. Git must remember your login, because Kuma cannot ask for it. When a save does not get there, it stays on your machine, and the next save sends it. On another machine, do the steps above with this in the place of `kuma init`:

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
- Once a day, a session asks GitHub whether a newer release exists. GitHub sees your network address and the version and language of your git, and nothing about your store. The same happens when you ask Claude whether Kuma is up to date. To turn the daily question off, write the line `look_for_releases = false` into the file `~/.config/kuma/config.toml`, and create it when it does not exist.

[The security page](docs/security.md) lists the limits.

## Learn more

- [Commands](docs/commands.md): every command, with its options and examples.
- [Architecture](docs/architecture.md) and [decisions](docs/decisions.md): how Kuma works, and why.
- [Kinds](kinds/README.md): how to change the kinds of pages, or add your own.
- [Changelog](CHANGELOG.md): what changed.
- [Contributing](CONTRIBUTING.md): bug reports are welcome. [Report a vulnerability](SECURITY.md) privately.

Claude tells you when a newer release exists, and offers the update. Update the plugin with `claude plugin marketplace update kuma` and `claude plugin update kuma@kuma`.

Kuma has the [Apache-2.0](LICENSE) license.
