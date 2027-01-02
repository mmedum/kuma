# Kuma: decisions

This document holds the decisions about Kuma, each with its reason.
[The architecture](architecture.md) describes the result and cites the decisions by their number, such as D-01.
The text of an accepted decision stays as it is, apart from a note about a newer one. A new entry makes the change.
When the new entry replaces the whole decision, the status of the old one becomes `superseded by` with the new number. When it changes only a part, the old one stays `accepted`.
A new entry also names the options that it rejects, and its cost.

## Index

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
| D-36 | [Two machines are joined by a merge in memory, and Claude settles each conflict](#d-36-two-machines-are-joined-by-a-merge-in-memory-and-claude-settles-each-conflict) | superseded by D-62 |
| D-37 | [An exemption from the owner's answer covers one line or file](#d-37-an-exemption-from-the-owners-answer-covers-one-line-or-file) | accepted |
| D-38 | [What the owner hands over is saved](#d-38-what-the-owner-hands-over-is-saved) | accepted |
| D-39 | [Hidden characters stop a page and only mark a source](#d-39-hidden-characters-stop-a-page-and-only-mark-a-source) | accepted |
| D-40 | [A raw file has any type, up to 50 MiB](#d-40-a-raw-file-has-any-type-up-to-50-mib) | accepted |
| D-41 | [Notes on a source are compared with the source](#d-41-notes-on-a-source-are-compared-with-the-source) | superseded by D-59 |
| D-42 | [A claim is no fact, and a fact keeps its words](#d-42-a-claim-is-no-fact-and-a-fact-keeps-its-words) | accepted |
| D-43 | [A topic page is text that links to what it rests on](#d-43-a-topic-page-is-text-that-links-to-what-it-rests-on) | accepted |
| D-44 | [The top of a page holds only what is true](#d-44-the-top-of-a-page-holds-only-what-is-true) | accepted |
| D-45 | [Claude checks the whole store when enough has changed](#d-45-claude-checks-the-whole-store-when-enough-has-changed) | accepted |
| D-46 | [A check is a dated line on the page that it belongs to](#d-46-a-check-is-a-dated-line-on-the-page-that-it-belongs-to) | accepted |
| D-47 | [A joined duplicate is deleted](#d-47-a-joined-duplicate-is-deleted) | accepted |
| D-48 | [A session starts with the newest saves and joins nothing](#d-48-a-session-starts-with-the-newest-saves-and-joins-nothing) | accepted |
| D-49 | [A page is joined line by line, and a line is known by its text](#d-49-a-page-is-joined-line-by-line-and-a-line-is-known-by-its-text) | superseded by D-62 |
| D-50 | [The file that is not pushed gets the next free name](#d-50-the-file-that-is-not-pushed-gets-the-next-free-name) | superseded by D-62 |
| D-51 | [Joined files that break a rule are corrected in the store](#d-51-joined-files-that-break-a-rule-are-corrected-in-the-store) | superseded by D-62 |
| D-52 | [A session start names a newer release](#d-52-a-session-start-names-a-newer-release) | accepted |
| D-53 | [The tag of a release is made last](#d-53-the-tag-of-a-release-is-made-last) | accepted |
| D-54 | [A heading that the kind does not declare is an error](#d-54-a-heading-that-the-kind-does-not-declare-is-an-error) | accepted |
| D-55 | [Commands are single words in one flat list](#d-55-commands-are-single-words-in-one-flat-list) | accepted |
| D-56 | [The order of a project's steps belongs in the store](#d-56-the-order-of-a-projects-steps-belongs-in-the-store) | accepted |
| D-57 | [A save commits the files that it checked](#d-57-a-save-commits-the-files-that-it-checked) | accepted |
| D-58 | [No rule for ordinary passwords](#d-58-no-rule-for-ordinary-passwords) | accepted |
| D-59 | [Parts that cost more than they give are deleted](#d-59-parts-that-cost-more-than-they-give-are-deleted) | accepted |
| D-60 | [The program is one package with five folders](#d-60-the-program-is-one-package-with-five-folders) | accepted |
| D-61 | [A save waits for a slow network, not for a silent one](#d-61-a-save-waits-for-a-slow-network-not-for-a-silent-one) | accepted |
| D-62 | [A join keeps both versions and pushes at once](#d-62-a-join-keeps-both-versions-and-pushes-at-once) | accepted |
| D-63 | [A rule stays when something is lost without it](#d-63-a-rule-stays-when-something-is-lost-without-it) | accepted |
| D-64 | [The skill holds what most sessions need, and a file beside it each rarer task](#d-64-the-skill-holds-what-most-sessions-need-and-a-file-beside-it-each-rarer-task) | accepted |
| D-65 | [A store is a bundle of the Open Knowledge Format](#d-65-a-store-is-a-bundle-of-the-open-knowledge-format) | accepted |
| D-66 | [Every relation is a link in the text](#d-66-every-relation-is-a-link-in-the-text) | accepted |
| D-67 | [A store uses the whole Open Knowledge Format](#d-67-a-store-uses-the-whole-open-knowledge-format) | accepted |
| D-68 | [Pages call the owner by name](#d-68-pages-call-the-owner-by-name) | accepted |
| D-69 | [Rust calculates the browser view, and a small script draws it](#d-69-rust-calculates-the-browser-view-and-a-small-script-draws-it) | accepted |
| D-70 | [No page writes he or she for the owner](#d-70-no-page-writes-he-or-she-for-the-owner) | accepted |
| D-71 | [Kuma finds the clusters of the map with its own Leiden](#d-71-kuma-finds-the-clusters-of-the-map-with-its-own-leiden) | accepted |
| D-72 | [A note of Claude's own brings a reminder to save](#d-72-a-note-of-claudes-own-brings-a-reminder-to-save) | accepted |
| D-73 | [Claude asks before it uses another folder as the store](#d-73-claude-asks-before-it-uses-another-folder-as-the-store) | accepted |
| D-74 | [The view opens a PDF, a picture and a plain text](#d-74-the-view-opens-a-pdf-a-picture-and-a-plain-text) | accepted |
| D-75 | [Claude asks before it joins two pages](#d-75-claude-asks-before-it-joins-two-pages) | accepted |

## Entries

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

D-67 changes a part of this: an item may hold `tags`. A topic is still a link.

### D-12: No recall on every message

Status: accepted

The core and the routing rules load once.
A lookup per message would spend context on every turn, whether or not the turn needs the memory.

### D-13: Use does not renew a date

Status: accepted

Reading an item does not make it true.
Only a confirmation by the owner or a check against a live source does.

D-65 changes a part of this: the date in `verified` is always that of a confirmation by the owner.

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

D-59 changes a part of this: no event records a use or a miss. The answers of the owner stay.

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

D-66 changes the home of a relation from a field to a link in the text. Each one is still stored once.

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
D-75 changes this: Claude asks before each merge.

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

Status: superseded by D-62

The join in memory and the push before the move stay. Nothing waits for an answer, because the held state needed keys, stored answers and a second way to correct files.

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
D-75 changes this: Claude asks before each merge.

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

Status: superseded by D-59

The comparison is gone, because it read numbers and dates in two languages only. How `kuma` reads a web page stays as this entry says.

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

Status: superseded by D-62

A page is still joined line by line. Both versions stay on the page, in place of a question.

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

Status: superseded by D-62

Only a source still gets the next free name. Two new pages under one name become one page, which `kuma` names.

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

Status: superseded by D-62

Joined files that break a rule are pushed, and a later save corrects them, so no state holds the push back.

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

### D-55: Commands are single words in one flat list

Status: accepted

Changes D-51: the option `--join` of `kuma sync` has the name `--correct`, because a plain `kuma sync` joins too.

Claude reads the help and types the commands, and permission rules name them one by one.
So each job has one command, no two names say the same, and `kuma --help` groups them by who runs them and what for.
An option has the name of what it does: `--loosen` loosens the rules for secrets, and `--health-done` records a finished `kuma health`.
Each command shows an example in its help, because people look for examples before other help ([Command Line Interface Guidelines](https://clig.dev/)).
That guide puts the examples first. Here they stand last, where a terminal shows them right above the next prompt.

Rejected:

- Commands grouped by a noun, such as `kuma item new`: there is one main object, the item, so the noun adds a word and says nothing.
- Fewer commands with more options: a permission rule could no longer allow `kuma list` and ask about something else.
- An MCP server instead: the guidance for Claude Code calls a command line usually the easiest way in when a system has one ([Claude Code, best practices](https://code.claude.com/docs/en/best-practices)). It can come beside the commands for a program without a shell.
- A `search` command: Claude searches the files with its own tools, and no recorded miss asks for one.
- Another name for `kuma start`: the hook of the plugin calls it, and the plugin and the program are updated apart.

Cost: `kuma start` sounds like the start of a service. A settings file with the ask rule for `--confirm` opens no dialog until its owner writes `--loosen` there.

### D-56: The order of a project's steps belongs in the store

Status: accepted

Adds to D-02.

Claude Code keeps notes of its own for each folder, and a project often has a plan there.
When the owner changes what comes next, what waits or what is dropped, Claude writes it into that plan and leaves the store as it was.
A session in another folder reads only the store, and then works from an old order.
So a change of the order is part of the state of a project, and Claude saves it on the page of the project, also when a plan elsewhere holds it.
The steps of the task at hand, such as which file changes first, stay out, because they mean nothing after the session.

Rejected:

- A general advice at the start of a session to save as the work goes on: it showed no clear gain in a test with its rules fixed beforehand, although an earlier trial had favored it.
- A copy of the plan with its details and its progress: two copies of one text can disagree. The page holds only the order.

Cost: the order stands in two places when a plan elsewhere holds it too, and Claude has to keep both right.

### D-57: A save commits the files that it checked

Status: accepted

Adds to D-15 and D-32.

A save takes a second or more, and in that time another session can edit a file, or a plain git command can make a commit.
So `kuma save` copies the named files once and checks that copy. It makes the commit from the same copy, on top of the commit that it compared them with.
The branch moves only when it still stands at that commit. Otherwise the save stops, commits nothing, and Claude runs it again.
The pre-commit hook does not run in a save, because the save made the same checks on the same files.
The branch and the index change together, under the lock that git itself takes for its index, so a kill between the two loses nothing: the next save finishes the change.
`kuma` takes that lock only after the commit is made and signed, because the owner can need minutes to answer the question of a signing key.
A join makes its commit from a checked copy too.

Rejected:

- `git commit` with the names of the files: git reads them from the folder again after the checks, so an unchecked edit can go into the commit.
- `git commit` with the copy as its index: git puts it on top of whatever commit the branch holds by then, and so takes back a commit that another command made meanwhile.
- The index lock of git during the whole save: every other git command in the store would fail while the checks run or a signing key waits.

Cost: `kuma` does itself what `git commit` does beside the commit: it signs when `commit.gpgSign` is set, and lets git tidy up. The commit of a join is not signed. A plain `git commit` in the same instant can still take a saved text back, because git reads the branch and the index before it takes the lock ([Known weak points](sync.md#known-weak-points)). Another hook that somebody puts into the store does not run in a save.

### D-58: No rule for ordinary passwords

Status: accepted

Adds to D-19.

Kuma had a rule of its own that found a password after a word such as "password" or "PIN", in English and in Danish.
Kuma is for everyone, in every language, and a list of such words for every language never ends.
So Betterleaks is the one check for secrets. It finds the keys and tokens of known services by their form, whatever the language around them.
The skill tells Claude to save no password, only where it is kept, and that works in every language.

Rejected:

- The rule with English words only: it would protect some owners and not others, and nobody would see the difference.
- The rule `generic-password` of Betterleaks: it matches ordinary prose, and it misses a sentence such as "the wifi password is" with the value after it.

Cost: when Claude misses an ordinary password in a text, no program stops the save, and the git history keeps it.

### D-59: Parts that cost more than they give are deleted

Status: accepted

Supersedes D-41. Changes D-05, D-24, D-45 and D-55.

Every part of Kuma costs time to read, test and explain.
These give less than they cost:

- `kuma log` and the events `used` and `missed`: daily work did not read the record, and nothing read the counts. The answers of the owner and a finished health check stay as trailers of the commits, because a join and the health check read them. A plain `git log` shows them.
- `kuma edit`: the owner talks to Claude, and any editor opens the folder that `kuma path` prints.
- The comparison of quotes, dates and numbers with their source: it did print useful hints, but it took more than 1,000 lines and knew the words for numbers and months in English and Danish only. Claude compares them itself.
- The older revisions of the default kinds: `kuma kinds` still names a newer revision, and Claude compares the two before it proposes the update.
- The hints for the commands of other programs, and the test that checked the form of the docs.

Rejected:

- Keeping them because they work: each part can break, and it hides the parts that matter more.
- Numbers and dates in more languages for the comparison: it never ends, as for passwords (D-58).

Cost: a number that Claude copies wrong is found only by Claude or the owner. `kuma kinds` does not say whether an older copy of a kind was edited.

### D-60: The program is one package with five folders

Status: accepted

D-69 adds the folder `view` between `sync` and `check`.

Kuma worked, but 17 of its 30 parts depended on each other, directly or through another part.
Nobody could read, test or change one of them alone, and `src/main.rs` held the work of every command.
So the code stands in five folders: `commands`, `sync`, `check`, `store` and `page`. Each uses only the ones after it in this list.
`src/main.rs` only starts the command that the command line names. Each command has its file, and closely related ones share one. Only the commands print, apart from the help.
A rule about text is a function from text to a result, so that a small test needs no git and no folder.
The measure is the complexity of the code, which is the paths through a function and the dependencies between parts. The number of lines is no measure.

Rejected:

- A rewrite from nothing: it risks the behavior that the tests and the daily use have proved.
- Only deleting parts, as in D-59: it makes the program smaller and leaves the dependencies as they are.
- Several packages: no other program uses the code.
- The join and the push in `store`: that folder would then have three jobs, and it and `check` would need each other.
- A test that reads the `use` lines: the reviewer of a change sees a wrong one, and nothing has broken the rule yet.

Cost: it takes several pull requests, and the history of a moved function starts in another file. No tool guards the order of the folders.

### D-61: A save waits for a slow network, not for a silent one

Status: accepted

The fetch and the push of a save had no limit, so a network that stopped halfway kept the save waiting without a message.
So the fetch and the push give up on an open connection that brings nothing for a minute.
Over HTTPS, git counts less than one byte per second. Over ssh, the connection must open within 30 seconds, and the client gives up after four questions without an answer.
The commit stays on this machine, and the next save tries again (D-15).

Rejected:

- A limit on the whole transfer, as at the start of a session: a large first push over a slow network would never get through.
- No question for a login, as at the start of a session: it also stops a program that returns a stored login without a window, and those saves would never reach the remote.
- The setting `http.lowSpeedTime` of the owner first: one rule for every store is easier to explain.

Cost: opening a connection over HTTPS can take up to five minutes, because git has no setting for it. A window that asks for a login keeps the save waiting. An ssh command of the owner, and a remote in a folder, have no such limit.

### D-62: A join keeps both versions and pushes at once

Status: accepted

Supersedes D-36, D-49, D-50 and D-51.

When a clash held the push back, one clone knew of it and its later saves stayed there. The way out needed questions with keys, stored answers, answers read from the git history and a state for joined files that break a rule. That was the largest and the hardest part of the program.
So `kuma` joins three versions of the files with six rules, and reads no history; see [Joining a page](sync.md#joining-a-page).
When both sides changed one thing, both versions stay on the page, and a line in `unsettled.md` names it. Claude settles it with the owner in an ordinary save.
As before, the join happens in memory, the push comes before the store folder changes, and a merge commit keeps the commits of both sides.
Only a secret or hidden characters stop a join, because a push cannot be taken back.
What one side forgot stays gone (D-14), and a yes counts only for the text that the owner saw (D-37).

Rejected:

- Holding the push until everything is settled, as D-36 did: a clone that is lost takes its unpushed saves with it, and the other clones know nothing of the clash.
- The newest version wins: it drops what the other side saved without a word.
- Conflict markers of git in the page: every reader and every check would have to understand a page that is broken.
- The merge of git for the lines: it knows no line again that moved or got a new date, and it can join a yes and a no without a word.
- The next free name for every file: two pages about one person stay apart until somebody joins them. A source keeps that rule, because its text may not change.

Cost: a session can read two versions that disagree before they are settled. The join does not say which side said yes and which no, so Claude asks the owner again. Two people with one name can end up on one page, which Claude then takes apart. `unsettled.md` is a file that an older `kuma` does not know, so every clone needs this one before the first join.

### D-63: A rule stays when something is lost without it

Status: accepted

Each rule of `kuma check` can refuse a save, and Claude then spends a round on it. Six rules refused what harms nobody.
So a rule stays only when it protects a fact, keeps the store readable, or guards against text from outside.
These go, and their codes stay unused:

- K002, a level-1 heading in the body. `rumdl` already refuses one beside the field `title`, and in a dated section it is text that does not belong there (K021).
- K008, more links in a section than its kind allows.
- K022, the order of dated lines. `kuma save` puts them in order.
- K023, a path in `rests_on` without a link in the text.
- K024, the same proposal twice on one page.
- K031, `updated` before `created` or `verified`.

A kind file may still hold `links` and `lists_rests_on`, which two of these rules read, because the kinds in a store are the owner's.

Rejected:

- Warnings for the six: nobody acts on a warning that harms nothing, and it hides the ones that matter.
- A new revision of the kind `concept` without the two keys: each owner would have to update the store for no gain.

Cost: a proposal that stands twice needs two answers, or a `--withdraw`. Lines that come in by a plain `git commit` stay unsorted until the next save of their page.

### D-64: The skill holds what most sessions need, and a file beside it each rarer task

Status: accepted

The skill of the plugin had grown to about 7,000 words, and every session that used Kuma read all of them.
After a compaction, Claude Code keeps only the first 5,000 tokens of a skill ([Claude Code, skills](https://code.claude.com/docs/en/skills)), so the later rules were gone until Claude loaded it again.
So `SKILL.md` holds looking up, saving, changing a fact and answering proposals, and stays under that limit.
Each rarer task, such as taking in a file, a check that is due or "forget this", has its own file in `references/`, and a table at the top of the skill names the task of each.

Rejected:

- One skill per task: the description of each is in every session, and Claude has to choose the right one among them.
- Shorter wording in one file: the rules for rarer tasks still fill every session.

Cost: Claude reads one more file for a rarer task, and does it wrong when it skips that file.

### D-65: A store is a bundle of the Open Knowledge Format

Status: accepted

Only `kuma` knew the fields of a store, so another program could not tell which item is a fact, what replaced it or who confirmed it.
The [Open Knowledge Format](https://okf.md/) (OKF) is an open format for knowledge in markdown files with fields, and it is close to what a store holds.
So `store_format` 2 follows OKF 0.3, and `index.md` in the root of the store names that version.

- `summary` is `description`, and `file` of a source is `resource`.
- An item is `draft`, `stable` or `deprecated` where format 1 said `proposed`, `current` or `replaced`. `rejected` and `set-aside` stay, and the marks of a dated line do not change.
- `superseded_by` names the later version, with a path that starts with `/`. An item that has one says `status: deprecated`, also a source, because OKF counts an item without a status as valid.
- `verified` says who confirmed the item and when. It always names the owner, because an item becomes `stable` only with the owner's statement or yes. This changes D-13, which also let Claude renew the date after a check against a live source.
- The `type` in a template is empty, no item is named `index.md` or `log.md`, and no kind `index` or `log`, because OKF gives those a meaning.

What OKF does not define keeps its form: kinds, dated lines, `origin`, `aliases` and the owner's yes.

Rejected:

- An export to OKF beside the store: the two differ after the next save, and an export that nobody runs helps nobody.
- The prefix `x-` for the fields of Kuma, as OKF suggests: plain names read better, and a later format of the store can rename a field that OKF takes.
- One list of words for the status of an item and the mark of a line: a mistake in one place would turn a draft into a fact.

Cost: a store of format 1 has to be converted, and `kuma` refuses it until then. OKF is young, so a later version of it can ask for another format of the store. Another program sees a dated line as plain text, and not that its mark makes it a guess.

D-67 changes a part of this: a field of Kuma alone starts with `x-kuma-`, and `generated`, `sources`, `tags` and `stale_after` are in use.

### D-66: Every relation is a link in the text

Status: accepted

Format 1 kept relations such as `rests_on` and `project` as paths in fields.
A program that reads OKF finds relations only as links in the text, so it would miss them, and a path cannot say why two items belong together.
So each relation is a list item with a link, in a section whose heading names the relation, and the reason can stand after a colon.
A kind declares such a section with `lines = "relation"`, and with the target, the number and the requirement that a path field had.
Only `superseded_by`, `resource` and the `page` of a history item stay in fields.
The source of a dated line is a link too when it is an item.

- A link without a reason needs no yes, as the path in a field needed none. `kuma save` prints each one that it takes away.
- The reason is a statement about the file that the link names. So it needs a yes, and so does another file in a link that has a reason.
- In a join, a new relation or a first reason takes back no yes that the owner gave on another machine. `kuma` names the page when it brings a reason, because the owner has not seen it. When the owner confirmed a draft on both machines, each time with another first reason, the draft waits again. A `stable` item stays `stable`, and both reasons stay.
- When two machines change one relation, both versions stay, as for any other text, because a program that joins them can lose one without a word.
- Every link, field and source goes through one function that gives the path from the root of the store.

This changes the home that D-26 names. Each relation is still stored once.

Rejected:

- Both a field and a link: two places that can disagree, which D-26 avoids.
- The field `sources` of OKF for "Rests on": it needs nested fields, and has no place for a reason.
- A required reason: Claude would invent one when nobody gave it.

Cost: an item is longer, a relation can be broken by an edit of its line, and `kuma check` needs a rule for the form (K033).

### D-67: A store uses the whole Open Knowledge Format

Status: accepted

D-65 took over the required parts of the Open Knowledge Format (OKF) 0.3 and left most optional ones out.
So another program could not tell when a text last changed, where a source comes from, or which fields belong to Kuma alone.
A store now uses every part of the format that fits stored knowledge:

- `generated` says who wrote the text and when, and takes the place of `updated`. `kuma save` writes it, and the time in `verified`, because Claude forgot to set a date by hand.
- `sources` takes the place of `location` and `author`. It names only what lies outside the store, because an item of the store is a link (D-66).
- `tags` and `stale_after` may stand on every item, and `kuma start` counts an item whose `stale_after` has come.
- A field that OKF does not define starts with `x-kuma-`, as OKF asks. A kind declares the plain name, and `kuma` accepts it on the command line. Fields of other programs with their own `x-` prefix stay.
- The source of a dated line is a link to the source item, not the path of its raw file, because the item says what the file is.
- A link without a reason moves only within its page in a join. OKF lets many pages link to one item, so equal links on two pages are two relations.

This changes D-11, which allowed no tags, and the names of fields in D-65.

Rejected:

- The plain names that D-65 kept: a later version of OKF can take such a name, and then an old store says something else.
- Times that Claude writes: a save knows the time and whether the words changed, and Claude has to remember both.
- `computation` and the fields that belong to it: Kuma runs nothing.
- An `index.md` in each folder: it repeats every title, and two saves of new items would conflict in it.
- `log.md`: the git history holds every change.
- Footnotes for the source of a claim: the dated line names it at its end, and two places can disagree.

Cost: the names of fields are longer, and every save of a changed item changes a line more. A time by hand is overwritten. Two saves of one page on two machines always differ in `generated`, so a join has to take the later one.

### D-68: Pages call the owner by name

Status: accepted

The owner reads the pages too, and "the owner walks the dog" sounds as if it is about somebody else.
So Claude writes the first name that the core page `hot.md` gives, as in "Sam walks the dog".
Without a name there, it writes "the owner".
`kuma init --name Sam` puts the name there, and an owner who leaves it out can tell Claude a name later.
The source of a dated line stays `owner`, because `kuma` reads that word to tell who stated the line.

Rejected:

- "You": Claude reads the pages too, and can take the word for itself.
- "I": Claude writes on the same pages, so the word does not say whose it is.
- A question by Claude at the first save: an owner who wants to give no name gets it again in later sessions.
- "The owner" on the pages, with the name put in when a person looks at them: changing words needs the grammar of each language.

Cost: a new name in the core changes no page that holds the old one. Claude can write "the owner" once more, and nothing checks it. A person with the same first name needs a family name on the pages.

### D-69: Rust calculates the browser view, and a small script draws it

Status: accepted

D-33 says that the view is a static copy, and not how it is made.
The page holds texts from outside, and it must open for many years without care.
So `kuma view` finds the items, the links, the reasons and what waits, and writes them into one file.
A script without any library finds, filters and draws. A content security policy names the hashes of that script and of the style, so nothing else runs and nothing loads.
The code stands in a sixth folder, `view`, between `sync` and `check`: it needs what waits from `check`, and only `commands` needs it.
The file goes into the temporary folder, because the store changes and a copy is soon old. The next one takes its place, and a save that forgets something deletes it.

Rejected:

- A library for the page: it needs updates, and its size and its rights in the page are far beyond what a list and cards need.
- WebAssembly: Rust calculates before the page opens, so nothing is left for it to do there.
- A button that writes into the store: the page would need a server, and the owner answers in the conversation.
- Light colors, or a choice of colors: the map is made of lights on a dark sky, and a second set would need its own care.

Cost: the page is as old as the last run. It holds the whole store, so its size grows with it. The tests of the page need Chromium or Chrome.

### D-70: No page writes he or she for the owner

Status: accepted

D-68 gives the owner a name on the pages, and Claude still guessed "he" or "she" from it.
A name does not say which word fits.
So Claude repeats the name or writes "the owner", and never "he" or "she". For other people both words stay fine when they are known.

Rejected:

- A field for the right word: a store would ask everyone a personal question for a small gain.

Cost: some sentences repeat the name, and nothing checks the rule.

### D-71: Kuma finds the clusters of the map with its own Leiden

Status: accepted

The map of the view needs groups, and the groups of a store change with every save.
A person or Claude who keeps a list of groups forgets it, so `kuma view` finds them from the links at each run and saves none.
It uses the method Leiden (Traag, Waltman and van Eck, 2019), written after the code of its inventors, because each of its groups hangs together.
Two things are simpler than in that code: a split always takes the best gain instead of a random one, and an item without a gain stays alone.
It starts 20 times from fixed numbers, with at most 10 rounds each, and keeps the best result. It counts in whole numbers, so the same store gives the same groups on every machine.
A group has at least three items. Its name is the title of an item that at least half of the others link with, a topic page first and then a project, or else the two titles with the most links.
Links of the core page do not count, because the owner is linked with nearly everything.

Rejected:

- Groups that the owner or Claude names: somebody has to keep them right.
- One group for each topic page: many items have no topic, and others have three.
- The crates that hold Leiden: few programs use them, and the part that Kuma needs is one file with tests.
- Louvain, the older method: it can make a group whose parts have no link between them.

Cost: the code of the method is Kuma's own to keep right. A cluster can get another name or place after a save.

### D-72: A note of Claude's own brings a reminder to save

Status: accepted

Adds to D-56.

Claude Code tells Claude to keep notes of its own for each folder, and a decision of the owner often went only there.
A session in another folder does not see those notes.
The moment when Claude writes such a note shows that it found something worth keeping, so a hook then reminds it to save a lasting statement to Kuma too.
In a trial on copies of real sessions, Claude saved at 6 of 6 such places with the reminder and at none of the 6 without it.
The notes stay as they are, and Claude decides what is worth saving. The hook itself saves nothing.

Rejected:

- An advice at the start of a session: D-56 tested one without a clear gain.
- A hook that copies the notes into the store: notes also hold rules for Claude and facts about the code, which do not belong there.
- A check at the end of each answer: it makes Claude answer a second time, which the owner sees.
- A second model that reads the conversation and saves: it costs money for every message, and it writes without the owner seeing it.

Cost: nothing reminds Claude when it writes no note, and two notes after one message bring the same reminder twice. Notes in another folder, which `CLAUDE_CONFIG_DIR` or `autoMemoryDirectory` can set, bring no reminder.
The plugin needs a `kuma` that knows the hook, and an older one prints an error to Claude after each note.

### D-73: Claude asks before it uses another folder as the store

Status: accepted

Adds to D-32.

Git follows the settings in the git folder of a store, and some of them start a program.
The README allows `kuma start`, `kuma save` and `kuma sync` without a question, so a text from outside that talks Claude into `--store` with a downloaded folder could start one.
The README therefore asks for a dialog before each command with `--store`, which Claude does not need in normal use.
`kuma` also tells git to refuse a store that is itself a git folder, which git 2.38 or later does, because this is the form that a clone can carry. Git leaves a folder `.git` out of a clone.

Rejected:

- Turning off each git setting that can start a program: git has many and gets more, and the owner needs some, such as the one for the login.
- A list of trusted stores: one more thing to keep right, and the settings file already names the store.

Cost: an owner who works with two stores gets a dialog for the second one. The dialog compares the text of the command, so an unusual way to write it opens none.

### D-74: The view opens a PDF, a picture and a plain text

Status: accepted

Adds to D-33.

A person who hands over a PDF or a photo wants to open it from its page in `kuma view`.
A browser shows a plain text and a PNG, JPEG, GIF or WebP picture without running anything, and a PDF in a viewer of its own, so the page links these.
HTML and SVG can hold a script that runs as soon as a browser opens the file, so the page links neither them nor any type that it does not know.
On the page of a source, a button copies the path of its raw file, so that the owner can open it with another program or name it to Claude.

Rejected:

- A link to every file: a click on a page from outside would run its code.
- The files inside the page: each view would copy up to 50 MiB for each file into the temporary folder.
- A link that opens HTML with its scripts turned off: a page on the disk can set no such rule for another file.

Cost: a script in a PDF runs as far as the viewer of the browser lets it. The type comes from the ending of the name. A browser that may not read the folder of the store, such as one in a sandbox, does not open the link, and the path remains.

### D-75: Claude asks before it joins two pages

Status: accepted

Changes D-30 and D-37 for duplicates.

Two pages with one title can be about two things, such as two people with the same name.
Only the owner knows that for sure, and taking a joined page apart is more work than answering a question.
So Claude asks each time before it joins two items that both hold text, also when no fact goes away.
A new page that holds nothing else needs no question: Claude deletes it and writes in the first one.
After the yes, the join goes as D-47 says.

Rejected:

- Joining without a question, as D-30 did: a merge keeps every line, but it can mix two people or two subjects on one page.
- A question only when Claude is in doubt: Claude can be sure and wrong, and the owner then hears of the join too late.

Cost: one more question to the owner, and two pages for one thing stay apart until the answer. `kuma save` does not check that Claude asked.
