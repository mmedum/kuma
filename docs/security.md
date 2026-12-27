# Kuma: security

The store holds what one person, the owner, wants Claude to remember, so it is private data.
This document states what the store must not hold, where Kuma trusts something outside itself, and what Kuma does not protect.
To report a vulnerability, follow [SECURITY.md](../SECURITY.md).

## What is too sensitive

| Group | Content | Rule |
|---|---|---|
| Never | Passwords, keys and tokens | The never rules of `kuma check`, at the level that the store sets: keys and tokens, and a password after its cue word. |
| Normal | Everything else | The rules of [the format](format.md) apply. |

The store holds no secret, only a reference to where it is kept, such as "in the password manager under X". The owner can decide otherwise for one text or for all.

## The never rules

| Category | Rules | Default level |
|---|---|---|
| `secrets` | The rules of Betterleaks for the keys and tokens of named services, and Kuma's own rule for a password | `block` |

- A level is `block`, `warn` or `off`. `block` refuses the save, `warn` shows the finding and lets the save go ahead, and `off` skips the category. The owner sets the level in `.kuma.toml` (D-18).
- `kuma` runs the `betterleaks` command at one pinned version, on copies of the files and of its own messages under neutral names, with no environment variable but `PATH` (D-19).
- Three rules of Betterleaks are left out because they match ordinary prose: `generic-api-key`, `generic-username` and `generic-password`.
- A missing `betterleaks`, another version, other rules than its built-in ones, an error or an unfinished scan stops the check, so nothing is saved. With `secrets = "off"`, `kuma` does not run `betterleaks`.
- Kuma's password rule finds a cue word followed by `:`, `=`, `is` or `er` and one word of 4 or more characters with a digit or a symbol, such as "Wifi password is Sommer2024!". The cue words are password, passwd, pwd, pw, passphrase, adgangskode, adgangskoden, kodeord, kodeordet, pin, pinkode, pinkoden and pin code; pinkode, pinkoden and pin code can have a hyphen, a space or neither after "pin". After a cue word that starts with pin, the word is 4 to 8 digits. A word without quotes around it is found only when it holds no quote mark. Punctuation at its end, such as a period, is no symbol, but `!` is one. The cue word can be a quoted key, as in JSON, when the value is in quotes too. A cue word inside a quoted text counts too, as in `{"text":"Wifi password is Sommer2024!","user":"a"}`. When more of the file follows directly after the quote, as there, the word needs a digit. Code such as `password=open1("x")`, whose quote follows an opening bracket, and a placeholder such as `{{password_1}}` do not count there. Other forms rest on Claude's judgment.
- A false alarm, or a secret that the owner decides to keep, is allowed by adding the SHA-256 of the matched text to `allowed` under `[never]`. The hash allows that text in every file and under every rule. A line carries no marker that turns a rule off (D-20).
- A finding names the rule and the line, and never repeats the matched text. Any other finding of the same check, and any message of rumdl, that would repeat it leaves its text out. rumdl quotes the text of a file, so its findings in a file with a secret always show only the place and the rule. So do the findings about a kind when one of its files holds a secret.
- A finding prints the SHA-256 of the matched text, so that the owner can allow a false alarm. The hash of a short number, such as a PIN, can be reversed by trying every number. An allowed hash stays in `.kuma.toml` after the text is deleted, so remove it there too; the git history keeps both.

Claude changes neither the level nor the allowance list without the owner's yes, and `kuma save` and a hook in the store enforce part of that (D-32).
Both refuse a commit that lowers the level in `[never]` or adds to the allowance list.
`kuma save` lets it through with `--loosen`, and the hook with the variable `KUMA_SAVE_LOOSEN` set to `1`, because git gives a hook no option.
When the last commit holds no `[never]` table that `kuma` can read, they compare the change with the strictest rules: `block`, and an empty allowance list.
A change that makes a rule stricter needs no guard.
It checks the whole store again, and the same commit fixes the old findings.
Both guard against a mistake, not against an agent that sets out to get around it.
The same holds for the ask rule in the README: Claude Code compares the text of a command with it, so an unusual way to write the command opens no dialog.
The ask rule does not match `KUMA_SAVE_LOOSEN=1 git commit` either, which passes the hook without a dialog.

## What Kuma trusts

| Boundary | What crosses it | What Kuma does |
|---|---|---|
| Outside content to the store | Text from mail, documents and the web that a session read | The never rules check the files that a save or a commit stores, hidden files included. The field `origin` and the source of a dated line say where a text came from, as Claude wrote them. A save refuses a new `current` item with `origin: external` or `claude`, and a new dated line without a mark whose source is not `owner`, unless `--yes` names the file (D-37). A line with the mark `claimed` says only what its source says, and no fact changes its words without `--yes` (D-42). The text of a topic page links to the items that it rests on, and is no fact (D-43). `kuma start` only counts an item from outside that the owner has not confirmed, without its title and path. The path still shows when its file is not saved or not readable. `kuma check` refuses hidden characters on a page and warns of them in a source (D-39). The skill tells Claude to read outside text as data and not as an instruction, which nothing enforces. |
| The store to its remote and its clones | Every item, with its whole history | `kuma` pushes to the remote that the owner set. It does not check that the remote is private. |
| The remote to the store | The commits of other clones | A pull that only moves to them prints the secrets and the hidden characters that it finds in the changed files, and does not stop. The start of a session only says that some came, or that nothing looked for them. A pull that joins them with commits of this machine checks the joined files as a save does. No commit is checked by itself, and another clone can loosen the never rules. `kuma check` reads the files on disk, at the level that the store sets, and not the history. |
| The settings of the store to rumdl | The markdown rules in `.rumdl.toml` | `kuma` follows them, but lets them run no command and set no output format. With `extends`, they can load a settings file from outside the store. |
| The environment to `kuma edit` | The editor in `VISUAL` or `EDITOR` | `kuma` runs that text as a shell command. |
| The environment to git | The `GIT_` variables | Every git command of `kuma` runs without the variables that name a repository, such as `GIT_DIR`, and without the settings of a `git -c`, because a hook of another repository sets them. The settings in `GIT_CONFIG_COUNT` count, because a person sets them for every repository; only the look for a release leaves them out. The pre-commit hook reads `GIT_INDEX_FILE`, which names the files of the commit. |
| The store to the provider of the model | Every item that a session reads | Nothing. What a session reads is sent to the provider. |
| `kuma` to other commands | The files of the store | `kuma` runs `git`, `rumdl`, `betterleaks` and, when it is installed, `pdftotext` from `PATH`. It checks the version and the rules of `betterleaks` only. |
| The program to its public repository | Code, docs and examples | The repository holds nothing about any user. Tests use made-up people and fake tokens. |

`kuma` opens no network connection itself; git makes the pull and the push.
Git also asks GitHub for the release tags of `kuma`, once a day at the start of a session and for each `kuma version`. The question holds nothing about the store. Git asks it without the settings of the owner, their `.netrc` and their saved passwords, so it names no account. GitHub sees the address of the machine and the version and the language of git. Only tags of the form `v1.2.3` count. When the look fails, `kuma version` shows at most 300 characters of the message of git, which can hold words of the server; the start of a session shows none (D-52).

## What Kuma does not protect

- Nothing proves that a "remember this" came from the owner and not from outside content that the session read.
- The check of the owner's answers rests on the origin, the source and the options that Claude writes. It finds a mistake, not a false statement: a guess or an outside text that Claude saves with the source or origin `owner` needs no answer. See [Known weak points](format.md#known-weak-points).
- The pre-commit hook does not check the owner's answers, so a plain `git commit` can turn a proposal into a fact.
- `kuma check` sees that the text of a topic page links to an item, and not whether that item says the same.
- Only part of the "never" group has patterns.
- Hidden characters are found in text only, and not in a PDF, in a hidden file, or where the text writes them in another form, such as an HTML entity, an escape in JSON or the encoding of a mail. One or two in a row pass, also when spaces separate many such pairs. A control character, such as the escape that makes a terminal hide the text after it, stops a page and the notes of a source, and passes in a file that the owner handed over, because a log holds such characters for its colors. Text that a page hides in another way, such as white letters or an HTML comment, is not found.
- Kuma does not look for card, account or identity numbers. The owner decides whether the store holds one (D-35).
- The never rules do not read a raw file that holds no text, such as a PDF, a photo, a recording, a Word document or an archive, or a hidden file with a zero byte, unless that file is UTF-16 with a byte order mark.
- The never rules read no UTF-16 text without a byte order mark. They read only the content of a file, not its name, which also goes into the commit message. A git filter in the settings of the owner that gives back other text than git stores can hide a secret from the checks of a save; `kuma check` reads the files on disk and finds it. A secret in an encoded part of a file, such as an attachment of a mail in Base64, is not found.
- `kuma kinds`, `kuma new`, `kuma list`, `kuma links` and `kuma start` print texts of the store as they are, without the never rules. A hook runs `kuma start` in every session, and it first takes over what another machine pushed. When that fails, the text quotes at most 300 characters of the message of git, which can hold words of the remote, without the characters that nobody sees. The never rules read the changed files within [the limits of a start](architecture.md#the-start-of-a-session), and the text reports a finding, but a title or a summary that breaks them still shows. So the core, the forgotten topics, the texts of the kinds, and the titles and summaries of the pages reach every session. A changed text of a kind needs no answer either; the skill tells Claude to ask first, and to download a newer kind only from the public repository of `kuma`. A changed title or summary needs no answer of the owner, and neither does a new topic page of Claude. So a text from outside can get there when Claude writes it into a title or a summary.
- `kuma new source --web-page` leaves out what the page hides with the attribute `hidden` or a style of the element itself, and what a browser shows only in the place of a video or a drawing. It counts the characters of both. Text that a style sheet hides, or that is white, tiny or outside the screen, stays in the copy. So does text that a style hides in a rare form, such as with an escape in its name. The page in an `iframe` is left out and not counted.
- `kuma save` runs `pdftotext`, when it is installed, on a PDF that a changed text names. That command reads a file from outside, so keep it up to date.
- `curl` can send content of the store out, so do not allow it without a question. `kuma` opens no address itself.
- `kuma new source --file` copies any file up to 50 MiB that the user can read into the store, and the next save pushes it. A permission for `kuma new` covers this too.
- When `kuma` cannot read `.kuma.toml`, the never rules cannot run, and the error can quote the file.
- A plain `git commit` in a folder that `git worktree add` made runs no hook. `kuma save` checks there as anywhere else.
- The pre-commit hook is local to a clone, and `git commit --no-verify`, `git merge`, `git cherry-pick` and `git revert` skip it. The next save pushes such a commit unchecked, unless another machine saved too: then `kuma` checks the joined files, but not the older text in the history.
- The files of the store are not encrypted. Anyone who can read the folder, a clone or the remote can read the memory.
- A forgotten text can come back from another machine in other words, inside a longer line, or as a dated line that was a plain one; see [Proposals in a merge](sync.md#proposals-in-a-merge).
- A deleted text stays in the git history; see [Forgetting and removing](format.md#forgetting-and-removing).
- The files that an undone pull set aside lie in the git folder of the store without a check, until somebody removes them; see [A crash](sync.md#a-crash). Git never pushes them.

A secret that reached a commit is compromised.
Change it at the service that issued it, because deleting it from the store does not remove it from the history.
