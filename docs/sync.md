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
| Two saves changed one thing | `kuma sync`: print both versions, then join with the answers and push (D-49) |
| The joined files break a rule | `kuma sync --correct`: move the store folder to them without a push, and the save that corrects them pushes (D-51) |

- When the pull or the push of a save fails, such as without a network, the commit stays local and `kuma` tells Claude. The next save tries again (D-15).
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

A pull joins the saves of this clone with those on the remote in memory, and checks the result before anything changes (D-36).
**This side** is the last commit of this machine, **the other side** is the last commit of the remote after a fetch, and **the ancestor** is the last commit that both share.

1. `kuma` undoes a move that stopped halfway; see [A crash](#a-crash). A save does this before it commits.
2. It fetches. When only this side has new commits, it pushes them.
3. It stops when the `store_format` of the two sides differs, because this `kuma` cannot read another one.
4. It stops when the other side changed a file that holds an edit that no save took, or added a file where one lies that git ignores, and names the file.
5. When only the other side has new commits, it moves the store folder and the branch there. Then it runs the never rules on the files that changed and prints what they find.
6. When both sides have new commits, it gives [a new file whose name is taken](#two-new-files-with-one-name) another one, merges both sides in memory, and joins the files in which git finds a conflict; see [Joining a page](#joining-a-page).
7. It checks every file that differs from either side with the checks of a save, and [the proposals and answers](#proposals-in-a-merge). It formats nothing.
8. It makes a merge commit with this side as the first parent, and pushes it.
9. It repeats step 4 for the files that change, and moves the store folder and the branch to the merge.

- A question in step 6 or an error in step 7 changes nothing in the store folder and pushes nothing. The message names the files. The saves stay on this machine until `kuma sync` has an answer to each question, or until a save corrects the error; see [Correcting joined files](#correcting-joined-files). What `kuma` cannot settle is in [the plan](plans/2026-12-22-merge-two-machines.md).
- A rejected push stops the pull, and `kuma` does not try again by itself.
- After the push, this machine can stay behind: when a file is edited during the push, or when another git command changes the branch. The merge is on the remote, so the next pull goes on from there.
- Edits outside the files that change stay as they are, staged or not. Nothing is stashed.
- The store and its remote must share exactly one last commit, because the checks compare both sides with it.

Git decides nothing that its settings can change:

- The merge runs `git merge-tree` in an empty git folder that reads the objects of the store, without the owner's settings, attributes and `GIT_` variables. A `merge=union` in any of them would join a yes and a no.
- The merge detects no renames, because an edit of a forgotten item could land in another item.
- The move is `git merge --ff-only` with `--no-overwrite-ignore`, because git otherwise overwrites an ignored file without a word. Other options undo settings that stop the move or leave the branch behind, and `kuma` compares the branch with the target afterward. It names the strategy `ort` and empties `branch.<name>.mergeOptions`. Without that, the strategy `ours` there or in `pull.twohead` makes a merge that drops the changes of the other machine.

### Two new files with one name

Two clones can each make an item under one name, such as a page about the same person.
The file that is on the remote keeps its name, and the one of this side gets the next free name, such as `jane-doe-2.md` (D-50).

- The new name stands in a commit of its own on top of this side, which the merge then joins. The message of that commit lists each old name with the new one, because git only guesses which file became which. Nobody else has seen the old name, because it was not pushed.
- A name is free when no file of the ancestor, of either side or of the store folder has it. An item of `history/` is named after its page, so it follows a page that gets another name, and otherwise gets the next number.
- The raw file of a source gets the same number as its item, also when both machines took in the same file.
- Every field, link and source of a dated line on this side that names the old file gets the new name. The files of the other side keep theirs, because they mean the other file. The words of a dated line, code and the raw text of a source stay as they are, also when they hold the path.
- The pull stops when it cannot change a link, such as one with a coded letter, or when an edit that no save took names the file.
- `kuma` names both files, so that Claude reads them and writes everything on one page when they are about the same.
- The push of the new name can succeed while the store folder stays behind, such as when a file was edited meanwhile. The next pull first joins this side with the commit that gave the name, so a later edit goes to the file under its new name.

This holds for items and their raw files. Any other file that both sides added, such as a kind file, is a question.

### Joining a page

`kuma` joins an item, `hot.md` or `erased.md` part by part, with the ancestor as the reference (D-49).
The parts are each field, the text of each section, and each item of a section that holds only a plain list, such as a dated line.

- A part that one side changed takes that change. A line that one side added stays, and a line that one side took away goes.
- `updated` takes the later date.
- A new dated line stands in the order that the kind declares, after the lines with the same date. Another new line follows the line that it follows on the other side.
- A line is known by its whole text. When both sides took the same line away, their new lines in that section can be two versions of it. A new line counts as one when it has the same date or at least half of the words, and without such a line every new one counts. In another section, to which the line can have moved, more than half of the words must be the same, also when only one side changed that section. There, a new line does not count when it is at least as much like a line that its own side took out of that section. When the versions differ, they are a question. A proposal is left to [the answers of the owner](#proposals-in-a-merge).
- A field or a text that both sides changed differently is a question.
- `kuma` names each page that it joined, so that Claude reads it and asks the owner when two lines contradict each other.

A file is one question as a whole when both sides changed it and one of these is true:

- One side deleted it.
- One side deleted it and made another file under its name, because a line about the old one must not land in the other.
- Git finds a conflict in it, and it is a kind file, `.kuma.toml` or another file that is not a page. When git joins such a file cleanly, there is no question.

The same holds when a check in [Proposals in a merge](#proposals-in-a-merge) stops and no question about a part settles it.
`kuma` also looks for questions in a file that git joined cleanly, because git joins an edit and a deletion of one line when other lines stand between them. Without a question, the file stays as git made it.
Two raw files with one name that no item names are no question, because an answer would lose one of them. No save makes such a file.

### Settling a question

`kuma sync` prints a key, the file, the part and both versions of each question. `--this <key>` keeps the version of this machine and `--other <key>` that of the other one.

- A question also says when one machine saved the owner's yes to a proposal and the other the no, and which machine forgot something in a save that changed the file, or deleted the file in a save without a "forget this", or made another file under its name. This holds also when the new file is the shared one and an answer on the other machine kept the old one. Claude then needs no git command to find it. An answer that only one machine saved is not named.
- An answer chooses between two saved versions, so it cannot invent a third one. A correction is a save afterward.
- The key is made from the file, the part and both versions, so an answer never takes a text that Claude has not seen.
- The answers wait in `kuma/answers` in the git folder until the push. They hold only as long as both machines share the same last commit. A command with an answer to no question stores none of its answers. `kuma` also deletes them when the joined files break a rule, so that Claude can answer otherwise.
- A version is not printed when its file holds a secret or hidden characters, or when that check did not run or read other bytes.
- Every check of a merge runs on the result. An answer replaces the checks of the proposals and the facts for the lines that its question showed, but nothing that a machine forgot can come back.
- When both machines forgot something in one file, each version is shown and kept without the lines that the other one forgot. When both versions are then the same, there is no question. When one machine forgot the whole page, only its deletion settles the question. An answer is also refused when its version holds the words of a forgotten line under another date or in a code block. Then choose the other version, or take the line out in a save and run `kuma sync` again.
- When one machine holds the owner's yes and the other the no, the answer that stays becomes a [trailer](format.md#what-a-commit-records) of the merge commit, unless a yes stays for one proposal of the item and a no for another. A yes stays when the joined file states the proposal, and otherwise a no. Where one of the three versions holds the same words on two dates, or the yes reworded the proposal, the answers to the questions that replace the line decide.

### Correcting joined files

Two saves can each keep every rule and break one together. A page passes its size limit, or a new link names an item that the other machine deleted.
The file with the error can be one that this side does not hold, so no save on this machine reaches it.

`kuma sync --correct` moves the store folder to the merge and pushes nothing (D-51). Claude corrects the files there, and the next save checks and pushes.

- It holds back every push until the joined files pass. A merge commit that is not on the remote marks this state, so no file has to remember it. Before the push, `kuma` checks each file that differs from a side of such a merge again.
- It does so only for an error that a save can correct. A question, a proposal or a forgotten line that would come back, a secret and hidden characters stop the merge as before.
- When the other machine pushes meanwhile, the next pull joins its saves too, and the check still covers the files of the first merge.
- `kuma start` says that joined files wait.

### Proposals in a merge

This check runs on every merge, because git can join two changes cleanly and still lose an answer.
A line or an item waits when its mark or its `status` is `proposed` or `set-aside`.
A line is known by its file and its whole text without the mark, with the date and the source. Equal lines in one file count once.

The merge stops when one of these is true, and `kuma sync` then asks about each file that the message names:

- **A proposal is lost or comes back.** The result must hold a mark that both sides hold or that one side added, and not one that a side took away. An item that a side deleted answers nothing here, also with a `--no`, so a line of it that the other side moved away waits again. A line that one side moved to another file is the same line there, so the answer of the other side counts for it.
- **A fact would come back.** One side took a dated line away or changed its words, and the other side moved it to another file, or gave it a new date. The same words that a side adds on another date are another fact. The plain text of a page is not compared here.
- **A fact would go away.** Both sides removed a duplicate, each from another page, so the result holds the words nowhere.
- **A yes meets a no.** The last answer of one side to a proposal of the ancestor is a `Yes:`, and that of the other is a `No:`. A trailer names only the item, so the answer belongs to each proposal that its commit took away. A proposal that waits again has no answer. After an earlier merge, the answer that the merge kept counts, as its trailer or else its text shows. A yes and a no for two different proposals of one item stop nothing.
- **A forgotten line can come back.** A "forget this" of one side changed a file, other than `erased.md`, that the other side changed too, also when that change has nothing to do with the forgotten text. A new file that only shares its name with one of the other side does not count (D-50). The same holds for a file of the result with a dated line that the "forget this" took away and that the last commit of that side does not hold there. For this comparison the date and the mark do not count.
- **Another forgotten text can come back.** A file of the result holds a plain line, a `title` or a `summary` that the "forget this" took away and that the last commit of that side holds in no file. The three are compared with each other, and the marker of a list item, a task or a quote does not count. Headings, other fields and lines with only links are left out, because many items hold the same ones.

The merge does not ask again for an answer that a save of either machine needed. A commit that skipped `kuma save`, or that an earlier version made, can therefore bring a fact without an answer.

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

- The lock orders the saves but cannot separate two sessions' edits to one file, so the first save carries both edits. The merge (D-36) joins commits, not two edits in one working folder. This is accepted for the first version.
- The other machine does not see that a conflict waits, and can contradict an answer that waits.
- When both sides replace the same item, both new items stay `current`, and `kuma check` does not name them. The question of the merge shows only the two paths in `replaced_by`.
- A clean merge can hold an unmarked line twice, and `kuma` does not notice. This includes a check that both sides moved to different days.
- An answer that the owner gave with a plain `git commit` carries no trailer, so a merge does not see it as a yes against a no. A merge also misses one when a side first moved the line to another item.
- `kuma` cannot tell that a line says something forgotten in other words, and does not see a forgotten sentence inside a longer line or broken over two lines. It compares a dated line only with dated lines. A short forgotten line, such as "None.", stops a merge when the other machine writes the same one.
- A plain `git commit` in the store that starts in the instant in which a save moves the branch can take the saved text back, because git reads the branch and the index before it takes its lock. The git history keeps the text. A second `kuma save` does not have this fault, because the saves wait for each other.
- A link that one machine adds to a page can lead to another subject, because the other machine deleted that page and made one about something else under its name. `kuma` does not notice.
- The undo of a move can disturb another git command that holds `index.lock` at that moment.
- On Windows, a git command does not hold the lock of a `kuma` that was killed. When the next command undoes the move while that git command still runs, a later save can take back a change of the other machine; the git history keeps it.
- The oldest git version that has every option of the merge is not known.
