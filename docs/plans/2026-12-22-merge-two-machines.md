# Settling the changes of several machines

This plan holds how the saves of machines are joined when git reports a conflict, which the code does not do.
[Joining two machines](../architecture.md#joining-two-machines) describes the merge, its checks, the push and the move that the code has.
**This side**, **the other side** and **the ancestor** mean the same as there.
Each machine joins its saves with the remote and never with another machine, so the number of machines has no limit.

The store is used on one machine until a conflict can be settled without git.

## What a trial showed

A throwaway program joined pages line by line, and each dated line had an ID in the file.
The joining held up in two reviews. The IDs did not replace the comparison of words that protects a fact, so today's program stays, and only the joining moves over.
Three rules follow from what broke:

- A page that only one side changed keeps its bytes.
- The check for unsaved edits covers every file that the join changes, before the push.
- When both sides changed one thing, `kuma` asks. It never takes one side without a word.

## 1. Join line by line

When git reports a conflict in an item, `kuma` joins the page itself, with the ancestor as the reference:

- The parts are each field, the text of each section, and each dated line.
- A part that one side changed takes that change. A line that one side added stays, and a line that one side took away goes.
- `updated` takes the later date. The lines stand in the order that the kind declares.
- A part that both sides changed differently is a question.
- The lines of `erased.md` of both sides stay.

First a test decides how a changed line is known: by its whole text in the ancestor, or by an ID in the file.
The text is the first choice, because it leaves the files as they are.
A line whose text one side changed is then gone on that side, and new words stand there, so both changes to one line show as one question.

All checks of a merge run on the result as they do today.
`kuma` names each page that it joined in this way, so that Claude reads it and asks the owner when two new lines contradict each other.

## 2. Settle a question

`kuma sync` pulls, joins and pushes. For each question it prints a key, the file and both versions, and it changes nothing.
Claude answers with `kuma sync --this <key>` or `--other <key>`, once per question.

- An answer only chooses between two saved versions, so a settlement can neither invent nor lose a third one. A correction is an ordinary save afterward.
- The key changes with the two versions, so an answer never takes a text that Claude has not seen.
- A version that holds a secret is named and not printed.
- Claude asks the owner when two facts exclude each other, and when one machine holds the yes and the other the no to one proposal.
- A page that one side deleted and the other changed is a question too. After a "forget this", the page stays gone, and `kuma` says that the other side had changed it.
- Two different items with one name need a way to keep both. The trial gave the unpushed one the next free name; its raw file and every link to it must follow.

## Tests

- The cases of the trial, with two and three clones of one bare repository, also with two pushes at the same moment.
- For each question, a run in which nothing is asked, because only one side changed.
- In live sessions, outside CI, Claude settles one made-up conflict of each kind. No run loses a line, brings back a forgotten one, or skips a question to the owner.

## What changes with the code

This plan moves into `docs/architecture.md` and `docs/security.md` with a decision that changes D-36, which names the command `kuma resolve` and leaves out the joining of lines, and the file is deleted.
The README, the skill, the allowed commands and the message in `src/main.rs` that this version cannot settle a conflict change with it.
