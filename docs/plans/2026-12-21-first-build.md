# First build

This plan holds the parts of the design in [the architecture](../architecture.md) that are not built yet.
Each part moves into `docs/architecture.md` in the change that builds it.

## Parts

| Part | What it is |
|---|---|
| The Claude Code setup | A skill, a hook at the start of a session, access to the store from any folder, and a wrap-up at the end of a session. Planned. |

### Commands

| Command | What it does |
|---|---|
| `kuma links <item>` | Prints the items that point to an item and the items that it points to. |
| `kuma review` | Prints the facts for the weekly review. |
| `kuma view` | Pulls, then writes the store as static HTML into a temporary folder and opens it in the browser. |

### The store

| Path in the store | Content |
|---|---|
| `.gitattributes` | Names the merge driver for the items. See [Storage and git](#storage-and-git). |

### The store file

- `kuma` publishes a JSON Schema for `.kuma.toml` and for a kind file. The first line of each file names its schema, so that an editor and a TOML checker can validate the file; see [The schema line](#the-schema-line).

#### The schema line

Not verified: that the TOML checker in use reads a schema named on the first line of a file.
A test at build time settles it; the fallback is to name the schemas in the checker's own configuration.

## What the store holds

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

The kind also decides how the item ages.

### The default kinds

When `kuma kinds` reports a default that has a newer revision, Claude tells the owner what changes and which items it affects, and on the owner's yes it updates the kind and edits those items in one commit.
For a kind that the owner edited, Claude shows both versions and proposes a merge.

A new kind is worth its own folder when it differs from every other kind in its fields, its aging limit, its confirmation level, or the cue by which Claude looks for it.
A topic or a project never creates a folder.

### What a kind declares

The published JSON Schema is the home of the exact keys; this section names what they express.

| A kind declares | Detail |
|---|---|
| Page or single item | Whether old dated lines move to a history item when the size limit is reached. |
| Aging limits | The limit, the unit that ages (the item, or a dated line in a named section), and the date that it counts from. |
| Confirmation level | How an item that Claude inferred gets confirmed. See [How information enters](#how-information-enters). |

The texts of the kinds are tested with a set of example cases whenever they change.

### What is the same in every store

| Fixed | Rule |
|---|---|
| Identity | An item is never renamed or moved. |
| Writes | Every write goes through `kuma save`. |

### Changing a kind

These changes need the owner's yes in the conversation before they are saved: creating a kind, changing a kind, deleting a kind without items, changing a level in `[never]`, and changing the allowance list.
Each of them changes a rule for many items at once; a change to one item goes in directly.
For a kind, Claude asks in the conversation and the running record shows the change.
For a change that loosens the never rules, a hook enforces the yes; see [The never rules](../security.md#the-never-rules).

### How Claude learns the kinds

A session runs `kuma kinds` at its start.
Past about 30 kinds, the start of a session loads only the names and the cues, and Claude reads the full texts when it needs them (D-09).

## Items

### Fields

| Field | Meaning |
|---|---|
| `type` | It never changes. |
| `created` | It never changes. |
| `updated` | The date of the last change to the body or to a field other than `verified`. |
| `origin` | It never changes. |

`kuma save` sets `updated`.

### Dated lines

- A line that Claude inferred, or that came from outside, ends with `| proposed` until the owner answers. Claude does not use such a line as a fact.
- The owner's yes removes the mark; the source stays, because the commit records the yes. In a section whose lines age, the yes also renews the date. In a section without an aging limit, such as "Entries", the date is the day of the event and stays.
- After the owner's no, Claude deletes the line. On a commitment whose new state Claude inferred, the no puts back the earlier state and its source instead, so the commitment stays.
- To renew a date, Claude rewrites the date on the line. Git keeps the old one.
- A line that gets no answer within a month gets the mark `set-aside`; time never deletes it (D-29).

### Commitments

- Aging counts from the date of the state, which for an open commitment is the opening date.
- The source names who stated the latest state. A state that Claude inferred gets the source `claude` and the mark `proposed`.

### The running record

- When Claude withdraws a proposal, it tells the owner, who can say "undo that", and the weekly review shows the count of withdrawals.
- Claude passes `--used` and `--missed` with the next save of the session, at the latest at the wrap-up.

## Links

`kuma links <item>` computes the relations in both directions.

## Status and replacement

- Claude uses only `current` items as facts. It may mention a `proposed` item as unconfirmed.
- A decision or a fact that changes gets a new item. The new item names the old one in `replaces`, and the old one gets `status: replaced` and `replaced_by`. Links to the old item stay.
- When an item is replaced, Claude lists the items that name it in `rests_on` and proposes for each: keep or replace.
- `set-aside` means that nobody answered within a month of `created`.
- A page is not replaced because its content changed. A change is a new dated line, and the current part is updated.
- A merge is the one case in which a page gets `status: replaced`. The item with the earlier `created` date survives, gains the title of the other as an alias, and takes over its lines. The other file stays, emptied of its lines, with `replaced_by`.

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

Loading the page of the project that matches the session's folder is a trial; see [The Claude Code setup](#the-claude-code-setup).

### The Claude Code setup

Not built and not tested: how a session in any folder gets the core and access to the store; whether the pull finishes before the core loads; whether the push of a save reaches the remote without a prompt; whether Claude Code's own memory feature stays on beside Kuma; and how the setup is installed on each machine.
The page of the project that matches the session's folder, loaded at the start, is a trial with no usage report behind it.

Claude Code caps each output of a hook at 10,000 characters.
It saves a longer output to a file, and Claude gets only the path and a preview of up to 2,000 characters ([Claude Code, hooks](https://code.claude.com/docs/en/hooks)).
It measures each hook by itself, so the core and the texts of the kinds come from separate hooks.
Each hook warns when its text is over the cap, because a core of 200 lines and a store with many kinds can both pass it.

## How the owner stays in control

- Claude names what it used.
- Claude presents the review queue and the weekly review in the conversation.
- The owner corrects by saying so.
- `kuma view` shows the whole store in the browser. See [The browser view](#the-browser-view).

Two signals show whether the three questions are right.
A miss: the owner repeats something that Claude should have known.
An unused item: nothing has read it for months.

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
How the rules that name a default kind work with other kinds is open ([#14](https://github.com/mmedum/kuma/issues/14)).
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
- "Forget this" deletes. Claude names exactly what goes, and the owner confirms. One ordinary commit deletes the item, its history items, every dated line that links to it, and every path to it in a field.
- A dated line in `erased.md` names the topic, not the content, so that Claude does not propose it again.

Any other removal follows from its reason (D-30):

| Reason | What happens |
|---|---|
| The item is a duplicate | Claude merges it into the other item, and it stays with `replaced_by`. See [Status and replacement](#status-and-replacement). |
| The owner refuses a proposal | A proposed item gets `status: rejected`. A proposed line is deleted. |
| The item was made by mistake | Claude deletes it, and git is the record. |

Claude merges the duplicates that it finds without asking first.
It tells the owner in the conversation, the running record shows the merge, and the owner can say "undo that".

## What is too sensitive

These rows and rules move into [Security](../security.md) in the change that builds them.

| Group | Content | Rule |
|---|---|---|
| Never | Full bodies of mail or documents that Claude read from the owner's services | No check finds them. A credential that reached a commit is changed at its source. |
| Only when the owner states it | Health; amounts and balances; account, card and identity numbers; family and relationship matters; sensitive facts about other people | Claude never infers these and never takes them from mail or documents. |

### The never rules

The owner adds `kuma save --confirm` to Claude Code's ask list, so that a dialog shows the exact change.
The owner puts that command on the list of commands for which Claude Code asks, so a dialog asks the owner.

## Storage and git

| Moment | What happens |
|---|---|
| A session starts | Pull, with a rebase. When the rebase fails, Claude aborts it and tells the owner. |
| `kuma view` | Pull before opening |

- When the pull or the push of a save fails, the next start of a session also tries again (D-15).
- A scheduled run that pulls, pushes and reports its failures may follow.

When two machines changed the same item, a merge driver of `kuma` joins the two versions (D-25).
`kuma init` and `kuma use` install it, and `.gitattributes` in the store names it for the items.

| Part of the item | What the driver does |
|---|---|
| `updated` | Takes the later date. |
| Other fields | Merges them key by key. |
| A dated section | Merges the lines as a set against the common ancestor, so a line that one side deleted stays deleted. It then sorts the lines in the declared order. |
| Anything else | Leaves conflict markers, and Claude shows the owner both versions. |

The driver knows a commitment by its opening date plus its text.
When two machines gave one commitment two different states, the driver gives up on that line and leaves it to the owner.

## Checks

- A page past the limit moves the oldest lines of its dated sections to a history item, closed commitments included. The history item repeats the `##` headings of the page, and each moved line goes under the heading that it left (D-28).

A separate pass by Claude looks for contradictions and only proposes.

## Known weak points

- The second group of sensitive content rests on Claude's judgment.
- The aging limits and the cap of 7 per wrap-up have no measured values behind them.
