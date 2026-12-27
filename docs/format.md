# Kuma: the format of a store

This page states what a store holds and how each file in it is written: the kinds, the fields, the dated lines and the links.
[The architecture](architecture.md) shows the whole of Kuma, and [Saving and joining](sync.md) how a save reaches the remote.
Each decision has an entry `D-NN` with its reason in [Decisions](decisions.md).

## The store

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
The order of a project's steps is part of what its page holds, and the steps of one task are not (D-56).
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
| Size limits | See [Checks](architecture.md#checks). Whether a single item gets a limit is open ([#10](https://github.com/mmedum/kuma/issues/10)). |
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

A dated section holds only dated lines, and the check rejects a paragraph there. Text below a list that is nested in a dated line is refused in a history item; on a page its words are guarded like those of free text.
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
- The commit message is `Save <path>`, `Save N files` with the list of paths, or `Save the record` for a save in which no named file differs from the last commit after the formatting, followed by the trailers. The commit that [joins the saves of two sides](sync.md#joining-saves) is `Merge the saves of another machine`.
- `kuma log` shows the trailers of a merge commit and no other event of it, because the commits that it joins hold the others.
- `kuma log` shows an answer only when the diff of its commit holds something that it can be about, because anyone can write a trailer. For a merge commit, the diff against any of its parents counts, and the one against the last commit that they share, because a no that the merge keeps shows only there. This test is weaker than the one of `kuma save`, so that an answer that an earlier version accepted still shows, except an answer for a change that `kuma` does not read as a change of a fact or a proposal. A merge keeps the commits of both sides, so the trailers survive when both made the same change. An answer that both sides record counts twice; this is accepted.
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

Names are lowercase letters, digits and hyphens. A Latin letter with an accent gets its plain form, and so do letters such as `ł`, `đ` and `ø`: Łukasz Škoda gives `lukasz-skoda`.
When a name is taken, the next file adds `-2`, `-3` and so on.
A kind states its own rule, such as `YYYY-MM-DD-short-name.md` with the `decided` date for a decision.

### Raw files

A raw file, such as a PDF, a photo, a mail or an archive, sits in `sources/` beside the source item that names it in its `file` field.
`kuma new source --file <path>` copies the file byte for byte under the name of the item, and fills `file` and `sha256`. The original stays where it is.
A markdown file is copied as `.txt`, because a file that ends in `.md` is an item. A `.htm` file is copied as `.html`. A file without a plain extension is copied as `.txt` when it holds text, and as `.bin` when it does not.
`kuma` refuses a file when a source item already names one with the same bytes, and names that one, and it keeps neither the copy nor the item when one breaks a rule.
A newer version of a file is a source of its own, and the older one names it in `replaced_by`.
`kuma new source --web-page <path>` keeps the text that a person sees on a downloaded page, as a `.txt` file, and needs the address in `location`. It says how much text the page hides, such as with the attribute `hidden`, and leaves that out. A raised or lowered number after another number gets a sign, as in `10^6`, so that it does not read as 106. A number that only a style raises gets none.
Text that the page strikes out stands in `~~` marks, because a price or a clause in it does not hold. An item of a numbered list has its number, such as `5.` or `b.`. The comparison of a save with its sources reads past both, except for the numbers of a list inside a table, those over 999 and letters after `z`. A wrong number that stands in the source as the number of an item gets no line. A text that only a style strikes out, or a number that only a style writes in another form, does not show.
`kuma` refuses a page that is not UTF-8, holds no text, takes more than 20 seconds to read, or has more than 2 million elements, attributes and texts. A browser copies open elements into each paragraph, so a small page can reach that limit. `kuma` also refuses an empty file.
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

## Known weak points

- A line can move back from "Earlier" to its section without an answer, and it can reach "Earlier" in two saves by way of a section that gets a new fact.
- Nothing but the rule keeps Claude from acting on a `proposed` item. The save checks only that the owner's answers agree with the diff.
- A new state of a commitment needs no answer, so Claude can set one that the owner stated to `done` or `dropped`, with the source `claude`. An answer for each settled commitment would stop ordinary work.
- A fact that keeps its words can get another source, such as `owner` for `claude`, without an answer.
- A claim that a later save states with the source `owner` passes, because `kuma` compares the files of one commit. So does a claim that one save replaces with other words of the source `owner`, because `kuma` compares no meaning.
- Texts that move to another page can change their order there, and a dated line can move to any place, also on its own page. So either can end up below another heading or list item without an answer, or a dated line on a page that is not `current`. A check of the order would ask about most merges of two pages.
- The same words on another page of the save count as the same fact, whatever their date, because a merge of duplicates needs no answer. [A join](sync.md#joining-saves) compares the words too, so one of two dates that one side deleted can come back when the other side moved it.
- A text that stands only inside a link counts as no words, and the definition of a kind decides which texts and fields count. So a save that changes only a kind file changes which texts are protected on every page of the kind.
- `kuma` protects only the dated lines of the core. The skill tells Claude to ask before it changes other words there.
- A commitment can get another opening date without an answer, as every dated line can get another date. The skill tells Claude to keep it (D-23).
- A text without a letter or a digit, such as a lone 👍, counts as no words.
- A save that replaces one topic of `erased.md` by another counts as a correction, so the log still shows an item that the same save deletes. No comparison of words can tell the two apart.
- A false `--yes`, `--no` or `--withdraw`, and a false source or origin, pass when the diff agrees.
- The miss signal depends on the owner or Claude noticing a repeat.
- The size limits have no measured values behind them.
- Nothing tells whether Claude looked before it set the next day of a check.
