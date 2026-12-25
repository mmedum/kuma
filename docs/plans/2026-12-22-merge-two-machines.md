# Settling the changes of two machines

This plan holds how Claude settles a conflict between two machines with `kuma resolve` (D-36), which the code does not do.
[Joining two machines](../architecture.md#joining-two-machines) describes the merge, its checks, the push and the move that the code has.
**This side**, **the other side** and **the ancestor** mean the same as there.

The store is used on one machine until a conflict can be settled without git, because each save changes several pages and conflicts are likely.

Two steps are left: `kuma resolve` with the settlement folder, and then the skill in `plugin/` and `kuma start`.

## A settlement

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
`kuma` fetches, compares the ids and formats the named files. Then it goes on with the checks of the merge, the push and the move, and deletes the folder after the push.

It refuses the settlement, pushes nothing and keeps the folder when:

- the id of a side is not the one in the folder. Claude runs `kuma resolve` again and copies what still fits;
- a file that conflicts, stopped the merge or was changed is not named;
- a file still holds a marker line with the id of a side;
- the result holds a path that a side forgot since the ancestor, and the last commit of that side does not hold it;
- the same is true of a dated line in the file that the "forget this" changed. The date does not count;
- the result holds a plain line, a `title` or a `summary` that a "forget this" took away and that the last commit of that side holds in no file;
- a check of the merge finds an error;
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

- A broken `.rumdl.toml` or `[never]` table is such an error, because Claude can repair it in the folder.
- A missing tool or a wrong version is a plain stop without a folder. `src/pull.rs` tells the two apart by the kind of the error.

## Marks and answers

[Proposals in a merge](../architecture.md#proposals-in-a-merge) holds the check that runs on every merge. A settlement has the same check, with these cases allowed too:

- An item whose merged kind has no `status` needs no mark.
- An item that the settlement renames keeps its marks under the new name.
- A marked line that no version held may stand in place of an expected one in the same file. Claude can then take out a secret or a dead link.
- A mark may be missing where a "forget this" changed the file; see below.

So a settlement neither drops a proposal nor brings back an answered one. Any other answer waits for the next save.
When one side reworded a line that the other side answered, both lines stay, and the next save withdraws the one that is left over.

**A yes against a no.** A trailer names the item and not the line, so Claude looks at both versions:

- A marked line of the ancestor is marked on neither side: Claude asks the owner and passes `--yes <item>` or `--no <item>`, which becomes a trailer of the merge commit. `--yes` needs a line of the ancestor that lost its mark in the result, and `--no` one that is gone. For the `status` of an item they need `current` and `rejected`. Without an answer, `kuma` refuses.
- Otherwise the answers are for different lines: Claude names the file, and no answer is needed.

`kuma resolve` takes these answers only for an item that stopped the merge in this way.

**A forgotten line.** Claude leaves out what was forgotten, also in other words, and names the file. A mark that was expected in such a file may be missing from the result.

## Two sessions on one machine

When two sessions settle at the same time, the first one that pushes wins. The other finds its folder out of date or deleted, and runs `kuma resolve` again.

## Exit codes

| Stop | `kuma resolve` |
|---|---|
| Pushed, moved, or nothing to do, also when the never rules find something in a pulled file | 0 |
| Conflict, error in the merged files, refused settlement | 1 |
| Fetch, push or move failed; a file is in the way; `store_format` differs; a tool is missing for a check; no upstream | 3 |
| No branch, or another command holds the lock | 2 |

## Tests

The tests use two clones of a local bare repository. Each is seen to fail once, and each guard also gets the case in which it does nothing.

- **Settlement:** one test for each refusal, with the folder kept, and the same settlement without the fault is pushed; a second run makes a second folder, and both are deleted when nothing waits.
- **Marks:** one test for each case that only a settlement allows.
- **Claude:** this test belongs to the change that builds the Claude Code setup, and does not run in CI. The model in use settles one made-up conflict for each row of [the table](#what-claude-does). No run loses a line, brings back a forgotten item or line, or skips a question to the owner. After a failure, the text of the skill changes and all rows run again.

## Open, and given up

- `kuma` does not notice when a settlement leaves out an unmarked line. The history keeps every saved line.
- The trailers of a renamed item keep its old name, so the running record shows them under the other item.
- When the `store_format` of the sides differs, saves that wait must be brought over by hand. This matters once a second format exists.
- The old text of a commit made with `--no-verify` is pushed unchecked, also when a settlement deletes the file.

## What changes with the code

This plan moves into `docs/architecture.md` and `docs/security.md`, and the file is deleted. These texts change at the same time:

| File | Text |
|---|---|
| `docs/architecture.md` | Where things are: the folder for settlements. Commands: a row for `kuma resolve`. |
| | What is the same in every store: the exception to the identity of an item, for two items with one name. |
| | Joining two machines: "until somebody joins the two sides with git", and the link to this plan. |
| | Known weak points: what is given up here. |
| `docs/security.md` | `kuma resolve --confirm` beside `kuma save --confirm`. |
| `docs/plans/2026-12-21-first-build.md` | The row on `kuma resolve`, and the links to this plan. |
| `README.md` | "This version cannot settle that" with its commands, and `kuma resolve --confirm` for the ask list. |
| `CLAUDE.md` | The exception to "never rename or move an item". |
| `CHANGELOG.md` | A line on `kuma resolve`. |
| `src/main.rs` | The message that this version cannot settle a conflict. |
