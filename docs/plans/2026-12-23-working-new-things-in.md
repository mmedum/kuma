# Working new things in

Started 2026-12-23. The first four pull requests of [the order](#order) are built; the fifth is not.
[Architecture](../architecture.md) describes what the code does.

## Goal

Everything that enters the store changes what the store already says, so that a later answer builds on all of it.
That holds for a remark, a decision, a person, a file and an article alike.
Three activities do this: adding, asking and the health check.
They follow the [LLM Wiki of Andrej Karpathy](https://gist.github.com/karpathy/442a6bf555914893e9891c11519de94f).

The owner only talks. Claude reads, writes, links and corrects, and says in the reply what it changed.

## Who said it

| Who | In the store | Becomes or stops being a fact |
|---|---|---|
| The owner | A dated line with the source `owner`, or an item with `origin: owner` | It is a fact. Other words need `--yes`. |
| A source | A line with the mark `claimed`, or linked text | Never by itself. Only a line can become a fact, with `--yes`. |
| Claude | A line or an item with the mark `proposed`, or linked text | The same |

### The mark `claimed`

```text
- 2026-12-23 | The supplier raises its prices in March | sources/2026-12-23-newsletter.md | claimed
```

- `claimed` means "this source says so". Its source is a file in `sources/`, an address or a topic page. A commitment cannot carry it.
- It needs no answer and does not wait in the queue. Claude can reword or delete the line freely.
- A line that loses the mark needs `--yes`, and so does the same text elsewhere without the mark.
- It keeps its mark in a history item and in a merge.
- A new line without a mark needs `--yes` unless its source is `owner`. Otherwise a claim could become a fact by way of another page, in other words.

### The words of a fact

These changes need `--yes`:

- other words in a dated line without a mark, whoever its source is, a mark added to it, or its removal;
- other words in the title, the summary or the body of a `current` decision or fact, or its deletion;
- another status of a `current` decision or fact, unless the item that replaces it is `current` in the same save;
- new or other words in the plain sections of a page, such as "Purpose" of a project, and another `state`. Linked text on a topic page gets its own rule with the third pull request;
- a change to the bytes of a raw file, or to the body of a source item without a `file`.

These need none:

- a new date, a new state of a commitment, and a move with the same words;
- a link under "Topics" or "People";
- what a "forget this" takes away. Words that the same save adds or changes still need it.

A correction that the owner gives in the conversation is the yes.
Claude joins two lines or items of the owner without asking only when their words are the same.

## The page of a topic

A topic is an item of the kind `concept`, as D-11 says. An idea and a saved answer use the same kind.
Revision 2 of the kind has these sections:

| Section | Holds | Form |
|---|---|---|
| What it is | The topic in a few lines | Linked text |
| What is known | The explanation, by theme and not by date | Linked text |
| What follows from it | What the owner said, thinks or does about it, and the conclusions of Claude | Dated lines |
| Open questions | Contradictions and gaps | Linked text |
| Related | Other topics, each with the reason | Links |

"Sources" and "Entries" go away, and so does the field `rests_on`: the text links each source where it uses it, and the running record holds the edits.

**Linked text** is a new form of section. Every paragraph and list item in it links to another item of the store, or starts with `No source:`.

- It is never a fact. It says what the linked items say, and `No source:` marks general knowledge of Claude or a plain gap.
- A statement about the owner goes into a dated line. A longer idea in the owner's own words becomes a source with `origin: owner`, and the text links to it.
- The check refuses a paragraph without either, and one that links only to its own page or to `proposed` items.
- The check covers these links in the whole store, so that a "forget this" shows every paragraph that used the forgotten source. Claude rereads each of them, and the pages that link to those pages, because the content can stand there in other words.
- A comparison that Claude draws itself says so in its words, such as "Together, these suggest".
- A page that reaches its size limit is condensed or split into two topics, because only dated lines can move to a history item.

A topic page has `origin: claude` and can be `current` without an answer.
`current` then means that the page is in use, and not that the owner confirmed it.
This is an exception to D-37 for kinds with linked text only.
The title and the summary name the subject and make no claim, because every session reads them.

## The page of a person or a project

These pages keep their dated lines, because each line carries its own trust.
What changes is that the top holds only what is true:

- The sections on top, such as "Current state", "Role" and "Context", hold one line per subject.
- A line that stops being true moves word for word to a new section "Earlier", in the save that adds the line which takes its place.
- Moving a line to "Earlier" without a new fact in the section that it leaves needs `--yes`, because it says that something is over.
- Claude corrects the summary in the same save, from the lines without a mark only.
- `kuma save` prints the other lines of the section beside each new one, so that Claude sees which of them it replaces.

"Entries" keeps events, such as a meeting. "Earlier" moves to a history item when the page is full.

## Adding

These steps hold for everything that Claude saves:

1. Claude saves the thing itself in its place: a line on a page, a decision, a fact, a person or a source.
2. Claude searches the store for the pages that it matters for, also by other words, and reads them. `kuma links` shows what points to a page that changes.
3. Claude works it into each of them:
   - on a topic page, Claude changes the sentences that it touches;
   - on a page of a person or a project, Claude adds a line, with `claimed` or `proposed` when the owner did not say it;
   - on a decision or a fact, Claude adds only a link, and asks when the new thing contradicts it.
4. Claude names a contradiction to the owner and writes it down with both sides linked, so that it is not lost when no answer comes. It goes under "Open questions" of the topic, or into the notes of the source when there is no topic. When the owner says that something changed, the new line replaces the old one. When two statements of the owner disagree and neither is a change, the later one is a proposed line or item.
5. Claude makes a topic page when two things belong together, or when the owner asks for one.
6. Claude tells the owner in a few lines what it saved, which pages changed, and what contradicts.

Claude does not ask first, and there is no number of pages to reach.
A thing that touches nothing else is saved and stands alone. A small remark, such as a shoe size, usually ends after step 2.
What the owner stated stays when something else contradicts it, until the owner answers.
`kuma save` prints each link to a source that left a topic page, because a rewrite can drop a point without a trace.

### What a source adds

- A pasted text becomes a raw file, and no longer the body of the item. So the body is free for notes of Claude: what the source is about, what it claims, passages worth quoting, and how much of it Claude read.
- Notes are a form of their own: free text about this source, which needs no link and is never a fact. `kuma save` compares them with the `file` of the item.
- `kuma new` marks such an item with the field `body: notes`, also when it has no `file`, such as an address alone or a large video. Without the field, the body stays raw text, as in older items.
- `kuma check` finds broken links, level-1 headings and hidden characters in notes, and `kuma links` reads their links.
- A photo or a transcript is a source like any other. Claude notes what it sees or reads in it.
- Revision 3 of the kind `source` adds the fields `body` and `replaced_by`, the second for a newer version.

### Web pages

Claude downloads a page with `curl` into a temporary file, because the web tool of Claude Code returns a retelling of most pages.
`kuma new source --web-page <path>` keeps the visible text of that file as the raw file, with the address in `location`.
`--file` keeps every file byte for byte, an HTML file too.
The code of a downloaded page is not kept: in a test with 18 pages, two held a public key that the check for secrets refuses.
When the text of the article is not in the download, Claude asks for a PDF or the pasted text.

`kuma` fetches nothing itself, because the owner allows its common commands without a question, and an address can carry content of the store out.
`curl` can do that too, so the README says to leave it out of the allowed commands. Claude Code can then ask once for each article.

### Quotes and numbers

`kuma save` compares each changed paragraph and line, the notes too, with the raw files of the sources that it links to, and prints what it does not find.

- A quote counts from four words on.
- A number is compared with its unit, such as a currency, `%` or `km`, because a long article holds nearly every small number somewhere.
- Both sides are compared as visible text, without differences in quote marks and number separators. The date of a dated line and the addresses of links are left out.
- The text of a PDF is read with `pdftotext` when that command is installed. A source that `kuma` cannot read is named as not compared. So is a source with notes and no `file`. An older source with its text in the body is compared with that text.

It refuses nothing at first, because a translated quote or the owner's own words are rightly absent from the source.
The check finds a wrong word or number. It does not find a wrong meaning.

## Asking

Claude answers from the pages first and from the sources when the pages are not enough, and names what it used.
It saves the answer when it brings together two or more items, says something that no page says, and could be asked for again.

When a topic page covers the subject, the answer goes into that page. Otherwise it becomes a topic page of its own.
Claude says in one line that it saved it.

## The health check

`kuma health` prints what a program can find, and changes nothing:

- a topic page that links to a source with `replaced_by`, or to a decision or fact that is `replaced`;
- a proposal that has waited for a month;
- two pages of one kind that share a title or an alias;
- a quote or a number that is not in its source, in the whole store.

It takes each age from git, and only counts the sources that no page uses.
Claude then reads the pages that changed since the last check and the pages that link to them or that they link to, and looks for contradictions, old claims, missing topics and missing links.

- Claude corrects links and linked text by itself.
- It asks about every fact. The check and the wrap-up share one limit of seven questions.
- It writes no report into the store, because reports pile up unread.
- `kuma save --checked` records the finished check as an event in the running record, also when nothing changed.
- `kuma start` says that a check is due after ten new items, or after 30 days in which the store changed, and at most once a week. Claude offers it at a pause. These numbers are guesses, and daily use corrects them.

The health check takes the place of the weekly review (D-34).

## What the store already holds

The first health check covers the whole store, in batches of about ten items.
Claude reads every item, moves lines that are no longer true to "Earlier", adds the missing links and makes the topics that two or more items share.
It shows the owner what it linked, and asks about what it only guesses.

A kind changes only with the owner's yes, as today. Claude then updates the kind and its items in one save.
An older `kuma` cannot read the new forms, so every machine updates the program first.
`kinds/old/` keeps the earlier definitions and templates, so that an unedited kind does not count as edited.

## Order

Each pull request also changes the lines of the skill and of [security](../security.md) that it makes wrong.

| Pull request | Content | Done when |
|---|---|---|
| 1 | Notes in a source item, `--web-page`, `replaced_by`, the comparison of quotes and numbers | A changed number and a changed quote are printed, right ones are not, and the false alarms on ten real articles are counted |
| 2 | The mark `claimed` and the protection of the words of a fact | No claim or guess becomes a fact, and no fact changes its words, without a yes |
| 3 | Topic pages, and the pages of people and projects | A paragraph without a link is refused, and a line that is no longer true moves down without a lost word |
| 4 | The rules for adding and asking in the skill | On a made-up store, a remark, a decision and an article each change the right pages, an answer becomes a page, and small talk saves nothing, each in three sessions out of three |
| 5 | `kuma health`, and the first check of the whole store | A planted contradiction is found in three sessions out of three, a clean store gives an empty list, and no line of the owner's store is lost |

Until two machines can settle a conflict without git, the store is used on one machine, as the owner decided. More pages in each save make conflicts more likely, so that step comes before a second machine.

Before pull request 3, a set of real questions with written answers runs on a frozen copy of the store, and again after pull request 5.

## Not in this step

- The list at the start of a session shows no summaries from about 40 pages on. The step on better pages decides what it shows first.
- A check at a later date, such as "look at this price again in March", belongs to the same step.

## Rejected

- **Dated lines only on a topic page.** The page becomes a log, and a reader has to put the topic together again at every visit.
- **Flowing text on the page of a person or a project.** A summary of dated lines is a second copy, and it stays old when a line changes.
- **Free text without links.** Nobody can tell where a claim comes from, or check a number.
- **A page for each source, person and term that a source names.** One user of such a wiki reports 623 pages from 144 sources, many of them about the same thing.
- **A kind of its own for articles, ideas or answers.** Kinds that overlap are chosen inconsistently.
- **A yes for each claim from an article.** The questions pile up.
- **A question before each addition.** The owner wants Claude to save without being asked.
- **A health check in the background.** Kuma runs nothing in the background (D-15).

## Not known

- Whether topic pages give better answers than the sources alone. The tests that others published disagree.
- Whether Claude picks the right pages to change.
- How much longer a save takes when Claude looks for other pages each time.
- How often the comparison of quotes and numbers gives a false alarm.
- How far a text from outside can influence Claude while it reads. The rule that it is data lowers the risk and does not remove it.
- Claude can still write `owner` as the source of something that the owner did not say. The program cannot see that.
