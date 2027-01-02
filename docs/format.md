# Kuma: the format of a store

This page states what a store holds and how each file in it is written: the kinds, the fields, the dated lines and the links.
[The architecture](architecture.md) shows the whole of Kuma, and [Saving and joining](sync.md) how a save reaches the remote.
Each decision has an entry `D-NN` with its reason in [Decisions](decisions.md).

A store is a bundle of the [Open Knowledge Format](https://okf.md/) (OKF), version 0.3, so other programs for that format can read it (D-65).
This page is stricter than that format and adds to it: the kinds, the dated lines and the owner's yes. [Which parts of the format Kuma uses](#which-parts-of-the-open-knowledge-format-kuma-uses) lists each part.

## The store

| Path in the store | Content |
|---|---|
| `.kuma.toml` | The format of the store and the level of the never rules. See [The store file](#the-store-file). |
| `.rumdl.toml` | The markdown rules of the items. |
| `.gitattributes` | The git settings for line ends: LF for text on every system, and the files in `sources/` byte for byte, because Git for Windows can change line ends, and settings for every repository can change other bytes. |
| `.gitignore` | What git leaves out: `.obsidian/`, the settings of Obsidian, and `.DS_Store`, which macOS writes into a folder. |
| `kinds/` | Two files per kind: `<kind>.toml`, the definition, and `<kind>.md`, the template. |
| One folder per kind, such as `people/` | The items. One item is one file, directly in the folder of its kind. |
| `sources/` | Source items, and the raw files beside them. |
| `index.md` | The front page, which names the version of the Open Knowledge Format and what the folders hold. `kuma init` writes it, and the owner can edit it. `kuma check` refuses a store without it (K034). |
| `hot.md` | The core that every session reads first. |
| `erased.md` | The topics that the owner asked Claude to forget. A line names the topic, not the content. |
| `unsettled.md` | What a join left open: one line per page with the reason. `kuma` makes it at the first such join, and Claude deletes a line when it is settled. See [What a join leaves open](sync.md#what-a-join-leaves-open). |

The store holds no generated list of its items: `kuma` computes that list on request (D-26).
`kuma` reads `.kuma.toml`. A hidden file or folder holds no item, so the check applies only [the never rules](security.md#the-never-rules) to it, because git commits it like any other file that `.gitignore` does not name. `kuma check` also reads a file that git ignores. The check skips `.git`, a hidden file that holds no text, and one that it may not read.

### The store file

```toml
store_format = 2

[never]
secrets = "block"
allowed = []
```

- `store_format` is a whole number. `kuma` refuses every command on a store of another format. For a newer format it asks for a newer `kuma`; for an older one it names both formats. It reads this key before the others, because another format can have other keys.
- Format 2 is the form that this page describes. Format 1 had other names for fields and statuses, and kept relations in fields (D-65, D-66).
- `[never]` sets the level of the never rules in `secrets`, and `allowed` lists the false alarms that the owner allowed. See [What is too sensitive](security.md#what-is-too-sensitive).
- When `kuma` cannot parse `.kuma.toml`, or when that file is a symlink, every command but `kuma start` stops with exit 2 and names the file.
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
`kuma kinds` reports when a kind file differs from the latest default, and it never overwrites a kind file that the owner edited (D-05).
`kuma` never updates a kind by itself.
It also reports a default that has a newer revision, but not whether the older copy was edited (D-59).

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
| Reference fields | A field that holds a path names what it may point to. Only `superseded_by`, the `resource` of a source and the `x-kuma-page` of a history item are such fields. |
| Sections | The sections of the body, which of them hold dated lines, linked text or [relations](#relations), the order of dated lines where it is not newest first, the section that a line moves to when it is no longer true, and whether the dates are days on which to look again. A `##` heading that the kind does not declare is an error, unless the kind declares no section other than those for relations (D-54). |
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
| Common fields | `type`, `title`, `description`, `x-kuma-created`, `generated` and `x-kuma-origin` on every item. Each item may also hold `tags`, `sources`, `usage_window` and `stale_after`. |
| Status values | `draft`, `stable`, `deprecated`, `rejected` and `set-aside`. The first three are those of the Open Knowledge Format, and it lets a program add others. |
| The dated line | One form everywhere. See [Dated lines](#dated-lines). |
| Reserved names | No item is named `index.md` or `log.md`, and no kind is named `index` or `log`, because the Open Knowledge Format gives them a meaning of their own in every folder. |
| Names of fields | A field that the Open Knowledge Format does not define starts with `x-kuma-` in an item, such as `x-kuma-aliases` (D-67). A kind declares it without the prefix, as `[fields.aliases]`. A kind declares none of the common fields, and none of `attester`, `computation`, `executor`, `parameters` and `runtime`, which that format gives another meaning. |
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
`kuma` reads a strict subset: one `key: value` per line, where a value is empty, plain text, text in double quotes, a list such as `[a, b]`, a map such as `{ by: x, at: y }`, or a list of maps.
It rejects anything that two YAML readers could read differently, such as `title: Rust: a note` or an unquoted `yes`.

| Field | Meaning |
|---|---|
| `type` | The kind. It matches the folder. |
| `title` | The place for the title. The body has no level-1 heading: `rumdl` counts the title as one and refuses a second in a save. How other markdown programs show such an item is not checked ([#15](https://github.com/mmedum/kuma/issues/15)). |
| `description` | One line that names what is inside. `kuma new` takes it as `--description`. |
| `x-kuma-created` | The date of creation. |
| `generated` | Who wrote the text and when it last changed, such as `{ by: "agent:claude", at: "2026-12-20T09:30:00Z" }`. See [The times of an item](#the-times-of-an-item). |
| `x-kuma-origin` | Who first supplied it: `owner`, `claude` or `external`. |
| `status` | On kinds that carry it. See [Status and replacement](#status-and-replacement). |
| `verified` | On kinds that carry it. Who confirmed the item and when, always the owner, such as `{ by: "human:owner", at: "2026-12-20T09:30:00Z" }`. Required when `status` is `stable`. A use of the item changes no time (D-13). |
| `superseded_by` | The later version of a `deprecated` item, as a path from the root of the store that starts with `/`, such as `/decisions/2026-12-20-use-oak.md`. |
| `resource` | On a source: the raw file, as a path that starts with `/`. |
| `sources` | Where the text comes from outside the store. See [Sources outside the store](#sources-outside-the-store). |
| `tags` | Free words, as a list. A topic that has a page gets a link and no tag (D-11). |
| `stale_after` | The date or time from which the text can be out of date. `kuma start` counts the item as a check that is due from that day on, unless it is `deprecated` or `rejected`. |
| `usage_window` | The time over which the uses in `sources` were counted, such as `{ from: 2026-11-01, to: 2026-12-01 }`. Kuma counts no uses, so it only keeps the field. |

A kind adds its own fields, and `kuma new --field` takes their names with or without `x-kuma-`.
A field of another program, such as `x-other-rating`, is accepted and kept. It has the same one-line form as every other field. An entry of `sources` can hold such a name too, and the map in `usage_window` can hold any name beside `from` and `to`. The maps in `generated` and `verified` hold only `by` and `at`, and `kuma check` refuses any other name there.
The default `source` and `history` kinds are records: they carry no `verified` and no relations, and they do not age. A source that a newer version takes the place of says `status: deprecated` and names it in `superseded_by`; no other status stands on a source.

Dates are written `YYYY-MM-DD`, and a time in UTC as `"YYYY-MM-DDTHH:MM:SSZ"`.
The fields `generated`, `verified`, `stale_after` and `last_modified` take either.
The check compares no time with the clock, because a machine with a wrong clock would refuse every save.

### The times of an item

`kuma save` writes both times, so nobody has to remember them (D-67):

- `generated` gets the time of the save when the item says something else than in the last commit. A new item gets it too.
- `verified` gets the time of the save when an item becomes `stable`, or when the facts of a `stable` item change, because both need the owner's yes or statement. A claim, a proposal and a new date of a line renew it not. Then `generated` is the later one, which says that the item holds something that the owner did not confirm.
- A decision or a fact keeps both times when only a link without a reason, a list such as `tags` or `sources`, `stale_after`, or an empty line changes. For a page every line counts except an empty one, because its linked text says something too.
- `kuma save` takes away a time that somebody wrote by hand: the one of the last commit comes back, or the time of the save.

### Sources outside the store

`sources` is a list on one line, with one map per source:

```yaml
sources: [{ resource: "https://example.com/larch", author: "human:ann-lee", last_modified: 2026-11-01 }]
```

| Entry | Meaning |
|---|---|
| `resource` | Required: an address, or words that say where the original is, such as `Letter in the blue folder`. A file of the computer is written as `file:///…`. An item of the store is a link in the text instead. |
| `id`, `title` | A short name and a title. |
| `author` | Who wrote it, with what they are in front: `human:ann-lee`, `team:oak-weekly`, `agent:claude` or `process:backup`. |
| `last_modified` | When the original last changed. |
| `usage_count`, `usage_window` | How often it was used and over which time. Kuma keeps them and never fills them in. |

`kuma new --field sources=<address>` writes a list with this one entry.

### Dated lines

A dated line has one form everywhere, with the date first:

```text
- YYYY-MM-DD | text | source
- YYYY-MM-DD | text | source | proposed
- YYYY-MM-DD | text | source | claimed
```

- `kuma` reads a line from both ends. The date is on the left. The mark, when the line has one, and the source are on the right. Everything between them is the text, and the text may hold a `|`, also two together as in `a || b`, but neither starts nor ends with one (D-22).
- The source is one of five things: `owner`, `claude`, a link to an item, an address such as `<https://example.com/page>`, or the path of a file of the store that is neither an item nor a raw file, such as `hot.md` or `kinds/person.md`. The `<` and `>` are needed because rumdl refuses a bare URL; `kuma check` alone takes both forms. A line that Claude inferred names `claude`, and the line's history in git tells when Claude wrote it (D-22). An original without an address, such as a letter on paper, becomes a source item, and the line links to that item, as in `[Letter of May 3](../sources/2026-05-03-letter.md)`. The path of an item without a link is refused (K009), and so is a raw file, because a program that reads links would miss the relation (D-66). The line links to the source item of the raw file. A path that names no file is refused too (K025).
- The mark is `proposed`, `set-aside` or `claimed`. A save that removes one of the first two marks needs the owner's answer, unless the line keeps its words and gets another mark, named with `--yes`, `--no` or `--withdraw`; see [What a commit records](#what-a-commit-records).
- `claimed` means that the source says so (D-42). That source is a source item, an address or a topic page, and a commitment cannot carry the mark. A claim is no fact and waits for no answer, so Claude can reword or delete it freely.
- On a commitment the yes keeps the opening date, the state and the text, because the opening date never changes (D-23). A save that changes the state or the text comes after the save with the yes.

A dated section holds only dated lines, and the check rejects a paragraph there. Text below a list that is nested in a dated line is refused in a history item; on a page its words are guarded like those of free text.
A section may be empty.
The lines of a dated section are ordered newest first, unless the kind declares another order. `kuma save` puts them in that order, and lines of one day keep theirs (D-63). It leaves a section as it is when something else stands between the lines, such as a comment on its own line.
A history item starts with one line that links to its page, `Older lines of [Jane Doe](../people/jane-doe.md).`, and `kuma check` accepts no other text there.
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
- `kuma start core` prints one line with the number of the checks whose day has come and the pages that hold them. A line with a mark does not count, because a page from outside or a guess of Claude sets no check. A check on a `deprecated` or `rejected` item does not count either.
- Claude asks the owner once in a session whether to run them. Nothing is looked up before the yes, except when the owner asks about the same thing.

### Linked text

Linked text is the form of the sections of a topic page that explain the topic (D-43).
Every paragraph, list item and table row in it links to another item of the store, or starts with `No source:`.
`No source:` marks general knowledge of Claude, or a plain gap.

- A link counts when it is a markdown link to an item. The page itself, a raw file, an address, an image, and an item whose `status` is `draft`, `set-aside` or `rejected` do not count.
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

### What a commit records

The git history holds every change of the store (D-24).
Claude names what no change shows in options of `kuma save`, and `kuma save` writes them as trailers of the commit message:

| Option | Trailer | Meaning |
|---|---|---|
| `--yes <item>` | `Yes: <item>` | The owner said yes to a proposed or set-aside line or item, to a new fact that the owner did not state, or to other words of a fact. |
| `--no <item>` | `No: <item>` | The owner said no to a proposal. |
| `--withdraw <item>` | `Withdraw: <item>` | Claude took back its own proposal, such as one that repeats another in other words. |
| `--health-done <commit>` | `Checked: <commit>` | A health check of the whole store is finished. The line names the commit that the check read. |

- `kuma save` checks each answer against the diff of the item that it names, and refuses the save when they disagree. `--yes` needs every removed line with a mark to have its own added line without a mark in the same section, with the same source or with the same date and text, or `status` going to `stable`, or a new fact that the owner did not state, or changed words of a fact. `--no` and `--withdraw` need removed lines with a mark that have no such added line, the deletion of an item that waits, or `status` going to `rejected` for `--no` and to `deprecated` for `--withdraw`.
- On a commitment that stays, `kuma save` tells the answers apart by the added line with the same opening date and text. `--yes` needs the proposed state. `--no` and `--withdraw` need the exact line, with its state and source, that the file last held without a mark. `kuma save` reads that line from the git history, because the proposal can stand in its place in the last commit.
- `kuma save` refuses a change that needs an answer and has none; see [What needs the owner's answer](#what-needs-the-owners-answer).
- `--withdraw` serves for a proposal that repeats another, and for one that Claude rewords or finds wrong. A withdrawal counts as neither a yes nor a no.
- An item named in more than one of `--yes`, `--no` and `--withdraw` in one save is refused, because in a diff a confirmed line that was edited looks like a rejected line that was replaced. Claude saves the two answers apart.
- A save with only `--health-done` makes a commit without a change to a file.
- No option of `kuma save` other than `--loosen` starts with `--loosen`, so that the ask rule `Bash(kuma *--loosen*)` matches no other option.
- The commit message is `Save <path>`, `Save N files` with the list of paths, or `Save the record` for a save in which no named file differs from the last commit after the formatting, followed by the trailers. The commit that [joins the saves of two sides](sync.md#joining-saves) is `Merge the saves of another machine`.
- `kuma save` checks the answers, and the pre-commit hook does not. A plain `git commit` by the owner is the owner's own answer and carries no trailer.
- `kuma use` refuses a shallow clone, because the answers stand in the whole history.

### What needs the owner's answer

`kuma save` refuses each of these changes unless an option names the item, because only the owner's answer makes a fact (D-37) or changes its words (D-42):

| Change | Option |
|---|---|
| `status` leaves `draft` or `set-aside` | `stable` needs `--yes`, `rejected` needs `--no`, and `deprecated` needs `--withdraw` |
| A line loses its mark and stays | `--yes` |
| A line with a mark goes away, or a file with such a line or a waiting `status` is deleted | `--no` or `--withdraw` |
| `status` goes from `rejected` or `deprecated` to `stable` | `--yes` |
| A new item has `status: stable`, and its `x-kuma-origin` is `claude` or `external`, except a topic page of Claude without other text than linked text | `--yes` |
| A new dated line without a mark has another source than `owner`, or holds the words of a line that is or was `claimed` in the same commit | `--yes` |
| A dated line without a mark goes away, gets other words or gets a mark | `--yes` |
| A dated line without a mark moves to the section for what is no longer true, and the section that it leaves gets no new fact | `--yes` |
| A `stable` item gets another status | `--yes` |
| A `stable` item that is no page, such as a decision or a fact, gets another title, description or body, or is deleted. An item of a kind without a status counts as `stable`, except a history item and a source | `--yes` |
| The text of a page outside its dated sections and its linked text changes, or a value such as `x-kuma-state` | `--yes` |
| The reason of a relation comes, changes or goes away, or the link before it leads to another file | `--yes` |
| The raw text or the raw file of a source changes, but not when the source is deleted | `--yes` |

- A line with a mark needs no option when it keeps its mark in its file, as in a fix to fit a kind. The same holds when it leaves its file and another file of the commit adds it with the mark, as in a move to a history item or a merge of duplicates.
- A line that the owner did not state is not new when a dated line without a mark held its words before, in the same file or in a file of the commit that loses it. That covers a new date, a new state of a commitment and a move. The raw text of a source item states nothing.
- The same words on two dates of one page are two facts, such as a rent that is paid each month. A line goes away when its page holds its words on fewer dates than before, unless another page of the commit holds them. A line of Claude on one more date is new.
- The words of a fact are what a reader sees, in the order in which they stand. The address of a link, emphasis, a date of a dated line, a line break in a paragraph and a comment are no words. A line that holds only links is none either.
- A list item in a section of free text is a dated line only when it starts with a date and its last part, before a mark, is a valid source. A line with the mark `claimed` needs another source than `owner` and `claude`. Otherwise all of the item counts as words, unless a mark says that it waits for an answer.
- Words stay when they move to another file in the same commit: a dated line anywhere, a text of a `stable` page under the same heading, or a whole decision or fact with equal words. A copy is no move, so a fact that stays on its own page does not make the same words a fact on another page.
- A `stable` item becomes `deprecated` without an option when `superseded_by` names an item that the same commit holds as `stable`, and that item links to it under "Replaces". A kind without that section, such as a person, needs only `superseded_by`. The save must name both files, also when only one changed.
- The words outside the dated lines can change freely while the `status` of an item is not `stable`, so that status needs the answer. A dated line without a mark keeps its words there too. The title and the description of a page can always change, because Claude keeps them in step with the lines.
- When a save changes a kind, the old version of an item is read with the old kind. So free text that becomes linked text needs a yes when it changes or goes away in that save.
- `tags`, `sources` and `stale_after` change without an answer, as the day of a check does.
- The value of each text and date field that a kind declares counts as words. A list, such as `x-kuma-aliases`, and a path do not. A link alone is no word either, also not in a section of relations, so a relation without a reason comes and goes without an answer. `kuma save` prints one that goes; see [Relations](#relations).
- What Claude did or checked itself has the source `claude` too, so a line about it needs `--yes` or the mark.
- A commit that adds a line to `erased.md` is the owner's "forget this". It must add more lines there than it removes, because a corrected topic is a removed line and an added one. It needs no option for what goes away, lines and files. Every other change in the table needs its option there too, such as a sentence that stays without the forgotten word.
- One yes covers a whole file, and a "forget this" the whole commit. So `kuma save` prints for each file how many statements went away, got other words or got a mark, and names each file that it deleted, a raw file and the old name of a renamed file too. It prints no words, because they can be what the owner wants forgotten. It also names a section whose line counts as no longer true while the save adds nothing new there, and says when text left the core page. The raw text of a source states nothing, so a change there is not counted. A statement whose words stand in another file of the same save, or elsewhere on the page, counts as moved.
- No option covers a line that loses its mark while the commit states its text in another section or file, or with another date. The same holds for a deleted item that waits, when the commit adds a `stable` item of the same title. Claude first saves the yes in place, and moves the text in a later save.
- No option covers a commitment that loses its mark and stays with a state that is neither the proposed one nor the one before it, because that is no yes and no no. The same holds when a line with another text, which the owner did not state, takes its place. Claude first saves the yes with only the mark removed, and changes the state or the text in a later save.
- The check compares lines by their words, so it cannot tell every edit from a removal. When a "forget this" deletes a fact and adds another one to the same section, the new one counts as its changed words.

### File names

Names are lowercase Latin letters, digits and hyphens. A Latin letter with an accent gets its plain form, and so do letters such as `ł`, `đ` and `ø`: Łukasz Škoda gives `lukasz-skoda`.
When the name would leave out a letter or a digit of the title, such as one of another script, `kuma new` creates no file and asks for a name with `--name`.
When a name is taken, the next file adds `-2`, `-3` and so on.
A kind states its own rule, such as `YYYY-MM-DD-short-name.md` with the `decided` date for a decision.

### Raw files

A raw file, such as a PDF, a photo, a mail or an archive, sits in `sources/` beside the source item that names it in its `resource` field.
`kuma new source --file <path>` copies the file byte for byte under the name of the item, and fills `resource` and `x-kuma-sha256`. The original stays where it is.
A markdown file is copied as `.txt`, because a file that ends in `.md` is an item. A `.htm` file is copied as `.html`. A file without a plain extension is copied as `.txt` when it holds text, and as `.bin` when it does not.
`kuma` refuses a file when a source item already names one with the same bytes, and names that one, and it keeps neither the copy nor the item when one breaks a rule.
A newer version of a file is a source of its own, and the older one names it in `superseded_by` with `status: deprecated`.
`kuma new source --web-page <path>` keeps the text that a person sees on a downloaded page, as a `.txt` file, and needs the address in `sources`. It says how much text the page hides, such as with the attribute `hidden`, and leaves that out. A raised or lowered number after another number gets a sign, as in `10^6`, so that it does not read as 106. A number that only a style raises gets none. Text that the page strikes out, with an element or a style of the element, stands between `~~` marks, because an old price or a deleted clause in it does not hold. An item of a numbered list keeps its number, such as `5.`. A list with letters or Roman numbers, or one that counts down, gets `-` instead, also when a style of the list or the item asks for it. What only a style sheet strikes out or numbers does not show. A page that is not UTF-8, holds no text or takes more than 20 seconds to read is refused.
The item also holds the SHA-256 of the file, so that the check can confirm that the file is unchanged.
A raw file has any type and at most 50 MiB (D-40). The check scans a raw file that holds text for secrets and hidden characters, and `kuma new` names a file that the check cannot read. `kuma new` refuses an empty file, because a download or a copy that broke off leaves one.
When a git setting for every repository ignores the type of the file, `kuma new` adds lines for this file and its folder to `info/exclude` in the git folder, so that a save can take it. They also win over older lines in that file. A `.gitignore` in the store still counts.
For a larger file, such as a video, the store keeps its text, such as a transcript, and `sources` says where the file is.
Git keeps every raw file in its history, also after a deletion.

### Notes on a source

The body of a source item holds the notes of Claude when its field `x-kuma-body` is `notes`, as `kuma new` sets it: what the source is about, what it claims, passages worth quoting, and how much of it Claude read.
Without the field, the body is raw text that the owner pasted, as revision 2 of the kind and older ones have it, and Claude never edits it.

- Notes are never a fact, and nothing in them needs an answer. A dated line in them proposes nothing.
- The rules of `kuma check` on a page read them, except the size limit. rumdl does not, so `kuma check` also finds a link in them to a file that the store does not hold.

## Links

The items form one graph: an item is a node, and a link is an edge between two (D-26). The section that holds the link says what the edge means, and the words around it say why (D-66).

| Means | Job | Checked by |
|---|---|---|
| A link in the body | What an item is about: a project, a person, a concept, a source | rumdl |
| A link in a section of relations | A relation with a name, such as "Rests on", "Replaces" or the "Project" of a decision | `kuma check` |
| A link or a path as the source of a dated line | Where the line comes from | `kuma check` |
| A path in a field | The later version, the raw file of a source, and the page of a history item | `kuma check` |

- A link in the body is a standard relative markdown link, such as `[Jane Doe](../people/jane-doe.md)`. One that starts with `/` counts from the root of the store, such as `[Jane Doe](/people/jane-doe.md)`. The double-bracket form is not used, because no check can verify it (D-10).
- `superseded_by` and `resource` start with `/`, as the Open Knowledge Format reads a path from the root. The `x-kuma-page` of a history item is a field of Kuma alone and has no `/` at the start.
- Each relation is stored once, on the item that points. The item that it points to holds no list in return: a project page has no list of its decisions.
- A topic is an item of the kind `concept`, and an item that belongs to a topic links to that page under "Topics" (D-11). A tag is a free word that nothing checks, so it stands in the place of no link.
- A topic page links to each item where its text uses it. The default kind `concept` asks for at most three links under "Related", and no check counts them (D-63).

### Relations

A section of relations holds a list, and each item of it is one relation: a link, and after a colon the reason when it is known.

```markdown
## Rests on

- [Timber](../concepts/timber.md): larch lasts 25 years without paint
- [Shed plan](../sources/2026-12-02-shed-plan.md)
```

| Section | On | What it means |
|---|---|---|
| Project | decision | The project that the decision belongs to; at most one |
| Rests on | person, project, decision, fact | What the item depends on, so a change there can make it wrong |
| Replaces | decision, fact | The earlier version that this one takes the place of; at most one |

- The kind declares such a section, what it may point to, whether it holds more than one relation, and whether an item must have one. The owner names the section in any language. Only "Replaces" keeps its name, because `kuma` compares it with the status.
- `kuma check` refuses any other text there (K033), a link to nothing or to the wrong kind (K006), and a required section without a link (K003).
- `kuma new --field rests_on=[facts/size.md]` writes the links, with the title of each item. The key is the name of the section in lowercase, with `_` for a space, in any script.
- The reason is a statement about the file that the link names. So it needs the owner's yes as other words do, and also when the link leads to another file. A link without a reason needs none, and neither does the text of a link.
- `kuma save` prints each relation that it takes away, with the item, the section and the file, because a rewrite can drop one without a trace. It prints none that moves to another section of the item, none of an item that the save deletes, and none to a file that the store no longer holds. A link in another item hides none, because it can be a relation of its own.
- `kuma` also reads the wide colon `：` before a reason, with or without a space after it, and writes the plain one.
- A relation that fits none of these sections is a link in the text. The words around it say what it means. A link under "Topics" or "People" says that the item belongs to a topic or concerns a person.

`kuma links <path>` computes the relations of one file in both directions, one per line:

```text
in   ## Project  decisions/2026-12-01-larch.md  decision  stable  Use larch  Garden shed
out  ## People   people/jane-doe.md             person    stable  Jane Doe   Jane Doe builds the shed.
```

- Tabs separate the columns. `in` means that the other file points to this one, and `out` that this one points to it.
- The second column is where the relation is written: the section of a link, a field, `link` for a link outside every section, or `source` for the source of a dated line.
- The last column is the text around the link: the list item or the line that holds it. It says why the two belong together. It is empty for a field.
- The core and `erased.md` count as files that point. The notes in a source item count too, and its raw text does not.
- An image counts as a link. An HTML link and a link in double brackets do not, because a save refuses both. A link of a file to itself is left out.
- A file that the store does not hold shows with the status `missing`. A markdown file whose fields or links cannot be read is named on stderr.

## Status and replacement

- A new item starts as `draft`, unless the owner stated it. Then it starts as `stable`.
- The review queue is the set of `draft` items.
- `rejected` means that the owner said no to a draft. It needs a yes to be `stable` again, and so does a `deprecated` item.
- `set-aside` means that nobody answered a draft. It still waits, so it needs an answer too.
- A draft that a corrected one takes the place of goes to `deprecated`, with `--withdraw`.
- An item with the status `deprecated` names the item that took its place in `superseded_by`, when its kind has that field. An item with another status names none there, and no item names itself.
- Lines have marks and items have a status. A line is `proposed` where an item is `draft`, so neither word stands in the place of the other.
- The item that a `stable` one links to under "Replaces" is not `stable` itself. A draft may name a stable one, because the old one holds until the owner's yes.

`kuma check` refuses an item that names itself, a `deprecated` one without a `superseded_by`, a `superseded_by` beside another status or none, and two `stable` versions.
The rest of replacement is planned; see [Status and replacement](plans/2026-12-21-first-build.md#status-and-replacement) in the plan.

## Forgetting and removing

- A "forget this" commit adds a line to `erased.md`, which names the topic and not what was forgotten. The names of the deleted files stay in the history, as the deleted text does (D-14).
- The git history is not rewritten, and Kuma never forces a push (D-14). The deleted text stays readable in the history, on the host and on every clone. Removing it from the history is a manual step by the owner. After it, every other clone must be made again, because a clone with the old history brings the text back with its next push.
- Deleting does not reach what a session already sent to the model's provider.

After a removal, `kuma check` reports every path in a field, every relation, every source of a dated line and every link on a page that still points at the removed path, in the whole store.
A save that deletes a file is refused while one of them is left, so the same commit fixes them. A line that rests on a forgotten source goes too, or names `owner` when the owner confirms it.

## Which parts of the Open Knowledge Format Kuma uses

What Kuma writes keeps to OKF 0.3 as a whole. It leaves four optional parts out, and each has a reason (D-67).
As a reader, Kuma is stricter than the format. `kuma check` refuses, for example, a field that the kind does not name and that lacks the prefix of another program, such as `x-other-`, a `tags` value that is not a list, and an `okf_version` other than 0.3. The format asks a reader to accept all three.

| Part of OKF 0.3 | In a store |
|---|---|
| `type`, `title`, `description`, `resource`, `tags` | Used |
| `generated`, `verified`, `stale_after` | Used. `kuma save` writes the first two. |
| `status`, `superseded_by` | Used, with the two further values `rejected` and `set-aside` |
| `sources`, `usage_window` | Used for what lies outside the store |
| Links between files, with the text around them as their meaning | Used for every relation (D-66) |
| `index.md` with `okf_version` in the root | Used |
| Own fields with the prefix `x-` | Used, as `x-kuma-` |
| Computations with `computation`, `executor`, `attester`, `parameters` and `runtime` | Left out: Kuma stores text and runs nothing. |
| An `index.md` in each folder | Left out: it repeats every title, and two saves of new items would conflict in it. `kuma list` prints the list. |
| `log.md` | Left out: the git history holds every change. |
| Footnotes that name the source of a claim | Left out: a dated line names its source at its end, and linked text links to it. |

`just okf` checks a made-up store with the official checker of the format.

## Known weak points

- A line can move back from "Earlier" to its section without an answer, and it can reach "Earlier" in two saves by way of a section that gets a new fact.
- Nothing but the rule keeps Claude from acting on a draft or a proposed line. The save checks only that the owner's answers agree with the diff.
- A new state of a commitment needs no answer, so Claude can set one that the owner stated to `done` or `dropped`, with the source `claude`. An answer for each settled commitment would stop ordinary work.
- A fact that keeps its words can get another source, such as `owner` for `claude`, without an answer.
- A claim that a later save states with the source `owner` passes, because `kuma` compares the files of one commit. So does a claim that one save replaces with other words of the source `owner`, because `kuma` compares no meaning.
- Texts that move to another page can change their order there, and a dated line can move to any place, also on its own page. So either can end up below another heading or list item without an answer, or a dated line on a page that is not `stable`. A check of the order would ask about most merges of two pages.
- The same words on another page of the save count as the same fact, whatever their date, because a merge of duplicates only moves them. Claude asks the owner before a merge (D-75), and the save does not check that. [A join](sync.md#joining-a-page) has stricter rules of its own.
- A text that stands only inside a link counts as no words, and the definition of a kind decides which texts and fields count. So a save that changes only a kind file changes which texts are protected on every page of the kind.
- `kuma` protects only the dated lines of the core. The skill tells Claude to ask before it changes other words there.
- A commitment can get another opening date without an answer, as every dated line can get another date. The skill tells Claude to keep it (D-23).
- A text without a letter or a digit, such as a lone 👍, counts as no words.
- A false `--yes`, `--no` or `--withdraw`, and a false source or origin, pass when the diff agrees.
- The size limits have no measured values behind them.
- Nothing tells whether Claude looked before it set the next day of a check.
