# Commands

This page holds the help of every `kuma` command that a person or Claude runs.
It leaves out `kuma hook`, which only git and the plugin call.
`just commands` writes it from `src/cli.rs`, so change the text there.

Stores information as markdown files in git, and finds it again.
You talk to Claude, and Claude runs most of the commands.

```text
kuma [OPTIONS] <COMMAND>
```

```sh
kuma init --name Sam
kuma new person --title "Jane Doe" --description "The carpenter." --origin owner
kuma save people/jane-doe.md
kuma list
```

'kuma new' prints the path of a file, which starts at the folder that 'kuma path' prints.
Write in that file, then save it.
'kuma <command> --help' says more about a command.

A command exits 0 when it did its work and 2 when it cannot run.
The help of a command names any other exit code.

## For every command

- `--store <STORE>`: The store folder. By default, `KUMA_STORE`, then the `store` key of the settings file, then `$XDG_DATA_HOME/kuma`, else `~/.local/share/kuma`.

`-h` prints a short help, `--help` prints all of it, and `kuma --version` prints the version.

## Set up and look (for you)

### `kuma view`

Open the whole store in the browser.

The page has a map of your items around you, a list of all items with a search, and a page for each item.

It writes one page into the temporary folder of the system, prints its path and opens it. The page shows the last commit, so run the command again after a save. On Linux and macOS, only you can read the file. It loads nothing from the network. The next run deletes it, and so does "forget this".

It first brings the store to the newest save of the other machines, as `kuma start` does. When that fails, the page says so. Exit 0 also when no browser opens the page.

```text
kuma view [OPTIONS]
```

```sh
kuma view
```

### `kuma init`

Create a store in a new or empty folder.

The store is a git repository with the default kinds and a pre-commit hook, which runs the checks. A folder that holds files is refused. Without PATH, it is made in the folder that `--store`, `KUMA_STORE` or the settings file names, else in the default folder.

When neither the settings file nor the default leads to the folder given as PATH, its path is written into the settings file. A folder chosen with `--store` or `KUMA_STORE` is not written there.

For a backup, or to use the store on another machine too, add an empty private repository as the remote with `git remote add origin <address>` in the store, and push once with `git push --set-upstream origin HEAD`. From then on, each save pushes.

```text
kuma init [OPTIONS] [PATH]
```

- `[PATH]`: The folder of the new store.
- `--name <NAME>`: What Claude calls you on the pages, such as your first name. It goes into the core page, `hot.md`. Without it, Claude writes "the owner".

```sh
kuma init --name Sam
kuma init --name Sam ~/brain
```

### `kuma use`

Use a store that exists, such as a clone of your repository.

It writes the folder into the settings file, and installs the pre-commit hook of the store. It refuses a folder that is not a store, one without a git repository of its own, one that `git worktree add` made, and a shallow clone.

```text
kuma use [OPTIONS] <PATH>
```

- `<PATH>`: The folder of the store.

```sh
kuma use ~/brain
```

### `kuma path`

Print the folder of the store.

```text
kuma path [OPTIONS]
```

```sh
kuma path
```

### `kuma version`

Print the version, and look for a newer release.

Exit 2 when the look fails. `kuma --version` prints the version only.

```text
kuma version [OPTIONS]
```

```sh
kuma version
```

## Find (for Claude)

### `kuma start`

Print what a session reads first: the core page, what needs attention, and the pages.

The core page is `hot.md`, which holds what every session needs.

It first brings the store to the newest save of the other machines, unless that needs a join, which `kuma sync` or the next save makes. A hook of Claude Code runs it, so it exits 0 also when the store cannot be read, because Claude sees the text of a hook only then.

```text
kuma start [OPTIONS] [PART]
```

- `[PART]`: Only `core`, the core page and what needs attention, or only `index`, the kinds and the pages. Each part is at most 10,000 characters, the limit of one hook. [possible values: core, index]

```sh
kuma start
kuma start core
```

### `kuma list`

Print every item, one per line.

The columns, separated by tabs, are the path, kind, status, title and description.

```text
kuma list [OPTIONS]
```

- `--kind <KIND>`: Only items of this kind.
- `--status <STATUS>`: Only items with this status.

```sh
kuma list
kuma list --kind person
kuma list --status draft
```

### `kuma links`

Print what a file points to, and what points to it.

Each line is one relation. The columns, separated by tabs, are: `in` when the other file points to this one or `out` when this one points to it; where the relation is written, which is a section such as `## Rests on`, a field such as `superseded_by`, `link` for a link outside every section, or `source` for a dated line; then the path, kind, status and title of the other file; and last the text around the link, which says why the two belong together. The status is `missing` when the store does not hold that file.

```text
kuma links [OPTIONS] <PATH>
```

- `<PATH>`: The file, as a path from the store root, such as `projects/kitchen-renovation.md`.

```sh
kuma links people/jane-doe.md
```

## Write (for Claude)

### `kuma kinds`

Print every kind of item, with its fields and sections.

It also says how each kind relates to the default of the program. Exit 0, or 1 when a kind file breaks a rule; the readable kinds print either way.

```text
kuma kinds [OPTIONS]
```

```sh
kuma kinds
```

### `kuma new`

Create an item from the template of its kind.

It prints the path of the item and the texts of the kind. Write in that file, then save it. With `--file` or `--web-page`, the second line is the path of the copy. Save both files.

The item starts `stable` when the owner supplied it or when it is a topic page of Claude, else `draft`. A kind without a status, such as `source`, gets none. The item is checked at once and not kept when it breaks a rule (exit 1). When a page of the same kind has the same title or alias, the item is made all the same, and stderr names that page.

```text
kuma new [OPTIONS] --title <TITLE> --description <DESCRIPTION> --origin <ORIGIN> <KIND>
```

- `<KIND>`: The kind, such as `person`. `kuma kinds` prints them.
- `--title <TITLE>`: The title.
- `--description <DESCRIPTION>`: One line that names what is inside.
- `--origin <ORIGIN>`: Who supplied it: owner, claude or external.
- `--field <KEY=VALUE>`: A field that the kind adds, as key=value, such as `decided=2026-12-20`. May repeat, with each key once; a list is one value, as in `aliases=[Al, Bo]`. A section of relations takes paths, as in `rests_on=[facts/size.md, sources/2026-12-20-plan.md]`, and kuma writes a link for each.
- `--name <NAME>`: The short name of the file, without the date that kuma puts first for a dated kind. It holds lowercase Latin letters, digits and hyphens. By default, made from the title; needed when that would leave out a letter of the title, such as one of another script.
- `--file <PATH>`: A file that a source keeps unchanged. kuma copies it beside the item and fills `resource` and `x-kuma-sha256`. A markdown file is kept as `.txt`.
- `--web-page <PATH>`: An HTML file that Claude downloaded, of which a source keeps the text that a person sees. Needs `--field sources=<address>`, and does not go together with `--file`.

```sh
kuma new person --title "Jane Doe" --description "The carpenter." --origin owner
kuma new decision --title "Use larch" --description "Larch for the shed." --origin owner --field decided=2026-12-20 --field project=projects/shed.md
kuma new source --title "Shed plan" --description "The drawing." --origin external --file ~/plan.pdf
kuma new source --title "Larch" --description "How long it lasts." --origin external --field sources=https://example.com/larch --web-page page.html
```

### `kuma check`

Check files against the rules of the store.

Exit 0 when no error is found, 1 when one is, 2 when the check cannot run.

Paths in fields and as the source of a dated line are checked in the whole store, because a deletion breaks paths in files that did not change. Without PATHS, so are the links on every page.

```text
kuma check [OPTIONS] [PATHS]...
```

- `[PATHS]...`: The files to check, items or raw files, as paths from the store root, such as `people/jane-doe.md`. By default, every file in the store.

```sh
kuma check
kuma check people/jane-doe.md
```

### `kuma save`

Check, commit and push the named files.

It formats and checks the files, commits them, pulls, joins the saves of other machines and pushes. Without a remote, the commit stays on this machine and is no backup; `kuma init --help` says how to add one.

Exit 0 when saved or when nothing changed, 1 when a check refuses the change or a stopped pull put a named file back, 2 when the save cannot run, and 3 when the pull or the push failed or the changes of two machines do not fit together. After exit 3 the commit is kept, and `kuma sync` or the next save tries again.

```text
kuma save [OPTIONS] [PATHS]...
```

- `[PATHS]...`: The files to save, as paths from the store root, such as `people/jane-doe.md`. Each ITEM below is such a path too. A deleted file is named too. Only these files go into the commit. None are needed when the save carries only `--health-done`.
- `--loosen`: Let the change loosen the rules for secrets in `.kuma.toml`; only with the owner's yes.
- `--yes <ITEM>`: An item in which the owner said yes to a proposal, to a new fact that the owner did not state, to other words of a fact or its removal, or to a rejected or deprecated item that is stable again. Name its file in the save too. May repeat.
- `--no <ITEM>`: An item in which the owner said no to a proposal, a deleted one included. Name its file in the save too. May repeat.
- `--withdraw <ITEM>`: An item from which Claude takes back its own proposal, by deleting it or with the status `deprecated`. Name its file in the save too. May repeat.
- `--health-done <COMMIT>`: Record that Claude finished a health check, and name the commit that `kuma health` printed. What came after that commit stays on the list of the next check.

```sh
kuma save people/jane-doe.md
kuma save projects/shed.md people/jane-doe.md
kuma save facts/shoe-size.md --yes facts/shoe-size.md
```

## Keep in order (for Claude)

### `kuma health`

Print what to look at in the whole store.

It prints what a program can find for Claude to look at, and each item that changed since the last health check. It reads the last commit and changes nothing. It exits 0 also when it finds something, because each line is a hint, and 2 when it cannot run.

```text
kuma health [OPTIONS]
```

```sh
kuma health
```

### `kuma sync`

Join the saves of other machines with those of this one.

It pulls, joins and pushes, as each save does. When both sides changed one thing, both versions stay, and `unsettled.md` says where. Exit 0 when that is done or nothing was to do, 2 when it cannot run, and 3 when the pull or the push failed.

```text
kuma sync [OPTIONS]
```

```sh
kuma sync
```
