# Kuma: architecture

Kuma stores what a person, the owner, tells Claude or hands over, and finds it again in a later session.
It keeps this as markdown files in a git repository, called the store.
The `kuma` program creates, checks and saves the items in the store.

This page shows the parts of Kuma and how they work together. Two pages hold the details:

- [The format of a store](format.md): the kinds, the fields, the dated lines and the links.
- [Saving and joining](sync.md): git, the pull, the push and the rules of a join.

Each decision has an entry `D-NN` with its reason in [Decisions](decisions.md).
Open questions are GitHub issues of this repository.
[Security](security.md) states what the store must not hold, what Kuma trusts and what it does not protect.
The [first-build plan](plans/2026-12-21-first-build.md) holds the parts of the design that the code does not have.

## Goal

One memory for everything the owner does with one Claude account: programming, research, planning, mail, calendar, documents and personal decisions.
Claude reads it, writes to it and navigates it.
The owner works through the conversation and does not need to open the files.
Claude runs `kuma`. The owner talks, answers yes or no, and types no `kuma` command in daily use (D-21).

### Non-goals

- Kuma does not look something up on every message, because that spends context on turns that need no memory (D-12).
- Kuma runs nothing in the background, because background sync fails without anyone seeing it (D-15).
- Kuma does not erase text from the git history, because a rewrite needs a forced push and breaks every other clone (D-14).

## Parts

| Part | What it is |
|---|---|
| The program | The `kuma` command, written in Rust, in a public repository under Apache-2.0. It holds no one's memory. |
| The store | One private git repository per owner, made by `kuma init`. It holds the items and the kinds, and its git history holds every change and every answer of the owner. |
| The plugin | The folder `plugin/` of the program's repository: a skill and the hooks for Claude Code. `.claude-plugin/marketplace.json` lists it, so that Claude Code can install it from the repository. |

The program and the store are separate repositories, so that the program can be shared and a store never is (D-01).

### Where things are

| Path | Content |
|---|---|
| `~/.local/share/kuma` | The default store, in the XDG data folder. `XDG_DATA_HOME` moves it. |
| `~/.config/kuma/config.toml` | The settings of one machine: `store`, the absolute path of the store, and `look_for_releases`, which `false` turns off. `XDG_CONFIG_HOME` moves it. |

`kuma` looks for the store in this order: the `--store` option, the `KUMA_STORE` variable, the settings file, the default path.
A `KUMA_STORE` that names a missing folder is an error.
A folder without `.kuma.toml` is not a store.

### Commands

[The command page](commands.md) holds every command with its options and examples, and the exit codes.
It is the help of the program: `just commands` writes it, and a test fails when the two differ.
These points give a reason, or lead to the part that describes a command:

- `kuma init` refuses a folder that is a store and points to `kuma use`.
- `kuma init` builds a new store in a folder `.kuma-init-…` beside its place and moves it there when it is complete, so a stopped `kuma init` leaves no half store. It can leave that folder, which can be deleted, or a store that lacks only its first commit, which the next `kuma init` makes. In an empty folder that exists, `kuma init` writes directly.
- `kuma use` refuses a shallow clone, because the answers of the owner stand in the whole history.
- `kuma use` refuses a folder without a git repository of its own, because the hook would land in the repository around it. It also refuses a folder that `git worktree add` made, because that folder shares its git settings with the store.
- `kuma list` refuses a kind or a status that does not exist, because an empty list would say that Kuma holds nothing.
- `kuma new` creates an item also when a page has the same title or alias, because two people can share a name.
- These commands have a section of their own: [`kuma sync`](sync.md#joining-saves), [`kuma links`](format.md#links), [`kuma new` with a file or a web page](format.md#raw-files), [`kuma health`](#the-health-check), [`kuma start`](#the-start-of-a-session) and [`kuma view`](#the-view).

`kuma --help` shows the commands in groups.
The first group is for a person who looks at the store or sets Kuma up: `view`, `init`, `use`, `path` and `version`.
Claude runs the others (D-21).
D-55 says why the commands are flat and what an option is called.

## The code

Kuma is one Rust package.
`src/main.rs` reads the command line and starts the command, both with the library behind `src/lib.rs`, and `src/cli.rs` holds the commands, their options and their help.

| Folder | Its job |
|---|---|
| `src/commands/` | Holds one file per command, and is the only part that prints, apart from the help; `init`, `use` and `path` share `init.rs` |
| `src/sync/` | Fetches the saves of other machines, joins them and pushes |
| `src/view/` | Makes the page of the whole store for the browser |
| `src/check/` | Says whether the files are valid, whether a change needs the owner's yes, and what is worth a look |
| `src/store/` | Finds the store, runs git, locks, commits, and moves the folder to other commits |
| `src/page/` | Reads a file of the store: its place, fields, text, dated lines and kind. It also holds the default kinds, and reads the text of a web page |

Each folder uses only the ones below it in this table (D-60, D-69).
`src/release.rs` looks for a newer release with the help of `store`, and `src/text.rs` holds small helpers for text.

| Job | Files |
|---|---|
| Find, open and create a store | `store/location.rs` finds and opens it, and `store/create.rs` creates it; `store/setup.rs` prepares its git repository, `page/files.rs` says where each file belongs, and `page/defaults.rs` holds the default kinds |
| Read an item | `page/document.rs` reads a file once; `page/front_matter.rs` reads the fields, `page/body.rs` the items, links and headings that the rules count, `page/blocks.rs` the text as a reader sees it, `page/line.rs` the dated lines, `page/relation.rs` the relations and `page/kinds/read.rs` the kinds; `page/kinds.rs` says what a kind is, `page/kinds/template.rs` checks its template, and `page/kind.rs` holds the values that every kind shares; `page/link.rs` is the one place that turns a link or a path into the path from the root of the store |
| Check a store | `store/files.rs` reads the files once, from the folder or from git; `check.rs` runs the rules, and `check/rules.rs` holds most of them and opens no file and starts no program; `page/finding.rs` holds the code of each rule, `check/linked.rs` checks the links of a topic page, `check/relations.rs` the sections of relations, the first line of a history item and the relations that a save takes away, `page/hidden.rs` finds hidden characters, and `check/never.rs` finds secrets with `check/betterleaks.rs`, which starts the `betterleaks` command |
| Save | `commands/save.rs`; `commands/hook.rs` runs the same checks before a plain `git commit`; `commands/stamp.rs` writes the times of the items that changed; `check/change.rs` holds what the checks say about a change, `check/compare.rs` reads a version of a file and compares two, `check/answers.rs` checks the answers that a save names, and `check/words.rs` finds the words of the facts in the text outside the dated lines |
| Join saves | `sync/pull.rs` holds the pull and the push, and hands the versions of the files to `sync/join.rs`, which joins the files of a store; `sync/lines.rs` holds the six rules for the lines of a page, `sync/rename.rs` gives a new source another name, and `page/parts.rs` takes a page apart, puts dated lines in order and writes the page |
| Look for what is worth a look | `check/health.rs` |
| Create an item | `commands/new.rs`; in `commands/new/`, `name.rs` makes the file name, `template.rs` fills the template and `handed.rs` reads the file or the web page that a source keeps; `page/web_page.rs` reads the text of a web page |
| Print the lines of items | `commands/items.rs`, which `list`, `links`, `start` and `new` share |
| Print what several commands say | `commands/output.rs` |
| Start a session | `commands/start.rs` writes the text, and `sync/refresh.rs` looks for new saves before it |
| Remind Claude to save | `commands/remind.rs` answers the hook that runs after Claude wrote a note of its own |
| Show the store in the browser | `commands/view.rs` writes and opens the page; `view.rs` gathers the items, the links and what waits, `view/html.rs` turns the text of an item into safe HTML, `view/reasons.rs` finds the reason for each link, `view/map.rs` makes the clusters with their names and gives each item its place, with `view/clusters.rs` for the groups and `view/layout.rs` for the places, `view/word.rs` finds the few words under the name of a person, `view/answer.rs` writes the sentence that says yes, and `view/page.rs` puts the file together; `view/view.html` and `view/view.css` are the page itself, `view/stars.js` draws the map, with `view/graph.js` for the stars and links from the data and `view/lights.js` for the drawing with WebGL, `view/home.js` holds what stands on it, `view/item.js` holds the page of an item with the cards around it, `view/ties.js` draws the lines between them, and `view/view.js` holds the list and the search; `check/waiting.rs` says what waits on an item, also for `kuma start`; `store/copy.rs` writes the file, deletes the one before and notes the commit that was shown |
| Work with git and the folder | `store/git.rs` runs git and reads commits, `store/lock.rs` holds the locks, `store/snapshot.rs` holds the named files of a save as git stores them, `store/private.rs` makes the temporary folders for the copies, `store/commit.rs` makes a commit, and `store/folder.rs` moves the folder to other commits and undoes a move that stopped |
| Run other programs | `check/rumdl.rs` and `check/betterleaks.rs`; `store/unattended.rs` runs a command with a time limit |

The paths in this table start at `src/`.

`build.rs` puts the commit into the version.

## The start of a session

`kuma start` prints two parts, and a hook of Claude Code can run each:

| Part | Content |
|---|---|
| `core` | The path of the store, the advice to load the skill again after a compaction, what needs attention, the forgotten topics in `erased.md`, and the core, which is `hot.md`; see [The store](format.md#the-store). |
| `index` | Each kind with its what and when, the number of items of each kind that is no page, and the title, the aliases, the path and the description of each page that is not `deprecated` or `rejected`. |

- The text shows the last commit and not the files on disk, so an edit that waits for the owner's yes reads as a fact in no other session.
- What needs attention is the [checks](format.md#check-again) whose day has come, the proposals that wait for the owner, the files that are not saved, the commits that are not pushed, the files that `kuma` cannot read, and a [health check](#the-health-check) that is due. The text tells Claude to save such files only when they are its own, because another session may be at work on them.
- Claude Code passes on at most 10,000 characters of each hook ([Claude Code, hooks](https://code.claude.com/docs/en/hooks)). `kuma` cuts a longer part at a line, and the first line then tells Claude what to read. The forgotten topics take at most 3,000 of them, and the core comes last, so a long core loses its end and nothing else.
- A description shows at most 200 characters. When the descriptions do not fit, `kuma` cuts all of them at one shorter length, the longest of 190, 180 and so on down to 20 that fits. When 20 do not fit either, all of them are left out before any title.
- An item with `x-kuma-origin: external` that is not `stable` is only counted, because somebody else wrote its title, which also gives its path, and every session reads this text. A kind without a status has nothing to confirm, so its pages show.
- The exit code is always 0, and a problem is part of the text, because Claude sees nothing of a hook that fails.
- The command first looks for saves of other machines (D-48). When only the remote has new commits, it moves the store folder there as [a pull](sync.md#joining-saves) does, and the text shows the result. It commits, joins and pushes nothing, and it stays before a `store_format` that this `kuma` does not have.
- The text says how many files another machine changed and tells Claude to read a page again before it relies on it. It names a changed core, kind or store file, because each counts in every session. It names no other file of the move.
- `kuma` writes these news to the git folder before the move, and deletes them after the core printed them. So a stopped hook loses none. News of a commit that the store does not hold do not count.
- The never rules run after the move, and the news then say what they found. Until then, and above 200 changed files, 10 MiB of changes or a store of 200 MiB, the news say to run `kuma check`. So a check that is too slow for the hook is not repeated by the next start.
- A fetch that needs more than its 3 seconds brings nothing, so a large save of another machine comes with `kuma sync` or the next save that changes something, which [waits as long as data flows](sync.md#storage-and-git). The text also names each file that [the undo of a stopped move](sync.md#a-crash) set aside.
- When the look brings nothing for a reason that the owner can act on, the text gives that reason in at most 300 characters: this machine has commits that are not joined, an unsaved edit is in the way, another `kuma` command is at work, or the fetch failed. The rest of the text is then the last commit of this machine.
- The fetch gets 3 seconds and runs apart from the terminal, so that it cannot take what the owner types. `kuma` asks git and ssh for no password prompt; an ssh command of the owner keeps its own options. The two hooks run at the same time, so the second one waits up to 5 seconds for [the lock](sync.md#a-crash) and takes over the result of the first. A save waits as long. The wait and the fetch take at most 7 seconds together.
- When a newer release of `kuma` exists, the text names it with the commands of the update, and tells Claude to offer it. `kuma` looks once a day for each store, for at most 3 seconds and at the same time as the fetch, and keeps the day and the newest release in the git folder of the store. A look that fails says nothing (D-52).
- The look for saves changes nothing for a store without a remote, and a session that runs on sees the saves of other machines only when it saves or after a compaction.

## The health check

Claude checks the whole store now and then, because a rule that reads one save cannot see that two pages contradict each other (D-45).
`kuma health` prints what Claude starts from, and changes nothing:

- [linked text](format.md#linked-text) that rests on an item which another one replaced, unless the same text links to the other one too;
- a proposal that has waited for 30 days;
- two pages of one kind that share a title or an alias;
- each item that changed since the last check, or every item when there was none. The core counts as one.

The command and the check follow these rules:

- `kuma health` reads the last commit, because an edit that nobody saved can belong to another session. It takes the day of a proposal from git too, because the date of a line can be older than the line.
- Only a count shows for the sources that no other item uses, because that is no error.
- No line repeats a text of the store, because a commit by hand can hold a secret that `kuma check` never refused.
- Each line is a hint, so the command exits 0 also when it finds something. Two people can share a name. Such a line shows at each check.
- Claude then reads the items that changed and the ones that they link to or that link to them. It corrects links and linked text by itself, and asks the owner about every fact.
- `kuma save --health-done <commit>` records the finished check, also when nothing changed. It names the commit that `kuma health` read and printed, because another session or machine can save something while Claude reads. The next check starts from the commits that this one did not read, so it also names the pages that Claude corrected in this one.
- `kuma start core` says that a check is due after 10 new items, or after 30 days in which an item changed, and not in the 7 days after a check. These numbers have no measured values behind them.

## The view

`kuma view` writes the whole store as one HTML file into the temporary folder and opens it (D-33, D-69).
The file is a copy to look at. Nobody can change the store through it.

- The page shows the last commit, after the look for saves of other machines that `kuma start` makes too. When newer saves can be missing, a notice on every screen says why until somebody closes it. The news still wait for the next `kuma start`.
- Rust calculates everything, and small scripts draw it. The page needs no server, no library and no network.
- The home is a map of stars (D-71). The owner stands in the middle, an item is a star, and items that are linked more to each other than to the rest stand together as a cluster. A deprecated or rejected item, one from outside that the owner has not confirmed, a history item and one of an unknown kind have no star, and the list still holds them. Kuma finds the clusters from the links at each run, and the title of the item that links with at least half of a cluster is its name. Without such an item, the two titles with the most links are the name.
- At first the map names the owner and the clusters only. A click on a cluster flies to it, a closer view names more items, and Esc or "Home" flies back. Pointing at a star shows its name, its links and their reasons, and a click opens its page.
- The stars and the names stand still. A soft light runs along one link after the other, and along the line of a card that the mouse is on.
- Links of the core page make no cluster. Each of them is a line of the owner. The owner also has a line to each project, because a project is something that the owner works on, and to each person whose page says so: the first thing that a line in its first dated section says names the owner. What follows a comma, a dash or another such sign does not count, because it can be about somebody else. The name has to stand as the core page holds it, so "Ivana" does not name Ivan. People outside every cluster stand near the owner, and all other items outside stand together by kind.
- In a window narrower than 64rem, or without WebGL 2, the list is the home. The page is dark only. Nothing moves by itself when the system asks for less motion.
- "Wander" opens an item beside the one that is open, and shows none twice until all have come. "History" lights the stars in the order in which their items were made. Its strip has one bar for each day in which something was saved, or for each such week, month or year when there are more than 60 bars, and shows the items of one period.
- An item is new when it changed since the commit that the last view on this machine showed. The git folder holds that commit in `kuma/seen`.
- A list shows every item, with a search, a tab for each kind and filters. The numbers of the tabs follow the search and the filters. In a wide window it stands beside the map, where the items of the list stay bright. The search finds typed words only, in the title and the aliases first, then in the description and the tags, then in the text. Case and accents do not count, and the raw files of sources are not searched.
- The page of an item stands between cards of the items that it links to and those that link to it, grouped by kind, each with [the reason for the link](format.md#links). A card also says when its item is replaced, rejected or waits for a yes, and when the commitment that links it is done or dropped. A reason that still holds comes before a settled one. A line joins each card with the page, at the link when the page shows it. When a side has no room for all cards, the rest opens as a list.
- A link to a raw file opens it when it is a PDF, a plain text or a picture (D-74). It opens the file in the store, not a copy in the page. On the page of a source, a button also copies the path of its raw file, whatever its type.
- What waits for the owner's yes has one row for each note, so the number is the one of `kuma start`. On the page of the item, a button beside a line in a list of dated lines copies a sentence with the answer for Claude. The sentence leaves out hidden characters of the note and cuts it after 300. Claude reads the page again and saves the answer, because the file can be older than the store.
- An item with `x-kuma-origin: external` that is not `stable`, and a `rejected` one, are left out of the list until a filter, or the list of what stands beside an item, asks for them. Of such an item from outside, the list and the cards show only the title, and its page has no button for a yes.
- The next `kuma view` deletes the file before it. So does a save or a pull that adds to `erased.md`, because the file still holds the forgotten text.

## The plugin

- Two `SessionStart` hooks run `kuma start core` and `kuma start index`. They have no matcher, so they also run when a session resumes and after a compaction.
- After Claude wrote or changed a note of its own, a `PostToolUse` hook runs `kuma hook own-note`, which reminds Claude to save a decision or another lasting statement in it to Kuma too (D-72). Claude Code starts it only for a file in `.claude/projects/<project>/memory/`. It says nothing for the index `MEMORY.md`, for a subagent, or without a store.
- A hook names the command and its arguments apart, so no shell takes part and the same file works on every system. It stops after 10 seconds, because the first message of the owner waits for it.
- The skill `memory` holds the rules for looking up, saving, changing a fact, answering proposals and wrapping up. Its description is in every session and the rest loads when Claude uses it, so the description names the occasions.
- The folder `references/` of the skill holds one file for each rarer task, such as taking in a file or forgetting something. The skill names the task of each, and Claude reads the file when that task starts (D-64).
- Claude saves during the session, because a session can end at any time and Claude cannot act after its end. No hook saves anything; the start of a session only brings in saves of other machines (D-48).
- The plugin sets no permission, because Claude Code gives a plugin no way to set one for a whole session; the README lists the lines that the owner adds. The skill names no `allowed-tools` either, because Claude Code then asks before it loads the skill.
- `plugin.json` has no `version`, so that Claude Code takes each commit as an update ([Claude Code, versions and updates](https://code.claude.com/docs/en/plugins/loading#versions-and-updates)).
- A subagent gets no text from the hooks, so the main session gives it the facts and saves.

## Checks

Two checks guard a save (D-16).
`kuma save` runs them itself (D-57), and the pre-commit hook of the store runs the same checks on a plain `git commit`.
`kuma init` and `kuma use` set `core.hooksPath` in the store's own git settings, so a global hooks folder does not hide the hook.

| Check | Covers |
|---|---|
| rumdl | The form of the markdown, and that every relative link in a body points to an existing file, in the files that the save or the commit changes. It skips `sources/`, because raw material stays byte for byte. |
| `kuma check` | The field block, the fields and values of the kind, the status against `superseded_by` and the section "Replaces", the `##` headings, the folder and the file name, paths in fields, relations, the front page, dated lines with their sources and dated sections, links on a page, the links of linked text, links in double-bracket form, the never rules, hidden characters, raw files, links in the notes of a source, and the size limits. |

- `rumdl fmt` may rewrite spacing only. Some of its other fixes change meaning: a paragraph that starts with `#52` becomes a heading. Every other finding is fixed by hand.
- `rumdl check` is the gate, because `rumdl fmt` exits 0 with findings left.
- `kuma` calls the `rumdl` command and not its Rust library, because rumdl's stability policy covers the command only. It passes `--no-code-block-tools`, because the `.rumdl.toml` of a store can name commands for rumdl to run, and it sets the output format, because `kuma` reads the findings from the output.
- `rumdl` reads no symlink, and no file in a folder that is a symlink, because `rumdl fmt` would rewrite a file outside the store.
- Each rule of `kuma check` has a code, such as `K003`. A code never changes meaning. The codes are defined in `src/page/finding.rs`.
- Paths in fields, relations, two stable versions of one item, the sources of dated lines, the links of linked text and the links between source items and raw files are checked in the whole store, because a change to one file breaks them in files that did not change. A save also checks the links on every page to a file that it deletes, and a pull those to a file that either machine deleted. Any other dead link on a page that did not change stops no save, except in linked text and in the notes of a source, and `kuma check` reports it. The other rules run on the changed files, with two exceptions. A save that changes a kind file checks every item of that kind. A save that changes the never rules checks the whole store.
- A page holds at most 500 lines and 40,000 characters, and the core at most 200 lines (D-17).
- A page past the limit gets a K012 finding, which asks for its oldest lines to move to a history item. Claude makes that item and moves the lines, and `kuma save` checks that no line is lost (D-28).

## Known weak points

The limits of the protection are in [Security](security.md#what-kuma-does-not-protect).
The pages on [the format](format.md#known-weak-points) and on [saving](sync.md#known-weak-points) list their own.

- No study compares these choices for a store that an agent maintains for one person.
- In a store of 10,000 pages, the text of `kuma start` takes more than 6 seconds. With a slow fetch and a check, the hook can then pass its 10 seconds, and that session starts without the core. The next start tells the news.
- Each fetch that `kuma start` stops can leave the part that it downloaded, a file `tmp_pack_*`, in the git folder of the store. On a slow connection these files add up until a save fetches.
- When something ends `kuma start` while it fetches, that fetch and its ssh run on until they end by themselves. They hold no lock.
