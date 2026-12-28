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

The rules, the answers and the join open no file and start no program. The two outside checkers run beside them:

1. `check` and `answers` return their findings.
2. `rumdl` gets a folder with the pages, and `betterleaks` gets the texts and the findings.
3. A finding that repeats a secret is hidden before anything is printed.

A save builds its `Files` from the exact tree that it commits, never from the folder, so that an unsaved edit of another session stays out (D-57).
It refuses an error in a file that it changes, and an error elsewhere that it caused. An error that was there before stops nothing.

## The join

Built. [Joining saves](../sync.md#joining-saves) states the rules, and D-62 the reasons and the cost.

## The rules about pages

A rule stays when it protects a fact, keeps the store readable, or guards against outside text.

| Rule | What happens |
|---|---|
| The order of dated lines (K022) | `kuma save` puts them in order instead of refusing |
| A path or a link that leads nowhere (K006, K025, K027, K032) | One function for the links of a page and of notes (K032, K027). A field (K006) and the source of a line (K025) are read differently and keep their own. The codes stay |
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
3. **The join and the publishing are replaced.**
4. **The check and the answers work on `Files`.** The rules above go or change.
5. **Claude's instructions become shorter.**

Steps 1 to 4 are built.

The paths per function are measured again after steps 3 and 4. A function with more than 20 paths needs a reason.

## What it costs

- The move takes five pull requests before the viewer and the release.
