# Joining the changes of two machines

This plan holds how `kuma` joins the saves of two machines (D-36), which the code does not do.
It replaces the rebase of the pull.

- **This side** is the last commit of this machine, and **the other side** is the last commit of the remote after a fetch.
- **The ancestor** is the last commit that both sides share.
- **The move** brings the store folder and its branch to a new commit.

## The pull and the push

Every command that pulls takes the save lock and follows all steps, so `kuma edit` also pushes the saves that wait.
A store on no branch, without a remote or without an upstream is treated as in a save.

1. Undo a move that stopped halfway; see [A crash](#a-crash). A save does this before it commits.
2. Fetch.
3. When only this side has new commits, push them. When neither side has, stop.
4. Stop when the other side changed a file that holds an unsaved edit, or added one where a new or ignored file lies. Name the file. "Changed" always means since the ancestor.
5. When only the other side has new commits, move to it. Then run the never rules on the files that it changed, and print what they find.
6. When both sides have new commits, stop when their `store_format` differs. Otherwise merge them in memory.
7. Check every merged file that differs from either side with the checks of a save, and check [the marks and the answers](#marks-and-answers) in place of a save's check of answers. A changed kind or never rule widens the check, as in a save. Nothing is formatted here.
8. Make the merge commit with `git commit-tree`, this side as the first parent, the owner's git identity and the message `Merge the saves of another machine`.
9. Push it, before this machine changes.
10. Repeat step 4 for the files of the move, then move.

A conflict in step 6 or an error in step 7 stops the pull, and [a settlement](#a-settlement) follows.
A rejected push also stops it. The commits stay on this machine, and the next command that pulls starts again.
When a pull stops, `kuma edit` says why and opens the store as it is.

### What git may not decide

- **The merge** runs `git merge-tree --write-tree -Xno-renames` with the full ids of both sides. With rename detection, an edit of a forgotten item can land in another item.
- It runs in an empty bare git folder with the object format of the store, and `GIT_OBJECT_DIRECTORY` names the objects of the store. `GIT_CONFIG_GLOBAL` and `core.attributesFile` are `/dev/null`, and `GIT_CONFIG_NOSYSTEM` and `GIT_ATTR_NOSYSTEM` are 1. No other `GIT_` variable is passed on. Otherwise a `merge=union` in any settings or attributes file joins a yes and a no.
- Exit 1 means a conflict only when the first line is a tree id, because a name that is no commit exits 1 too.
- **The move** runs `git merge --ff-only --no-overwrite-ignore --no-verify-signatures --no-squash --no-autostash`. Otherwise git overwrites an ignored file without a word, or the owner's settings stop the move or leave the branch behind. Afterward `kuma` compares the branch with the target.

## A settlement

While a conflict or an error waits, `kuma` changes nothing in the store folder and pushes nothing. Saves still commit.
A stopped save names the files and points to `kuma resolve`.

`kuma resolve` is also the command that a session starts with.
Without a conflict it pulls and pushes. Otherwise it makes a folder, and prints its path, the number of saves that wait, the date of the oldest, and whether one of them is a "forget this":

| In the folder | Content |
|---|---|
| `merged/` | All merged files, byte for byte as git stores them. Its state is the result: a file deleted there is deleted, and a new one is added. |
| `ancestor/`, `this/` and `other/` | The versions of each file that conflicts or stopped the merge, byte for byte. |
| `commits` | The path of the store and the ids of both sides. |

- The folder lies in `~/.cache/kuma/resolve/`, or under `XDG_CACHE_HOME`, and only the owner's account can read it.
- Each run makes a folder of its own, so two sessions never edit one settlement. It names an older folder with the same ids, which Claude can go on with when no other session does. When nothing waits, `kuma resolve` deletes the other folders of this store.
- For each file, `kuma` prints each "forget this" since the ancestor that deleted or changed it, with its side and commit, found as `kuma log` finds it. A deleted one is left out of `merged/`.
- The output names files and never quotes them, because a file can hold a secret.

Claude edits `merged/` and runs `kuma resolve <folder> <path>…` with every file that conflicts, stopped the merge or was changed.
`kuma` fetches, compares the ids, formats the named files, goes on at step 7, and deletes the folder after the push.

It refuses the settlement, pushes nothing and keeps the folder when:

- the id of a side is not the one in the folder. Claude runs `kuma resolve` again and copies what still fits;
- a file that conflicts, stopped the merge or was changed is not named;
- a file still holds a marker line with the id of a side;
- the result holds a path that a side forgot since the ancestor, and the last commit of that side does not hold it;
- the same is true of a dated line in the file that the "forget this" changed. The date does not count;
- step 7 finds an error;
- Claude changed `.kuma.toml`, the same loosening is reported against both sides, and `--confirm` is missing (D-32).

### What Claude does

| Conflict | Claude |
|---|---|
| Both sides added lines or changed `updated` | Keeps all lines in the declared order, and the later date. |
| Two facts that exclude each other, or two states of a commitment | Asks the owner. |
| A yes against a no | Asks the owner when both answer one line; see below. |
| A forgotten item or line that the other side changed | Leaves it out, and tells the owner what the other side had added. |
| An item deleted without "forget this" that the other side changed | Keeps it, and tells the owner. |
| Two different items, or two raw files, with one name | Leaves the name to the other side, because it is pushed. The file of this side takes the next free name, and Claude repairs the paths to it. |
| `hot.md` | Keeps both changes when they agree, else asks the owner. |
| `erased.md` | Keeps every line. |
| A kind file or `.kuma.toml` | Shows the owner both versions and asks. |
| A secret, from either side | Takes it out, and tells the owner to change it at its source. |

A clean merge can fail a check too, such as a page over its limit or a path to a forgotten item. Claude fixes the file.
These rules go into the skill of [the Claude Code setup](2026-12-21-first-build.md#the-claude-code-setup).

### What the check needs

- Any error stops the merge, whichever side it comes from. A secret is printed by file, line and hash.
- A broken `.rumdl.toml` or `[never]` table is such an error, because Claude can repair it in the folder.
- A missing tool or a wrong version is a plain stop without a folder. `kuma` asks each tool for its version first, to tell the two apart.

## Marks and answers

This check runs on every merge, also a clean one.
A line or an item is marked when it is `proposed` or `set-aside`.
A line is known by its file and the whole line without the mark, date and source included, and equal lines in one file count once. A line that a side moved is the same line in its new file.

- A mark is expected when both sides have it, or when one side added it. It is not expected when one side removed it.
- The result must hold exactly the expected marks. These cases are allowed too:
  - An item that the result deletes, or whose merged kind has no `status`, needs no mark.
  - A mark that a side removed only by deleting its item is expected when the result keeps the item.
  - An item that the settlement renames keeps its marks under the new name.
  - A marked line that no version held may stand in place of an expected one in the same file. Claude can then take out a secret or a dead link.
  - A mark may be missing where a "forget this" changed the file; see below.

So a settlement neither drops a proposal nor brings back an answered one. Any other answer waits for the next save.
When one side reworded a line that the other side answered, both lines stay, and the next save withdraws the one that is left over.

**A yes against a no.** The merge also stops when the commits since the ancestor carry `Yes:` for an item on one side and `No:` for it on the other.
Git can join these cleanly: a yes that renews the date moves the line, and the line would stay without a question.
A trailer names the item and not the line, so Claude looks at both versions:

- A marked line of the ancestor is marked on neither side: Claude asks the owner and passes `--yes <item>` or `--no <item>`, which becomes a trailer of the merge commit. `--yes` needs a line of the ancestor that lost its mark in the result, and `--no` one that is gone. For the `status` of an item they need `current` and `rejected`. Without an answer, `kuma` refuses.
- Otherwise the answers are for different lines: Claude names the file, and no answer is needed.

`kuma resolve` takes these answers only for an item that stopped the merge in this way.

**A forgotten line.** The merge also stops when a "forget this" of one side changed a file, other than `erased.md`, that the other side changed too.
Git can join these cleanly as well, and a line whose date the other side renewed would come back.
It also stops for each file of the result that holds a dated line which the "forget this" removed and which the last commit of that side does not hold there, because the other side can have moved it.
Claude leaves out what was forgotten, also in other words, and names the file. A mark that was expected in such a file may be missing from the result.

## Two sessions on one machine

- The lock covers a whole pull. A second command that needs it is refused, as in a save.
- Edits outside the files of the move stay as they are, and nothing is stashed.
- When step 10 finds an edit, or a plain `git commit` came between, this machine does not move. The merge is on the remote, so the next pull goes on from there.
- When two sessions settle at the same time, the first one that pushes wins. The other finds its folder out of date or deleted, and runs `kuma resolve` again.

## A crash

Before the push, a crash leaves only objects that no branch names. After the push, this machine is behind, and the next pull moves it.

For a crash inside the move, `kuma` writes both ids, this side and the target, to `kuma-move` in the git folder before it moves, and deletes the file afterward.
It writes the file under another name first and renames it, so the file is never half-written.
A killed command also leaves the save lock. As in a save, the message names that file, and Claude deletes it when the process is gone.
The undo runs first in every command that takes the lock, and at once when git fails during the move:

1. Stop when there is no `kuma-move`. Otherwise delete git's `index.lock`.
2. Delete `kuma-move` and stop when the target is an ancestor of the branch, or when no file that differs between the two ids has changed.
3. Copy each of those files that has neither the version of the branch nor that of the target to `kuma/aside/` in the git folder, under a free name. It is half-written, or somebody edited it.
4. Put every file that differs between the two ids back to the version of the branch, in the index and in the folder. Delete the ones that the branch does not have.
5. Delete `kuma-move`.

- The copy comes first, so a crash inside the undo loses nothing, and the undo runs again.
- A save that names a file that its own undo set aside stops and says so.
- Every command that takes the lock names the files in `kuma/aside/` until Claude has removed them.
- A lock that is left on the branch or on `HEAD` stops the move. The message names the file.

## Exit codes

| Stop | `kuma save` | `kuma resolve` |
|---|---|---|
| Pushed, moved, or nothing to do, also when step 5 prints a finding | 0 | 0 |
| Conflict, error in the merged files, refused settlement | 3 | 1 |
| Fetch, push or move failed; a file is in the way; `store_format` differs; a tool is missing in step 7; no upstream | 3 | 3 |
| No branch, or another command holds the lock | 2 | 2 |
| The save names a file that the undo set aside | 1 | |

## The running record

- `kuma log` drops `--no-merges` and sets `--diff-merges=off`. It shows the answers of a settlement, and no other event of it.
- A forgotten path is hidden in every commit that does not descend from the "forget this" (`git rev-list --ancestry-path`). By date alone, a `used` line from the other machine would show it.

## Tests

The tests use two clones of a local bare repository. Each is seen to fail once, and each guard also gets the case in which it does nothing.

- **Pull and push:** two saves of different items meet in one merge commit; a second run does nothing; a rejected push stops after one merge.
- **Git's own choices:** `union` in each settings and attributes file still conflicts; an edit of a forgotten item does not land in a similar one; an ignored file stops the move; signature and squash settings change nothing.
- **Settlement:** one test for each refusal, with the folder kept, and the same settlement without the fault is pushed; a second run makes a second folder, and both are deleted when nothing waits.
- **Marks:** one test for each way in which the sides can keep, add or remove a mark, and for each allowed case; the same sentence in two files; a yes against a no that merges cleanly stops; a yes on one side alone does not; a forgotten line that the other side renewed or reworded stops, and a "forget this" in a file that only one side changed does not.
- **Undo:** a half-written file, a new index with an old branch, a write that fails, an edit after the crash, a target that is already in the branch, and no `kuma-move`.
- **Record:** an answer of a merge commit shows; a path that the other machine forgot does not; a later file at that path does.
- **Claude:** this test belongs to the change that builds the Claude Code setup, and does not run in CI. The model in use settles one made-up conflict for each row of [the table](#what-claude-does). No run loses a line, brings back a forgotten item or line, or skips a question to the owner. After a failure, the text of the skill changes and all rows run again.

## Open, and given up

- The oldest version of git with every option is not known. The steps are tried with git 2.56.1 on Linux, with killed processes and not with a loss of power.
- The other machine does not see that a conflict waits, and can contradict an answer that waits.
- `kuma` does not notice when a settlement leaves out an unmarked line, or when a clean merge holds an unmarked line twice. The history keeps every saved line.
- `kuma` does not see an answer that the owner gave with a plain `git commit`, which carries no trailer. It also misses a yes against a no when one side first moved the line to another item.
- `kuma` cannot tell that a line says something forgotten in other words. Only Claude can.
- The trailers of a renamed item keep its old name, so the running record shows them under the other item.
- When the `store_format` of the sides differs, saves that wait must be brought over by hand. This matters once a second format exists.
- The old text of a commit made with `--no-verify` is pushed unchecked, as today, also when a settlement deletes the file.
- When the owner purged text from the history by hand, a clone with the old history brings it back with its next push, as today.
- The undo can disturb another git command that holds `index.lock` at that moment.

## What changes with the code

This plan moves into `docs/architecture.md` and `docs/security.md`, and the file is deleted. These texts change at the same time:

| File | Text |
|---|---|
| `docs/architecture.md` | Where things are: the folder for settlements. Commands: a row for `kuma resolve`, and `kuma edit` also pushes. |
| | What is the same in every store: the exception to the identity of an item, for two items with one name. |
| | The running record: "which a rebase keeps", `git rebase --empty=keep`, the commit messages, and the row on events from the diff, because a settlement gives none. |
| | Forgetting and removing: "up to and including that commit". |
| | Storage and git: "pull with a rebase", the row on `kuma edit`, "on a conflict … The next save tries again", the stash, "A failed rebase is aborted", and the link to this plan. |
| | Known weak points: "The planned merge", and what is given up here. |
| `docs/security.md` | "A pull checks no commit"; `kuma resolve --confirm` beside `kuma save --confirm`. |
| `docs/plans/2026-12-21-first-build.md` | The row on `kuma resolve`, and the links to this plan. |
| `README.md` | `kuma save` "with a rebase", `kuma edit`, the exit codes, "The next save pushes a commit that stayed local", and `kuma resolve --confirm` for the ask list. |
| `CLAUDE.md` | The list of source files, and the exception to "never rename or move an item". |
| `CHANGELOG.md` | A line on `kuma resolve` and the merge. |
| `src/main.rs`, `src/save.rs` and `src/record.rs` | The help text and the comments on the rebase and the order of the log. |
