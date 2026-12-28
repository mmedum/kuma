# A simple model for the program

Status: accepted (D-60).

## The problem

Kuma does what it should, but its code is hard to follow and to change.

- Before step 1, 17 of the 30 parts depended on each other, directly or through another part. A save needs the pull, the pull needs the save, and the page rules need both.
- 90 of 650 functions have more than 10 paths through them, and 17 have more than 20. The highest are in the save, the pull and the join.
- A dated line is taken apart separately in the page rules, in the check of the owner's answers and in the join.
- The join reads the commit history to learn who said yes, no or "forget this", and it guesses which new line replaces which old one.
- The tests of the answers and of the join need a store with git, although both are questions about text.

## The goals

1. A reader can say in a sentence or two what each part does.
2. Each part depends on others in one direction only.
3. Every rule about text is a function from text to a result, with a small test.
4. Nothing is lost, and nothing that the owner stated changes without a yes, as today.

The number of lines is no goal, and this work brings no new feature.

## The model

| Folder | What it holds when the steps are done |
|---|---|
| `commands` | One file per command, such as `save`, `sync`, `new`, `list`, `health` and `start`, and the hook of the store. Each reads, decides and writes, in that order, and only these files print. |
| `sync` | How saves reach the remote and come from there: fetch, join and push. The join makes one text from two versions and touches no git. |
| `check` | Is this store valid, which changes need the owner's yes, and what is worth a look? |
| `store` | Finds the store, runs git, locks, commits, and moves the folder, with the undo of a stopped move. |
| `page` | A file as its fields, sections, paragraphs and dated lines, and what a page of a kind holds. |

A folder uses only the ones below it in this table. The reviewer of a change checks that.
`src/main.rs` only starts the command that the command line names, and `src/cli.rs` holds the commands, their options and their help.
Kuma stays one package, because no other program uses its code.

- **`Files`** holds an entry per path: the text of a page, the size and SHA-256 of a raw file with its text if it has one, or "no regular file". It never holds the bytes of a large file. Git, the disk and a test can each make one.
- **`Page`** is a file that was read once. A dated line in it is a value with its date, state, text, source and mark.

After step 4, the check, the answers and the join open no file and start no program. The two outside checkers run beside them:

1. `check` and `answers` return their findings.
2. `rumdl` gets a folder with the pages, and `betterleaks` gets the texts and the findings.
3. A finding that repeats a secret is hidden before anything is printed.

A save builds its `Files` from the exact tree that it commits, never from the folder, so that an unsaved edit of another session stays out (D-57).
It refuses an error in a file that it changes, and an error elsewhere that it caused. An error that was there before stops nothing.

## The join

Two copies of a store are joined when both have saves that the other lacks. The join gets three `Files`: the last shared version and both new ones. It reads no history.

1. **What one side added stays, and what one side took away goes.**
2. **A line that a side moved, dated anew or answered is still the same line.** The change of one side counts when the other left the line alone.
3. **When both sides changed or replaced the same thing, both results stay**, and Kuma says so.
4. **What one side forgot stays gone**, also when the other side moved it or gave it a new date. Kuma names each page that both sides changed and where something was forgotten.
5. **A yes counts only for what the owner saw.** When the other side said no, or changed the words, the proposal waits again. This holds for a line and for a whole item, whose status belongs to its text.
6. **When each side took another fact out of one section, or another copy of one fact, both stay**, because otherwise nothing would be left. Kuma says so.

Three definitions go with them:

- A line is "the same" only when a side took it away in one place and wrote its text in another place or with another date. Equal words on two pages are otherwise two lines.
- "Forgot" means that a side took it away and that its `erased.md` names a new topic.
- Fields follow the same rules. When both sides changed one, a date takes the later value. Any other takes the value of the side that forgot something on the page, or else the value on the remote.

**Where Kuma says so:** in its output, and as a line in `unsettled.md` of the store. The line names the page, the reason, and a field value that lost. It never repeats a value from a page where something was forgotten.
`kuma start` says how many lines wait. Claude reads the page, settles it with the owner, and deletes the line.

**Other files:**

- Two new pages under one name become one page with both texts. The page waits when one of them did.
- Two new sources under one name both stay, and the one that is not on the remote gets the next free name.
- When both sides changed a kind, the version on the remote stays, and the other is in the history. `.kuma.toml` follows rule 1 for each allowed hash and keeps the stricter level.
- A secret or hidden characters in the joined files stop the join, as today.
- Any other broken rule is printed and corrected by a later save. It stops neither the push nor another save.

### What this replaces

The questions with keys, `--this`, `--other` and `--correct`, the stored answers, the reading of trailers, most renaming, and the state in which joined files are not pushed.

### The choice for the owner

Today nothing is pushed while a question waits (D-36), which the owner chose as the stricter way.
This design pushes at once, with both versions on the page.

| | Push at once (recommended) | Hold the push until it is settled |
|---|---|---|
| While it waits | Every copy has both versions and the note | Only one copy knows, and its later saves stay there |
| What it needs | A line in `unsettled.md` | Keys, stored answers and a held state, as today |
| The risk | A session can read two lines that disagree before they are settled | A copy that is lost takes its unpushed saves with it |

### What was tried

A prototype of the rules ran on 35 made-up cases, each in both directions, and on random joins that repeat words on several pages.
It checked that nothing new is lost, that nothing forgotten comes back, that no refused guess becomes a fact, that every clash is named, and that both directions give the same lines.

| Case | Result |
|---|---|
| Both add a line | Both stay, in the order of their dates |
| Yes against no, for a line or an item | It waits again |
| Yes against other words for the same item | It waits again, with both texts |
| Yes with other words against no, for a line | The new words stay, and Kuma says so |
| Both replace the same role | Both new lines stay, and Kuma says so |
| One settles for the first role, the other for the second | Both stay, and Kuma says so |
| One side forgets a line, the other moves it or dates it anew | It stays gone, and Kuma says so |
| One side forgets a line on one page, the other writes the same words on another | The forgotten one is gone, and the new one stays |
| One side forgets something, the other writes more about it | The new line stays, and Kuma names the page |
| Both rewrite one paragraph | Both paragraphs stay, and Kuma says so |

The prototype reads simple pages only. It has no nested lists, code blocks, kinds or raw files.

## The rules about pages

A rule stays when it protects a fact, keeps the store readable, or guards against outside text.

| Rule | What happens |
|---|---|
| The order of dated lines (K022) | `kuma save` puts them in order instead of refusing |
| A path or a link that leads nowhere (K006, K025, K027, K032) | One function; the codes stay |
| More than three related links (K008), `rests_on` without a link (K023), the same proposal twice (K024), `updated` before `created` (K031) | Go, because nothing is lost without them. A kind file may still hold their keys |
| A title as heading (K002) | Goes. Such a heading in a dated section counts as text that does not belong there (K021) |
| All others | Stay |

## How it is tested

- **Pages, checks and answers:** a table of small texts per rule, each with its expected result. No git, no folder.
- **Join:** the cases above, and random joins with a fixed seed.
- **Git and the other programs:** one test per call that Kuma depends on, against the real program.
- **Commands:** a few whole stories with git: save, proposal, yes, no, forget, move, a join, and a save that is killed.

A test that goes through git stays until a small one checks the same behavior. Each is named in its pull request.

## The steps

Each step is one pull request, and Kuma works after each. Claude's instructions and the docs change together with the behavior.

1. **Git, the disk and the shared helpers get their own parts, and the program gets its folders.** Nothing changes for a user. No part depends on itself through another part after it.
2. **One reader for a page and its dated lines**, used by the check and the answers. The kind of a file is found in one place, a dated line is taken apart in one place, and the part of `check/words.rs` that reads markdown moves to `page`.
3. **The join and the publishing are replaced.** Two reviewers look at this step.
4. **The check and the answers work on `Files`.** The rules above go or change.
5. **Claude's instructions become shorter.**

The paths per function are measured again after steps 3 and 4. A function with more than 20 paths needs a reason.

## What it costs

- The join does not say which side said yes and which no. The proposal waits, and Claude asks.
- Two versions can stand on one page until somebody settles them.
- When both sides write the same thing in other words, it stands twice, and Kuma does not notice.
- What one side takes away in the same save period as a "forget this" counts as forgotten. The page is named.
- `unsettled.md` is a new file in the store, so each machine needs the `kuma` of step 3 before the first join.
- The move takes five pull requests before the viewer and the release.
