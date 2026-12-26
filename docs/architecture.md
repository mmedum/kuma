# Kuma: architecture

Kuma is a persistent memory that Claude keeps for one person, the owner.
The memory is a set of markdown files in a git repository, called the store.
The `kuma` program creates, checks and saves the items in the store.

This document states what Kuma is and how it is built.
Each decision has an entry `D-NN` with its reason in [Decisions](decisions.md).
Open questions are GitHub issues of this repository.
[Security](security.md) states what the store must not hold, what Kuma trusts and what it does not protect.
The [first-build plan](plans/2026-12-21-first-build.md) holds the parts of the design that the code does not have.

## Goal

One memory for everything the owner does with one Claude account: programming, research, planning, mail, calendar, documents and personal decisions.
Claude reads it, writes to it and navigates it.
The owner works through the conversation and does not need to open the files.
Claude runs `kuma`. The owner talks, answers yes or no, and types no `kuma` command in daily use (D-21).

### Non-goals

- Kuma does not look something up on every message, because that spends context on turns that need no memory (D-12).
- Kuma runs nothing in the background, because background sync fails without anyone seeing it (D-15).
- Kuma does not erase text from the git history, because a rewrite needs a forced push and breaks every other clone (D-14).

## Parts

| Part | What it is |
|---|---|
| The program | The `kuma` command, written in Rust, in a public repository under Apache-2.0. It holds no one's memory. |
| The store | One private git repository per owner, made by `kuma init`. It holds the items and the kinds, and its git history holds the running record. |
| The plugin | The folder `plugin/` of the program's repository: a skill and two hooks for Claude Code. `.claude-plugin/marketplace.json` lists it, so that Claude Code can install it from the repository. |

The program and the store are separate repositories, so that the program can be shared and a store never is (D-01).

### Where things are

| Path | Content |
|---|---|
| `~/.local/share/kuma` | The default store, in the XDG data folder. `XDG_DATA_HOME` moves it. |
| `~/.config/kuma/config.toml` | The settings of one machine: `store`, the absolute path of the store, and `look_for_releases`, which `false` turns off. `XDG_CONFIG_HOME` moves it. |

`kuma` looks for the store in this order: the `--store` option, the `KUMA_STORE` variable, the settings file, the default path.
A `KUMA_STORE` that names a missing folder is an error.
A folder without `.kuma.toml` is not a store.

### Commands

| Command | What it does |
|---|---|
| `kuma init [path]` | Creates a store with the default kinds, and installs the pre-commit hook. It writes a path given as `[path]` into the settings file when `kuma` would not find that store otherwise. A store chosen by `--store` or `KUMA_STORE` is not written. It refuses an existing store and points to `kuma use`, and it refuses a folder that is not empty. |
| `kuma use <path>` | Points the settings file at an existing store, such as a clone on a second machine, and installs the pre-commit hook. It refuses a folder that is not a store, and a shallow clone. |
| `kuma path` | Prints the path of the store. |
| `kuma edit` | Pulls and pushes, then opens `$VISUAL`, else `$EDITOR`, in the store. When the pull or the push fails, it says why and opens the store as it is. |
| `kuma sync` | Pulls, joins and pushes, and prints each question of the join. `--this <key>` and `--other <key>` answer one; see [Settling a question](#settling-a-question). `--correct` brings joined files that break a rule into the store; see [Correcting joined files](#correcting-joined-files). |
| `kuma kinds` | Prints the texts of every kind, and reports a default kind that has a newer revision. |
| `kuma list` | Prints the list of all items, each with its title and summary. `--kind` and `--status` limit it, and a kind or a status that does not exist is an error, because an empty list would say that Kuma holds nothing. |
| `kuma links <path>` | Prints what a file points to and what points to it; see [Links](#links). |
| `kuma new <kind>` | Creates an item from the template of its kind, and prints the texts of that kind. With `--file`, a source also gets a copy of that file, and with `--web-page` the text of a downloaded page; see [Raw files](#raw-files). When a page of the same kind has the same title or alias, it names that page and creates the item all the same, because two people can share a name. |
| `kuma check [<path>…]` | Checks the store against Kuma's own rules. A path starts at the store root, as in every command that takes a file of the store. |
| `kuma save [<path>…]` | Formats, runs both checks, checks the owner's answers that Claude names against the diff, commits the named files, pulls and pushes. Claude names the files that the session changed, deleted ones included; a save with only `--used`, `--missed` or `--health-done` names none. |
| `kuma log` | Prints the running record, derived from the git history. |
| `kuma health` | Prints what a program can find in the whole store for Claude to look at, and the items that changed since the last health check; see [The health check](#the-health-check). |
| `kuma start [core\|index]` | Prints what Claude reads when a session starts; see [The start of a session](#the-start-of-a-session). |
| `kuma version` | Prints the version, and looks whether a newer release exists. `kuma --version` prints the version only. |

`kuma --help` shows the commands in groups.
The first group is for a person who sets Kuma up or looks into it: `init`, `use`, `path`, `edit` and `version`.
Claude runs the others (D-21).
D-55 says why the commands are flat and what an option is called.

### The store

| Path in the store | Content |
|---|---|
| `.kuma.toml` | The format of the store and the level of the never rules. See [The store file](#the-store-file). |
| `.rumdl.toml` | The markdown rules of the items. |
| `.gitattributes` | The git settings for line ends: LF for text on every system, and the files in `sources/` byte for byte, because Git for Windows can change line ends, and settings for every repository can change other bytes. |
| `kinds/` | Two files per kind: `<kind>.toml`, the definition, and `<kind>.md`, the template. |
| One folder per kind, such as `people/` | The items. One item is one file, directly in the folder of its kind. |
| `sources/` | Source items, and the raw files beside them. |
| `hot.md` | The core that every session reads first. |
| `erased.md` | The topics that the owner asked Claude to forget. A line names the topic, not the content. |

The store holds no generated file: `kuma` computes the list of items on request (D-26).
`kuma` reads `.kuma.toml`. A hidden file or folder holds no item, so the check applies only [the never rules](security.md#the-never-rules) to it, because git commits it like any other file. The check skips `.git`, a hidden file that holds no text, and one that it may not read.

### The store file

```toml
store_format = 1

[never]
secrets = "block"
allowed = []
```

- `store_format` is a whole number. `kuma` refuses every command on a store of another format. For a newer format it asks for a newer `kuma`; for an older one it names both formats.
- `[never]` sets the level of the never rules in `secrets`, and `allowed` lists the false alarms that the owner allowed. See [What is too sensitive](security.md#what-is-too-sensitive).
- When `kuma` cannot parse `.kuma.toml`, every command but `kuma start` stops with exit 2 and names the file.
- When the commit would hold a `[never]` table that `kuma` cannot read, `kuma` refuses the save and names the file and the line. It does not fall back to the defaults, and reading the store still works (D-31).

## What the store holds

People, projects, decisions with their reasons, facts about the owner, concepts that the owner has learned, and whatever the owner hands over to keep (D-38).
The rules that decide what enters are planned; see [What the store holds](plans/2026-12-21-first-build.md#what-the-store-holds) in the plan.

## Kinds

Every item has a kind.
The kind decides the folder, the fields and the sections.
A store defines its own kinds: the owner can create, edit and delete them (D-04).

### The default kinds

`kuma init` copies these kinds into `kinds/`, each with a stamp that names the revision it came from.
After that they are ordinary files of the store.
`kuma` has no hidden built-in kind.
It reports when a kind file differs from the default that its stamp names, and it never overwrites a kind file that the owner edited (D-05).
`kuma` never updates a kind by itself.
`kuma kinds` reports a default that has a newer revision.

| Kind | Folder | What it is |
|---|---|---|
| person | `people/` | One page per person: role, context, what was agreed, and how to work with them |
| project | `projects/` | One page per project |
| concept | `concepts/` | One page per topic, which can be a concept, an idea or an answer worth keeping (D-43) |
| decision | `decisions/` | One item per decision: the decision, the reason, the options rejected, the evidence |
| fact | `facts/` | One item per fact about the owner that belongs to no single person or project |
| source | `sources/` | Raw material as the owner added it, with notes of Claude about it |
| history | `history/` | Older dated lines that were moved out of a page |

A page has a short current part on top and dated lines below.
The page of a topic explains it in linked text; see [Linked text](#linked-text).
On the page of a person or a project, the sections on top hold what is true today, one line per subject; see [Lines that are no longer true](#lines-that-are-no-longer-true).
The other kinds are single items.
A page carries `status` and no `verified`, because each of its dated lines carries its own confirmation (D-27).
A single item keeps `verified`.

Two kinds cannot share a folder, and a kind cannot take a folder that the store uses itself: `kinds`.

### What a kind declares

A kind is a TOML definition plus a markdown template (D-06).
`kinds/README.md` in the program's repository defines the exact keys.

| A kind declares | Detail |
|---|---|
| Its folder | One folder per kind. |
| Three texts | What it is, when Claude creates one, and the file name rule. |
| Fields | For each: its type, one value or a list, required or not, and the allowed values. |
| Reference fields | A field that holds the path of another item names the kind that it may point to. |
| Sections | The sections of the body, which of them hold dated lines or linked text, the order of dated lines where it is not newest first, the section that a line moves to when it is no longer true, and whether the dates are days on which to look again. A `##` heading that the kind does not declare is an error, unless the kind declares no section (D-54). |
| Status | Whether its items carry `status`. |
| Verified | Whether its items carry `verified`. |
| Page or single item | Whether its items are pages, which have the size limits of a page. |

A kind chooses among behaviors that the program defines.
It cannot add a behavior, and kinds do not inherit from each other (D-07).
A kind file is checked as strictly as an item, with rule codes of its own.
When the commit would hold a kind file that `kuma` cannot read, `kuma` refuses the save and names the file and the line; reading the store still works (D-31).
The check reports an item whose kind file is missing, and `kuma` refuses a save that touches that item.

The text "what it is" names the neighboring kind to use instead, such as "not a decision; use `fact`".
Claude chooses a kind from these texts, and a wrong choice still produces a valid item that no check can catch.

A template holds no comments.
Each rule about a kind lives once, in the texts of the kind, and an item holds data only (D-06).

### What is the same in every store

| Fixed | Rule |
|---|---|
| Common fields | `type`, `title`, `summary`, `created`, `updated` and `origin` on every item. |
| Status values | `proposed`, `current`, `replaced`, `rejected` and `set-aside`. |
| The dated line | One form everywhere. See [Dated lines](#dated-lines). |
| Identity | The path of an item is its identity. |
| Links | See [Links](#links). |
| Never rules | The rules are the same in every store. A store sets only their level. See [What is too sensitive](security.md#what-is-too-sensitive). |
| Size limits | See [Checks](#checks). Whether a single item gets a limit is open ([#10](https://github.com/mmedum/kuma/issues/10)). |
| `history` and `source` | They may gain fields. They cannot be deleted or have their behavior changed, because the size limit and the raw files depend on them. |

These rules are fixed because Claude and the owner rely on them to trust and to audit the memory (D-07).

### Changing a kind

| Change | What `kuma` does |
|---|---|
| Delete a kind that has items | Refuses: each item of the kind gets a K018 finding, because no kind declares its folder. |
| Rename a kind or its folder | Refuses, because the path of every item would change. |
| Any other change to a kind file | `kuma save` checks every item of that kind and refuses until all of them fit. |

Claude edits the items that no longer fit, as ordinary edits.
The change to the kind and the edits to its items land in one commit.
`kuma` never rewrites items by itself (D-08).

A change that lowers the level in `[never]` or adds to the allowance list needs `kuma save --loosen`; see [The never rules](security.md#the-never-rules).
The owner's yes for the other changes to the rules is planned; see [Changing a kind](plans/2026-12-21-first-build.md#changing-a-kind) in the plan.

`kuma save` and the store's pre-commit hook read the kind files as the commit holds them, not as they are on disk; the `kuma check` command reads the disk.
So a change to a kind that waits for the owner's yes affects no other session.
A save that changes a kind is checked against the state that it saves, which includes its own kind file.

### How Claude learns the kinds

`kuma start` prints what each kind is and when Claude creates one.
`kuma kinds` prints the three texts of every kind, with its fields and sections.
`kuma new <kind>` prints the texts of that kind again.

## Items

### Fields

Every item starts with a field block in YAML form.
`kuma` reads a strict subset: one `key: value` per line, where a value is empty, plain text, text in double quotes, or a list such as `[a, b]`.
It rejects anything that two YAML readers could read differently, such as `title: Rust: a note` or an unquoted `yes`.

| Field | Meaning |
|---|---|
| `type` | The kind. It matches the folder. |
| `title` | The only place for the title. The body has no level-1 heading. How other markdown programs show such an item is not checked ([#15](https://github.com/mmedum/kuma/issues/15)). |
| `summary` | One line that names what is inside. |
| `created` | The date of creation. |
| `updated` | A date. `kuma new` sets it to the day of creation. It never lies before `created` or `verified`. The check compares no date with the clock, because a machine with a wrong clock would refuse every save. |
| `origin` | Who first supplied it: `owner`, `claude` or `external`. |
| `status` | On kinds that carry it. See [Status and replacement](#status-and-replacement). |
| `verified` | On kinds that carry it. The date on which the owner confirmed the item or Claude checked it against a live source. Required when `status` is `current`. |
| `rests_on` | The paths of the items that this one depends on. |
| `replaces`, `replaced_by` | The path of the earlier or the later version. |

A kind adds its own fields.
The default `source` and `history` kinds are records: they carry no `status`, `verified` or `rests_on`, and they do not age.

Dates are written `YYYY-MM-DD`.

### Dated lines

A dated line has one form everywhere, with the date first:

```text
- YYYY-MM-DD | text | source
- YYYY-MM-DD | text | source | proposed
- YYYY-MM-DD | text | source | claimed
```

- `kuma` reads a line from both ends. The date is on the left. The mark, when the line has one, and the source are on the right. Everything between them is the text, and the text may hold a `|` (D-22).
- The source is one of four things: `owner`, `claude`, the path of a file that the store holds, or an address such as `<https://example.com/page>`. The `<` and `>` are needed because rumdl refuses a bare URL; `kuma check` alone takes both forms. A line that Claude inferred names `claude`, and the line's history in git tells when Claude wrote it (D-22). An original without an address, such as a letter on paper, becomes a source item, and the line names the path of that item.
- The mark is `proposed`, `set-aside` or `claimed`. A save that removes one of the first two marks needs the owner's answer, unless the line keeps its words and gets another mark, named with `--yes`, `--no` or `--withdraw`; see [The running record](#the-running-record).
- `claimed` means that the source says so (D-42). That source is a file in `sources/`, an address or a topic page, and a commitment cannot carry the mark. A claim is no fact and waits for no answer, so Claude can reword or delete it freely.
- On a commitment the yes keeps the opening date, the state and the text, because the opening date never changes (D-23). A save that changes the state or the text comes after the save with the yes.

A dated section holds only dated lines, and the check rejects a paragraph there.
A section may be empty.
The lines of a dated section are ordered newest first, unless the kind declares another order.
Every list item of a history item and of `erased.md` is a dated line too.

### Commitments

A commitment is a dated line with a state after the date:

```text
- YYYY-MM-DD | open | what | source
- YYYY-MM-DD | done YYYY-MM-DD | what | source
- YYYY-MM-DD | dropped YYYY-MM-DD | what | source
```

- The first date is the day on which the commitment was opened, and it never changes (D-23).
- The state is `open`, or `done` or `dropped` with the date of that state.
- Commitments are ordered by their opening date, so a line keeps its place when its state changes.

### Check again

A person, a project and a topic have a section "Check again" for what the owner wants looked at again (D-46):

```text
- 2027-03-01 | The price of the Nordvik 9, at <https://shop.example/nordvik-9>, each month until summer | owner
```

- It is a dated line whose date is the day of the next look, with the soonest on top. A kind marks such a section with `due`.
- The value that was seen is an ordinary dated line of the same page, so a new look changes the date of the check and not its words.
- A new date needs no answer. Other words, or a check that is deleted, need `--yes`, as for every fact. A check that moves to another section or file needs none, so the skill tells Claude never to move one.
- `kuma start core` prints one line with the number of the checks whose day has come and the pages that hold them. A line with a mark does not count, because a page from outside or a guess of Claude sets no check. A check on a `replaced` or `rejected` item does not count either.
- Claude asks the owner once in a session whether to run them. Nothing is looked up before the yes, except when the owner asks about the same thing.

### Linked text

Linked text is the form of the sections of a topic page that explain the topic (D-43).
Every paragraph, list item and table row in it links to another item of the store, or starts with `No source:`.
`No source:` marks general knowledge of Claude, or a plain gap.

- A link counts when it is a markdown link to an item. The page itself, a raw file, an address, an image, and an item whose `status` is `proposed`, `set-aside` or `rejected` do not count.
- A heading and the first row of a table need no link. A block of code belongs to the text above it.
- A link to a file that the store does not hold is refused, also beside a good one. `kuma check` reads all linked text at each save, so a "forget this" names every paragraph that used the forgotten item.
- Linked text is never a fact, so its words change without an answer. A statement about the owner goes into a dated line.
- Only dated lines can move to a history item. When a topic page reaches its size limit, Claude shortens it or splits it into two topics.
- `kuma save` prints each source that a changed topic page no longer links to, because a rewrite can drop a point without a trace.

### Lines that are no longer true

A kind can name the section that takes the lines of another section when they are no longer true (D-44).
On the page of a person or a project, that section is "Earlier", and it takes the lines of "Role", "Context", "How to work with them" and "Current state".

- Such a line moves word for word, in the save that adds the line which takes its place.
- When its section gets no new fact in that save, the move needs `--yes`, because it says that something is over. A line that stood before in a file that the save changes is not new, such as one that comes back from "Earlier". A line that also goes to another section, or to the same section of another file, only moved. The same holds for a line that moves to "Earlier" from any other section, or to that heading in another file.
- `kuma save` prints the other lines of the section beside each new fact, claims and proposals too, so that Claude sees which of them the new one replaces.

### The running record

The running record lists the events of the store, one line per event:

```text
- YYYY-MM-DD | event | path
```

No file holds it: `kuma log` derives it from the git history of the store, with the author date of each commit (D-24).

| Event | Comes from | Meaning |
|---|---|---|
| `added`, `changed`, `removed` | The diff | A file of the store, such as an item, a kind, `hot.md` or `.kuma.toml`, was added, changed or removed. |
| `proposed` | The diff | An item or a line was added with `proposed`. |
| `confirmed`, `rejected` | The diff, for the item that Claude names | The owner answered a proposed or set-aside line or item, or said yes to a new fact that the owner did not state or to other words of a fact. |
| `withdrawn` | The diff, for the item that Claude names | Claude took back its own proposal, such as one that repeats another in other words. |
| `erased` | The diff | The owner said "forget this": the commit adds a line to `erased.md`. The line of the record names `erased.md`, not what was forgotten. |
| `used` | Claude | An answer relied on the item. |
| `missed` | Claude | The owner pointed out something that Claude should have known. The line names the item that Claude creates after it. |
| `checked` | Claude | A health check of the whole store is finished. In place of a path, the line names the commit that the check read. |

- The list of events is closed, and a line has no free note.
- `kuma log` writes one line per item and event in each commit, and a `used` line at most once per item and day.
- Claude names what no diff shows in options of `kuma save`: `--yes <item>` and `--no <item>` for the owner's answers, `--withdraw <item>` for a proposal that it takes back, `--used <item>` and `--missed <item>`, and `--health-done <commit>` for a finished health check. `kuma save` writes them as trailers of the commit message, such as `Used: people/jane-doe.md`.
- `kuma save` checks each answer against the diff of the item that it names, and refuses the save when they disagree. `--yes` needs every removed line with a mark to have its own added line without a mark in the same section, with the same source or with the same date and text, or `status` going to `current`, or a new fact that the owner did not state, or changed words of a fact. `--no` and `--withdraw` need removed lines with a mark that have no such added line, the deletion of an item that waits, or `status` going to `rejected` for `--no` and to `replaced` for `--withdraw`.
- On a commitment that stays, `kuma save` tells the answers apart by the added line with the same opening date and text. `--yes` needs the proposed state. `--no` and `--withdraw` need the exact line, with its state and source, that the file last held without a mark. `kuma save` reads that line from the git history, because the proposal can stand in its place in the last commit.
- `kuma save` refuses a change that needs an answer and has none; see [What needs the owner's answer](#what-needs-the-owners-answer).
- `kuma check` refuses two identical proposed lines in one item, so `--withdraw` serves for a proposal that repeats another in other words, or with another date or source, and for one that Claude rewords or finds wrong. A withdrawal counts as neither a yes nor a no.
- An item named in more than one of `--yes`, `--no` and `--withdraw` in one save is refused, because in a diff a confirmed line that was edited looks like a rejected line that was replaced. Claude saves the two answers apart.
- A save with only `--used`, `--missed` and `--health-done` makes a commit without a change to a file.
- No option of `kuma save` other than `--loosen` starts with `--loosen`, so that the ask rule `Bash(kuma *--loosen*)` matches no other option.
- The commit message is `Save <path>`, `Save N files` with the list of paths, or `Save the record` for a save in which no named file differs from the last commit after the formatting, followed by the trailers. The commit that joins two machines is `Merge the saves of another machine`.
- `kuma log` shows the trailers of a merge commit and no other event of it, because the commits that it joins hold the others.
- `kuma log` shows an answer only when the diff of its commit holds something that it can be about, because anyone can write a trailer. For a merge commit, the diff against any of its parents counts, and the one against the last commit that they share, because a no that the merge keeps shows only there. This test is weaker than the one of `kuma save`, so that an answer that an earlier version accepted still shows, except an answer for a change that `kuma` does not read as a change of a fact or a proposal. A merge keeps the commits of both machines, so the trailers survive when two machines made the same change. Two machines that record the same answer count it twice; this is accepted.
- `kuma save` checks the answers, and the pre-commit hook does not. A plain `git commit` by the owner is the owner's own answer and carries no trailer.
- `kuma use` refuses a shallow clone, because the record needs the whole history.

### What needs the owner's answer

`kuma save` refuses each of these changes unless an option names the item, because only the owner's answer makes a fact (D-37) or changes its words (D-42):

| Change | Option |
|---|---|
| `status` leaves `proposed` or `set-aside` | `current` needs `--yes`, `rejected` needs `--no`, and `replaced` needs `--withdraw` |
| A line loses its mark and stays | `--yes` |
| A line with a mark goes away, or a file with such a line or a waiting `status` is deleted | `--no` or `--withdraw` |
| `status` goes from `rejected` or `replaced` to `current` | `--yes` |
| A new item has `status: current`, and its `origin` is `claude` or `external`, except a topic page of Claude without other text than linked text | `--yes` |
| A new dated line without a mark has another source than `owner`, or holds the words of a line that is or was `claimed` in the same commit | `--yes` |
| A dated line without a mark goes away, gets other words or gets a mark | `--yes` |
| A dated line without a mark moves to the section for what is no longer true, and the section that it leaves gets no new fact | `--yes` |
| A `current` item gets another status | `--yes` |
| A `current` item that is no page, such as a decision or a fact, gets another title, summary or body, or is deleted | `--yes` |
| The text of a page outside its dated sections and its linked text changes, or a value such as `state` | `--yes` |
| The raw text or the raw file of a source changes, but not when the source is deleted | `--yes` |

- A line with a mark needs no option when it keeps its mark in its file, as in a fix to fit a kind. The same holds when it leaves its file and another file of the commit adds it with the mark, as in a move to a history item or a merge of duplicates.
- A line that the owner did not state is not new when a dated line without a mark held its words before, in the same file or in a file of the commit that loses it. That covers a new date, a new state of a commitment and a move. The raw text of a source item states nothing.
- The same words on two dates of one page are two facts, such as a rent that is paid each month. A line goes away when its page holds its words on fewer dates than before, unless another page of the commit holds them. A line of Claude on one more date is new.
- The words of a fact are what a reader sees, in the order in which they stand. The address of a link, emphasis, a date of a dated line, a line break in a paragraph and a comment are no words. A line that holds only links is none either.
- A list item in a section of free text is a dated line only when it starts with a date and its last part, before a mark, is a valid source. A line with the mark `claimed` needs another source than `owner` and `claude`. Otherwise all of the item counts as words, unless a mark says that it waits for an answer.
- Words stay when they move to another file in the same commit: a dated line anywhere, a text of a `current` page under the same heading, or a whole decision or fact with equal words. A copy is no move, so a fact that stays on its own page does not make the same words a fact on another page.
- A `current` item becomes `replaced` without an option when `replaced_by` names an item that the same commit holds as `current`, and that item names it in `replaces`. A kind without that field, such as a person, needs only `replaced_by`. The save must name both files, also when only one changed.
- The words outside the dated lines can change freely while the `status` of an item is not `current`, so that status needs the answer. A dated line without a mark keeps its words there too. The title and the summary of a page can always change, because Claude keeps them in step with the lines.
- When a save changes a kind, the old version of an item is read with the old kind. So free text that becomes linked text needs a yes when it changes or goes away in that save.
- The value of each text and date field that a kind declares counts as words. A list, such as `aliases`, and a path do not.
- What Claude did or checked itself has the source `claude` too, so a line about it needs `--yes` or the mark.
- A commit that adds a line to `erased.md` is the owner's "forget this". It must add more lines there than it removes, because a corrected topic is a removed line and an added one. It needs no option for what goes away, lines and files. Every other change in the table needs its option there too, such as a sentence that stays without the forgotten word.
- No option covers a line that loses its mark while the commit states its text in another section or file, or with another date. The same holds for a deleted item that waits, when the commit adds a `current` item of the same title. Claude first saves the yes in place, and moves the text in a later save.
- No option covers a commitment that loses its mark and stays with a state that is neither the proposed one nor the one before it, because that is no yes and no no. The same holds when a line with another text, which the owner did not state, takes its place. Claude first saves the yes with only the mark removed, and changes the state or the text in a later save.
- The check compares lines by their words, so it cannot tell every edit from a removal. When a "forget this" deletes a fact and adds another one to the same section, the new one counts as its changed words.

### File names

Names are lowercase letters, digits and hyphens.
When a name is taken, the next file adds `-2`, `-3` and so on.
A kind states its own rule, such as `YYYY-MM-DD-short-name.md` with the `decided` date for a decision.

### Raw files

A raw file, such as a PDF, a photo, a mail or an archive, sits in `sources/` beside the source item that names it in its `file` field.
`kuma new source --file <path>` copies the file byte for byte under the name of the item, and fills `file` and `sha256`. The original stays where it is.
A markdown file is copied as `.txt`, because a file that ends in `.md` is an item. A `.htm` file is copied as `.html`. A file without a plain extension is copied as `.txt` when it holds text, and as `.bin` when it does not.
`kuma` refuses a file when a source item already names one with the same bytes, and names that one, and it keeps neither the copy nor the item when one breaks a rule.
A newer version of a file is a source of its own, and the older one names it in `replaced_by`.
`kuma new source --web-page <path>` keeps the text that a person sees on a downloaded page, as a `.txt` file, and needs the address in `location`. It says how much text the page hides, such as with the attribute `hidden`, and leaves that out. A raised or lowered number after another number gets a sign, as in `10^6`, so that it does not read as 106. A number that only a style raises gets none. A page that is not UTF-8, holds no text or takes more than 20 seconds to read is refused.
The item also holds the SHA-256 of the file, so that the check can confirm that the file is unchanged.
A raw file has any type and at most 50 MiB (D-40). The check scans a raw file that holds text for secrets and hidden characters, and `kuma new` names a file that the check cannot read.
When a git setting for every repository ignores the type of the file, `kuma new` adds lines for this file and its folder to `info/exclude` in the git folder, so that a save can take it. They also win over older lines in that file. A `.gitignore` in the store still counts.
For a larger file, such as a video, the store keeps its text, such as a transcript, and `location` says where the file is.
Git keeps every raw file in its history, also after a deletion.

### Notes on a source

The body of a source item holds the notes of Claude when its field `body` is `notes`, as `kuma new` sets it: what the source is about, what it claims, passages worth quoting, and how much of it Claude read.
Without the field, the body is raw text that the owner pasted, as revision 2 of the kind and older ones have it, and Claude never edits it.

- Notes are never a fact, and nothing in them needs an answer. A dated line in them proposes nothing.
- The rules of `kuma check` on a page read them, except the size limit. rumdl does not, so `kuma check` also finds a link in them to a file that the store does not hold.
- `replaced_by` names the source that holds a newer version.

## Links

The items form one graph: an item is a node, a reference field is an edge with a type, and a link in the body is an edge without one (D-26).

| Means | Job | Checked by |
|---|---|---|
| A link in the body | What an item is about: a project, a person, a concept, a source | rumdl |
| A path in a field | A dependency, a version or another typed relation, such as `rests_on`, `replaced_by` or the `project` of a decision | `kuma check` |
| A path as the source of a dated line | Where the line comes from | `kuma check` |

- A link in the body is a standard relative markdown link, such as `[Jane Doe](../people/jane-doe.md)`. The double-bracket form is not used, because no check can verify it (D-10).
- A path in a field is written from the root of the store, such as `people/jane-doe.md`.
- Each relation is stored once, in the reference field of one item. The item that it points to holds no list in return: a project page has no list of its decisions.
- A kind can name one section that links to every path in `rests_on`, and the check then requires those links. No default kind has such a section.
- The store has no free tags. A topic is an item of the kind `concept`, and an item that belongs to a topic links to that page under "Topics" (D-11).
- A topic page links to each item where its text uses it, and to at most three related topics.

`kuma links <path>` computes the relations of one file in both directions, one per line:

```text
in   project    decisions/2026-12-01-larch.md  decision  current  Use larch
out  ## People  people/jane-doe.md             person    current  Jane Doe
```

- Tabs separate the columns. `in` means that the other file points to this one, and `out` that this one points to it.
- The second column is where the relation is written: a field, the section of a link, `link` for a link outside every section, or `source` for the source of a dated line.
- The core and `erased.md` count as files that point. The notes in a source item count too, and its raw text does not.
- An image counts as a link. An HTML link and a link in double brackets do not, because a save refuses both. A link of a file to itself is left out.
- A file that the store does not hold shows with the status `missing`. A markdown file whose fields or links cannot be read is named on stderr.

### The start of a session

`kuma start` prints two parts, and a hook of Claude Code can run each:

| Part | Content |
|---|---|
| `core` | The path of the store, the advice to load the skill again after a compaction, what needs attention, the forgotten topics, and the core. |
| `index` | Each kind with its what and when, the number of items of each kind that is no page, and the title, the aliases, the path and the summary of each page that is not `replaced` or `rejected`. |

- The text shows the last commit and not the files on disk, so an edit that waits for the owner's yes reads as a fact in no other session.
- What needs attention is the [checks](#check-again) whose day has come, the proposals that wait for the owner, the files that are not saved, the commits that are not pushed, the files that `kuma` cannot read, and a [health check](#the-health-check) that is due. The text tells Claude to leave files that are not saved alone, because another session may be at work on them.
- Claude Code passes on at most 10,000 characters of each hook ([Claude Code, hooks](https://code.claude.com/docs/en/hooks)). `kuma` cuts a longer part at a line, and the first line then tells Claude what to read. The forgotten topics take at most 3,000 of them, and the core comes last, so a long core loses its end and nothing else.
- A summary shows at most 200 characters. When the summaries do not fit, all of them are left out before any title.
- An item with `origin: external` that is not `current` is only counted, because somebody else wrote its title, which also gives its path, and every session reads this text. A kind without a status has nothing to confirm, so its pages show.
- The exit code is always 0, and a problem is part of the text, because Claude sees nothing of a hook that fails.
- The command first looks for saves of other machines (D-48). When only the remote has new commits, it moves the store folder there as [a pull](#joining-two-machines) does, and the text shows the result. It commits, joins and pushes nothing, and it stays before a `store_format` that this `kuma` does not have.
- The text says how many files another machine changed and tells Claude to read a page again before it relies on it. It names a changed core, kind or store file, because each counts in every session. It names no other file of the move.
- `kuma` writes these news to the git folder before the move, and deletes them after the core printed them. So a stopped hook loses none. News of a commit that the store does not hold do not count.
- The never rules run after the move, and the news then say what they found. Until then, and above 200 changed files, 10 MiB of changes or a store of 200 MiB, the news say to run `kuma check`. So a check that is too slow for the hook is not repeated by the next start.
- A fetch that needs more than its 3 seconds brings nothing, so a large save of another machine comes with the next save that changes something, which has no such limit. The text also names each file that [the undo of a stopped move](#a-crash) set aside.
- When the look brings nothing for a reason that the owner can act on, the text gives that reason in at most 300 characters: this machine has commits that are not joined, an unsaved edit is in the way, another `kuma` command is at work, or the fetch failed. The rest of the text is then the last commit of this machine.
- The fetch gets 3 seconds and runs apart from the terminal, so that it cannot take what the owner types. `kuma` asks git and ssh for no password prompt; an ssh command of the owner keeps its own options. The two hooks run at the same time, so the second one waits up to 5 seconds for the lock and takes over the result of the first. A save waits as long. The wait and the fetch take at most 7 seconds together.
- When a newer release of `kuma` exists, the text names it with the commands of the update, and tells Claude to offer it. `kuma` looks once a day for each store, for at most 3 seconds and at the same time as the fetch, and keeps the day and the newest release in the git folder of the store. A look that fails says nothing (D-52).
- The look for saves changes nothing for a store without a remote, and a session that runs on sees the saves of other machines only when it saves or after a compaction.

### The health check

Claude checks the whole store now and then, because a rule that reads one save cannot see that two pages contradict each other (D-45).
`kuma health` prints what Claude starts from, and changes nothing:

- linked text that rests on an item which another one replaced, unless the same text links to the other one too;
- a proposal that has waited for 30 days;
- two pages of one kind that share a title or an alias;
- a quote, a date or a number that its source does not hold, in the whole store;
- each item that changed since the last check, or every item when there was none. The core counts as one.

The command and the check follow these rules:

- `kuma health` reads the last commit, because an edit that nobody saved can belong to another session. It takes the day of a proposal from git too, because the date of a line can be older than the line.
- Only counts show for the sources that no other item uses, and for the texts whose source `kuma` cannot read, because neither is an error.
- No line repeats a text of the store, because a commit by hand can hold a secret that `kuma check` never refused.
- Each line is a hint, so the command exits 0 also when it finds something. Two people can share a name, and a translated quote is rightly absent from its source. Such a line shows at each check.
- Claude then reads the items that changed and the ones that they link to or that link to them. It corrects links and linked text by itself, and asks the owner about every fact.
- `kuma save --health-done <commit>` records the finished check, also when nothing changed. It names the commit that `kuma health` read and printed, because another session or machine can save something while Claude reads. The next check starts from the commits that this one did not read, so it also names the pages that Claude corrected in this one.
- `kuma start core` says that a check is due after 10 new items, or after 30 days in which an item changed, and not in the 7 days after a check. These numbers have no measured values behind them.

### The plugin

- Two `SessionStart` hooks run `kuma start core` and `kuma start index`. They have no matcher, so they also run when a session resumes and after a compaction.
- A hook names the command and its arguments apart, so no shell takes part and the same file works on every system. It stops after 10 seconds, because the first message of the owner waits for it.
- The skill `memory` holds the rules for looking up, saving, answering proposals, forgetting and wrapping up. Its description is in every session and the rest loads when Claude uses it, so the description names the occasions.
- Claude saves during the session, because a session can end at any time and Claude cannot act after its end. No hook saves anything; the start of a session only brings in saves of other machines (D-48).
- The plugin sets no permission, because Claude Code gives a plugin no way to set one for a whole session; the README lists the lines that the owner adds.
- `plugin.json` has no `version`, so that Claude Code takes each commit as an update ([Claude Code, versions and updates](https://code.claude.com/docs/en/plugins/loading#versions-and-updates)).
- A subagent gets no text from the hooks, so the main session gives it the facts and saves.

## Status and replacement

- A new item starts as `proposed`, unless the owner stated it. Then it starts as `current`.
- The review queue is the set of `proposed` items.
- `rejected` means that the owner said no to a proposed item. It needs a yes to be `current` again, and so does a `replaced` item.
- A proposed item that a corrected one takes the place of goes to `replaced`, with `--withdraw`.
- An item with the status `replaced` names the item that took its place in `replaced_by`, when its kind has that field, and no item names itself.
- The item that a `current` one names in `replaces` is not `current` itself. A proposed item may name a current one, because the old one holds until the owner's yes.

`kuma check` refuses an item that breaks one of the last two rules.
The rest of replacement is planned; see [Status and replacement](plans/2026-12-21-first-build.md#status-and-replacement) in the plan.

## Forgetting and removing

- A "forget this" commit adds a line to `erased.md`, so the running record shows one `erased` event, which names `erased.md` and not what was forgotten.
- `kuma log` hides every path that a commit with an `erased` event deleted, in every event and trailer that names it. It hides them in every commit that does not descend from the "forget this", so a machine that did not know of it shows nothing either. A file that a later commit creates at the same path shows again. The record keeps those paths in the history, as it keeps the deleted text (D-14).
- The git history is not rewritten, and Kuma never forces a push (D-14). The deleted text stays readable in the history, on the host and on every clone. Removing it from the history is a manual step by the owner. After it, every other clone must be made again, because a clone with the old history brings the text back with its next push.
- Deleting does not reach what a session already sent to the model's provider.

After a removal, `kuma check` reports every path in a field, every source of a dated line and every link on a page that still points at the removed path, in the whole store.
A save that deletes a file is refused while one of them is left, so the same commit fixes them. A line that rests on a forgotten source goes too, or names `owner` when the owner confirms it.

## Storage and git

The store is a git repository with a private remote.
It is separate from the folder of the project that a session works in, and a commit in the store touches only the store.
Claude commits and pushes in the store by itself.

| Moment | What happens |
|---|---|
| A change | `kuma save`: format, check, commit, then pull and push |
| A session starts | `kuma start`: fetch, and move the store folder when only the remote has new commits (D-48) |
| `kuma edit` | Pull and push before opening |
| Two machines changed one thing | `kuma sync`: print both versions, then join with the answers and push (D-49) |
| The joined files break a rule | `kuma sync --correct`: move the store folder to them without a push, and the save that corrects them pushes (D-51) |

- When the pull or the push of a save fails, such as without a network, the commit stays local and `kuma` tells Claude. The next save tries again (D-15).
- A save with nothing to do pulls only when the last fetch or push left the store and its remote apart, so it needs no network otherwise.
- Kuma has no background process. `kuma` runs git only inside a command that Claude or the owner runs.
- A session saves only the files that it changed itself, and a lock lets one save or pull run at a time.
- A store on no branch is refused, and a branch with a remote but no upstream counts as a failed push.
- The checks read a copy of what the commit stores, so edits that the commit leaves out change no result.
- A save takes whole files. When two sessions edit the same item, the first save carries both edits; see [Known weak points](#known-weak-points).

### Joining two machines

A pull joins the saves of two machines in memory and checks the result before anything changes (D-36).
**This side** is the last commit of this machine, **the other side** is the last commit of the remote after a fetch, and **the ancestor** is the last commit that both share.

1. `kuma` undoes a move that stopped halfway; see [A crash](#a-crash). A save does this before it commits.
2. It fetches. When only this side has new commits, it pushes them.
3. It stops when the other side changed a file that holds an edit that no save took, or added a file where one lies that git ignores, and names the file.
4. When only the other side has new commits, it moves the store folder and the branch there. Then it runs the never rules on the files that changed and prints what they find.
5. When both sides have new commits, it stops when their `store_format` differs. Otherwise it gives [a new file whose name is taken](#two-new-files-with-one-name) another one, merges both sides in memory, and joins the files in which git finds a conflict; see [Joining a page](#joining-a-page).
6. It checks every file that differs from either side with the checks of a save, and [the proposals and answers](#proposals-in-a-merge). It formats nothing.
7. It makes a merge commit with this side as the first parent, and pushes it.
8. It repeats step 3 for the files that change, and moves the store folder and the branch to the merge.

- A question in step 5 or an error in step 6 changes nothing in the store folder and pushes nothing. The message names the files. The saves stay on this machine until `kuma sync` has an answer to each question, or until a save corrects the error; see [Correcting joined files](#correcting-joined-files). What `kuma` cannot settle is in [the plan](plans/2026-12-22-merge-two-machines.md).
- A rejected push stops the pull, and `kuma` does not try again by itself.
- After the push, this machine can stay behind: when a file is edited during the push, or when another git command changes the branch. The merge is on the remote, so the next pull goes on from there.
- Edits outside the files that change stay as they are, staged or not. Nothing is stashed.
- The store and its remote must share exactly one last commit, because the checks compare both sides with it.

Git decides nothing that its settings can change:

- The merge runs `git merge-tree` in an empty git folder that reads the objects of the store, without the owner's settings, attributes and `GIT_` variables. A `merge=union` in any of them would join a yes and a no.
- The merge detects no renames, because an edit of a forgotten item could land in another item.
- The move is `git merge --ff-only` with `--no-overwrite-ignore`, because git otherwise overwrites an ignored file without a word. Other options undo settings that stop the move or leave the branch behind, and `kuma` compares the branch with the target afterward. It names the strategy `ort` and empties `branch.<name>.mergeOptions`. Without that, the strategy `ours` there or in `pull.twohead` makes a merge that drops the changes of the other machine.

### Two new files with one name

Two machines can each make an item under one name, such as a page about the same person.
The file that is on the remote keeps its name, and the one of this side gets the next free name, such as `jane-doe-2.md` (D-50).

- The new name stands in a commit of its own on top of this side, which the merge then joins. Nobody else has seen the old name, because it was not pushed.
- A name is free when no file of the ancestor, of either side or of the store folder has it. An item of `history/` is named after its page, so it follows a page that gets another name, and otherwise gets the next number.
- The raw file of a source gets the same number as its item, also when both machines took in the same file.
- Every field, link and source of a dated line on this side that names the old file gets the new name. The files of the other side keep theirs, because they mean the other file. The words of a dated line, code and the raw text of a source stay as they are, also when they hold the path.
- The pull stops when it cannot change a link, such as one with a coded letter, or when an edit that no save took names the file.
- `kuma` names both files, so that Claude reads them and writes everything on one page when they are about the same.

This holds for items and their raw files. Any other file that both sides added, such as a kind file, is a question.

### Joining a page

`kuma` joins an item, `hot.md` or `erased.md` part by part, with the ancestor as the reference (D-49).
The parts are each field, the text of each section, and each item of a section that holds only a plain list, such as a dated line.

- A part that one side changed takes that change. A line that one side added stays, and a line that one side took away goes.
- `updated` takes the later date.
- A new dated line stands in the order that the kind declares, after the lines with the same date. Another new line follows the line that it follows on the other side.
- A line is known by its whole text. When both sides took the same line away, their new lines in that section can be two versions of it. A new line counts as one when it has the same date or at least half of the words, and without such a line every new one counts. In another section, to which the line can have moved, only the words count. When the versions differ, they are a question.
- A field or a text that both sides changed differently is a question.
- `kuma` names each page that it joined, so that Claude reads it and asks the owner when two lines contradict each other.

A file is one question as a whole when it has another form, when one side deleted it, or when it is a kind file or `.kuma.toml`.
The same holds when a check in [Proposals in a merge](#proposals-in-a-merge) stops and no question about a part settles it.
`kuma` also looks for questions in a file that git joined cleanly, because git joins an edit and a deletion of one line when other lines stand between them. Without a question, the file stays as git made it.
Two raw files with one name that no item names are no question, because an answer would lose one of them. No save makes such a file.

### Settling a question

`kuma sync` prints a key, the file, the part and both versions of each question. `--this <key>` keeps the version of this machine and `--other <key>` that of the other one.

- A question also says when one machine saved the owner's yes to a proposal and the other the no, and which machine forgot something in a save that changed the file, or deleted the file in a save without a "forget this". Claude then needs no git command to find it. An answer that only one machine saved is not named.
- An answer chooses between two saved versions, so it cannot invent a third one. A correction is a save afterward.
- The key is made from the file, the part and both versions, so an answer never takes a text that Claude has not seen.
- The answers wait in `kuma/answers` in the git folder until the push. They hold only as long as both machines share the same last commit. A command with an answer to no question stores none of its answers. `kuma` also deletes them when the joined files break a rule, so that Claude can answer otherwise.
- A version is not printed when its file holds a secret or hidden characters, or when that check did not run or read other bytes.
- Every check of a merge runs on the result. An answer replaces the checks of the proposals and the facts for the lines that its question showed, but nothing that a machine forgot can come back.
- When one machine holds the owner's yes and the other the no, the answer that stays becomes a trailer of the merge commit, unless a yes stays for one proposal of the item and a no for another. A yes stays when the joined file states the proposal, and otherwise a no. Where one of the three versions holds the same words on two dates, or the yes reworded the proposal, the answers to the questions that replace the line decide.

### Correcting joined files

Two saves can each keep every rule and break one together. A page passes its size limit, or a new link names an item that the other machine deleted.
The file with the error can be one that this side does not hold, so no save on this machine reaches it.

`kuma sync --correct` moves the store folder to the merge and pushes nothing (D-51). Claude corrects the files there, and the next save checks and pushes.

- It holds back every push until the joined files pass. A merge commit that is not on the remote marks this state, so no file has to remember it. Before the push, `kuma` checks each file that differs from a side of such a merge again.
- It does so only for an error that a save can correct. A question, a proposal or a forgotten line that would come back, a secret and hidden characters stop the merge as before.
- When the other machine pushes meanwhile, the next pull joins its saves too, and the check still covers the files of the first merge.
- `kuma start` says that joined files wait.

### Proposals in a merge

This check runs on every merge, because git can join two changes cleanly and still lose an answer.
A line or an item waits when its mark or its `status` is `proposed` or `set-aside`.
A line is known by its file and its whole text without the mark, with the date and the source. Equal lines in one file count once.

The merge stops when one of these is true, and `kuma sync` then asks about each file that the message names:

- **A proposal is lost or comes back.** The result must hold a mark that both sides hold or that one side added, and not one that a side took away. An item that a side deleted answers nothing here, also with a `--no`, so a line of it that the other side moved away waits again. A line that one side moved to another file is the same line there, so the answer of the other side counts for it.
- **A fact would come back.** One side took a dated line away or changed its words, and the other side moved it to another file, or gave it a new date. The same words that a side adds on another date are another fact. The plain text of a page is not compared here.
- **A fact would go away.** Both sides removed a duplicate, each from another page, so the result holds the words nowhere.
- **A yes meets a no.** The last answer of one side to a proposal of the ancestor is a `Yes:`, and that of the other is a `No:`. A trailer names only the item, so the answer belongs to each proposal that its commit took away. A proposal that waits again has no answer. After an earlier merge, the answer that the merge kept counts, as its trailer or else its text shows. A yes and a no for two different proposals of one item stop nothing.
- **A forgotten line can come back.** A "forget this" of one side changed a file, other than `erased.md`, that the other side changed too, also when that change has nothing to do with the forgotten text. A new file that only shares its name with one of the other side does not count (D-50). The same holds for a file of the result with a dated line that the "forget this" took away and that the last commit of that side does not hold there. For this comparison the date and the mark do not count.
- **Another forgotten text can come back.** A file of the result holds a plain line, a `title` or a `summary` that the "forget this" took away and that the last commit of that side holds in no file. The three are compared with each other, and the marker of a list item, a task or a quote does not count. Headings, other fields and lines with only links are left out, because many items hold the same ones.

The merge does not ask again for an answer that a save of either machine needed. A commit that skipped `kuma save`, or that an earlier version made, can therefore bring a fact without an answer.

### A crash

A crash before the push leaves objects that no branch names, and a crash after it leaves a machine that is behind its remote.
For a crash inside the move, `kuma` writes this side and the target to `kuma-move` in the git folder before it moves, and deletes the file afterward.
Every command that saves or pulls first undoes such a move, and `kuma` also undoes it at once when git fails:

- When the branch is at the target, or holds later commits on top of it, the move is done, and nothing changes. When another merge joined the target to the branch, `kuma` stops and changes and pushes nothing, because that merge can lack changes of the other machine.
- A file with neither the version of the branch nor that of the target is half-written, or somebody edited it. `kuma` first copies it to `kuma/aside/` in the git folder, unless an equal copy is there.
- A file of the move that is missing was deleted by somebody or by the move, or the move had not written it yet. These look the same on disk, so `kuma` lists every such file in `kuma/missing` in the git folder before it puts one back.
- Then every file that the move touched goes back to the version of the branch, in the index and in the folder.
- A save that names a file that its own undo set aside or found missing stops, because the file holds the last commit again and not what Claude wanted to save. When somebody deleted the file, Claude deletes it again and repeats the save. A missing file that changed again since the undo stops nothing.
- A save of other files goes through. It and `kuma edit` name the missing files once.
- Every save and `kuma edit` name the files in `kuma/aside/` until Claude has removed them.

The lock is a lock of the operating system on `kuma-save.lock` in the git folder. The system releases it when the command ends, also when it is killed, so the file that stays blocks nothing.
A git command that `kuma` started lives on when only `kuma` is killed. On Linux and macOS it holds the lock too when it changes the store, so the next command cannot undo a move that still runs.
When git itself is killed, it can leave a lock of its own, such as `index.lock`. The next save names that file, and Claude deletes it when no git command runs.

## Checks

Two checks guard a save (D-16).
The pre-commit hook of the store runs the same checks on a plain `git commit`.
`kuma init` and `kuma use` set `core.hooksPath` in the store's own git settings, so a global hooks folder does not hide the hook.

| Check | Covers |
|---|---|
| rumdl | The form of the markdown, and that every relative link in a body points to an existing file, in the files that the save or the commit changes. It skips `sources/`, because raw material stays byte for byte. |
| `kuma check` | The field block, the fields and values of the kind, the order of its dates, the status against `replaces` and `replaced_by`, the `##` headings, the folder and the file name, paths in fields, dated lines with their sources and dated sections, links on a page, the links of linked text, links in double-bracket form, the never rules, hidden characters, raw files, links in the notes of a source, and the size limits. |

`kuma save` also compares each changed paragraph and line with the sources that it links to, and notes with their own raw file (D-41). It prints what neither a source nor another linked item holds, and refuses nothing.

- `rumdl fmt` may rewrite spacing only. Some of its other fixes change meaning: a paragraph that starts with `#52` becomes a heading. Every other finding is fixed by hand.
- `rumdl check` is the gate, because `rumdl fmt` exits 0 with findings left.
- `kuma` calls the `rumdl` command and not its Rust library, because rumdl's stability policy covers the command only. It passes `--no-code-block-tools`, because the `.rumdl.toml` of a store can name commands for rumdl to run, and it sets the output format, because `kuma` reads the findings from the output.
- `rumdl` reads no symlink, and no file in a folder that is a symlink, because `rumdl fmt` would rewrite a file outside the store.
- Each rule of `kuma check` has a code, such as `K003`. A code never changes meaning. The codes are defined in `src/finding.rs`.
- Paths in fields, two current versions of one item, the sources of dated lines, the links of linked text and the links between source items and raw files are checked in the whole store, because a change to one file breaks them in files that did not change. A save also checks the links on every page to a file that it deletes, and a pull those to a file that either machine deleted. Any other dead link on a page that did not change stops no save, except in linked text and in the notes of a source, and `kuma check` reports it. The other rules run on the changed files, with two exceptions. A save that changes a kind file checks every item of that kind. A save that changes the never rules checks the whole store.
- A page holds at most 500 lines and 40,000 characters, and the core at most 200 lines (D-17).
- A page past the limit gets a K012 finding, which asks for its oldest lines to move to a history item. Claude makes that item and moves the lines, and `kuma save` checks that no line is lost (D-28).

## Known weak points

The limits of the protection are in [Security](security.md#what-kuma-does-not-protect).

- A line can move back from "Earlier" to its section without an answer, and it can reach "Earlier" in two saves by way of a section that gets a new fact.
- Nothing but the rule keeps Claude from acting on a `proposed` item. The save checks only that the owner's answers agree with the diff.
- A new state of a commitment needs no answer, so Claude can set one that the owner stated to `done` or `dropped`, with the source `claude`. An answer for each settled commitment would stop ordinary work.
- A fact that keeps its words can get another source, such as `owner` for `claude`, without an answer.
- A claim that a later save states with the source `owner` passes, because `kuma` compares the files of one commit. So does a claim that one save replaces with other words of the source `owner`, because `kuma` compares no meaning.
- Texts that move to another page can change their order there, and a dated line can move to any place, also on its own page. So either can end up below another heading or list item without an answer, or a dated line on a page that is not `current`. A check of the order would ask about most merges of two pages.
- The same words on another page of the save count as the same fact, whatever their date, because a merge of duplicates needs no answer. A join of two machines compares the words too, so one of two dates that one machine deleted can come back when the other machine moved it.
- A text that stands only inside a link counts as no words, and the definition of a kind decides which texts and fields count. So a save that changes only a kind file changes which texts are protected on every page of the kind.
- `kuma` does not protect the words of the core. The skill tells Claude to ask before it changes them.
- A save that replaces one topic of `erased.md` by another counts as a correction, so the log still shows an item that the same save deletes. No comparison of words can tell the two apart.
- A false `--yes`, `--no` or `--withdraw`, and a false source or origin, pass when the diff agrees.
- The miss signal depends on the owner or Claude noticing a repeat.
- The size limits have no measured values behind them.
- No study compares these choices for a store that an agent maintains for one person.
- The lock orders the saves but cannot separate two sessions' edits to one file, so the first save carries both edits. The merge (D-36) joins the commits of two machines, not two edits in one working folder. This is accepted for the first version.
- The other machine does not see that a conflict waits, and can contradict an answer that waits.
- When two machines each replace the same item, both new items stay `current`, and `kuma check` does not name them. The question of the merge shows only the two paths in `replaced_by`.
- A clean merge can hold an unmarked line twice, and `kuma` does not notice. This includes a check that two machines moved to different days.
- Nothing tells whether Claude looked before it set the next day of a check.
- An answer that the owner gave with a plain `git commit` carries no trailer, so a merge does not see it as a yes against a no. A merge also misses one when a side first moved the line to another item.
- `kuma` cannot tell that a line says something forgotten in other words, and does not see a forgotten sentence inside a longer line or broken over two lines. It compares a dated line only with dated lines. A short forgotten line, such as "None.", stops a merge when the other machine writes the same one.
- In a store of 10,000 pages, the text of `kuma start` takes more than 6 seconds. With a slow fetch and a check, the hook can then pass its 10 seconds, and that session starts without the core. The next start tells the news.
- Each fetch that `kuma start` stops can leave the part that it downloaded, a file `tmp_pack_*`, in the git folder of the store. On a slow connection these files add up until a save fetches.
- When something ends `kuma start` while it fetches, that fetch and its ssh run on until they end by themselves. They hold no lock.
- The undo of a move can disturb another git command that holds `index.lock` at that moment.
- On Windows, a git command does not hold the lock of a `kuma` that was killed. When the next command undoes the move while that git command still runs, a later save can take back a change of the other machine; the git history keeps it.
- The oldest git version that has every option of the merge is not known.
