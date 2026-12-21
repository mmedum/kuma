# Kuma: security

The store holds what one person, the owner, wants Claude to remember, so it is private data.
This document states what the store must not hold, where Kuma trusts something outside itself, and what Kuma does not protect.
To report a vulnerability, follow [SECURITY.md](../SECURITY.md).

## What is too sensitive

| Group | Content | Rule |
|---|---|---|
| Never | Passwords, keys and tokens; account, card and identity numbers | The never rules of `kuma check`, at the levels that the store sets: keys and tokens, a password after its cue word, card numbers, IBANs and national identity numbers. |
| Normal | Everything else | The other rules of [the architecture](architecture.md) apply. |

The store holds no secret, only a reference to where it is kept, such as "in the password manager under X".

## The never rules

| Category | Rules | Default level |
|---|---|---|
| `secrets` | The rules of Betterleaks for the keys and tokens of named services, and Kuma's own rule for a password | `block` |
| `personal_numbers` | Kuma's own rules for card numbers, IBANs and national identity numbers | `warn` |

- A level is `block`, `warn` or `off`. `block` refuses the save, `warn` shows the finding and lets the save go ahead, and `off` skips the category. The owner sets the levels in `.kuma.toml` (D-18).
- `kuma` runs the `betterleaks` command at one pinned version, on copies of the files under neutral names, with no environment variable but `PATH` (D-19).
- Three rules of Betterleaks are left out because they match ordinary prose: `generic-api-key`, `generic-username` and `generic-password`.
- A missing `betterleaks`, another version, other rules than its built-in ones, an error or an unfinished scan stops the check, so nothing is saved. With `secrets = "off"`, `kuma` does not run `betterleaks`.
- Kuma's password rule finds a cue word followed by `:`, `=`, `is` or `er` and one word of 4 or more characters with a digit or a symbol, such as "Wifi password is Sommer2024!". The cue words are password, passwd, pwd, pw, passphrase, adgangskode, kodeord, pin and pinkode; after pin or pinkode, the word is 4 to 8 digits. Other forms rest on Claude's judgment.
- The national identity numbers are the Danish CPR number, the Swedish personnummer, the Norwegian fødselsnummer, the Finnish henkilötunnus, the US Social Security number, the UK National Insurance number and the German tax ID. Each must pass the checks of its number, such as a date, a check digit, letter rules or excluded ranges, so that ordinary numbers rarely match.
- A false alarm is allowed by adding the SHA-256 of the matched text to `allowed` under `[never]`. The hash allows that text in every file and under every rule. A card, IBAN or national identity number is hashed without its spaces and dashes. A line carries no marker that turns a rule off (D-20).
- A finding names the rule and the line, and never repeats the matched text. Any other finding of the same check, and any message of rumdl, that would repeat it leaves its text out. rumdl quotes the text of a file, so its findings in a file with a secret or a personal number always show only the place and the rule.
- A finding prints the SHA-256 of the matched text, so that the owner can allow a false alarm. The hash of a short number, such as a PIN or an identity number, can be reversed by trying every number. An allowed hash stays in `.kuma.toml` after the text is deleted, so remove it there too; the git history keeps both.

Claude changes neither a level nor the allowance list without the owner's yes, and a hook in the store enforces part of that (D-32).
The hook refuses a commit that lowers a level in `[never]` or adds to the allowance list, unless the commit runs through `kuma save --confirm`.
A change that makes a rule stricter needs no guard.
It checks the whole store again, and the same commit fixes the old findings.
The hook guards against a mistake, not against an agent that sets out to get around it.

## What Kuma trusts

| Boundary | What crosses it | What Kuma does |
|---|---|---|
| Outside content to the store | Text from mail, documents and the web that a session read | The never rules check the files that a save or a commit stores, hidden files included. The field `origin` and the source of a dated line say where a text came from, as Claude wrote them. |
| The store to its remote and its clones | Every item, with its whole history | `kuma` pushes to the remote that the owner set. It does not check that the remote is private. |
| The remote to the store | The commits of other clones | Nothing. A pull checks no commit, so another clone can also loosen the never rules. `kuma check` reads the files on disk, at the levels that the store sets, and not the history. |
| The settings of the store to rumdl | The markdown rules in `.rumdl.toml` | `kuma` follows them, but lets them run no command and set no output format. With `extends`, they can load a settings file from outside the store. |
| The environment to `kuma edit` | The editor in `VISUAL` or `EDITOR` | `kuma` runs that text as a shell command. |
| The store to the provider of the model | Every item that a session reads | Nothing. What a session reads is sent to the provider. |
| `kuma` to other commands | The files of the store | `kuma` runs `git`, `rumdl` and `betterleaks` from `PATH`. It checks the version and the rules of `betterleaks` only. |
| The program to its public repository | Code, docs and examples | The repository holds nothing about any user. Tests use made-up people and fake tokens. |

`kuma` opens no network connection itself; git makes the pull and the push.

## What Kuma does not protect

- Nothing proves that a "remember this" came from the owner and not from outside content that the session read.
- Only part of the "never" group has patterns.
- The never rules do not read a raw file that holds no text, such as a PDF, a photo or a recording, or a hidden file with a zero byte, unless that file is UTF-16 with a byte order mark.
- The never rules read no UTF-16 text without a byte order mark. They read only the content of a file, not its name, which also goes into the commit message.
- The never rules report one number of each type on a line, and an allowed first number hides the next one.
- When `kuma` cannot read `.kuma.toml`, the never rules cannot run, and the error can quote the file. `kuma kinds`, and a check that does not name a kind file, can quote that kind file too.
- The pre-commit hook is local to a clone, and `git commit --no-verify`, `git merge` and `git cherry-pick` skip it.
- The files of the store are not encrypted. Anyone who can read the folder, a clone or the remote can read the memory.
- A deleted text stays in the git history; see [Forgetting and removing](architecture.md#forgetting-and-removing).

A secret that reached a commit is compromised.
Change it at the service that issued it, because deleting it from the store does not remove it from the history.
