# Joining the changes of two machines

This plan holds how `kuma` joins the saves of two machines (D-36), which the code does not do.
It replaces the rebase of the pull.
[What changes with the code](#what-changes-with-the-code) lists the text that moves or changes in the change that builds it.

## Words

| Word | Meaning |
|---|---|
| This side | The last commit of this machine |
| The other side | The last commit of the remote, after a fetch |
| The ancestor | The last commit that both sides share |
| The merged files | The whole store as the merge in memory makes it |
| The move | The step that brings the store folder and its branch to the new commit |

## The ordinary pull and push

Every command that pulls takes the save lock and follows all of these steps, so `kuma edit` also pushes the saves that wait.

1. Undo a move that stopped halfway; see [A crash](#a-crash).
2. Fetch.
3. Stop when the other side changed a file that holds an unsaved edit, and name the file to save first.
4. When only this side has new commits, push them. When neither side has, stop.
5. When only the other side has new commits, [check](#the-checks-of-a-merge) its files, then move to its commit.
6. When both sides have new commits, merge them in memory. A conflict stops here; see [A conflict](#a-conflict).
7. Check exactly the merged files. A finding that blocks stops here, in the same way as a conflict.
8. Make the merge commit with `git commit-tree`. Its message is `Merge the saves of another machine`.
9. Push that commit to the branch of the remote, before this machine changes.
10. Move with `git merge --ff-only`.

When the push is rejected, `kuma` fetches again.
If the other side moved, it starts again at step 3, and it merges at most three times in one command.
If the other side did not move, a new merge cannot help, so it stops at once.
In both cases the commits stay on this machine, and the next pull tries again (D-15).
When a pull stops, `kuma edit` says why and opens the store as it is.

### The git settings that the steps fix

| Setting | Reason |
|---|---|
| `git merge-tree --write-tree` with both commits as full ids | It touches neither the store folder nor the index, and the conflict markers carry the ids. |
| `-Xno-renames` | With rename detection, an edit of a forgotten item lands in another item that looks like it. |
| `--attr-source` with the empty tree, and `merge.default=text` | An attribute or a setting such as `union` joins two answers without a conflict. |
| `merge.conflictStyle=merge` | The markers have one form on every machine. |
| `merge.autoStash=false` for the move | With `true`, git leaves conflict markers in a file that holds an unsaved edit. |

`git merge-tree` exits 0 for a clean merge and 1 for a conflict, but also 1 for a name that is no commit.
So `kuma` reads both ids before the merge, and treats an exit 1 without a tree id on the first line as an error.

## A conflict

A conflict changes nothing in the store folder, and `kuma` pushes nothing while it waits.
`kuma save` keeps its commit, names each conflicting file, points to `kuma resolve` and exits 3.
The start of a session prints the same, with the number of saves that wait and the date of the oldest.
It also says when one of them is a "forget this", because the other machine still holds that text.

`kuma` stores no note of a conflict: the two sides show it again on each run, so nothing goes stale.
Later saves commit as usual, also a save of a conflicting file.

### Settling it

1. Claude runs `kuma resolve`. It pulls, and pushes when nothing is in the way. Otherwise it makes a folder in the temporary folder of the machine, which only the owner's account can read, and prints its path and what to settle.
2. Claude edits the files under `merged/` in that folder. It asks the owner where the next section says so.
3. Claude runs `kuma resolve <folder> <path>…` and names every conflicting file.
4. `kuma` fetches and merges again, puts Claude's changes on the merged files, formats and checks the result, and goes on at step 8 of the ordinary pull.
5. After the push, `kuma` deletes the folder.

| In the folder | Content |
|---|---|
| `merged/` | All merged files. The state of this folder is the result: a deleted file is deleted, and a new file is added. |
| `ancestor/`, `this/` and `other/` | The three versions of each conflicting file, byte for byte. A version that does not exist is missing. |
| `commits` | The ids of both sides. |

`kuma resolve` accepts a change to any file, because a clean merge can fail a check.
A merged page can pass its size limit, and an item can point to one that the other side forgot.

The output names files and never quotes them, because a file can hold a secret.

### When `kuma resolve` refuses

It then changes nothing in the store, pushes nothing and keeps the folder:

- A conflicting file is not named. A deleted file against an edited one has no markers, so only the name shows that Claude settled it.
- The result still holds a marker line with the id of a side.
- One of the three versions of a file that conflicts or that Claude changed is not the one in the folder. Claude runs `kuma resolve` again for a new folder, and takes over what still fits.
- The result holds a file that a "forget this" of either side deleted since the ancestor.
- A check blocks, or an answer or `--confirm` is missing.
- A file that the move would change holds an unsaved edit.
- The fetch or the push fails.

It exits 0 when it pushed or when nothing waits, 1 when something is left to settle, 2 when it cannot run, and 3 when the fetch or the push failed.

### What Claude does with each kind of conflict

| Conflict | Claude |
|---|---|
| Both sides added lines, or changed `updated` | Keeps the lines of both in the declared order, and takes the later date. |
| Two facts that exclude each other, or two states of one commitment | Asks the owner. |
| A yes on one side and a no on the other | Asks the owner, and passes the final answer to `kuma resolve`. |
| An item that one side forgot and the other changed | Leaves it deleted, and tells the owner what the other side had added. |
| A line that a "forget this" removed and the other side changed | Leaves it out, and tells the owner. |
| An item that one side deleted without "forget this" and the other changed | Keeps the changed item, and tells the owner, who can delete it again. |
| Two different items with one name | Keeps the name of the other side, because it is pushed. The item of this side takes the next free name, and Claude repairs the paths to it. |
| `hot.md` | Keeps the changes of both when they agree. Asks the owner when they do not, or when the result is over its limit. |
| `erased.md` | Keeps every line of both sides. |
| A kind file | Shows the owner both versions and asks. The check covers every item of that kind. |
| `.kuma.toml` | Shows the owner both versions and asks. A looser result needs `--confirm`. |
| A raw file in `sources/` | Never edits or joins it. Two different files with one name are two sources: this side's file and its source item take the next free name. |

These rules go into the skill of [the Claude Code setup](2026-12-21-first-build.md#the-claude-code-setup).

## The checks of a merge

`kuma` runs both checks on a copy of the merged files, for each file that differs from either side.
A change to a kind or to the never rules widens the check, as in a save.
It then runs them on the other side, with the never rules of the merged files, and compares.

**A finding blocks unless the other side already has it.**
Two findings are the same when the rule, the file and the message agree. The line number does not count, and for a secret the hash in the message must agree.

- What the other side has is on the remote. Blocking cannot take it back, and one bad commit from there would stop every later push of this machine.
- A finding of this side alone does block, because the push of the merge would publish it.
- `kuma` prints every finding, also one that does not block.

### A secret

- A secret that only this side has blocks the merge. It can come from a plain commit with `--no-verify`. Taking it out of the file lets the push go ahead, but the older commit still carries it. So Claude tells the owner before it settles this, and the secret is changed at its source.
- A secret that the other side already pushed does not block. `kuma` reports it in the pull that brings it, under a heading of its own, with the file, the line and the hash, and never the text. This holds for step 5 too, where nothing can block.
- Claude tells the owner to change that secret at its source, and removes it with an ordinary save. Until then `kuma check` reports it, and a save of that file is refused.

When a check cannot run, such as without `betterleaks`, a merge stops and the commits stay on this machine.
Step 5 goes ahead and says that nothing was checked, because those commits are on the remote and reading must still work (D-31).

### Answers

A mark such as `proposed` is the owner's to remove, so `kuma` compares the result with both sides:

- A mark that one side still has and the result lacks needs an answer, unless the ancestor had the mark and the other side's saves removed it.
- When both sides removed the same mark, one with a yes and the other with a no, the result needs an answer too.

`kuma resolve` takes `--yes`, `--no` and `--withdraw`, and checks them as a save does, against the version that still has the mark.
It writes them as trailers of the merge commit, so the record shows both answers and then the final one.
One item takes one kind of answer in one command, as in a save.
When two lines of an item need different answers, Claude puts the mark back on one of them and answers it with the next save.

### The never rules

A clean merge of `.kuma.toml` needs no `--confirm`, because each side confirmed its own change.
When Claude changed that file in the folder, the result needs `kuma resolve --confirm` if it is looser than either side (D-32).
The owner adds `kuma resolve --confirm` to the ask list beside `kuma save --confirm`, and no other option of the command starts with `--confirm`.

## Unsaved edits and a second session

- The lock covers a whole pull, from the undo to the move. A second save or `kuma resolve` is refused and names the process that holds it, as in a save.
- An unsaved, staged or new file that the move does not change stays as it is, and nothing is stashed.
- An edit that appears after step 3 in a file that the move changes makes git refuse the whole move. The merge is on the remote by then, so nothing is lost: the next pull names the file to save first.
- A plain `git commit` between the merge and the move also makes git refuse the move. The next pull merges again.
- Each `kuma resolve` makes a folder of its own, so two sessions cannot edit one settlement. The first one that pushes wins, and the other finds nothing left to settle.

## A crash

| Crash after | State | The next command that pulls |
|---|---|---|
| The merge or the commit, before the push | An object that no branch names | Starts again. The folder of a settlement is still there. |
| The push, before the move | This machine is behind the remote | Fetches and moves (step 5). |
| Part of the move | Some files are changed, one can be empty, and git's `index.lock` is left | Undoes the move, then pulls. |

Before the move, `kuma` writes the target commit to `kuma-move` in the git folder. It deletes that file after the move, also when git refuses the move.
Step 3 has shown that no file of the move holds an unsaved edit, so the undo touches only those files:

1. When the branch is already at the target, delete `kuma-move` and stop.
2. Delete git's `index.lock`.
3. List the files that differ between the last commit of this machine and the target.
4. Copy each listed file that equals neither version to `kuma/aside/` in the git folder, under a name that is not taken, and print that path. It is a half-written file, or an edit made after step 3.
5. Only then put the listed files back to the last commit of this machine, in the index and in the folder, and delete the ones that it does not have.
6. Delete `kuma-move`.

The copy comes before the first change, so a crash inside the undo loses nothing, and the undo can run again.
Without `kuma-move` the undo does nothing.

A crash also leaves the save lock, as it does in a save. Its message says which file to delete, and Claude deletes it when that process is gone.

## The running record

- `kuma log` reads the trailers of merge commits: it drops `--no-merges` and sets `--diff-merges=off`, so that the owner's git settings cannot add a diff.
- The commits of both sides keep their author dates and trailers, because nothing rewrites them.
- A change that only a settlement makes, such as a new history item, gives no event.
- A forgotten path is hidden in every commit that does not descend from the commit of the "forget this" (`git rev-list --ancestry-path`). In the order of the dates, a `used` line that the other machine wrote without knowing of the "forget this" would show the path.

## Tests

Each row is a test in `tests/save.rs` with two clones of a local bare repository. Each is seen to fail once.

| Part | It acts | It does nothing |
|---|---|---|
| Merge and push | Two saves of different items are both on the remote, in one merge commit | A second save without a change makes no commit and no push |
| Rename detection | One side forgets an item and adds a similar one, the other edits the first: a conflict | |
| Fixed settings | `union` in the owner's settings and in `.gitattributes` still gives a conflict | |
| Rejected push | The remote moves once: the second merge is pushed. It moves each time: stop after three merges | A hook of the remote refuses: no second merge |
| Conflict | The folder, the index and the remote are unchanged, and the exit code is 3 | `kuma resolve` without a conflict makes no folder, twice in a row |
| Each refusal of `kuma resolve` | One test each, with the folder kept | The same settlement without the fault is pushed |
| Settlement of any file | A link to a forgotten item is removed in a file that did not conflict | A folder without a change gives the tree of the merge |
| Checks | A secret of this side blocks | A secret of the other side is printed and does not block, in steps 5 and 7 |
| Answers | An unanswered mark, and a yes against a no, are refused without an answer | A yes of one side alone needs no second answer |
| Never rules | A looser settlement needs `--confirm` | A clean merge of a confirmed change needs none |
| Unsaved edits | An edit in a changed file stops the pull and stays | Unsaved, staged and new files elsewhere stay the same |
| Undo | Half-written files, a missing file, a moved index and an edit after the crash | Without `kuma-move` nothing changes; a second run does nothing |
| `kuma log` | Shows an answer of a merge commit, and hides a path that the other machine forgot | A file made later at that path shows |

### How well Claude settles conflicts

A set of made-up conflicts covers each row of [the table](#what-claude-does-with-each-kind-of-conflict), and each case states its right result, including whether Claude must ask.
Three Claude models settle each case three times, with the text of the skill and the real `kuma resolve`.

- **To ship:** no run loses a line that a side saved, brings back forgotten text, or settles without asking where the table says to ask. After a failure, the text of the skill changes and the whole set runs again.
- **To add joining inside `kuma`:** one of these holds.
  - Claude still loses or misplaces a line in a case where both sides only added lines or changed `updated`, after two changes to the text of the skill.
  - In four weeks of use, more than two conflicts a week are of that kind. Running the merge again on the parents of each merge commit counts them.

Joining inside `kuma` then covers that kind of conflict only, and reads the three versions that `git merge-tree` names. It needs no merge driver.

## What stays open

- The oldest version of git that has every option of this plan is not known. The steps are tried with git 2.56.1 on Linux only. The change that builds this finds the version, and `kuma` refuses an older one.
- A loss of power is not tried, only a killed process.
- The numbers in the bar, and the limit of three merges, have no measured values behind them.

## What is given up

- The other machine does not see that a conflict waits, and gets none of the waiting saves. Its sessions can contradict an answer that waits.
- Claude spends time on conflicts that a program could join.
- `kuma` does not notice when a settlement leaves out an unmarked line. The commit that saved the line still holds it.
- A clean merge can hold one line twice, when both sides added it at different places. The check refuses that for proposed lines only.
- The check of a merge reads the merged files, and not the older commits that the push also sends. Step 4 checks nothing, because the save checked its commit, so it also pushes a plain commit made with `--no-verify`.
- The temporary folder can be emptied before a settlement is done. Claude then settles the conflict again.
- When git's `index.lock` belongs to another git command that runs during the undo, the undo disturbs that command.

## What changes with the code

The parts of this plan move into `docs/architecture.md` and `docs/security.md`, and this file is deleted.
These sentences describe the code as it is and change at the same time:

| File | Text |
|---|---|
| `docs/architecture.md`, Commands | `kuma resolve` gets a row. |
| `docs/architecture.md`, The running record | "which a rebase keeps"; the sentence on `git rebase --empty=keep`; the list of commit messages. |
| `docs/architecture.md`, Forgetting and removing | "up to and including that commit". |
| `docs/architecture.md`, Storage and git | "pull with a rebase"; the pull that stashes edits; "A failed rebase is aborted"; the line that points to this plan. |
| `docs/security.md`, What Kuma trusts | "A pull checks no commit" in the row on the remote. |
| `docs/security.md`, The never rules | `kuma resolve --confirm` beside `kuma save --confirm`. |
| `README.md`, Use | "then pull with a rebase and push"; the exit codes and the ask list. |
| `CLAUDE.md`, The Rust program | The source file that holds the merge, if it is a new one. |
| `src/main.rs`, `src/save.rs` and `src/record.rs` | The help text and the comments that name the rebase or the order of the log. |
