# Changelog

This file lists the changes that a user of `kuma` sees.
The format is [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `kuma init` creates a store with the default kinds, and `kuma use` points the settings at an existing one. Both install a pre-commit hook. A new store leaves the settings of Obsidian and `.DS_Store` out of its saves.
- `kuma path` prints the path of the store.
- `kuma view` opens the whole store in the browser: a map with clusters that Kuma finds from the links, a list with a search, each page with its links and their reasons, the history, and what waits for your yes. A card says when something is replaced, done or dropped. Allow `Bash(kuma view *)` in Claude Code.
- `kuma kinds` prints the kinds, `kuma new` creates an item from its template and names a page that has the same title or alias, and `kuma list` prints all items with their descriptions.
- `kuma new source --file <path>` copies a file of any type, up to 50 MiB and not empty, unchanged into the store, beside an item that names it.
- `kuma new source --web-page <path>` keeps the text of a web page that Claude downloaded, without its code. A raised number stays apart, as in `10^6`, struck text stands in `~~`, and a list keeps its numbers.
- A source item holds notes of Claude beside its raw file, and names the source that replaces it. A store made earlier needs revision 3 of the kind `source`, which `kuma kinds` reports.
- A dated line can end in `claimed`, which says that its source says so. It needs no answer and is never a fact.
- `kuma save` refuses other words in a fact, such as a dated line, a decision or the purpose of a project, unless `--yes` names the file.
- `kuma check` finds a link in the notes of a source that names no file (K027).
- `kuma check` checks the items against Kuma's rules, and finds the keys and tokens of known services, also in hidden files.
- `kuma check` finds hidden characters, which can carry an instruction that you do not see (K026). They refuse a page and only warn in a file that you handed over.
- `kuma save` formats, checks and commits the named files, then pulls and pushes.
- `kuma save --loosen` saves a change that loosens the rules for secrets; without it, `kuma save` and the hook refuse one. Write `--loosen` for `--confirm` in the `ask` line of your Claude Code settings.
- Claude writes about you by your first name when the core page `hot.md` gives your name, and otherwise as "the owner". `kuma init --name Sam` writes the name there.
- The plugin keeps the instructions for rarer tasks in files of their own. Allow `Read(~/.claude/plugins/cache/kuma/**)` in Claude Code, or it asks before it reads one.
- `kuma --help` shows the commands in groups, and the help of each command holds an example. `docs/commands.md` holds all of it.
- `kuma save` joins your saves with those on the remote, line by line where both changed one page, checks the result and pushes. `kuma sync` does the same without a save. Allow `Bash(kuma sync *)` in Claude Code.
- When two saves changed one thing, both versions stay on the page, and `unsettled.md` in the store names it. `kuma start` says how many lines wait. Update `kuma` on every machine first.
- Two new pages with one name become one page. A new source that has the name of another machine's source gets the next free name, and the links to it follow.
- Joined files that break a rule are pushed and printed, and a later save corrects them. A secret or hidden characters stop the join.
- `kuma save` is not refused for an old fault in a file that the save leaves alone.
- `kuma save` records your answers to proposals. It refuses to turn a proposal into a fact, or to delete one, without an answer; "forget this" needs none.
- `kuma save` asks for your yes to a new fact that Claude inferred or took from outside.
- `kuma save` asks for your yes before a rejected or deprecated item is stable again.
- A dated line takes an address such as `<https://example.com/page>` as its source.
- `kuma check` refuses a `##` heading that the kind does not declare (K029). Correct the heading, or add the section to the kind.
- `kuma check` refuses a deprecated item that does not name its replacement, and two stable versions of one item (K030).
- `kuma check` refuses `superseded_by` in an item without `status: deprecated` (K030).
- `kuma check` finds a link on a page that names no file (K032). Correct such links in an existing store; the next save of the page needs it.
- `kuma save` refuses to delete a file while a page links to it. Update `kuma` on every machine, because an older one can still push such a page.
- A refused save that misses a file names the new files that you did not save.
- `kuma check <path>` reads the path from the store root, as `kuma save` and `kuma links` do.
- `kuma save` takes only the files that you name: it refuses a deleted folder, and reads no pattern in a name.
- `kuma save` gives up on an open connection that stays silent for a minute. The commit stays, and the next save tries again.
- `kuma save` asks for your yes to new words in an item of a kind without pages and without a status, such as your own kind for recipes.
- `kuma new` refuses a field that is given twice. Write a list as one value, such as `aliases=[Al, Bo]`.
- `kuma sync` and `kuma save` pull no newer store format, and say that this machine needs a newer `kuma`.
- `kuma save` commits what it checked. It stops when another git command makes a commit meanwhile, or has a merge open.
- Joining two saves loses no line in four rare cases, such as a page that was deleted and made again under its name.
- `kuma check` finds text below a nested list in a history item (K021), and a link without a text in linked text (K028).
- A claim can name any topic page as its source, also one of a kind that you made.
- `kuma check` accepts a link to a folder in the notes of a source, as on a page.
- `kuma save` puts the dated lines of a page in order, by the date of each line. Lines of one day keep their order.
- `kuma new` writes every accented Latin letter plainly in a file name, such as `lukasz-skoda`.
- `kuma use` refuses a folder without a git repository of its own, and one that `git worktree add` made.
- `kuma list` refuses a kind or a status that does not exist, and names the ones that do.
- `kuma check` finds a dated line whose source names no file (K025). Correct or delete such lines.
- A topic page explains its topic in text that links to its sources (K028), and Claude writes it without your answer. A store made earlier needs revision 2 of the kind `concept`, and every machine needs this `kuma` first.
- A line that is no longer true moves to "Earlier" on the page of a person or a project. A store made earlier needs revision 2 of both kinds.
- Only you can open the temporary copies that `kuma` makes for its checks, also on a machine with several accounts.
- `kuma save` says how many statements went away, got other words or got a mark under your yes or a "forget this", and names each file that it deleted.
- `kuma save` prints the lines beside a new one, and each source that left a topic page.
- `kuma links` prints what points to an item and what it points to.
- `kuma start` prints what Claude reads when a session starts: the core, what needs attention, the kinds and the pages with their descriptions. It only counts items from outside that you have not confirmed.
- A session starts with the newest saves of your other machines, or says why they can be missing and what to do, such as `kuma sync`.
- When Claude writes into its own notes, the plugin reminds it to save a decision in them to Kuma too. Update `kuma` before the plugin.
- A Claude Code plugin gives every session the memory and tells Claude how to use it. The README lists the permissions to add.
- `kuma start` says when a check is due that you asked for, such as a price in March. A store made earlier needs revision 3 of `person`, `project` and `concept`, and every machine this `kuma` first.
- `kuma health` prints what to look at in the whole store and what changed since the last check, which `kuma save --health-done` records. Allow `Bash(kuma health *)`.
- Claude asks about an open proposal at most once in a session, and only when it fits the work.
- Claude saves a changed order of a project's steps on the page of the project, also when its own notes or a plan file hold it.
- Claude works each new thing into the pages that it matters for, names what contradicts, and saves a good answer as a topic page or as part of one.
- `kuma --version` names the commit of the build, and `kuma version` also says whether a newer release exists.
- Claude says at the start of a session when a newer release exists, and offers the update. `look_for_releases = false` in the settings turns it off.
- Each release has finished programs for Linux, macOS and Windows, so an installation needs no Rust.
- `kuma` runs on Linux, macOS and Windows. A store made earlier needs the `.gitattributes` that `kuma init` writes.
- A store follows the [Open Knowledge Format](https://okf.md/) 0.3, so other programs can read it. This `kuma` refuses a store of format 1; keep the older `kuma` for such a store.
- Fields and statuses have other names: `description`, `resource` and `superseded_by`, and `draft`, `stable` and `deprecated`. `verified` says who confirmed an item.
- `kuma new` takes `--description` where it took `--summary`.
- Relations such as "Rests on", "Replaces" and "Project" are links in the text, each with room for its reason (K033). A reason needs your yes, also when its link leads to another file.
- `kuma save` prints each relation that it takes away.
- `kuma save` writes when the text of an item last changed (`generated`) and when you confirmed it (`verified`).
- An item can hold `tags`, `sources` and `stale_after`. `kuma start` counts an item as due from the day in `stale_after`.
- A field that only Kuma knows starts with `x-kuma-`, such as `x-kuma-aliases` (K014). A field of another program stays.
- `sources` takes the place of `location` and `author` on a source. Write `kuma new source --field sources=<address>`.
- The source of a dated line is a link to the source item, and no longer the path of its raw file (K009).
- Joining two saves keeps a link on one page when the other side removes the same link from another page.
- `kuma links` also prints the text around each link, which says why two items belong together.
- `kuma new --field rests_on=[facts/size.md]` writes such links with the title of each item.
- A dated line links to an item that is its source, as in `[Letter](../sources/2026-12-20-letter.md)` (K009).
- A relation or a reason that you add on one machine takes back no yes that you gave on another.
- When two machines each write a link in a section for one, `unsettled.md` names it.
- `kuma init` writes `index.md`, which tells another reader what the store holds. No item is named `index.md` or `log.md`, and no kind `index` or `log`.

[Unreleased]: https://github.com/mmedum/kuma/commits/main
