# Kuma: saving and joining

This page states how a save reaches the remote, and how `kuma` joins saves that meet there.
A store is a git repository, and every clone of it works the same way.
[The architecture](architecture.md) shows the whole of Kuma, and [The format of a store](format.md) states what a file holds.
Each decision has an entry `D-NN` with its reason in [Decisions](decisions.md).

## Storage and git

The store is a git repository with a private remote.
It is separate from the folder of the project that a session works in, and a commit in the store touches only the store.
Claude commits and pushes in the store by itself.

| Moment | What happens |
|---|---|
| A change | `kuma save`: format, check, commit, then pull and push |
| A session starts | `kuma start`: fetch, and move the store folder when only the remote has new commits (D-48) |
| Both sides changed one thing | The same pull joins them: both versions stay, and `unsettled.md` names the page (D-62) |
| A push failed, or saves of another machine wait | `kuma sync`: pull, join and push without a save |

- When the pull or the push of a save fails, such as without a network, the commit stays local and `kuma` tells Claude. `kuma sync` or the next save tries again (D-15), and the start of a session names `kuma sync` while something waits.
- The fetch and the push of a save have no time limit, so a large save gets through a slow network. They give up on an open connection that brings nothing for a minute. Opening one takes at most 30 seconds over ssh and up to five minutes over HTTPS (D-61). An ssh command of the owner keeps its own options.
- A save with nothing to do pulls only when the last fetch or push left the store and its remote apart, so it needs no network otherwise.
- Kuma has no background process. `kuma` runs git only inside a command that Claude or the owner runs.
- A session saves only the files that it changed itself, and a lock lets one save or pull run at a time.
- A store on no branch is refused, and a branch with a remote but no upstream counts as a failed push.
- The checks read a copy of what the commit stores, so edits that the commit leaves out change no result. The commit takes that same copy, so an edit that comes during the checks stays unsaved. When another git command makes a commit meanwhile, the save stops, and Claude runs it again (D-57).
- A name stands for one file. `kuma` tells git to read no pattern in it, and refuses a folder, also a deleted one. When a file takes the place of a folder, or a folder that of a file, `kuma` names what would go. Claude then moves the newcomer out of the store, saves the deletion alone, and moves it back.
- `kuma` refuses a name with a line break or another control character, because it would write a line of its own into the commit message.
- A save stops while a merge or a cherry-pick of a plain git command is open in the store.
- A save takes whole files. When two sessions edit the same item, the first save carries both edits; see [Known weak points](#known-weak-points).

### Joining saves

A pull joins the saves of this clone with those on the remote in memory, and checks the result before anything changes (D-62).
**This side** is the last commit of this machine, **the other side** is the last commit of the remote after a fetch, and **the shared version** is the last commit that both have.

1. `kuma` undoes a move that stopped halfway; see [A crash](#a-crash). A save does this before it commits.
2. It fetches. When only this side has new commits, it pushes them.
3. It stops when the `store_format` of the two sides differs, because this `kuma` cannot read another one.
4. It stops when the other side changed a file that holds an edit that no save took, or added a file where one lies that git ignores, and names the file.
5. When only the other side has new commits, it moves the store folder and the branch there. Then it runs the never rules on the files that changed and prints what they find.
6. When both sides have new commits, it joins the files of both with the shared version as the reference; see [Joining a page](#joining-a-page) and [Joining other files](#joining-other-files).
7. It checks every file that differs from either side with the checks of a save. A secret or hidden characters stop the join. Any other finding is printed, and a later save corrects it. It formats nothing.
8. It makes a merge commit with this side as the first parent, and pushes it.
9. It repeats step 4 for the files that change, and moves the store folder and the branch to the merge.

- A stop in step 4 or 7 changes nothing in the store folder and pushes nothing. The saves stay on this machine, and `kuma sync` or the next save tries again. Claude saves an edit in the way only when it is its own, and asks the owner otherwise. Take a secret out on the side that holds it, and save there.
- A save is not refused for what the last commit already breaks in a file that the save leaves alone, so a page that a join broke stops no other save. A kind file that `kuma` cannot read still does (D-31). A secret and hidden characters in such a file count only when the save changes the rules for secrets.
- A rejected push stops the pull, and `kuma` does not try again by itself.
- After the push, this machine can stay behind: when a file is edited during the push, when a page with an edit that no save took links to a source that gets a new name, or when another git command changes the branch. The merge is on the remote, so the next pull goes on from there.
- Edits outside the files that change stay as they are, staged or not. Nothing is stashed.
- The store and its remote must share exactly one last commit, because the join compares both sides with it.
- Git merges no text. It gives `kuma` the three versions, so no setting and no attributes file of the owner changes the result.
- The move is `git merge --ff-only` with `--no-overwrite-ignore`, because git otherwise overwrites an ignored file without a word. Other options undo settings that stop the move or leave the branch behind, and `kuma` compares the branch with the target afterward. It names the strategy `ort` and empties `branch.<name>.mergeOptions`. Without that, the strategy `ours` there or in `pull.twohead` makes a merge that drops the changes of the other side.

### Joining a page

`kuma` takes a page apart into its fields, its sections, and the blocks of each section: a list item, a paragraph, a table or a code block. Six rules join them.

1. What one side added stays, and what one side took away goes.
2. A line that a side moved, dated anew or answered is still the same line. The change of one side counts when the other side left the line alone.
3. When both sides changed or replaced the same thing, both results stay, and `kuma` says so.
4. What one side forgot stays gone, also when the other side moved it or gave it a new date. `kuma` names each page that both sides changed and where something was forgotten. Text that the other side wrote in other words stays, and so does a relation whose link got another text there.
5. A yes counts only for what the owner saw. When the other side said no, or changed the words, the proposal waits again. This holds for a line and for a whole item, whose `status` belongs to its text. A line whose page is gone waits on the page that it moved to. A yes to corrected words counts for those words. A relation that the other side added takes no yes back; see below.
6. When each side took another fact out of one section, or another copy of one fact, both stay, because otherwise nothing would be left. `kuma` says so.

- A line is the same only when a side took it away in one place and wrote its text in another place or with another date. Equal words on two pages are otherwise two lines, so words that one side forgot on one page stay on another where the other side wrote them.
- A link without a reason, in a list item of its own, moves only within its page. Two pages can each link to one item, so equal links on two pages say nothing about a move (D-67).
- A side forgot what it took away when its `erased.md` names a new topic.
- When both sides changed a field, `generated`, `verified` and `x-kuma-created` take the later value. Any other field takes the value of the side that forgot something on the page, or else the value on the remote. `kuma` names the value that lost, but not on a page where something was forgotten.
- A page that one side deleted and the other changed stays, unless the first side forgot something in that save. When a source stays so, its raw file stays too.
- Two new pages under one name become one page with the text of both. It waits when one of them did.
- The fields, the sections and the blocks stand in the order of the side that gave them another one. When both did, this side's order stays, and `kuma` names the page only as one that both sides changed.
- When both sides add text at one place, a new heading or list of one side comes after what the other side added, because it would take that text over. When both sides add a heading or a list there, text of one can land under that of the other. A new block stays below the one that it was written under, also when the other side corrected that one.
- A relation is a list item, and the rules hold for it as for any other text. A link with another text is another line.
- So one relation can stand twice in its section after a join, until Claude settles it with the owner. When both sides only added a line for it, `unsettled.md` does not name the page, and `kuma` prints it as one that both sides changed.
- When each side writes a link of its own in a section that holds one relation, both stay, and `kuma` names the section.
- A relation that one side added leaves the status of the item as the owner set it on the other, and so does a first reason on a link that had none. When it gives a reason, `kuma` names the page, because the owner said yes without it. A reason that one side changed or took away counts as changed words.
- When the owner confirmed a draft on both sides, each time with another first reason, the draft waits again, because no yes covers both. A `stable` item stays `stable`, and both lines stay.
- `erased.md` and `unsettled.md` follow only rule 1.

### Joining other files

- Two new sources under one name both stay. The one that is not on the remote gets the next free name, such as `2030-01-10-note-2.md`, and its raw file gets the same number. Every field, link, relation and source of a dated line on this side that names the old file gets the new name. The words of a line and the raw text of a source stay as they are. `kuma` names a page whose link it cannot change, such as one with a coded letter.
- When both sides changed a kind file, the version on the remote stays, and the other one is in the git history. The same holds for any other file that is not a page, and for a page that `kuma` cannot read.
- In `.kuma.toml`, rule 1 holds for each allowed hash, and the stricter level stays.

### What a join leaves open

`kuma` prints each thing that a rule tells it to say, and adds a line with the page and the reason to `unsettled.md` of the store.
The file goes with the push, so every clone knows what is open.
`kuma start` says how many lines wait. Claude reads the page, settles it with the owner, and deletes the line in the same save.
A page that both sides changed without such a clash is only printed, because two lines on it can still contradict each other.

### A crash

A crash before the push leaves objects that no branch names, and a crash after it leaves a machine that is behind its remote.
For a crash inside the move, `kuma` writes this side and the target to `kuma-move` in the git folder before it moves, and deletes the file afterward.
Every command that saves or pulls first undoes such a move, and `kuma` also undoes it at once when git fails:

- When the branch is at the target, or holds later commits on top of it, the move is done, and nothing changes. When another merge joined the target to the branch, `kuma` stops and changes and pushes nothing, because that merge can lack changes of the other machine.
- A file with neither the version of the branch nor that of the target is half-written, or somebody edited it. `kuma` first copies it to `kuma/aside/` in the git folder, unless an equal copy is there.
- A file of the move that is missing was deleted by somebody or by the move, or the move had not written it yet. These look the same on disk, so `kuma` lists every such file in `kuma/missing` in the git folder before it puts one back.
- Then every file that the move touched goes back to the version of the branch, in the index and in the folder.
- A save that names a file that its own undo set aside or found missing stops, because the file holds the last commit again and not what Claude wanted to save. When somebody deleted the file, Claude deletes it again and repeats the save. A missing file that changed again since the undo stops nothing.
- A save of other files goes through. It names the missing files once.
- Every save names the files in `kuma/aside/` until Claude has removed them.

The lock is a lock of the operating system on `kuma-save.lock` in the git folder. The system releases it when the command ends, also when it is killed, so the file that stays blocks nothing.
A git command that `kuma` started lives on when only `kuma` is killed. On Linux and macOS it holds the lock too when it changes the store, so the next command cannot undo a move that still runs.
`kuma` takes `index.lock`, the lock of git, for the moment in which it moves the branch (D-57). When it is killed then, git makes no commit until the next `kuma save` or `kuma sync`, which finishes or drops what the killed one began. Run one of them rather than delete the file by hand, because without it a plain `git commit` can take the saved text back.
On a file system without hard links, a kill at that moment can leave an unfinished `index.lock` that `kuma` does not know. The next save then names it, as below.
When git itself is killed, it can leave a lock of its own, such as `index.lock`. The next save names that file, and Claude deletes it when no git command runs.

## Known weak points

- The lock orders the saves but cannot separate two sessions' edits to one file, so the first save carries both edits. A join compares commits, not two edits in one working folder. This is accepted for the first version.
- Two versions can stand on one page until somebody settles them, and a session can read them before that.
- The join does not say which side said yes and which no. The proposal waits, and Claude asks.
- When a proposal waits again, a change that the yes made elsewhere on the page stays, such as a new line under "Role". The skill tells Claude to take it back after a no.
- A line that waits again on another page has its old text. When that page is in another folder, a relative link in the line can lead nowhere, and `kuma` names it.
- When one side moves a line to a page that the other side deletes with a "forget this", the line goes with that page. `kuma` names the page, and the line is in the git history.
- When a page clashes a second time for the same reason before the first clash is settled, `unsettled.md` holds one line for both. When one side deletes that line at that moment, the second clash is no longer named. Both texts stay on the page.
- When both sides write the same thing in other words, it stands twice, and `kuma` does not notice. This includes two items that both replace one.
- Everything that one side took away between two joins with a "forget this" counts as forgotten, also what it only deleted. The page is named.
- When each side takes away another one of two lines for one file in a section of relations, both are gone, and `kuma` does not say so.
- `kuma` cannot tell that a line says something forgotten in other words, or that a longer line holds it.
- When each side takes another line out of a section and that empties it, both lines come back, although each side meant its own.
- After a crash between the push and the move, a later edit on this machine that links to a source with a new name means the source of the other side. An edit that no save took does so too.
- Saves of two store formats must be brought over by hand, because a `kuma` reads one format only.
- A plain `git commit` in the store that starts in the instant in which a save moves the branch can take the saved text back, because git reads the branch and the index before it takes its lock. The git history keeps the text. A second `kuma save` does not have this fault, because the saves wait for each other.
- A link that one machine adds to a page can lead to another subject, because the other machine deleted that page and made one about something else under its name. `kuma` does not notice.
- The undo of a move can disturb another git command that holds `index.lock` at that moment.
- On Windows, a git command does not hold the lock of a `kuma` that was killed. When the next command undoes the move while that git command still runs, a later save can take back a change of the other machine; the git history keeps it.
- The oldest git version that has every option of the pull is not known.
