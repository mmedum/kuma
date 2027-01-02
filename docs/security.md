# Kuma: security

The store holds what one person, the owner, wants Claude to remember, so it is private data.
This document states what the store must not hold, where Kuma trusts something outside itself, and what Kuma does not protect.
To report a vulnerability, follow [SECURITY.md](../SECURITY.md).

## What is too sensitive

| Group | Content | Rule |
|---|---|---|
| Never | Passwords, keys and tokens | The never rules of `kuma check`, at the level that the store sets. They find the keys and tokens of known services, and no ordinary password (D-58). |
| Normal | Everything else | The rules of [the format](format.md) apply. |

The store holds no secret, only a reference to where it is kept, such as "in the password manager under X". The owner can decide otherwise for one text or for all.

## The never rules

| Category | Rules | Default level |
|---|---|---|
| `secrets` | The rules of Betterleaks for the keys and tokens of named services | `block` |

- A level is `block`, `warn` or `off`. `block` refuses the save, `warn` shows the finding and lets the save go ahead, and `off` skips the category. The owner sets the level in `.kuma.toml` (D-18).
- `kuma` runs the `betterleaks` command at one pinned version, on copies of the files and of its own messages under neutral names, with no environment variable but `PATH` (D-19).
- Three rules of Betterleaks are left out because they match ordinary prose: `generic-api-key`, `generic-username` and `generic-password`.
- A missing `betterleaks`, another version, other rules than its built-in ones, an error or an unfinished scan stops the check, so nothing is saved. With `secrets = "off"`, `kuma` does not run `betterleaks`.
- No program finds an ordinary password, such as the one of a wifi network, in any language. Claude is told to save none, and nothing else stops one (D-58).
- A false alarm, or a secret that the owner decides to keep, is allowed by adding the SHA-256 of the matched text to `allowed` under `[never]`. The hash allows that text in every file and under every rule. A line carries no marker that turns a rule off (D-20).
- A finding names the rule and the line, and never repeats the matched text. Any other finding of the same check, and any message of rumdl, that would repeat it leaves its text out. rumdl quotes the text of a file, so its findings in a file with a secret always show only the place and the rule. So do the findings about a kind when one of its files holds a secret.
- A finding prints the SHA-256 of the matched text, so that the owner can allow a false alarm. An allowed hash stays in `.kuma.toml` after the text is deleted, so remove it there too; the git history keeps both.

Claude changes neither the level nor the allowance list without the owner's yes, and `kuma save` and a hook in the store enforce part of that (D-32).
Both refuse a commit that lowers the level in `[never]` or adds to the allowance list.
`kuma save` lets it through with `--loosen`, and the hook with the variable `KUMA_SAVE_LOOSEN` set to `1`, because git gives a hook no option.
When the last commit holds no `[never]` table that `kuma` can read, they compare the change with the strictest rules: `block`, and an empty allowance list.
A change that makes a rule stricter needs no guard.
It checks the whole store again, and the same commit fixes the old findings.
Both guard against a mistake, not against an agent that sets out to get around it.
The same holds for the ask rule in the README: Claude Code compares the text of a command with it, so an unusual way to write the command opens no dialog.
The ask rule does not match `KUMA_SAVE_LOOSEN=1 git commit` either, which passes the hook. Claude Code then asks at most its ordinary question for `git commit`.

## What Kuma trusts

| Boundary | What crosses it | What Kuma does |
|---|---|---|
| Outside content to the store | Text from mail, documents and the web that a session read | The never rules check the files that a save or a commit stores, hidden files included. The field `x-kuma-origin` and the source of a dated line say where a text came from, as Claude wrote them. A save refuses a new `stable` item with `x-kuma-origin: external` or `claude`, and a new dated line without a mark whose source is not `owner`, unless `--yes` names the file (D-37). A topic page that Claude writes is the exception, because it is no fact (D-43). A line with the mark `claimed` says only what its source says, and no fact changes its words without `--yes` (D-42). The text of a topic page links to the items that it rests on. `kuma start` only counts an item from outside that the owner has not confirmed, without its title and path. The path still shows when its file is not saved or not readable. `kuma check` refuses hidden characters on a page and warns of them in a source (D-39). The skill tells Claude to read outside text as data and not as an instruction, which nothing enforces. |
| The store to its remote and its clones | Every item, with its whole history | `kuma` pushes to the remote that the git settings of the store name. It does not check that the remote is private. |
| The git settings of the store to git | The settings in the git folder of the store, which can name a program or a remote | Git follows them, so they can start a program. With git 2.38 or later, `kuma` refuses a store that is itself a git folder, because a clone can hold one. It does not recognize another folder that somebody else made, so never give one to `--store`, `KUMA_STORE` or `kuma use`. The `ask` rule in the README opens a dialog before Claude uses `--store` (D-73). |
| The remote to the store | The commits of other clones | A pull that only moves to them prints the secrets and the hidden characters that it finds in the changed files, and does not stop. The start of a session says that some came, and whether a secret or hidden characters came with them or nothing looked for them. `kuma view` pulls too, and leaves that news to the next start. A pull that joins them with commits of this machine checks the joined files as a save does, and a secret or hidden characters in them stop it before the push. No commit is checked by itself, and another clone can loosen the never rules. `kuma check` reads the files on disk, at the level that the store sets, and not the history. |
| The settings of the store to rumdl | The markdown rules in `.rumdl.toml` | `kuma` follows them, but lets them run no command and set no output format. With `extends`, or as a symlink, they can load a settings file from outside the store, and an error of rumdl can quote that file. |
| The environment to git | The `GIT_` variables | Every git command of `kuma` runs without the variables that name a repository, such as `GIT_DIR`, and without the settings of a `git -c`, because a hook of another repository sets them. The settings in `GIT_CONFIG_COUNT` count, because a person sets them for every repository; only the look for a release leaves them out. The pre-commit hook reads `GIT_INDEX_FILE`, which names the files of the commit. |
| The store to the browser | Every item, as the page of `kuma view` | On Unix, only the user can read the file (mode 0600). On Windows, `kuma` sets no rights, and the file has those of the temporary folder. No text of the store becomes HTML or a script. A content security policy in the page lets only the script and the style of `kuma` run and loads nothing from the network. A link opens only after a click, and only when it leads to an `http` or `https` address or to a raw file that is a PDF, a plain text, or a PNG, JPEG, GIF or WebP picture. A script in a PDF runs only as far as the viewer of the browser lets it. The page shows only the path of any other raw file, because HTML or SVG would run its scripts (D-74). |
| The store to the provider of the model | Every item that a session reads | Nothing. What a session reads is sent to the provider. |
| `kuma` to other commands | The files of the store | `kuma` runs `git`, `rumdl` and `betterleaks` from `PATH`, and the program of the system that opens the browser. It checks the version and the rules of `betterleaks` only. `rumdl fmt` changes the named files in the store itself. `rumdl check` and `betterleaks` read copies in a temporary folder. On Unix, only the user can open it (mode 0700). On Windows, `kuma` sets no rights on it. |
| A release to the machine of a user | The program, and the plugin with its hooks | Each file of a release has a SHA-256 checksum and an attestation of GitHub, which says that the workflow of this repository built it, and nobody can change a published release. The programs are not signed for macOS or Windows. The `cargo install` command of the README builds the newest commit of `main`, and the plugin comes from there too, so neither has an attestation. |
| The program to its public repository | Code, docs and examples | The repository holds nothing about any user. Tests use made-up people and fake tokens. |

`kuma` opens no network connection itself; git makes the pull and the push.
Git also asks GitHub for the release tags of `kuma`, once a day at the start of a session and for each `kuma version`. The question holds nothing about the store. Git asks it without the settings of the owner, their `.netrc` and their saved passwords, so it names no account. GitHub sees the address of the machine and the version and the language of git. Only tags of the form `v1.2.3` count. When the look fails, `kuma version` shows at most 300 characters of the message of git, which can hold words of the server; the start of a session shows none (D-52).

## What Kuma does not protect

- Nothing proves that a "remember this" came from the owner and not from outside content that the session read.
- The check of the owner's answers rests on the origin, the source and the options that Claude writes. It finds a mistake, not a false statement: a guess or an outside text that Claude saves with the source or origin `owner` needs no answer. See [Known weak points](format.md#known-weak-points).
- The pre-commit hook does not check the owner's answers, so a plain `git commit` can turn a proposal into a fact.
- `kuma check` sees that the text of a topic page links to an item, and not whether that item says the same.
- Only part of the "never" group has patterns.
- Hidden characters are found in text only, and not in a PDF, in a hidden file, or where the text writes them in another form, such as an HTML entity, an escape in JSON or the encoding of a mail. One or two in a row pass, also when spaces separate many such pairs. Text that a page hides in another way, such as white letters or an HTML comment, is not found.
- `kuma check` refuses a control character in the field block of a page, but finds none in its body, such as an escape character, a backspace or a carriage return inside a line. So a terminal that prints the body can hide or overwrite text there, and a session still reads it.
- Kuma does not look for card, account or identity numbers. The owner decides whether the store holds one (D-35).
- The never rules can miss a token in a mail that stores its text as Base64 or quoted-printable, such as when the token runs over the end of a line.
- The never rules read the text of a file as it is written, not as a page shows it. So they miss a token that the markdown breaks up: with an escape such as `\_`, an HTML entity, emphasis marks, a line break or a soft hyphen inside it.
- The never rules do not read a raw file that holds no text, such as a PDF, a photo, a recording, a Word document or an archive, or a hidden file with a zero byte, unless that file is UTF-16 with a byte order mark.
- The never rules read no UTF-16 text without a byte order mark. They read only the content of a file, not its name, which also goes into the commit message.
- `kuma kinds`, `kuma new`, `kuma list`, `kuma links` and `kuma start` print texts of the store as they are, without the never rules. A hook runs `kuma start` in every session, and it first takes over what another machine pushed. When that fails, the text quotes at most 300 characters of the message of git, which can hold words of the remote, without the characters that nobody sees. The never rules read the changed files within [the limits of a start](architecture.md#the-start-of-a-session), and the text reports a finding, but a title or a description that breaks them still shows. So the core, the forgotten topics, the texts of the kinds, and the titles and descriptions of the pages reach every session. A changed text of a kind needs no answer either; the skill tells Claude to ask first, and to download a newer kind only from the public repository of `kuma`. A changed title or description needs no answer of the owner, and neither does a new topic page of Claude. So a text from outside can get there when Claude writes it into a title or a description.
- `kuma new source --web-page` leaves out what an element hides with the attribute `hidden` or `popover`, as a closed `dialog`, or with `display: none` or `visibility: hidden` or `collapse` in its own `style`. It also leaves out what a browser shows only in the place of a video or a drawing. It counts the characters of all of these. Text that a style or an attribute hides in any other way stays in the copy. Examples are a style sheet, `hidden="until-found"`, `opacity: 0`, a height of 0 with hidden overflow, `clip`, a scale of 0, and text that is white, tiny or outside the screen.
- `curl` can send content of the store out, so do not allow it without a question. `kuma` opens no address itself.
- `kuma new source --file` copies any file up to 50 MiB that the user can read into the store, and the next save pushes it. A permission for `kuma new` covers this too.
- When `kuma` cannot read `.kuma.toml`, the never rules cannot run, and the error can quote the file. `kuma` refuses a `.kuma.toml` that is a symlink, and the error quotes nothing of its target.
- A plain `git commit` in a folder that `git worktree add` made runs no hook. `kuma save` checks there as anywhere else.
- The pre-commit hook is local to a clone, and `git commit --no-verify`, `git merge`, `git cherry-pick` and `git revert` skip it. The next save pushes such a commit unchecked, unless another machine saved too: then `kuma` checks the joined files, but not the older text in the history.
- The page of `kuma view` shows no HTML comment, no title of a link and no link reference definition in the text of an item. A session reads them in the file, so the owner does not see there all that Claude reads. Raw text that the owner pasted into a source shows in full.
- The page of `kuma view` holds the whole store and stays in the temporary folder until the next `kuma view`, a save or a pull that adds to `erased.md`, or the system deletes it. A browser tab that is open keeps the forgotten text until somebody closes it. An extension of the browser that may read local files can read the page.
- A command of `kuma` that is killed leaves its copies of the files in the temporary folder, until the system clears it. On Unix, only the user can open them.
- The files of the store are not encrypted. Anyone who can read the folder, a clone or the remote can read the memory. `kuma init` gives the store the ordinary rights of a new folder, so another account of the machine can read it when it can open the home folder.
- Claude Code keeps [the text of each session](https://code.claude.com/docs/en/data-usage) in the home folder for some time, with what the session read from the store. "Forget this" does not reach it.
- A pasted text or a download that Claude takes in also stays in the temporary folder, until somebody or the system deletes it.
- The history of the browser keeps the title of each item that was open in `kuma view`.
- A forgotten text can come back from another machine in other words or inside a longer line, and it stays on another page where that machine wrote it too; see [Joining a page](sync.md#joining-a-page).
- A deleted text stays in the git history; see [Forgetting and removing](format.md#forgetting-and-removing).
- The files that an undone pull set aside lie in the git folder of the store without a check, until somebody removes them; see [A crash](sync.md#a-crash). Git never pushes them.

A secret that reached a commit is compromised.
Change it at the service that issued it, because deleting it from the store does not remove it from the history.
A secret that `kuma save` refused stays as an object in the git folder until git cleans up. Git does not push it, but a backup of the folder holds it.
