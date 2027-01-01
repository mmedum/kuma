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
- Say "show me what Kuma holds", and Claude opens the whole store in your browser, with a list, a search and the links between the pages.
- Say "remember this", "forget this" or "wrap up" when you want to be sure.

## Set up

You need [git](https://git-scm.com) with [your name and email](docs/setup.md#tell-git-who-you-are), [Rust](https://rustup.rs) 1.100 or later and Claude Code. Kuma runs on Linux, macOS and Windows.
[The setup page](docs/setup.md) holds the notes for each system, and the way without Rust.

1. Install `kuma` and [rumdl](https://github.com/rvben/rumdl), which checks the markdown. This can take several minutes:

   ```sh
   cargo install --git https://github.com/mmedum/kuma --locked
   cargo install rumdl --locked
   ```

2. Install [betterleaks 2.0.3](https://github.com/betterleaks/betterleaks/releases/tag/v2.0.3), which finds keys and tokens before they are saved. Kuma accepts only this version. [The command for your system](docs/setup.md#install-betterleaks).

3. Create your store in `~/.local/share/kuma`, and check it. Write your own first name for `Sam`, because Claude calls you by it on the pages. Without `--name`, Claude writes "the owner". To change it later, tell Claude. The check ends with "0 errors", and the last command prints a version:

   ```sh
   kuma init --name Sam
   kuma check
   rumdl --version
   ```

4. Install the plugin, which tells Claude how to use Kuma:

   ```sh
   claude plugin marketplace add mmedum/kuma
   claude plugin install kuma@kuma
   ```

5. Let Claude use the store without a question each time. Ask Claude Code to add this block to `~/.claude/settings.json` and to keep what the file holds. Look at the change before you allow it. [What the block allows, and the lines for Windows](docs/setup.md#the-permission-block):

   ```json
   {
     "permissions": {
       "additionalDirectories": ["~/.local/share/kuma"],
       "allow": [
         "Edit(~/.local/share/kuma/**)",
         "Read(~/.claude/plugins/cache/kuma/**)",
         "Bash(kuma check *)",
         "Bash(kuma health *)",
         "Bash(kuma kinds *)",
         "Bash(kuma links *)",
         "Bash(kuma list *)",
         "Bash(kuma new *)",
         "Bash(kuma path *)",
         "Bash(kuma save *)",
         "Bash(kuma start *)",
         "Bash(kuma sync *)",
         "Bash(kuma version *)",
         "Bash(kuma view *)"
       ],
       "ask": ["Bash(kuma *--loosen*)", "Bash(kuma *--store*)"]
     }
   }
   ```

6. Start a new session, and tell Claude something worth keeping. Claude says that it saved it. Then say "show me what Kuma holds". When Claude does not know Kuma, look for `kuma@kuma` in `claude plugin list`.

## Backup

The store stays on your machine until you connect it to a repository somewhere else.
Create an empty **private** repository, for example on GitHub, without a README, a license or a `.gitignore`.
Git must [remember your login](https://docs.github.com/en/get-started/git-basics/caching-your-github-credentials-in-git) for it, because each save goes there without a question.
Then send the store there once:

```sh
git -C "$(kuma path)" remote add origin <address>
git -C "$(kuma path)" push --set-upstream origin HEAD
```

From then on, each save goes there too.

## What is private

- The store holds plain text without encryption. Everyone who can read the folder or its remote can read it.
- What Claude reads from the store goes to the provider of the model, such as Anthropic, like the rest of your session.
- Kuma refuses the keys and tokens of known services in text, and cannot look into a PDF or a photo. It does not recognize an ordinary password, so do not hand one over.
- "Forget this" deletes a text from the pages. The git history still holds it.
- Once a day, a session asks GitHub whether a newer release exists, and sends nothing about your store. [You can turn that off](docs/setup.md#turn-off-the-daily-question-to-github).

[The security page](docs/security.md) lists the limits.

## Learn more

- [Setup](docs/setup.md): notes for each system, a store that exists, another folder, and the way without Rust.
- [Commands](docs/commands.md): every command, with its options and examples.
- [Architecture](docs/architecture.md) and [decisions](docs/decisions.md): how Kuma works, and why. Details stand in [the format of a store](docs/format.md) and [saving and joining](docs/sync.md).
- [Kinds](kinds/README.md): how to change the kinds of pages, or add your own.
- [Changelog](CHANGELOG.md): what changed.
- [Contributing](CONTRIBUTING.md): bug reports are welcome. [Report a vulnerability](SECURITY.md) privately.

Claude tells you when a newer release exists, and offers the update. Update the plugin with `claude plugin marketplace update kuma` and `claude plugin update kuma@kuma`.

Kuma has the [Apache-2.0](LICENSE) license.
