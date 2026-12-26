# Kuma: architecture

Kuma is a persistent memory that Claude keeps for one person, the owner.
The memory is a set of markdown files in a git repository, called the store.
The `kuma` program creates, checks and saves the items in the store.

This document states what Kuma is and why it is built this way.
Each decision has an entry `D-NN` under [Decisions](#decisions).
The decisions live in this document and in no second file.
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
| `kuma sync` | Pulls, joins and pushes, and prints each question of the join. `--this <key>` and `--other <key>` answer one; see [Settling a question](#settling-a-question). `--join` brings joined files that break a rule into the store; see [Correcting joined files](#correcting-joined-files). |
| `kuma kinds` | Prints the texts of every kind, and reports a default kind that has a newer revision. |
| `kuma list` | Prints the list of all items, each with its title and summary. |
| `kuma links <path>` | Prints what a file points to and what points to it; see [Links](#links). |
| `kuma new <kind>` | Creates an item from the template of its kind, and prints the texts of that kind. With `--file`, a source also gets a copy of that file, and with `--web-page` the text of a downloaded page; see [Raw files](#raw-files). When a page of the same kind has the same title or alias, it names that page and creates the item all the same, because two people can share a name. |
| `kuma check` | Checks the store against Kuma's own rules. |
| `kuma save [<path>…]` | Formats, runs both checks, checks the owner's answers that Claude names against the diff, commits the named files, pulls and pushes. Claude names the files that the session changed, deleted ones included; a save with only `--used`, `--missed` or `--checked` names none. |
| `kuma log` | Prints the running record, derived from the git history. |
| `kuma health` | Prints what a program can find in the whole store for Claude to look at, and the items that changed since the last health check; see [The health check](#the-health-check). |
| `kuma start [core\|index]` | Prints what Claude reads when a session starts; see [The start of a session](#the-start-of-a-session). |
| `kuma version` | Prints the version, and looks whether a newer release exists. `kuma --version` prints the version only. |

The first four commands are for the owner: two for setup and two for optional browsing.
Claude runs the others (D-21).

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

A change that lowers the level in `[never]` or adds to the allowance list needs `kuma save --confirm`; see [The never rules](security.md#the-never-rules).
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
- Claude names what no diff shows in options of `kuma save`: `--yes <item>` and `--no <item>` for the owner's answers, `--withdraw <item>` for a proposal that it takes back, `--used <item>` and `--missed <item>`, and `--checked <commit>` for a finished health check. `kuma save` writes them as trailers of the commit message, such as `Used: people/jane-doe.md`.
- `kuma save` checks each answer against the diff of the item that it names, and refuses the save when they disagree. `--yes` needs every removed line with a mark to have its own added line without a mark in the same section, with the same source or with the same date and text, or `status` going to `current`, or a new fact that the owner did not state, or changed words of a fact. `--no` and `--withdraw` need removed lines with a mark that have no such added line, the deletion of an item that waits, or `status` going to `rejected` for `--no` and to `replaced` for `--withdraw`.
- On a commitment that stays, `kuma save` tells the answers apart by the added line with the same opening date and text. `--yes` needs the proposed state. `--no` and `--withdraw` need the exact line, with its state and source, that the file last held without a mark. `kuma save` reads that line from the git history, because the proposal can stand in its place in the last commit.
- `kuma save` refuses a change that needs an answer and has none; see [What needs the owner's answer](#what-needs-the-owners-answer).
- `kuma check` refuses two identical proposed lines in one item, so `--withdraw` serves for a proposal that repeats another in other words, or with another date or source, and for one that Claude rewords or finds wrong. A withdrawal counts as neither a yes nor a no.
- An item named in more than one of `--yes`, `--no` and `--withdraw` in one save is refused, because in a diff a confirmed line that was edited looks like a rejected line that was replaced. Claude saves the two answers apart.
- A save with only `--used`, `--missed` and `--checked` makes a commit without a change to a file.
- No option of `kuma save` other than `--confirm` starts with `--confirm`, so that the ask rule `Bash(kuma *--confirm*)` matches no other option.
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
- `kuma save --checked <commit>` records the finished check, also when nothing changed. It names the commit that `kuma health` read and printed, because another session or machine can save something while Claude reads. The next check starts from the commits that this one did not read, so it also names the pages that Claude corrected in this one.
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

After a removal, `kuma check` reports every path in a field and every source of a dated line that still points at the removed path, in the whole store.
rumdl reports a link in a body that points at it only in the files that the save or the commit changes.
The same commit fixes them. A line that rests on a forgotten source goes too, or names `owner` when the owner confirms it.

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
| The joined files break a rule | `kuma sync --join`: move the store folder to them without a push, and the save that corrects them pushes (D-51) |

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

`kuma sync --join` moves the store folder to the merge and pushes nothing (D-51). Claude corrects the files there, and the next save checks and pushes.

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
| `kuma check` | The field block, the fields and values of the kind, the order of its dates, the status against `replaces` and `replaced_by`, the `##` headings, the folder and the file name, paths in fields, dated lines with their sources and dated sections, the links of linked text, links in double-bracket form, the never rules, hidden characters, raw files, links in the notes of a source, and the size limits. |

`kuma save` also compares each changed paragraph and line with the sources that it links to, and notes with their own raw file (D-41). It prints what neither a source nor another linked item holds, and refuses nothing.

- `rumdl fmt` may rewrite spacing only. Some of its other fixes change meaning: a paragraph that starts with `#52` becomes a heading. Every other finding is fixed by hand.
- `rumdl check` is the gate, because `rumdl fmt` exits 0 with findings left.
- `kuma` calls the `rumdl` command and not its Rust library, because rumdl's stability policy covers the command only. It passes `--no-code-block-tools`, because the `.rumdl.toml` of a store can name commands for rumdl to run, and it sets the output format, because `kuma` reads the findings from the output.
- `rumdl` reads no symlink, and no file in a folder that is a symlink, because `rumdl fmt` would rewrite a file outside the store.
- Each rule of `kuma check` has a code, such as `K003`. A code never changes meaning. The codes are defined in `src/finding.rs`.
- Paths in fields, two current versions of one item, the sources of dated lines, the links of linked text and the links between source items and raw files are checked in the whole store, because a change to one file breaks them in files that did not change. The other rules run on the changed files, with two exceptions. A save that changes a kind file checks every item of that kind. A save that changes the never rules checks the whole store.
- A page holds at most 500 lines and 40,000 characters, and the core at most 200 lines (D-17).
- A page past the limit gets a K012 finding, which asks for its oldest lines to move to a history item. Claude makes that item and moves the lines, and `kuma save` checks that no line is lost (D-28).

## Decisions

| ID | Decision | Status |
|---|---|---|
| D-01 | [The program and the store are separate repositories](#d-01-the-program-and-the-store-are-separate-repositories) | accepted |
| D-02 | [Three questions decide what is remembered](#d-02-three-questions-decide-what-is-remembered) | accepted |
| D-03 | [Rules for Claude's behavior stay outside the store](#d-03-rules-for-claudes-behavior-stay-outside-the-store) | accepted |
| D-04 | [Kinds are configurable](#d-04-kinds-are-configurable) | accepted |
| D-05 | [Default kinds are copied into the store, with no hidden layer](#d-05-default-kinds-are-copied-into-the-store-with-no-hidden-layer) | accepted |
| D-06 | [A kind is a TOML definition plus a markdown template](#d-06-a-kind-is-a-toml-definition-plus-a-markdown-template) | accepted |
| D-07 | [The lifecycle is fixed, and a kind only chooses among behaviors](#d-07-the-lifecycle-is-fixed-and-a-kind-only-chooses-among-behaviors) | accepted |
| D-08 | [A change to a kind never rewrites items silently](#d-08-a-change-to-a-kind-never-rewrites-items-silently) | accepted |
| D-09 | [Every kind loads at the start of a session](#d-09-every-kind-loads-at-the-start-of-a-session) | accepted |
| D-10 | [Standard markdown links, not double brackets](#d-10-standard-markdown-links-not-double-brackets) | accepted |
| D-11 | [Folders for the kind, fields for fixed values, links for topics, no free tags](#d-11-folders-for-the-kind-fields-for-fixed-values-links-for-topics-no-free-tags) | accepted |
| D-12 | [No recall on every message](#d-12-no-recall-on-every-message) | accepted |
| D-13 | [Use does not renew a date](#d-13-use-does-not-renew-a-date) | accepted |
| D-14 | ["Forget this" is an ordinary commit](#d-14-forget-this-is-an-ordinary-commit) | accepted |
| D-15 | [Each save commits, pulls and pushes, and nothing runs in the background](#d-15-each-save-commits-pulls-and-pushes-and-nothing-runs-in-the-background) | accepted |
| D-16 | [rumdl for the markdown, `kuma check` for Kuma's own rules](#d-16-rumdl-for-the-markdown-kuma-check-for-kumas-own-rules) | accepted |
| D-17 | [200 lines for the core, 500 lines and 40,000 characters per page](#d-17-200-lines-for-the-core-500-lines-and-40000-characters-per-page) | accepted |
| D-18 | [The owner sets the level of each never category](#d-18-the-owner-sets-the-level-of-each-never-category) | accepted |
| D-19 | [The rules for secrets come from the betterleaks command](#d-19-the-rules-for-secrets-come-from-the-betterleaks-command) | accepted |
| D-20 | [A false alarm is allowed by a hash in one list](#d-20-a-false-alarm-is-allowed-by-a-hash-in-one-list) | accepted |
| D-21 | [The owner types no `kuma` command in daily use](#d-21-the-owner-types-no-kuma-command-in-daily-use) | accepted |
| D-22 | [A dated line is read from both ends](#d-22-a-dated-line-is-read-from-both-ends) | accepted |
| D-23 | [A commitment keeps its opening date](#d-23-a-commitment-keeps-its-opening-date) | accepted |
| D-24 | [The running record is derived from git and has a closed list of events](#d-24-the-running-record-is-derived-from-git-and-has-a-closed-list-of-events) | accepted |
| D-25 | [A merge driver joins two versions of an item](#d-25-a-merge-driver-joins-two-versions-of-an-item) | superseded by D-36 |
| D-26 | [Each relation is stored once](#d-26-each-relation-is-stored-once) | accepted |
| D-27 | [On a page, trust lives in each dated line](#d-27-on-a-page-trust-lives-in-each-dated-line) | accepted |
| D-28 | [A history item repeats the headings of its page](#d-28-a-history-item-repeats-the-headings-of-its-page) | accepted |
| D-29 | [Time sets a proposal aside and never deletes it](#d-29-time-sets-a-proposal-aside-and-never-deletes-it) | accepted |
| D-30 | [A removal follows from its reason](#d-30-a-removal-follows-from-its-reason) | accepted |
| D-31 | [A file that `kuma` cannot read stops every save](#d-31-a-file-that-kuma-cannot-read-stops-every-save) | accepted |
| D-32 | [A hook guards the changes that loosen the never rules](#d-32-a-hook-guards-the-changes-that-loosen-the-never-rules) | accepted |
| D-33 | [The browser view is a static copy](#d-33-the-browser-view-is-a-static-copy) | accepted |
| D-34 | [One review a week, and no warnings at a save](#d-34-one-review-a-week-and-no-warnings-at-a-save) | superseded by D-45 |
| D-35 | [Kuma does not look for personal numbers](#d-35-kuma-does-not-look-for-personal-numbers) | accepted |
| D-36 | [Two machines are joined by a merge in memory, and Claude settles each conflict](#d-36-two-machines-are-joined-by-a-merge-in-memory-and-claude-settles-each-conflict) | accepted |
| D-37 | [An exemption from the owner's answer covers one line or file](#d-37-an-exemption-from-the-owners-answer-covers-one-line-or-file) | accepted |
| D-38 | [What the owner hands over is saved](#d-38-what-the-owner-hands-over-is-saved) | accepted |
| D-39 | [Hidden characters stop a page and only mark a source](#d-39-hidden-characters-stop-a-page-and-only-mark-a-source) | accepted |
| D-40 | [A raw file has any type, up to 50 MiB](#d-40-a-raw-file-has-any-type-up-to-50-mib) | accepted |
| D-41 | [Notes on a source are compared with the source](#d-41-notes-on-a-source-are-compared-with-the-source) | accepted |
| D-42 | [A claim is no fact, and a fact keeps its words](#d-42-a-claim-is-no-fact-and-a-fact-keeps-its-words) | accepted |
| D-43 | [A topic page is text that links to what it rests on](#d-43-a-topic-page-is-text-that-links-to-what-it-rests-on) | accepted |
| D-44 | [The top of a page holds only what is true](#d-44-the-top-of-a-page-holds-only-what-is-true) | accepted |
| D-45 | [Claude checks the whole store when enough has changed](#d-45-claude-checks-the-whole-store-when-enough-has-changed) | accepted |
| D-46 | [A check is a dated line on the page that it belongs to](#d-46-a-check-is-a-dated-line-on-the-page-that-it-belongs-to) | accepted |
| D-47 | [A joined duplicate is deleted](#d-47-a-joined-duplicate-is-deleted) | accepted |
| D-48 | [A session starts with the newest saves and joins nothing](#d-48-a-session-starts-with-the-newest-saves-and-joins-nothing) | accepted |
| D-49 | [A page is joined line by line, and a line is known by its text](#d-49-a-page-is-joined-line-by-line-and-a-line-is-known-by-its-text) | accepted |
| D-50 | [The file that is not pushed gets the next free name](#d-50-the-file-that-is-not-pushed-gets-the-next-free-name) | accepted |
| D-51 | [Joined files that break a rule are corrected in the store](#d-51-joined-files-that-break-a-rule-are-corrected-in-the-store) | accepted |
| D-52 | [A session start names a newer release](#d-52-a-session-start-names-a-newer-release) | accepted |
| D-53 | [The tag of a release is made last](#d-53-the-tag-of-a-release-is-made-last) | accepted |
| D-54 | [A heading that the kind does not declare is an error](#d-54-a-heading-that-the-kind-does-not-declare-is-an-error) | accepted |

### D-01: The program and the store are separate repositories

Status: accepted

The program is public and the store is private.
One repository for both would publish the memory or keep the program closed.

### D-02: Three questions decide what is remembered

Status: accepted

A memory that keeps everything costs a search on every use and hides what matters.
The questions keep out what a session can find by itself and what goes stale within weeks.

### D-03: Rules for Claude's behavior stay outside the store

Status: accepted

Claude Code already loads the owner's standing instructions in every session.
A second home for the same rules would let the two drift apart.
The routing rules in the core are not such rules: they say which item to read for a task, so they belong to the store that they navigate.

### D-04: Kinds are configurable

Status: accepted

Owners remember different things.
A fixed set of kinds would force a person's own categories into the nearest default one.

### D-05: Default kinds are copied into the store, with no hidden layer

Status: accepted

With built-in kinds, an upgrade of the program would change what a store means without a commit in that store.
With a layered lookup, the definition in force is not visible in any one file.
The cost of copying is that a copy does not receive later fixes; the stamp lets `kuma` report the difference.
An update of a copy is a change to a kind, so it happens only on the owner's yes and never by `kuma` alone.

Rejected: built-in kinds that a store file overrides.

### D-06: A kind is a TOML definition plus a markdown template

Status: accepted

One pair of files per kind keeps edits to two kinds from conflicting and gives each kind its own history.
TOML requires quotes around every string, so a value such as `no` stays text.
YAML 1.1, and the readers that still follow it, turn an unquoted `no` into false; the core schema of YAML 1.2 does not ([YAML 1.2.2, section 10.3.2](https://yaml.org/spec/1.2.2/#1032-tag-resolution)).
The template stays markdown, so that items keep one syntax.
A template holds no comments, because a comment would be copied into every item and would be a second home for a rule that the texts of the kind already state.

Rejected: one file for all kinds; YAML for the definition.

### D-07: The lifecycle is fixed, and a kind only chooses among behaviors

Status: accepted

The status values, the dated line, the path as identity and the commit path are what the checks and Claude's instructions depend on.
If a store could redefine them, no check and no instruction would hold for every store.
Kinds do not inherit, so no rule is needed for a conflict between a kind and its parent.

### D-08: A change to a kind never rewrites items silently

Status: accepted

Refusing the commit until every item fits keeps the change and its consequences in one commit that can be reviewed and reverted.
Tools that migrate content automatically have user reports of lost data.

Rejected: an automatic migration; reporting the items that no longer fit without blocking.

### D-09: Every kind loads at the start of a session

Status: accepted

Claude cannot choose a kind that it has not seen, and the texts of a personal store are short.
The limit of about 30 follows guidance for the number of tools that a model chooses among: accuracy "degrades once you exceed 30–50 available tools" ([Anthropic, tool search](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool)).
Loading names first follows the listing of skills in Claude Code, which keeps every name and drops descriptions past a budget ([Claude Code, skills](https://code.claude.com/docs/en/skills)).
Both are inferences: no study measures the choice among kinds of notes, or whether naming the neighboring kind in a text improves it.

### D-10: Standard markdown links, not double brackets

Status: accepted

rumdl reports a standard link to a missing file.
It does not report a double-bracket link to a missing item.

### D-11: Folders for the kind, fields for fixed values, links for topics, no free tags

Status: accepted

A folder and a field can be checked, and a free tag cannot.
This layout is chosen for what can be checked and for the cost of a search, not for better answers.
One preprint, not peer reviewed, compares shapes of agent memory: a hierarchy that the agent organizes, a verbatim dump, and retrieval of chunks ([arXiv 2607.26637](https://arxiv.org/abs/2607.26637)).
It reports that "organized stores roughly halve retrieval cost where material is large", that "organization erodes for all but the strongest management agent", and that "no agent we measure converts organization itself into better answers".
The first finding supports the cost argument, and the second supports checking every commit.
The preprint does not study tags.

### D-12: No recall on every message

Status: accepted

The core and the routing rules load once.
A lookup per message would spend context on every turn, whether or not the turn needs the memory.

### D-13: Use does not renew a date

Status: accepted

Reading an item does not make it true.
Only a confirmation by the owner or a check against a live source does.

### D-14: "Forget this" is an ordinary commit

Status: accepted

A rewrite of the history needs a forced push, breaks every other clone, and still leaves copies on the host for a time.
An ordinary deletion removes the text from what Claude reads, which is what the command is for.

### D-15: Each save commits, pulls and pushes, and nothing runs in the background

Status: accepted

A commit per change gives each change its own check and its own entry in the history.
A push with each save keeps every machine current without a step that someone must remember.
The cost is small: GitHub sends no notification for a push, and its guidance of at most 6 pushes per minute is far above what a session saves ([GitHub, repository limits](https://docs.github.com/en/repositories/creating-and-managing-repositories/repository-limits)).
A failed push stays local and is tried again, so a save works without a network.

No process syncs in the background, because background sync fails without anyone seeing it.
One sync tool for Claude's memory, claude-memsync, stayed stuck for about three months while its status said that it ran.
A Logseq user reports that the timer for git commits kept corrupting the `.git` file, and suspects hibernation as the cause ([Logseq issue 11614](https://github.com/logseq/logseq/issues/11614)).

Rejected: one push per session; a background process.

### D-16: rumdl for the markdown, `kuma check` for Kuma's own rules

Status: accepted

rumdl knows markdown and the links between files.
It does not know fields, kinds or dated lines, so those rules live in `kuma`.

### D-17: 200 lines for the core, 500 lines and 40,000 characters per page

Status: accepted

The core is loaded in every session.
Claude Code's guidance for an instruction file that loads in every session is to "target under 200 lines" ([Claude Code, memory](https://code.claude.com/docs/en/memory)).

A page is read on demand, and three reasons set its limits.
Claude Code's read tool returns a whole page of that size in one call; above at least 25,000 tokens it returns only a first part ([Claude Code, tools reference](https://code.claude.com/docs/en/tools-reference)).
Anthropic's guidance for the body of a skill, which Claude also reads on demand, is to keep it under 500 lines ([Anthropic, skill best practices](https://platform.claude.com/docs/en/agents-and-tools/agent-skills/best-practices)).
And the NoLiMa benchmark measures that accuracy declines as the input grows, with "considerable drops even at 2K-8K tokens" ([arXiv 2502.05167](https://arxiv.org/abs/2502.05167)).
The limit of 40,000 characters is not a point at which Claude Code cuts a file.

### D-18: The owner sets the level of each never category

Status: accepted

The store belongs to the owner, who decides what it may hold.
A key or a token is almost never wanted in a memory, so `secrets` blocks by default.

Rejected: a check that no setting can turn off.

### D-19: The rules for secrets come from the betterleaks command

Status: accepted

A maintained rule set covers far more services than a list written for Kuma would.
The gitleaks project takes security patches only, and its README points to Betterleaks as its author's current project.
Betterleaks 2 filters most matches with scripts in the Expr language, some of which count tokens with a tokenizer, and it decodes base64 and pairs rules.
Rebuilding that engine in `kuma` would lose rules or drift from upstream, so `kuma` calls the command, as it calls rumdl.
The version and the hash of its rules are pinned, so that an upgrade of the rules is a visible change of the program.
The three generic rules are left out because they match ordinary prose, and a memory is mostly prose.

Rejected: a list of patterns written for Kuma only; the generic rules; the rules of Betterleaks built into `kuma` with its own evaluator for the filters; the rules of gitleaks.

### D-20: A false alarm is allowed by a hash in one list

Status: accepted

One list in the store shows every exception in one place, and a change to it needs the owner's yes.
A marker on the line would let the same edit add a secret and switch off the rule that finds it.
The list holds a hash, so it never repeats the text that it allows.

Rejected: a marker on the line.

### D-21: The owner types no `kuma` command in daily use

Status: accepted

The point of the memory is that the owner talks and Claude does the work.
So Claude runs `kuma`, and the owner answers yes or no in the conversation.
Only setup and optional browsing are commands for the owner.
The command that writes is named `kuma save`, for what it does for the owner, and each save is one git commit.

### D-22: A dated line is read from both ends

Status: accepted

The date on the left and the source on the right have closed forms, so everything between them can be the text.
The text then needs no escape for a `|`.
An escape such as `\|` would show in a markdown renderer like a separator, and would need a rule for code spans.
The source is a closed set, so that every source can be found again.
The source `claude` is found through the history of the line, with `git log -L`, which follows the line back through its edits; `git blame` names only the last commit that changed it.

Rejected: an escape for `|`; `session` as a source, because it names nothing that can be found.

### D-23: A commitment keeps its opening date

Status: accepted

With one date that moves at each change of state, the day on which a commitment was made is lost, and the line changes its place in the list.
The opening date is fixed, and the state carries its own date.
In a test of 9 runs across three Claude models, all 63 lines that the models wrote in this form were valid. All 18 lines with a `|` in the text kept it unescaped, and all 36 changes of a state and its date were correct.

### D-24: The running record is derived from git and has a closed list of events

Status: accepted

The git history already holds every change, so the record is derived from it and not stored: a stored file is a second copy that can disagree with the history, and a plain `git commit` would be missing from it.
Every event that a diff shows comes from the diff, so Claude cannot forget it.
Claude names only what no diff shows: the owner's answers, that an answer used an item, and that the owner pointed out a miss.
A closed list can be counted for the weekly review, and a free note cannot.

Claude names the item of each answer, because a diff alone counts a line that was set aside, moved to a history item, merged or fixed to fit a kind as rejected, and the rejections steer what Claude proposes.
Claude names the item and not the line, so no line needs an id and no line text passes through the shell.
`kuma save` checks each answer against the diff, and the commit holds the text of the line before and after.

No AI memory tool that the research for Kuma checked stores an approval as an event of its own: Mem0 keeps a history of adds, updates and deletes ([Mem0, storage.py](https://github.com/mem0ai/mem0/blob/main/mem0/memory/storage.py)).
Git review records an acceptance in the commit, as the `Reviewed-by` trailer does ([Linux, submitting patches](https://www.kernel.org/doc/html/latest/process/submitting-patches.html)).

Claude withdraws its own duplicate proposal with an event of its own: keeping it makes the owner answer the same thing twice and uses the cap of 7, and counting it as a no records a rejection that the owner never gave.

Rejected: one file per session under `log/`; one file per machine and day; answers derived from the diff alone; answered lines named by their text or their line number; a free note on each line; ids on dated lines.

### D-25: A merge driver joins two versions of an item

Status: superseded by D-36

The driver needs a setup on each machine and rules for when two lines are the same, and Claude can settle the same conflicts without it.

Every save rewrites `updated`, and every new line of a dated section is inserted at the same place.
Without a driver, two machines that edit one item on different days get a conflict on both.
The driver settles what has one right answer and leaves the rest to the owner.
It merges a dated section against the common ancestor, so that a line that one machine deleted does not come back.

### D-26: Each relation is stored once

Status: accepted

A relation that is written on both items needs a check that the two agree, and every edit has to change two files.
The reference field is the one home, and `kuma` computes the reverse direction on request.
Nothing generated is stored, so nothing generated can be stale; a cache that git ignores is added only if a store gets slow.
A topic page has no `rests_on`, because its text links each item where it uses it (D-43).

Rejected: reverse lists on pages; a stored index.

### D-27: On a page, trust lives in each dated line

Status: accepted

A page changes line by line, and each line is confirmed by itself.
One `verified` date for the whole page would claim more than anyone checked.

### D-28: A history item repeats the headings of its page

Status: accepted

A moved line keeps the section that it left, so a closed commitment stays apart from a plain line.
Every dated section can then move its oldest lines, not only "Entries".
A dated section holds only dated lines, so that the check sees every line in it.
"Entries" holds events about the subject of the page, such as a meeting, a release or a move; edits to the page are in git and in the running record.

### D-29: Time sets a proposal aside and never deletes it

Status: accepted

Deleting an unanswered line would remove something that nobody rejected.
A line that is set aside stays findable, and the owner can still confirm or refuse it.
No AI memory product that the research for Kuma found has a waiting state, so `proposed` is Kuma's own, and this rule is revisited if proposals pile up.

### D-30: A removal follows from its reason

Status: accepted

A duplicate and a refused proposal carry information, so they stay as `replaced` and `rejected` items.
Only an item made by mistake carries none, and git keeps the record of it.
Claude merges duplicates without asking, because a merge loses nothing and the owner can undo it.
When it leaves out a fact or changes its words, that needs a yes (D-42).

### D-31: A file that `kuma` cannot read stops every save

Status: accepted

Falling back to the defaults would check items against rules that the owner did not set, and could let a secret pass.
Reading still works, so that Claude can show the owner what is wrong.

### D-32: A hook guards the changes that loosen the never rules

Status: accepted

A yes in the conversation is not visible to `kuma`.
A command on Claude Code's ask list is: the dialog shows the owner the exact change.
Only loosening is guarded, because tightening cannot let a secret in.
Rules that `kuma` cannot read count as the strictest ones, because a repair could otherwise loosen them unseen.
A change to a kind has no such guard; it is visible in the running record and can be reverted.

### D-33: The browser view is a static copy

Status: accepted

The owner sees the store as pages and as one graph without a server and without a second program that writes.
The copy is made on request in a temporary folder, so it is never stale and never committed.
A live server may follow.

### D-34: One review a week, and no warnings at a save

Status: superseded by D-45

A count of the week does not show that two pages contradict each other.

An item without links is not an error, so a warning at each save would be noise.
One short review gathers what needs the owner's attention: what was set aside, what is past its limit, what nothing links to, and the counts of the week.

### D-35: Kuma does not look for personal numbers

Status: accepted

The owner decides which numbers the store holds.
A card, account or identity number looks like an ordinary number. The check digit of a card lets one in ten random numbers through, so rows of amounts and years give false alarms.
Detection tools such as Amazon Macie and Microsoft Purview lower that rate with a list of words that must stand near the number.
Such a list needs upkeep for each language and country, and it misses a number without its word.

Rejected: a check of the number alone; a check that also needs a word near the number; a warning that the owner switches off.

### D-36: Two machines are joined by a merge in memory, and Claude settles each conflict

Status: accepted

Supersedes D-25.

`kuma` merges the last commits of both machines in memory, checks exactly that result, pushes it as a merge commit, and only then changes the store folder.
A conflict therefore leaves the folder as it was, with no stopped rebase and no hidden stash between two commands.
The push comes first, so a crash before the folder changes leaves a machine that is only behind its remote.
A merge commit keeps the commits of both machines with their dates and trailers, which the running record reads (D-24).

Claude settles every conflict with `kuma resolve`, because the owner types no git command (D-21).
Nothing is pushed while a conflict or an error in the merged files waits, so the remote never holds a state that nobody settled.
An item or a line that one machine forgot stays forgotten when the other machine edited it, and Claude tells the owner (D-14).
When one machine holds the owner's yes and the other the no for one proposal, Claude asks the owner, and the merge commit records the final answer. `kuma` stops for this also when git merges the two cleanly, because a yes that renews a date moves the line.

Rejected:

- The merge driver of D-25: git skips a driver that is not configured without a word, and leaves no conflict markers when its command is missing. A driver also has to know a line again after its date or its mark changed, and a wrong guess turns a refused proposal into a fact.
- Joining dated lines inside `kuma`, for now: it needs no setup, but the same guess about lines. It is added when Claude loses a line where both machines only added lines, or when such conflicts come more than twice a week for four weeks. That number is a guess.
- One combined commit in place of the merge: the unpushed saves lose their own dates and entries in the running record.
- The rebase of the pull: it stops in the middle on a conflict, and git runs no check on the commits that it replays.
- A copy of one version beside the other, as [Joplin](https://joplinapp.org/help/apps/conflict) makes: the copy waits unseen, and the record would show an answer that the item does not hold.

Cost: every page that both machines changed at the same place is a conflict, which takes Claude's time. While one waits, the other machine gets no save of this one and no sign of the conflict.

### D-37: An exemption from the owner's answer covers one line or file

Status: accepted

Adds to D-24 and D-30.

The check of the answers compares the versions of an item, and every exemption from it is a way for a guess to become a fact.
An exemption for a whole commit or a whole file also covers changes that it is not about: a "forget this" would free the yes for another item, and a deleted file could come back without its marks.
So each exemption covers only what gave the reason for it: the line that moves with its mark, and the line or the file that a "forget this" takes away.
A `status` that stops waiting needs an option whatever its new value is, because a later save can set the next value without one.

What Claude inferred, or took from outside, is a guess about the owner's life until the owner confirms it, so a new line or item of that kind needs a yes even when it never carried a mark.
This also covers a guess that Claude took back and later writes as a fact.
A new date of such a line needs none, because an answer for each renewed date would teach the owner to say yes without reading. Other words need one (D-42).
A `rejected` or `replaced` item needs a yes to be `current` again, because the owner refused it, or because another item holds what is true.
This includes the undoing of a mistaken replacement: `replaced` does not tell whether the item was ever a fact, because a proposal goes there too.
When the owner asks for the undoing, that is the yes. When Claude finds the mistake, it asks, or sets the item to `proposed`, which needs no option.

Claude merges duplicates without asking (D-30), and names the item with `--withdraw` when the duplicate was a proposal.

Rejected:

- An answer in the pre-commit hook: a plain `git commit` is the owner's own, and the hook sees no option.
- An exemption for what Claude did or checked itself, such as "Page created.": the source `claude` is the same for a note on work and for a guess, so a guess would pass as a note.
- A refusal of a bare address in `kuma check`: rumdl refuses it at the save, and a store that switched that rule off would stop working.

Cost: a note of Claude on its own work needs a yes or stays a proposal, a proposal that is confirmed and moved at once takes two saves, and a store with a source path that names no file needs that line fixed before its next save.

### D-38: What the owner hands over is saved

Status: accepted

Adds to D-02.

The owner sets no limit on what the store can hold.
So the three questions decide only what Claude saves unasked, and never refuse a file, a text or a remark that the owner asks to keep.
They also decide what gets a page: a source can stand alone.

A file is copied by `kuma` and not by Claude, because a copy that a model writes can differ from the original.

Rejected:

- A type for any file, such as a zip: the check cannot read what is inside, and a store in git grows with every binary file. D-40 replaces this point.
- A second copy of the same file under a new title: two sources for one text look like two independent ones.

Cost: the store holds more, so `kuma list` and `kuma start` show the summary of an item, and a search by other words can find it.

### D-39: Hidden characters stop a page and only mark a source

Status: accepted

A language model reads characters that a person does not see, so a text can carry an instruction that the owner cannot find ([AWS on Unicode character smuggling](https://aws.amazon.com/blogs/security/defending-llm-applications-against-unicode-character-smuggling)).
`kuma check` finds three forms: a tag character, the control U+202E that turns the text after it around, and three or more invisible characters in a row.
In a kind file it also reads the values as TOML gives them, where a number can stand for a character, because `kuma start` prints them.
The flags of England, Scotland and Wales are written with tag characters and pass.
One or two invisible characters in a row pass, because emoji, soft hyphens, and Persian and Indian scripts need them.

On a page, in the core and in a kind, the finding refuses the save, because Claude wrote that text and can clean it.
In `sources/` it is a warning, because a text that the owner hands over is always kept (D-38) and stays unchanged. The fields of a source item are the exception, because Claude writes them.
A pull that only moves to the commits of another machine prints the finding and does not stop, as for a secret.

Rejected:

- Removing the characters from a source: the copy would differ from the original, and the owner would not learn of them.
- A refusal of every invisible character: common texts from the web hold single ones.
- A refusal of the other controls of the order: phone numbers and names that a person copies from an address book or a chat hold them.
- Counting invisible characters across spaces: the hidden padding of many newsletters would give a warning each time.

Cost: a text that hides one or two characters between letters or spaces passes, so a determined sender can still hide a sentence.

### D-40: A raw file has any type, up to 50 MiB

Status: accepted

Changes D-38.

The owner sets no limit on what the store can hold, and a fixed list of types refused common files such as a Word document.
So `kuma` keeps a file of any type.
The check reads a file of an unknown type as text when it has no zero byte or starts with the byte order mark of UTF-16, and `kuma new` says when it cannot read a file. It judges that from control characters, because a coded file can hold no zero byte. A coded file that is written in letters, such as an armored PGP message, passes as text.

The size is the one limit left. [GitHub warns above 50 MiB and refuses a file above 100 MiB](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github), and git keeps every version for good.
Of a larger file, the store keeps the text and the place.

Rejected:

- Separate storage for large files, such as Git LFS: it is one more thing to set up and back up on every machine.
- Opening archives and office files for the check: it needs a reader for each format, and each reader is a target for a harmful file.

Cost: a secret or a hidden instruction inside a file that is no text is not found, and the store grows with every such file. Each save reads all raw files, so it takes longer as they grow: about 3 seconds with 400 MB on a laptop.

### D-41: Notes on a source are compared with the source

Status: accepted

Adds to D-38.

A model that retells a text can change a number, a date or a quote, and every link still works.
So `kuma save` reads the raw file again and prints each quote, date and number that it does not find.

- A quote counts from four words on, between double quote marks in any form or `«»`. Single quote marks do not count, because an apostrophe looks the same. The comparison reads letters and digits only, so markup and a line break make no difference. `…` in a quote stands for words that are left out.
- A number counts with its unit when that is a currency, a percentage, a million, a billion, a kilometer or a kilogram, in English or Danish. `1.000` can be a thousand or one, and either one in the source is enough. A number at the start or the end of a table cell, without a unit, fits every unit, because the unit often stands in the heading.
- A date in the form `YYYY-MM-DD` is found in the usual English and Danish forms.
- With several sources in one paragraph, one that holds the text is enough.
- The text of a PDF comes from the `pdftotext` command when it is installed. Of another file that holds no text, or more than 5 MiB of it, `kuma` says that it is not compared.
- A save waits at most 5 seconds for one PDF and about 20 seconds for the whole comparison, because a file from outside can be made to take hours. It then says that the comparison stopped, and saves.
- The comparison reads only files inside the store, and follows no symlink.
- When the store allows a secret, or does not block secrets, the output leaves out the quotes, the numbers and the paths.

It refuses nothing, because a translated quote, the owner's own words and a sum are rightly absent from the source.

Claude downloads a web page, and `kuma` opens no address, because the owner allows `kuma new` without a question and an address can carry content of the store out.
`kuma` keeps the text of the page and not its code, because the code of common pages holds public keys that the never rules refuse, and lines of some hundred thousand characters that no search can show. The parser of the html5ever crate builds the page as a browser does.

Rejected:

- The page as the web tool of Claude Code gives it: for most pages, that is a retelling.
- A second model that compares the meaning: it costs a call at each save and can be wrong in the same way.
- A reader of tags without such a parser: pages leave out many end tags, and it lost visible text.
- Notes in an item of their own: every source would have two items, and a search would find both.

In notes on ten articles in English and Danish, it printed two lines. One was a false alarm, "1980s" for "80'erne", and one named a figure that Claude had added from elsewhere. Of 308 numbers that were changed on purpose in these notes, it found 245.

Cost: a wrong number passes when the source holds the same one elsewhere, a wrong meaning always passes, and text that a page shows only after a click can be left out.

### D-42: A claim is no fact, and a fact keeps its words

Status: accepted

Adds to D-37.

A source says many things that the owner never confirmed. As proposals, they would fill the queue of questions, and as facts, they would be false.
So a line can carry the mark `claimed`, which says that its source says so. It asks nothing, and it never counts as a fact.

When Claude works each new thing into the pages that it touches, it edits many pages in each save. A changed word in a fact would then pass unseen.
So other words in a fact need the owner's yes, wherever the fact stands and whoever its source is. A correction that the owner gives in the conversation is that yes.

A new date, a new state of a commitment, a move, and an added link stay free, because the words stay the same.

Rejected:

- A question for each claim of an article: the questions pile up, and the owner says yes without reading.
- An edit that is free when the line keeps its source: every line that Claude inferred has the source `claude`, so a guess could take the place of a fact.
- A comparison of meaning: it needs a model, which can make the same mistake.

Cost: a corrected typing error in a fact needs a yes too, and a line that one page of two loses needs one when the save does not name the other page.

### D-43: A topic page is text that links to what it rests on

Status: accepted

Changes D-37 for topic pages.

The page of a topic has to explain it, by theme and not by date, and Claude rewrites it when something is added.
Dated lines alone make a log, which the reader has to put together again at every visit.
Free text loses its sources: nobody can tell where a sentence comes from, or check a number in it.
So each paragraph links to the item that it rests on, or says that it has none.

Such text says what the linked items say, and it is never a fact about the owner. So Claude writes and changes it without an answer, and a new topic page of Claude is `current` at once.
`current` then means that the page is in use, and not that the owner confirmed it.
The title and the summary name the subject and make no claim, because every session reads them.
This holds only for a page kind that has linked text, no free text and no field with words. Text under a heading that the kind does not name needs a yes, as on every page.

Rejected:

- Dated lines only: the page becomes a log.
- Free text without links: a wrong claim cannot be traced.
- A kind of its own for articles, ideas or answers: kinds that overlap are chosen inconsistently.

Cost: `kuma check` sees that a link is there, and not that the linked item says the same.

### D-44: The top of a page holds only what is true

Status: accepted

Adds to D-37 and D-42.

A page that only gets lines becomes a log, in which a reader has to find out which line still holds.
So a line that is no longer true moves, word for word, below the rest of the page. No word is lost, and the top holds one line per subject.
The new line of the owner is the reason for the move, so it needs no answer. Without a new line, the move itself says that something is over, and only the owner can say that.

`kuma` does not decide which line a new one replaces, because that needs the meaning of both. It prints the lines beside the new one, and Claude decides.

Rejected:

- Flowing text on the page of a person or a project: a summary of dated lines is a second copy, and it stays old when a line changes.
- A mark for a line that is over: the line stays on top, where every reader has to skip it.

Cost: one new line frees the move of every line of its section in that save.

### D-45: Claude checks the whole store when enough has changed

Status: accepted

Supersedes D-34. Adds the event `checked` to D-24.

Each save works one new thing into the pages that Claude finds for it. It misses a page now and then, and two pages then say different things.
A program finds what stands in fields, links and dates. Only a reader finds a contradiction, an old claim or a topic without a page.
So `kuma health` prints the first kind, and names the items that changed since the last check, so that Claude reads those and their neighbors and not the whole store each time.

The changes decide when a check is due and not the calendar alone, because a store that did not change has nothing new to find.
The record of a finished check is a trailer, as for the other events that no diff shows, so it exists also for a check that found nothing.
An item without links is still no error, and a save gives no warning about it.

Rejected:

- A check in the background: Kuma runs nothing in the background (D-15), and the owner answers in a conversation.
- A report in the store: reports pile up unread, and each one is a copy that gets old.
- A list of findings that the owner accepted, so that they show no more: it needs a rule for when such an entry is out of date.
- A record of the finished check without the commit that it read: a save of another session during the check then counts as read.

Cost: a check of many items takes Claude's time, a finding that is right as it is shows again at each check, and the next check reads the corrected pages again.

### D-46: A check is a dated line on the page that it belongs to

Status: accepted

Some things change without the owner saying so, such as a price, and only the owner knows which of them matter.
A page can hold the wish to look again, but a session reads that page only when its subject comes up.
So a section of a page holds the checks, each with the day of the next look, and `kuma start` counts those whose day has come.

Claude asks before it runs them, because many checks fill the context of a session that is about something else.
The start names the number and at most 10 pages, so its length does not depend on the number of checks.

Rejected:

- A date field on the item: one page can need several checks on different days.
- One list for the whole store: it drifts apart from the pages.
- A day on an open commitment: only a project has commitments, and a check that repeats is never done.
- A mark at the end of any dated line: every rule that reads marks has to learn it.
- The last value on the line of the check: each look then changes the words of a fact, which needs the owner's yes.
- A fixed age for each kind: it asks about things that never change.

Cost: nothing runs in the background, so a check waits for the next session after its day. A store made earlier needs the next revision of the three kinds, and a `kuma` that does not know the key `due` refuses them.

### D-47: A joined duplicate is deleted

Status: accepted

Changes D-30 for duplicates.

Every line of the second page moves to the first one, and its title and aliases become aliases there, so a search for the old name finds the first page.
The second page then holds nothing of its own, and Claude deletes it. Its history items get the next numbers of the first page.
`kuma save` refuses a join that loses a fact, unless the owner says yes (D-42).

Rejected: keeping the second page as `replaced`, because a search then finds two pages for one thing.

Cost: only the git history shows that two pages existed.

### D-48: A session starts with the newest saves and joins nothing

Status: accepted

A session that only reads saves nothing, so it never pulled, and Claude answered from an old store without knowing it.
`kuma start` therefore fetches, and moves the store folder forward when this machine has no commit of its own that the remote lacks.
A join can need a question and a push can take long, so both wait for a save, where Claude can act on the outcome.
The text says when newer saves can be missing, or that the branch has no upstream, because a failure that nobody sees is the reason for D-15.

Rejected:

- A second command that Claude runs: Claude can forget it, and the text of the start would already be old.
- A third hook for the pull: Claude Code runs the hooks of an event at the same time, so the text could be printed before the pull ends.
- A full pull with the join and the push: it can take longer than the 10 seconds of a hook, and a stopped hook tells Claude nothing.

Cost: a session starts up to a few seconds later when the remote is slow, and the start of a session changes files on disk.

### D-49: A page is joined line by line, and a line is known by its text

Status: accepted

Changes D-36: `kuma` joins the lines of a page itself, and the command that settles a conflict is `kuma sync`.

Every update of a page adds a line at the top of a section, so two machines that work on one page conflict each time in git, although nothing contradicts.
`kuma` therefore joins the page part by part, and asks only about a part that both machines changed.
A changed line is an old line that is gone and a new one, so `kuma` asks when both machines took the same line away and wrote different ones.
In a simulation of 40,000 pairs of random edits, about 1 pair in 80 got a question that it did not need. In 17 pairs, both versions of a line stayed without a question, because both sides had moved it and one had also rewritten it.
A dated line that one side deleted and the other moved stops at the check of the facts and proposals, which asks.
An answer chooses one of the two versions, because a text that neither machine saved has passed no check.

Rejected:

- An ID in each dated line: it knows a line after every change, but it stands in the text that a person reads, and an edit by hand can copy or lose it.
- A question only when the new lines are alike: in the simulation it missed 182 pairs, such as one in which one side rewrote a line fully.
- The newest version wins: it drops what the other machine saved without a word.

Cost: a question that covers several lines keeps all of one side, so Claude has to save again what is still true in the other version. Two new lines that contradict each other are not a question when no old line connects them. When one side moves a line word for word to another section, it stays there beside the other side's new version, and a line without a date also when the other side deleted it.

### D-50: The file that is not pushed gets the next free name

Status: accepted

The path of an item is its identity, and two machines can each make a file under one path before they meet.
A question about it kept one file and lost the other, so Claude had to save the lost one again by hand, and two raw files needed git.
The file on the remote keeps its name, because other machines can link to it. The other file is on one machine only, so `kuma` can still change each link to it.
A commit of its own holds the new name, so the merge, its checks and the running record read this side as they read any other.

Rejected:

- Joining both files line by line: two people with one name would become one page, and nothing could take them apart.
- A name with a part that is unique to each machine: every path gets longer for a case that is rare.
- A question that offers to keep both: the answer would always be yes.

Cost: two pages about one person stay until Claude joins them. A trailer of an unpushed save, such as `Used:`, still names the old path, which then belongs to the other file. When a plain `git commit` of the owner turned a line of the page into a proposal, `kuma save` finds the line from before under the old name only, so it refuses a no that puts the line back.

### D-51: Joined files that break a rule are corrected in the store

Status: accepted

Changes D-36: with `kuma sync --join`, the store folder moves to a merge that is not pushed.

A merge that broke a rule changed nothing, so Claude could correct only a file that this machine held. An error in a file of the other machine left this one unable to push.
In the store folder, Claude corrects the file as it corrects any other, and the save compares it with the joined text.
It needs an option, because the store then breaks a rule until the correction, and a session should choose that moment.

Rejected:

- A corrected file as an argument of `kuma sync`: Claude would have to write a whole page again, and the checks of a save would not see the change.
- Pushing the broken files and correcting them afterward: every other machine would get the error.
- Joining so without an option: a save about something else would leave a broken store behind.

Cost: until the correction, this machine pushes nothing, and an error that `kuma check` finds from any file, such as a missing path in a field, refuses every other save.

### D-52: A session start names a newer release

Status: accepted

The version number stays the same between two releases, so it cannot tell which build a machine has, and nobody sees that a machine is behind.
The version therefore names the commit that the program is built from, and `kuma start` compares its number with the release tags of the public repository.
`kuma` asks through `git ls-remote`, because it needs git anyway and the question names neither the owner nor the store.
Claude offers the update and runs it after a yes, because a program that changes by itself can break a machine while nobody looks.

Rejected:

- An update without a question: the reason above.
- A comparison with the newest commit: the owner would hear of every small merge.
- A look only when somebody asks: nobody asks about an update that they do not know of.
- The web interface of GitHub: it needs a client for the web in the program, and it limits the number of questions.

Cost: GitHub sees the address of the machine about once a day, until `look_for_releases = false` stands in the settings. The look leaves the owner's git settings out, because they can add an account, so it finds a proxy or a certificate only in the settings of the system or in a variable such as `https_proxy` or `GIT_SSL_CAINFO`. Two sessions that start at the same moment can both ask. After a look that failed, the next one comes on the next day. The plugin has no number and follows the newest commit, so it can name a command that the newest release does not have.

### D-53: The tag of a release is made last

Status: accepted

Every machine offers a release as soon as its tag exists (D-52), and a machine without Rust needs a finished program.
A workflow that a person starts on `main` therefore takes the number from `Cargo.toml`, runs every test, builds the programs, tests each of them, and only then publishes a draft, which makes the tag.
A run that fails leaves no tag, so its number stays free.
GitHub locks the files and the tag of a published release, and proves which commit and workflow made each program.

Rejected:

- A tag that starts the workflow, as many projects do: a tag whose tests fail is already offered to every machine, and it blocks its number.
- `cargo-dist`: its large workflow needs regular upgrades, for more kinds of installers than `kuma` needs.
- Signing for macOS and Windows: Apple takes a fee each year, and Windows warns about a new signed program too.
- A rule on GitHub that protects the tags too: the lock covers each tag of a release, and a tag pushed by mistake must be easy to remove.
- A second approval on GitHub: the owner approves the release in the conversation, and one person would approve twice.

Cost: macOS and Windows warn about a program that a browser downloaded. A release waits when GitHub has no free Mac. The Intel program for macOS is tested through Rosetta, not on an Intel Mac. Nothing builds a program for Windows on ARM.

### D-54: A heading that the kind does not declare is an error

Status: accepted

The rules for dated lines, commitments and linked text find a section by the text of its `##` heading.
Under a misspelled heading, such as "Agree" for "Agreed", none of them runs, and nothing says so.
`kuma check` therefore refuses a `##` heading that the kind does not declare, and names the ones that it does.
A kind without sections, such as `history` and `source`, takes every heading.

Rejected:

- A warning: a save goes through with one, and the lines stay without their rules.
- An error only for a heading that looks like a declared one: it needs a measure of likeness, and it misses a heading in other words.

Cost: a new section goes into the kind before a page can use it. A change to a kind that drops a section also changes every page that has it. Below a `##` heading inside a quote the same rules stop, so a quoted heading needs a smaller level.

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
