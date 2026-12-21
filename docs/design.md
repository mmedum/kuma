# Kuma: design

Kuma is a persistent memory that Claude keeps for one person, the owner.
The memory is a set of markdown files in a git repository, called the store.
The `kuma` program creates, checks and saves the items in the store.

This document states what Kuma is and why it is built this way.
Each decision has an entry `D-NN` under [Decisions](#decisions), and each undecided point has an entry `O-NN` under [Open questions](#open-questions).
The decisions live in this document and in no second file.
Version 0.1.0 of the program has one command, `kuma check`; every other command in this document is planned.

## Goal

One memory for everything the owner does with one Claude account: programming, research, planning, mail, calendar, documents and personal decisions.
Claude reads it, writes to it and navigates it.
The owner works through the conversation and does not need to open the files.
Claude runs `kuma`. The owner talks, answers yes or no, and types no `kuma` command in daily use (D-21).

## Parts

| Part | What it is |
|---|---|
| The program | The `kuma` command, written in Rust, in a public repository under Apache-2.0. It holds no one's memory. |
| The store | One private git repository per owner, made by `kuma init`. It holds the items and the kinds, and its git history holds the running record. |
| The Claude Code setup | A skill, a hook at the start of a session, access to the store from any folder, and a wrap-up at the end of a session. Planned. |

The program and the store are separate repositories, so that the program can be shared and a store never is (D-01).

### Where things are

| Path | Content |
|---|---|
| `~/.local/share/kuma` | The default store, in the XDG data folder. `XDG_DATA_HOME` moves it. |
| `~/.config/kuma/config.toml` | The settings of one machine: the absolute path of the store. `XDG_CONFIG_HOME` moves it. |

`kuma` looks for the store in this order: the `--store` option, the `KUMA_STORE` variable, the settings file, the default path.
A `KUMA_STORE` that names a missing folder is an error.
A folder without `.kuma.toml` is not a store.

### Commands

| Command | What it does |
|---|---|
| `kuma init [path]` | Creates a store with the default kinds, and installs the merge driver and the pre-commit hook. It writes a path other than the default into the settings file. It refuses an existing store and points to `kuma use`, and it refuses a folder that is not empty. |
| `kuma use <path>` | Points the settings file at an existing store, such as a clone on a second machine, and installs the merge driver and the pre-commit hook. It refuses a folder that is not a store, and a shallow clone. |
| `kuma path` | Prints the path of the store. |
| `kuma edit` | Pulls, then opens `$EDITOR` in the store. When the pull fails, it says so and opens the store anyway. |
| `kuma kinds` | Prints the texts of every kind, and reports a default kind that has a newer revision. |
| `kuma list` | Prints the list of all items. |
| `kuma new <kind>` | Creates an item from the template of its kind, and prints the texts of that kind. |
| `kuma check` | Checks the store against Kuma's own rules. |
| `kuma save [<path>…]` | Formats, runs both checks, checks the owner's answers that Claude names against the diff, commits the named files, pulls and pushes. Claude names the files that the session changed, deleted ones included; a save with only `--used` or `--missed` names none. |
| `kuma log` | Prints the running record, derived from the git history. |
| `kuma resolve <file>…` | Merges the settled versions of the conflicting files into one merge commit with the other machines' last commit, checks it and pushes it (D-35). |
| `kuma links <item>` | Prints the items that point to an item and the items that it points to. |
| `kuma review` | Prints the facts for the weekly review. |
| `kuma view` | Pulls, then writes the store as static HTML into a temporary folder and opens it in the browser. |

The first four commands are for the owner: two for setup and two for optional browsing.
Claude runs the others (D-21).

### The store

| Path in the store | Content |
|---|---|
| `.kuma.toml` | The format of the store and the levels of the never rules. See [The store file](#the-store-file). |
| `.gitattributes` | Names the merge driver for the items. See [Storage and git](#storage-and-git). |
| `kinds/` | Two files per kind: `<kind>.toml`, the definition, and `<kind>.md`, the template. |
| One folder per kind, such as `people/` | The items. One item is one file, directly in the folder of its kind. |
| `sources/` | Source items, and the raw files beside them. |
| `hot.md` | The core that every session reads first. |
| `erased.md` | The topics that the owner asked Claude to forget. A line names the topic, not the content. |

The store holds no generated file: `kuma` computes the list of items and the links between them on request (D-26).
`kuma` reads `.kuma.toml`. Every other hidden file or folder holds no item, and the check skips it (O-09).

### The store file

```toml
store_format = 1

[never]
secrets = "block"
personal_numbers = "warn"
allowed = []
```

- `store_format` is a whole number. A `kuma` that is older than the format refuses to write, and names the version that the store needs. A `kuma` that is newer than the format refuses too, and names the upgrade step.
- `[never]` sets a level for each category of the never rules, and `allowed` lists the false alarms that the owner allowed. See [What is too sensitive](#what-is-too-sensitive).
- When `kuma` cannot read `.kuma.toml` or its `[never]` table, it refuses every save and names the file and the line. It does not fall back to the defaults, and reading the store still works (D-31).
- `kuma` publishes a JSON Schema for `.kuma.toml` and for a kind file. The first line of each file names its schema, so that an editor and a TOML checker can validate the file (O-26).

## What the store holds

People, projects, decisions with their reasons, facts about the owner, concepts that the owner has learned, and the raw material behind those concepts.

An item enters only when all three answers are yes (D-02):

1. Would a later session do something differently because of it?
2. Would a later session fail to find it by itself in a live source, such as the code, the mail or the calendar?
3. Will it still be true in a few weeks? An open commitment passes this question until it is done.

Raw material that the owner adds on purpose is exempt from question 2.
It stays as it is, because concepts derived from it lose detail.

A live source wins over the store: the code, the mail, the calendar.

| Knowledge | Place |
|---|---|
| How the owner wants Claude to work | The owner's standing instructions for Claude, outside the store (D-03) |
| Facts about one codebase | That codebase and its documents |
| Goals, state, what was tried and dropped, commitments | The project page |
| A choice and its reason | A decision item |
| Reports, papers and articles that the owner adds | A source item, unchanged |
| Findings and concepts | Concept pages that link to source items |
| Lessons across projects | Concept pages or fact items |
| The plan of one task | The session, or the codebase |
| Mail, contracts, statements, documents | They stay where they are. The page that they belong to gets a dated line with the URL of the original as its source. |
| An agreement with a person | A dated line on that person's page. It becomes a decision item only when it changes how a project proceeds. |

## Kinds

Every item has a kind.
The kind decides the folder, the fields, the sections and how the item ages.
A store defines its own kinds: the owner can create, edit and delete them (D-04).

### The default kinds

`kuma init` copies these kinds into `kinds/`, each with a stamp that names the revision it came from.
After that they are ordinary files of the store.
`kuma` has no hidden built-in kind.
It reports when a kind file differs from the default that its stamp names, and it never overwrites a kind file that the owner edited (D-05).
`kuma` never updates a kind by itself.
`kuma kinds` reports a default that has a newer revision.
Claude then tells the owner what changes and which items it affects, and on the owner's yes it updates the kind and edits those items in one commit.
For a kind that the owner edited, Claude shows both versions and proposes a merge.

| Kind | Folder | What it is |
|---|---|---|
| person | `people/` | One page per person: role, context, what was agreed, and how to work with them |
| project | `projects/` | One page per project |
| concept | `concepts/` | One page per concept or topic |
| decision | `decisions/` | One item per decision: the decision, the reason, the options rejected, the evidence |
| fact | `facts/` | One item per fact about the owner that belongs to no single person or project |
| source | `sources/` | Raw material, byte for byte as the owner added it |
| history | `history/` | Older dated lines that were moved out of a page |

A page has a short current part on top and dated lines below.
The other kinds are single items.
A page carries `status` and no `verified`, because each of its dated lines carries its own confirmation (D-27).
A single item keeps `verified`.

A new kind is worth its own folder when it differs from every other kind in its fields, its aging limit, its confirmation level, or the cue by which Claude looks for it.
A topic or a project never creates a folder.
Two kinds cannot share a folder, and a kind cannot take a folder that the store uses itself: `kinds`.

### What a kind declares

A kind is a TOML definition plus a markdown template (D-06).
The published JSON Schema is the home of the exact keys; this section names what they express.

| A kind declares | Detail |
|---|---|
| Its folder | One folder per kind. |
| Three texts | What it is, when Claude creates one, and the file name rule. |
| Fields | For each: its type, one value or a list, required or not, and the allowed values. |
| Reference fields | A field that holds the path of another item names the kind that it may point to. |
| Sections | The sections of the body, which of them hold dated lines, and the order of those lines where it is not newest first. |
| Status | Whether its items carry `status`. |
| Verified | Whether its items carry `verified`. |
| Page or single item | Whether old dated lines move to a history item when the size limit is reached. |
| Aging limits | The limit, the unit that ages (the item, or a dated line in a named section), and the date that it counts from. |
| Confirmation level | How an item that Claude inferred gets confirmed. See [How information enters](#how-information-enters). |

A kind chooses among behaviors that the program defines.
It cannot add a behavior, and kinds do not inherit from each other (D-07).
A kind file is checked as strictly as an item, with rule codes of its own.
When `kuma` cannot read a kind file, it refuses every save and names the file and the line; reading the store still works (D-31).
The check reports an item whose kind file is missing, and `kuma` refuses a save that touches that item.

The text "what it is" names the neighboring kind to use instead, such as "not a decision; use `fact`".
Claude chooses a kind from these texts, and a wrong choice still produces a valid item that no check can catch.
So the texts are tested with a set of example cases whenever they change.

A template holds no comments.
Each rule about a kind lives once, in the texts of the kind, and an item holds data only (D-06).

### What is the same in every store

| Fixed | Rule |
|---|---|
| Common fields | `type`, `title`, `summary`, `created`, `updated` and `origin` on every item. |
| Status values | `proposed`, `current`, `replaced`, `rejected` and `set-aside`. |
| The dated line | One form everywhere. See [Dated lines](#dated-lines). |
| Identity | The path of an item is its identity. An item is never renamed or moved. |
| Links | See [Links](#links). |
| Never rules | The rules are the same in every store. A store sets only their levels. See [What is too sensitive](#what-is-too-sensitive). |
| Size limits | See [Checks](#checks). |
| Writes | Every write goes through `kuma save`. |
| `history` and `source` | They may gain fields. They cannot be deleted or have their behavior changed, because the size limit and the raw files depend on them. |

These rules are fixed because Claude and the owner rely on them to trust and to audit the memory (D-07).

### Changing a kind

| Change | What `kuma` does |
|---|---|
| Delete a kind that has items | Refuses, and prints the number of items. |
| Rename a kind or its folder | Refuses, because the path of every item would change. |
| Any other change to a kind file | `kuma save` checks every item of that kind and refuses until all of them fit. |

Claude edits the items that no longer fit, as ordinary edits.
The change to the kind and the edits to its items land in one commit.
`kuma` never rewrites items by itself (D-08).

These changes need the owner's yes in the conversation before they are saved: creating a kind, changing a kind, deleting a kind without items, changing a level in `[never]`, and changing the allowance list.
Each of them changes a rule for many items at once; a change to one item goes in directly.
For a kind, Claude asks in the conversation and the running record shows the change.
For the never rules, a hook enforces the yes; see [The never rules](#the-never-rules).

`kuma check` reads the kind files as git has them committed, not as they are on disk.
So a change to a kind that waits for the owner's yes affects no other session.
A save that changes a kind is checked against the state that it saves, which includes its own kind file.

### How Claude learns the kinds

`kuma kinds` prints the three texts of every kind, and a session runs it at its start.
`kuma new <kind>` prints the texts of that kind again.
Past about 30 kinds, the start of a session loads only the names and the cues, and Claude reads the full texts when it needs them (D-09).

## Items

### Fields

Every item starts with a field block in YAML form.
`kuma` reads a strict subset: one `key: value` per line, where a value is empty, plain text, text in double quotes, or a list such as `[a, b]`.
It rejects anything that two YAML readers could read differently, such as `title: Rust: a note` or an unquoted `yes`.

| Field | Meaning |
|---|---|
| `type` | The kind. It matches the folder and never changes. |
| `title` | The only place for the title. The body has no level-1 heading. |
| `summary` | One line that names what is inside. |
| `created` | The date of creation. It never changes. |
| `updated` | The date of the last change to the body or to a field other than `verified`. `kuma save` sets it. |
| `origin` | Who first supplied it: `owner`, `claude` or `external`. It never changes. |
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
```

- `kuma` reads a line from both ends. The date is on the left. The mark, when the line has one, and the source are on the right. Everything between them is the text, and the text may hold a `|` (D-22).
- The source is one of four things: `owner`, `claude`, the path of a file in the store, or a URL. A line that Claude inferred names `claude`, and the line's history in git tells when Claude wrote it (D-22). An original without a URL, such as a letter on paper, becomes a source item, and the line names the path of that item.
- The mark is `proposed` or `set-aside`. A line that Claude inferred, or that came from outside, ends with `| proposed` until the owner answers. Claude does not use such a line as a fact.
- The owner's yes removes the mark; the source stays, because the commit records the yes. In a section whose lines age, the yes also renews the date. In a section without an aging limit, such as "Entries", the date is the day of the event and stays. On a commitment the yes removes only the mark, because the opening date never changes (D-23).
- After the owner's no, Claude deletes the line. On a commitment whose new state Claude inferred, the no puts back the earlier state and its source instead, so the commitment stays. A line that gets no answer within a month gets the mark `set-aside`; time never deletes it (D-29).
- To renew a date, Claude rewrites the date on the line. Git keeps the old one.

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
- The state is `open`, or `done` or `dropped` with the date of that state. Aging counts from the date of the state, which for an open commitment is the opening date.
- The source names who stated the latest state. A state that Claude inferred gets the source `claude` and the mark `proposed`.
- Commitments are ordered by their opening date, so a line keeps its place when its state changes.

### The running record

The running record lists the events of the store, one line per event:

```text
- YYYY-MM-DD | event | path
```

No file holds it: `kuma log` derives it from the git history of the store, with the author date of each commit, which a rebase keeps (D-24).

| Event | Comes from | Meaning |
|---|---|---|
| `added`, `changed`, `removed` | The diff | A file of the store, such as an item, a kind, `hot.md` or `.kuma.toml`, was added, changed or removed. |
| `proposed` | The diff | An item or a line was added with `proposed`. |
| `confirmed`, `rejected` | The diff, for the item that Claude names | The owner answered a proposed or set-aside line or item. |
| `withdrawn` | The diff, for the item that Claude names | Claude removed its own proposed line that repeats another proposal in other words. |
| `erased` | The diff | The owner said "forget this": the commit adds a line to `erased.md`. The line of the record names `erased.md`, not what was forgotten. |
| `used` | Claude | An answer relied on the item. |
| `missed` | Claude | The owner pointed out something that Claude should have known. The line names the item that Claude creates after it. |

- The list of events is closed, and a line has no free note.
- `kuma log` writes one line per item and event in each commit, and a `used` line at most once per item and day.
- Claude names what no diff shows in options of `kuma save`: `--yes <item>` and `--no <item>` for the owner's answers, `--withdraw <item>` for its own duplicate proposal, `--used <item>` and `--missed <item>`. `kuma save` writes them as trailers of the commit message, such as `Used: people/jane-doe.md`.
- `kuma save` checks each answer against the diff of the item that it names, and refuses the save when they disagree. `--yes` needs every removed line with a mark to have its own added line without a mark in the same section, with the same source or with the same date and text, or `status` going to `current`. `--no` and `--withdraw` need removed lines with a mark that have no such added line, or for `--no`, `status` going to `rejected`.
- On a commitment, `--yes` keeps the state and `--no` puts back the earlier state, so `kuma save` tells them apart by the state of the added line with the same opening date and text.
- A save that removes a line with a mark from an item, or moves `status` from `proposed` or `set-aside` to `current` or `rejected`, is refused unless `--yes`, `--no` or `--withdraw` names the item, because only the owner answers a proposal. These cases need no option: the same commit adds the line, mark included, to another file, as a move to a history item or a merge does; the line stays with its mark, as in a fix to fit a kind; the item is deleted, which is a `removed` event; and the commit adds a line to `erased.md`, because "forget this" is the owner's own decision.
- `kuma check` refuses two identical proposed lines in one item, so `--withdraw` serves only for a proposal that repeats another in other words, or with another date or source. A withdrawal counts as neither a yes nor a no. Claude tells the owner, who can say "undo that", and the weekly review shows the count of withdrawals.
- An item named in more than one of `--yes`, `--no` and `--withdraw` in one save is refused, because in a diff a confirmed line that was edited looks like a rejected line that was replaced. Claude saves the two answers apart.
- Claude passes `--used` and `--missed` with the next save of the session, at the latest at the wrap-up. A save with only these options makes a commit without a change to a file.
- No option of `kuma save` other than `--confirm` starts with `--confirm`, so that the ask-list entry for `kuma save --confirm` matches nothing else.
- The commit message is `Save <path>`, or `Save N files` with the list of paths, followed by the trailers.
- `kuma log` counts a trailer as written, because `kuma save` checked it against the diff. The rebase of the pull keeps a commit that it empties (`git rebase --empty=keep`), so the trailers survive when two machines made the same change. Two machines that record the same answer count it twice; this is accepted.
- `kuma save` checks the answers, and the pre-commit hook does not. A plain `git commit` by the owner is the owner's own answer and carries no trailer.
- `kuma use` refuses a shallow clone, because the record needs the whole history.

### File names

Names are lowercase letters, digits and hyphens.
When a name is taken, the next file adds `-2`, `-3` and so on.
A kind states its own rule, such as `YYYY-MM-DD-short-name.md` with the `decided` date for a decision.

### Raw files

A raw file, such as a PDF, a photo or a mail, sits in `sources/` beside the source item that names it in its `file` field.
The item also holds the SHA-256 of the file, so that the check can confirm that the file is unchanged.
The check limits the types and the size of raw files, and it scans the types that hold text for secrets.
Git keeps every raw file in its history, also after a deletion.

## Links

The items form one graph: an item is a node, a reference field is an edge with a type, and a link in the body is an edge without one (D-26).

| Means | Job | Checked by |
|---|---|---|
| A link in the body | What an item is about: a project, a person, a concept, a source | rumdl |
| A path in a field | A dependency, a version or another typed relation, such as `rests_on`, `replaced_by` or the `project` of a decision | `kuma check` |

- A link in the body is a standard relative markdown link, such as `[Jane Doe](../people/jane-doe.md)`. The double-bracket form is not used, because no check can verify it (D-10).
- A path in a field is written from the root of the store, such as `people/jane-doe.md`.
- Each relation is stored once, in the reference field of one item. The item that it points to holds no list in return: a project page has no list of its decisions. `kuma links <item>` computes the relations in both directions.
- One relation is stored twice. A concept keeps `rests_on` and also links to the same items under "Sources", and the check requires that every path in `rests_on` appears as a link there.
- The store has no free tags. A topic is a concept page, and an item that belongs to a topic links to that page under "Topics" (D-11).
- A concept page links to its sources and to at most three related concepts.

## Status and replacement

- A new item starts as `proposed`, unless the owner stated it. Then it starts as `current`.
- Claude uses only `current` items as facts. It may mention a `proposed` item as unconfirmed.
- The review queue is the set of `proposed` items.
- A decision or a fact that changes gets a new item. The new item names the old one in `replaces`, and the old one gets `status: replaced` and `replaced_by`. Links to the old item stay.
- When an item is replaced, Claude lists the items that name it in `rests_on` and proposes for each: keep or replace.
- `rejected` means that the owner said no to a proposed item. `set-aside` means that nobody answered within a month of `created`.
- A page is not replaced because its content changed. A change is a new dated line, and the current part is updated.
- A merge is the one case in which a page gets `status: replaced`. The item with the earlier `created` date survives, gains the title of the other as an alias, and takes over its lines. The other file stays, emptied of its lines, with `replaced_by`.

The check does not yet verify that `replaces`, `replaced_by` and `status` agree (O-05).

## How information enters

| Path | Confirmation |
|---|---|
| The owner states it, including a correction, a decision or a deletion | None. The statement is the confirmation. |
| A renewed `verified` date after Claude checked a live source | None |
| A merge of two duplicates that Claude finds | None. Claude tells the owner in the conversation, and the owner can say "undo that". |
| Items and dated lines that Claude inferred from a session | In a batch at the wrap-up, at most 7 per wrap-up |
| A change to the core; a replacement of a decision; anything from mail, documents or the web; a deletion that Claude proposes; a fact about money that the owner did not state | One by one, when it arises |

- Claude shows the evidence with each item: the sentence from the session or the quote from the source.
- Proposals beyond the cap stay `proposed` for the next wrap-up.
- An item or a line that stays `proposed` for a month becomes `set-aside`. Claude can still find it, and mentions it now and then. The owner's yes confirms it, and the owner's no lets Claude remove it (D-29).
- When the owner rejects the same narrow pattern twice, Claude proposes a rule not to propose it. The owner can lift the rule.

## How Claude uses the store

At the start of a session, Claude gets:

1. The core, `hot.md`: who the owner is, the facts that every session needs, and the routing rules.
2. The texts of the kinds.
3. The latest entries of the running record, from `kuma log`.
4. The number of `proposed` items.
5. Once a week, the facts for [the weekly review](#the-weekly-review).

Routing rules cover work with no starting place, such as "before replying to a person, read that person's page".
When no rule covers a task, Claude reads the list of all items from `kuma list` and searches the text.
Nothing is added on every message (D-12).

When an answer uses the store, Claude names the item.
When the store has no answer, Claude says so.

Loading the page of the project that matches the session's folder is a trial (O-11).

## How the owner stays in control

- Claude names what it used.
- Claude presents the review queue and the weekly review in the conversation.
- The owner corrects by saying so.
- `kuma view` shows the whole store in the browser. See [The browser view](#the-browser-view).

Two signals show whether the three questions are right.
A miss: the owner repeats something that Claude should have known.
An unused item: nothing has read it for months.
The running record notes both, as `missed` and `used`.

### The weekly review

Once a week, at the start of a session, Claude gives one short review (D-34).
`kuma review` supplies its facts:

- the lines and items that are `set-aside`;
- what is past its aging limit;
- the items that no link or field points to and that point to nothing;
- the counts of the week from the running record, which count items and not lines.

The review reports and never blocks.
A save gives no warning about an item without links.

### The browser view

`kuma view` writes a static HTML copy of the store into a temporary folder and opens it in the browser (D-33).
Every item is a page with its links in both directions.
One graph shows all items and relations, colored by kind.
Lines that are `proposed`, `set-aside` or past their aging limit are marked.
The copy stays on the machine.

## Aging

A kind sets its own limits.
The default kinds have these:

| What ages | Limit |
|---|---|
| An open commitment | 2 weeks from its opening date |
| A line under "Current state" of a project | 1 month from its date |
| A `proposed` item or line | 1 month, then `set-aside` |
| A line under "Role", "Context" or "How to work with them" of a person | 1 year from its date |
| A fact item | 2 years from `verified` |
| A decision, a concept, a source, a history item, the core | No limit |

- The unit that ages is the dated line or the single item, never a whole page.
- Aging is computed, and no field stores it. The one stored effect of time is `set-aside`.
- Passing a limit never deletes anything and never blocks a save. The weekly review reports it.
- When Claude uses something past its limit, it states the age and checks a live source first where one exists.
- Only two things renew a date: the owner confirms, or Claude verifies against a live source. Use does not renew it (D-13).
- An ended project stops aging, and its open commitments are closed with it.

## Forgetting and removing

- "That is wrong" or "that changed" replaces. The old version stays as an item.
- "Forget this" deletes. Claude names exactly what goes, and the owner confirms. One ordinary commit deletes the item, its history items, every dated line that links to it, and every path to it in a field. The commit adds a line to `erased.md`, so the running record shows one `erased` event, which names `erased.md` and not what was forgotten.
- `kuma log` hides every path that a commit with an `erased` event deleted, in every event and trailer that names it, up to and including that commit. A file created later at the same path shows again. The record keeps those paths in the history, as it keeps the deleted text (D-14).
- A dated line in `erased.md` names the topic, not the content, so that Claude does not propose it again.
- The git history is not rewritten, and Kuma never forces a push (D-14). The deleted text stays readable in the history, on the host and on every clone. Removing it from the history is a manual step by the owner.
- Deleting does not reach what a session already sent to the model's provider.

Any other removal follows from its reason (D-30):

| Reason | What happens |
|---|---|
| The item is a duplicate | Claude merges it into the other item, and it stays with `replaced_by`. See [Status and replacement](#status-and-replacement). |
| The owner refuses a proposal | A proposed item gets `status: rejected`. A proposed line is deleted. |
| The item was made by mistake | Claude deletes it, and git is the record. |

After a removal, the check reports every field and every link that still points at the removed path, and the same commit fixes them.
Claude merges the duplicates that it finds without asking first.
It tells the owner in the conversation, the running record shows the merge, and the owner can say "undo that".

## What is too sensitive

| Group | Content | Rule |
|---|---|---|
| Never | Passwords, keys and tokens; account, card and identity numbers; full bodies of mail or documents that Claude read from the owner's services | The never rules of `kuma check`, at the levels that the store sets. A credential that reached a commit is changed at its source. |
| Only when the owner states it | Health; amounts and balances; family and relationship matters; sensitive facts about other people | Claude never infers these and never takes them from mail or documents. |
| Normal | Everything else | The other sections apply. |

The store holds no secret, only a reference to where it is kept, such as "in the password manager under X".

### The never rules

| Category | Rules | Default level |
|---|---|---|
| `secrets` | The rules of Betterleaks for the keys and tokens of named services, and Kuma's own rule for a password | `block` |
| `personal_numbers` | Kuma's own rules for card numbers, IBANs and national identity numbers | `warn` |

- A level is `block`, `warn` or `off`. `block` refuses the save, `warn` shows the finding and lets the save go ahead, and `off` skips the category. The owner sets the levels in `.kuma.toml` (D-18).
- `kuma` runs the `betterleaks` command at one pinned version, on copies of the files under neutral names, with no environment variable but `PATH` (D-19).
- Three rules of Betterleaks are left out because they match ordinary prose: `generic-api-key`, `generic-username` and `generic-password`.
- A missing `betterleaks`, another version, other rules than its built-in ones, an error or an unfinished scan stops the check, so nothing is saved. With `secrets = "off"`, `kuma` does not run `betterleaks`.
- Kuma's password rule finds a cue word followed by `:`, `=`, `is` or `er` and one word of 4 or more characters with a digit or a symbol, such as "Wifi password is Sommer2024!". The cue words are password, passwd, pwd, pw, passphrase, adgangskode, kodeord, pin and pinkode; after pin or pinkode, the word is 4 to 8 digits. Other forms rest on Claude's judgment.
- The national identity numbers are the Danish CPR number, the Swedish personnummer, the Norwegian fødselsnummer, the Finnish henkilötunnus, the US Social Security number, the UK National Insurance number and the German tax ID. Each must pass its date, its check digit or its letter rules, so that ordinary numbers rarely match.
- A false alarm is allowed by adding the SHA-256 of the matched text to `allowed` under `[never]`. The hash allows that text in every file and under every rule. A card, IBAN or national identity number is hashed without its spaces and dashes. A line carries no marker that turns a rule off (D-20).
- A finding names the rule and the line, and never repeats the matched text.

Claude changes neither a level nor the allowance list without the owner's yes, and a hook in the store enforces part of that (D-32).
The hook refuses a commit that lowers a level in `[never]` or adds to the allowance list, unless the commit runs through `kuma save --confirm`.
The owner adds `kuma save --confirm` to Claude Code's ask list, so that a dialog shows the exact change.
The owner puts that command on the list of commands for which Claude Code asks, so a dialog asks the owner.
A change that makes a rule stricter needs no guard.
It checks the whole store again, and the same commit fixes the old findings.
The hook guards against a mistake, not against an agent that sets out to get around it.

## Storage and git

The store is a git repository with a private remote.
It is separate from the folder of the project that a session works in, and a commit in the store touches only the store.
Claude commits and pushes in the store by itself.

| Moment | What happens |
|---|---|
| A session starts | Pull, as described below, and report a conflict that waits. |
| A change | `kuma save`: format, check, commit, pull, push |
| `kuma view` or `kuma edit` | Pull before opening |

- When the pull or the push of a save fails, such as without a network, the commit stays local and `kuma` tells Claude. The next save or the next start of a session tries again (D-15). A conflict waits for `kuma resolve` (D-35).
- Kuma has no background process. `kuma` runs git only inside a command that Claude or the owner runs. A scheduled run that pulls, pushes and reports its failures may follow.
- A session saves only the files that it changed itself, and a lock lets one save run at a time.
  The pull stashes the edits that no save took and puts them back, so another session's unsaved work survives it.
- When the remote changed a file that holds edits that no save took, the save does not pull: the commit stays local, and kuma names the file to save first.
- A store on no branch is refused, and a branch with a remote but no upstream counts as a failed push.
- The checks read a copy of what the commit stores, so edits that the commit leaves out change no result.
- A save takes whole files. When two sessions edit the same item, the first save carries both edits (O-10).

When two machines changed the same file, a merge driver of `kuma` joins the two versions (D-25).
`kuma init` and `kuma use` write the driver into the store's own git settings, with the absolute path of the `kuma` that runs them, and `.gitattributes` in the store names it.
`kuma` also passes that setting on every git command that it runs, because git merges a file as plain text without a word when a driver is not set, and leaves the other machine's version without markers when the driver command is missing.

| File | What the driver does |
|---|---|
| An item, history items included | Joins the two versions as the next table says. |
| `erased.md` | Keeps every line of both versions, and never drops one. |
| `hot.md`, kinds and `.kuma.toml` | Nothing: any conflict goes to the owner, because these hold the owner's rules. |
| A raw file in `sources/` | Nothing: git treats it as binary, and a conflict goes to the owner. |

| Part of an item | What the driver does |
|---|---|
| `updated` | Takes the later date. |
| A list field, such as `rests_on` | Merges the values as a set against the common ancestor, so a value that one side removed stays removed. |
| `status`, `verified` and `replaced_by` | Merges them as one group: it takes the side that changed the group, and leaves a conflict when both sides changed it differently. |
| Another field | Takes the side that changed it, and leaves a conflict when both sides changed it differently or one side removed it and the other changed it. |
| A dated section | Merges the lines against the common ancestor, then sorts them in the declared order. |
| Other body text | Merges it line by line, and leaves conflict markers on the lines that differ. |

- The driver knows a dated line by its section and its text, not its date, because a yes or a renewal changes the date; it knows a commitment by its opening date and text.
- A line that the two sides changed differently is a conflict, and so is a line that one side deleted and the other changed: otherwise a confirmation against a rejection becomes a fact, and a renewal against "forget this" brings the line back. Two lines with the same text in one section are a conflict too.
- The driver gives the same result whichever side git calls its own, because git swaps the sides between a rebase and a merge. Its markers say "this machine" and "other machine".
- Two machines that create the same item reach the driver with an empty common ancestor, so a field that differs is a conflict.
- Git reports a file that one side deleted and the other changed as a conflict. When the deletion is part of "forget this" (D-14), Claude settles it as deleted without asking.

Every pull merges in memory first, so that a conflict never leaves the store in the middle of a rebase or a merge (D-35):

1. `kuma` fetches, and merges the last commit of this machine with the last commit of the other machines in memory (`git merge-tree --write-tree`), without touching the working folder. Rename detection is off, because it can move an edit into another file and bring back a forgotten one.
2. `kuma` runs both checks on the merged files, because the pre-commit hook does not run on the commits that a rebase replays.
3. When the merge is clean and the checks pass, `kuma` rebases as before. When the rebase still stops, because one commit replayed alone can conflict where the whole merge does not, `kuma` aborts it and commits the clean merge instead.
4. Otherwise `kuma` pulls nothing, and the commits stay local. It notes the other machine's commit in the store's git folder, and prints each part that it could not join three times: as the common ancestor, this machine and the other machine had it. A failed check prints its findings.

A conflict waits on this machine until `kuma resolve` settles it:

1. Claude edits each conflicting file in the working folder into its settled version, and asks the owner when a part is an answer, a fact or a removal.
2. `kuma resolve <file>…` names every conflicting file, and takes `--yes`, `--no`, `--withdraw` and `--confirm` as a save does.
3. It takes the lock, merges again against the noted commit, puts the settled files in place, runs both checks, and checks the answers against the change from the other machine's version to the settled one. An answer that a commit of this machine already carries for the item needs no repeat.
4. It builds one merge commit with the trailers of the result, and pushes it before it changes anything on this machine. Then it moves the branch to that commit, and keeps the edits that no save took.

- `kuma resolve` changes nothing when a conflicting file is not named, a settled file still holds markers or fails a check, an answer disagrees with the change, or the push fails. When the other machines moved on since the noted commit, it prints the conflict against their new commit.
- The commits of this machine keep their dates and trailers. `kuma log` reads the trailers of a merge commit and not its diff.
- Until the conflict is settled, each save still commits locally and prints the conflict again. A save that names a conflicting file is refused and points to `kuma resolve`.
- The start of a session prints a conflict that waits, the number of saves that wait unpushed, and the date of the oldest. When one of them is "forget this", it says so, because the other machines still hold what the owner asked to forget.

## Checks

Two checks guard a save (D-16).
The pre-commit hook of the store runs the same checks on a plain `git commit`.
`kuma init` and `kuma use` set `core.hooksPath` in the store's own git settings, so a global hooks folder does not hide the hook.

| Check | Covers |
|---|---|
| rumdl | The form of the markdown, and that every link in a body points to an existing file. It skips `sources/`, because raw material stays byte for byte. |
| `kuma check` | The field block, the fields and values of the kind, the folder and the file name, paths in fields, dated lines and dated sections, the links of a concept to what it rests on, links in double-bracket form, the never rules, raw files, conflict markers, and the size limits. |

- `rumdl fmt` may rewrite spacing only. Some of its other fixes change meaning: a paragraph that starts with `#52` becomes a heading. Every other finding is fixed by hand.
- `rumdl check` is the gate, because `rumdl fmt` exits 0 with findings left.
- `kuma` calls the `rumdl` command and not its Rust library, because rumdl's stability policy covers the command only.
- Each rule of `kuma check` has a code, such as `K003`. A code never changes meaning. The codes are defined in `src/finding.rs`.
- Paths in fields and the links between source items and raw files are checked in the whole store, because a removal breaks them in files that did not change. The other rules run on the changed files, with two exceptions. A save that changes a kind file checks every item of that kind. A save that makes a never rule stricter checks the whole store.
- A page holds at most 500 lines and 40,000 characters, and the core at most 200 lines (D-17).
- A page past the limit moves the oldest lines of its dated sections to a history item, closed commitments included. The history item repeats the `##` headings of the page, and each moved line goes under the heading that it left (D-28).

A separate pass by Claude looks for contradictions and only proposes.

## Decisions

### D-01: The program and the store are separate repositories

The program is public and the store is private.
One repository for both would publish the memory or keep the program closed.

### D-02: Three questions decide what is remembered

A memory that keeps everything costs a search on every use and hides what matters.
The questions keep out what a session can find by itself and what goes stale within weeks.

### D-03: Rules for Claude's behavior stay outside the store

Claude Code already loads the owner's standing instructions in every session.
A second home for the same rules would let the two drift apart.
The routing rules in the core are not such rules: they say which item to read for a task, so they belong to the store that they navigate.

### D-04: Kinds are configurable

Owners remember different things.
A fixed set of kinds would force a person's own categories into the nearest default one.

### D-05: Default kinds are copied into the store, with no hidden layer

With built-in kinds, an upgrade of the program would change what a store means without a commit in that store.
With a layered lookup, the definition in force is not visible in any one file.
The cost of copying is that a copy does not receive later fixes; the stamp lets `kuma` report the difference.
An update of a copy is a change to a kind, so it happens only on the owner's yes and never by `kuma` alone.

Rejected: built-in kinds that a store file overrides.

### D-06: A kind is a TOML definition plus a markdown template

One pair of files per kind keeps edits to two kinds from conflicting and gives each kind its own history.
TOML requires quotes around every string, so a value such as `no` stays text.
YAML 1.1, and the readers that still follow it, turn an unquoted `no` into false; the core schema of YAML 1.2 does not ([YAML 1.2.2, section 10.3.2](https://yaml.org/spec/1.2.2/#1032-tag-resolution)).
The template stays markdown, so that items keep one syntax.
A template holds no comments, because a comment would be copied into every item and would be a second home for a rule that the texts of the kind already state.

Rejected: one file for all kinds; YAML for the definition.

### D-07: The lifecycle is fixed, and a kind only chooses among behaviors

The status values, the dated line, the path as identity and the commit path are what the checks and Claude's instructions depend on.
If a store could redefine them, no check and no instruction would hold for every store.
Kinds do not inherit, so no rule is needed for a conflict between a kind and its parent.

### D-08: A change to a kind never rewrites items silently

Refusing the commit until every item fits keeps the change and its consequences in one commit that can be reviewed and reverted.
Tools that migrate content automatically have user reports of lost data.

Rejected: an automatic migration; reporting the items that no longer fit without blocking.

### D-09: Every kind loads at the start of a session

Claude cannot choose a kind that it has not seen, and the texts of a personal store are short.
The limit of about 30 follows guidance for the number of tools that a model chooses among: accuracy "degrades once you exceed 30–50 available tools" ([Anthropic, tool search](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool)).
Loading names first follows the listing of skills in Claude Code, which keeps every name and drops descriptions past a budget ([Claude Code, skills](https://code.claude.com/docs/en/skills)).
Both are inferences: no study measures the choice among kinds of notes, or whether naming the neighboring kind in a text improves it.

### D-10: Standard markdown links, not double brackets

rumdl reports a standard link to a missing file.
It does not report a double-bracket link to a missing item.

### D-11: Folders for the kind, fields for fixed values, links for topics, no free tags

A folder and a field can be checked, and a free tag cannot.
This layout is chosen for what can be checked and for the cost of a search, not for better answers.
One preprint, not peer reviewed, compares shapes of agent memory: a hierarchy that the agent organizes, a verbatim dump, and retrieval of chunks ([arXiv 2607.26637](https://arxiv.org/abs/2607.26637)).
It reports that "organized stores roughly halve retrieval cost where material is large", that "organization erodes for all but the strongest management agent", and that "no agent we measure converts organization itself into better answers".
The first finding supports the cost argument, and the second supports checking every commit.
The preprint does not study tags.

### D-12: No recall on every message

The core and the routing rules load once.
A lookup per message would spend context on every turn, whether or not the turn needs the memory.

### D-13: Use does not renew a date

Reading an item does not make it true.
Only a confirmation by the owner or a check against a live source does.

### D-14: "Forget this" is an ordinary commit

A rewrite of the history needs a forced push, breaks every other clone, and still leaves copies on the host for a time.
An ordinary deletion removes the text from what Claude reads, which is what the command is for.

### D-15: Each save commits, pulls and pushes, and nothing runs in the background

A commit per change gives each change its own check and its own entry in the history.
A push with each save keeps every machine current without a step that someone must remember.
The cost is small: GitHub sends no notification for a push, and its guidance of at most 6 pushes per minute is far above what a session saves ([GitHub, repository limits](https://docs.github.com/en/repositories/creating-and-managing-repositories/repository-limits)).
A failed push stays local and is tried again, so a save works without a network.

No process syncs in the background, because background sync fails without anyone seeing it.
One sync tool for Claude's memory, claude-memsync, stayed stuck for about three months while its status said that it ran.
In Logseq, git driven by a timer corrupted the `.git` folder after the machine slept ([Logseq issue 11614](https://github.com/logseq/logseq/issues/11614)).

Rejected: one push per session; a background process.

### D-16: rumdl for the markdown, `kuma check` for Kuma's own rules

rumdl knows markdown and the links between files.
It does not know fields, kinds or dated lines, so those rules live in `kuma`.

### D-17: 200 lines for the core, 500 lines and 40,000 characters per page

The core is loaded in every session.
Claude Code's guidance for an instruction file that loads in every session is to "target under 200 lines" ([Claude Code, memory](https://code.claude.com/docs/en/memory)).

A page is read on demand, and three reasons set its limits.
Claude Code's read tool returns a whole page of that size in one call; above at least 25,000 tokens it returns only a first part ([Claude Code, tools reference](https://code.claude.com/docs/en/tools-reference)).
Anthropic's guidance for the body of a skill, which Claude also reads on demand, is to keep it under 500 lines ([Anthropic, skill best practices](https://platform.claude.com/docs/en/agents-and-tools/agent-skills/best-practices)).
And the NoLiMa benchmark measures that accuracy declines as the input grows, with "considerable drops even at 2K-8K tokens" ([arXiv 2502.05167](https://arxiv.org/abs/2502.05167)).
The limit of 40,000 characters is not a point at which Claude Code cuts a file.

### D-18: The owner sets the level of each never category

The store belongs to the owner, who decides what it may hold.
A key or a token is almost never wanted in a memory, so `secrets` blocks by default.
A card or identity number looks like an ordinary number far more often than a token does, and the owner may want to keep one, so `personal_numbers` warns by default.

Rejected: a check that no setting can turn off; blocking personal numbers in every store.

### D-19: The rules for secrets come from the betterleaks command

A maintained rule set covers far more services than a list written for Kuma would.
The gitleaks project takes security patches only, and its README points to Betterleaks as its author's current project.
Betterleaks 2 filters most matches with scripts in the Expr language, some of which count tokens with a tokenizer, and it decodes base64 and pairs rules.
Rebuilding that engine in `kuma` would lose rules or drift from upstream, so `kuma` calls the command, as it calls rumdl.
The version and the hash of its rules are pinned, so that an upgrade of the rules is a visible change of the program.
The three generic rules are left out because they match ordinary prose, and a memory is mostly prose.

Rejected: a list of patterns written for Kuma only; the generic rules; the rules of Betterleaks built into `kuma` with its own evaluator for the filters; the rules of gitleaks.

### D-20: A false alarm is allowed by a hash in one list

One list in the store shows every exception in one place, and a change to it needs the owner's yes.
A marker on the line would let the same edit add a secret and switch off the rule that finds it.
The list holds a hash, so it never repeats the text that it allows.

Rejected: a marker on the line.

### D-21: The owner types no `kuma` command in daily use

The point of the memory is that the owner talks and Claude does the work.
So Claude runs `kuma`, and the owner answers yes or no in the conversation.
Only setup and optional browsing are commands for the owner.
The command that writes is named `kuma save`, for what it does for the owner, and each save is one git commit.

### D-22: A dated line is read from both ends

The date on the left and the source on the right have closed forms, so everything between them can be the text.
The text then needs no escape for a `|`.
An escape such as `\|` would show in a markdown renderer like a separator, and would need a rule for code spans.
The source is a closed set, so that every source can be found again.
The source `claude` is found through the history of the line, with `git log -L`, which follows the line back through its edits; `git blame` names only the last commit that changed it.

Rejected: an escape for `|`; `session` as a source, because it names nothing that can be found.

### D-23: A commitment keeps its opening date

With one date that moves at each change of state, the day on which a commitment was made is lost, and the line changes its place in the list.
The opening date is fixed, and the state carries its own date.
In a test of 9 runs across three Claude models, all 63 lines that the models wrote in this form were valid. All 18 lines with a `|` in the text kept it unescaped, and all 36 changes of a state and its date were correct.

### D-24: The running record is derived from git and has a closed list of events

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

Every save rewrites `updated`, and every new line of a dated section is inserted at the same place.
Without a driver, two machines that edit one item on different days get a conflict on both.
The driver settles what has one right answer and leaves the rest to the owner.
It merges a dated section against the common ancestor, so that a line that one machine deleted does not come back, and it knows a line by its date and text, so that two different answers to one line become a conflict.

### D-26: Each relation is stored once

A relation that is written on both items needs a check that the two agree, and every edit has to change two files.
The reference field is the one home, and `kuma` computes the reverse direction on request.
Nothing generated is stored, so nothing generated can be stale; a cache that git ignores is added only if a store gets slow.
A concept is the exception: its "Sources" section says which passage of each source supports what, so it is not a copy of `rests_on`.
The check requires only that every path in `rests_on` also appears as a link under "Sources".

Rejected: reverse lists on pages; a stored index.

### D-27: On a page, trust lives in each dated line

A page changes line by line, and each line is confirmed by itself.
One `verified` date for the whole page would claim more than anyone checked.

### D-28: A history item repeats the headings of its page

A moved line keeps the section that it left, so a closed commitment stays apart from a plain line.
Every dated section can then move its oldest lines, not only "Entries".
A dated section holds only dated lines, so that the check sees every line in it.
"Entries" holds events about the subject of the page, such as a meeting, a release or a move; edits to the page are in git and in the running record.

### D-29: Time sets a proposal aside and never deletes it

Deleting an unanswered line would remove something that nobody rejected.
A line that is set aside stays findable, and the owner can still confirm or refuse it.
No AI memory product that the research for Kuma found has a waiting state, so `proposed` is Kuma's own, and this rule is revisited if proposals pile up.

### D-30: A removal follows from its reason

A duplicate and a refused proposal carry information, so they stay as `replaced` and `rejected` items.
Only an item made by mistake carries none, and git keeps the record of it.
Claude merges duplicates without asking, because a merge loses nothing and the owner can undo it.

### D-31: A file that `kuma` cannot read stops every save

Falling back to the defaults would check items against rules that the owner did not set, and could let a secret pass.
Reading still works, so that Claude can show the owner what is wrong.

### D-32: A hook guards the changes that loosen the never rules

A yes in the conversation is not visible to `kuma`.
A command on Claude Code's ask list is: the dialog shows the owner the exact change.
Only loosening is guarded, because tightening cannot let a secret in.
A change to a kind has no such guard; it is visible in the running record and can be reverted.

### D-33: The browser view is a static copy

The owner sees the store as pages and as one graph without a server and without a second program that writes.
The copy is made on request in a temporary folder, so it is never stale and never committed.
A live server may follow.

### D-34: One review a week, and no warnings at a save

An item without links is not an error, so a warning at each save would be noise.
One short review gathers what needs the owner's attention: what was set aside, what is past its limit, what nothing links to, and the counts of the week.

### D-35: A conflict waits on its machine until `kuma resolve` merges it in one commit

The owner types no git command, so a conflict must not leave the store in the middle of a rebase or a merge between two commands.
In a stopped rebase, git leaves no branch checked out and holds unsaved edits in a hidden stash; another session's staged file joins the wrong commit, and a missing driver can drop a local commit.
A replay of the rebase with a settled file cannot finish when two files conflict, when one file stops the rebase at two commits, or when the settled file equals the other machine's version, which empties the commit and drops its trailers.
So `kuma` merges in memory before it pulls, and `kuma resolve` turns the settled files into one merge commit that it pushes before the branch moves; the next pull then has nothing to flatten.
The cost: while a conflict waits, this machine pushes nothing, so other machines do not see its saves.

Note tools for people who do not use git keep syncing and set one version aside, as Joplin's "Conflicts" notebook, Syncthing's `.sync-conflict` files, Obsidian Sync's conflict file and git-annex's `.variant` files do ([Joplin](https://joplinapp.org/help/apps/conflict), [Syncthing](https://docs.syncthing.net/users/syncing), [Obsidian](https://obsidian.md/help/sync/troubleshoot), [git-annex](https://git-annex.branchable.com/automatic_conflict_resolution/)).
Kuma does not, because set-aside copies pile up unseen, and a commit whose answer the merge set aside would leave a trailer in the record that the file does not show.

Rejected: a rebase or merge left stopped for Claude to finish; replaying the rebase with the settled file; taking the other machine's version and keeping this machine's under a separate ref.

## Open questions

The number of a settled question is not used again.
A settled question is a decision under [Decisions](#decisions) or a rule in the text.

### O-04: The tool files of a store

Not decided: which tool files `kuma init` writes into a store, such as the rumdl configuration.
A file that an editor saves after `kuma edit` is checked only when it is committed.

### O-05: Checking that a replacement is consistent

An item with `status: replaced` and no `replaced_by` passes.
So does an item that names a `current` item in `replaces`, and an item that names itself.

### O-06: A size limit for kinds that are not pages

The limits apply to pages and to the core.
A single item has none.

### O-07: Unknown sections

A kind declares its sections.
Whether a section that the kind does not declare is an error is not decided; a misspelled name of a dated section otherwise turns off the rule for its lines.

### O-08: The order of dates

Nothing compares the dates of an item, so `updated` may lie before `created` and `verified` may lie in the future.
Aging is computed from these dates.

### O-09: Hidden files

The check skips hidden files and folders, but git commits them.
A secret in a hidden file passes.

### O-10: Two sessions that edit the same item

The lock orders the saves but cannot separate two sessions' edits to one file.
The merge driver joins the versions of two machines, not two edits in one working folder.
This is accepted for the first version.

### O-11: The Claude Code setup

Not built and not tested: how a session in any folder gets the core and access to the store; whether the pull finishes before the core loads; whether the push of a save reaches the remote without a prompt; whether Claude Code's own memory feature stays on beside Kuma; and how the setup is installed on each machine.
The page of the project that matches the session's folder, loaded at the start, is a trial with no usage report behind it.

### O-12: Rules that name a default kind

The start of a session, the aging limits and the weekly review name `project`, `person`, `decision` and `concept` directly.
With configurable kinds, these rules need to become behaviors that a kind can choose, or to apply only when those kinds exist.

### O-13: Commands that are planned

Built: `kuma init`, `kuma use`, `kuma path`, `kuma edit`, `kuma kinds`, `kuma list`, `kuma new`, `kuma check`, `kuma save` and `kuma log`.

### O-26: The schema line

Not verified: that the TOML checker in use reads a schema named on the first line of a file.
A test at build time settles it; the fallback is to name the schemas in the checker's own configuration.

### O-36: Other markdown programs

The store is also read with other markdown programs and with an editor; these only read, and every write goes through `kuma save`.
Not checked: how such programs show an item whose title lives in a field, and whether they keep a list in the `[a, b]` form when they edit one.

## Known weak points

- Nothing proves that a "remember this" came from the owner and not from outside content that the session read.
- Only part of the "never" group has patterns. The second group of sensitive content rests on Claude's judgment.
- Nothing but the rule keeps Claude from acting on a `proposed` item.
- The miss signal depends on the owner or Claude noticing a repeat.
- The aging limits, the cap of 7 per wrap-up and the size limits have no measured values behind them.
- No study compares these choices for a store that an agent maintains for one person.
- While a conflict waits, its machine pushes nothing (D-35). Another machine sees none of the waiting saves and gives no sign of them, so its sessions can contradict an answer that waits; only a session on the waiting machine reports it.
