# Changelog

This file lists the changes that a user of `kuma` sees.
The format is [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `kuma init` creates a store with the default kinds, and `kuma use` points the settings at an existing one. Both install a pre-commit hook.
- `kuma path` prints the path of the store, and `kuma edit` pulls and opens it in your editor.
- `kuma kinds` prints the kinds, `kuma new` creates an item from its template and names a page that has the same title or alias, and `kuma list` prints all items with their summaries.
- `kuma new source --file <path>` copies a file of any type, up to 50 MiB, unchanged into the store, beside an item that names it.
- `kuma new source --web-page <path>` keeps the text of a web page that Claude downloaded, without its code. A raised number stays apart, as in `10^6`.
- A source item holds notes of Claude beside its raw file, and names the source that replaces it. A store made earlier needs revision 3 of the kind `source`, which `kuma kinds` reports.
- `kuma save` prints each quote, date and number that the named source does not hold. It refuses nothing. Install `pdftotext` to compare PDF files too.
- A dated line can end in `claimed`, which says that its source says so. It needs no answer and is never a fact.
- `kuma save` refuses other words in a fact, such as a dated line, a decision or the purpose of a project, unless `--yes` names the file.
- `kuma check` finds a link in the notes of a source that names no file (K027).
- `kuma check` checks the items against Kuma's rules, and finds secrets, also in hidden files.
- `kuma check` finds hidden characters, which can carry an instruction that you do not see (K026). They refuse a page and only warn in a file that you handed over.
- `kuma save` formats, checks and commits the named files, then pulls and pushes.
- `kuma save --loosen` saves a change that loosens the rules for secrets; without it, `kuma save` and the hook refuse one. Write `--loosen` for `--confirm` in the `ask` line of your Claude Code settings.
- `kuma --help` shows the commands in groups, and the help of each command holds an example. `docs/commands.md` holds all of it.
- `kuma save` and `kuma edit` join your saves with those on the remote, line by line where both changed one page, and check the result. A conflict changes and pushes nothing.
- `kuma sync` prints both versions of what two saves changed differently and what each machine did, and `--this <key>` or `--other <key>` keeps one. Allow `Bash(kuma sync *)` in Claude Code.
- A new item that has the name of another machine's item gets the next free name. Its raw file and the links to it follow.
- `kuma sync --correct` brings joined files that break a rule into the store, where Claude corrects them. The save that corrects them pushes.
- `kuma save` records your answers to proposals, and which items a session used or missed. It refuses to turn a proposal into a fact, or to delete one, without an answer; "forget this" needs none.
- `kuma save` asks for your yes to a new fact that Claude inferred or took from outside.
- `kuma save` asks for your yes before a rejected or replaced item is current again.
- A dated line takes an address such as `<https://example.com/page>` as its source.
- `kuma check` refuses a `##` heading that the kind does not declare (K029). Correct the heading, or add the section to the kind.
- `kuma check` refuses a replaced item that does not name its replacement, and two current versions of one item (K030). Until you correct two current versions, every save is refused.
- `kuma check` refuses an item whose `updated` lies before `created` or `verified` (K031).
- `kuma check` finds a link on a page that names no file (K032). Correct such links in an existing store; the next save of the page needs it.
- `kuma save` refuses to delete a file while a page links to it. Update `kuma` on every machine, because an older one can still push such a page.
- A refused save that misses a file names the new files that you did not save.
- `kuma check <path>` reads the path from the store root, as `kuma save` and `kuma links` do.
- `kuma save` takes only the files that you name: it refuses a deleted folder, and reads no pattern in a name.
- `kuma save` commits what it checked. It stops when another git command makes a commit meanwhile, or has a merge open.
- Joining two saves loses no line in four rare cases, such as a page that was deleted and made again under its name.
- `kuma check` finds text below a nested list in a history item (K021), and a link without a text in linked text (K028).
- `kuma log` shows a proposal that goes over several lines.
- The text of a web page marks struck text as `~~100~~` and keeps the numbers of a list. `kuma new` refuses a page that needs too much memory.
- `kuma new` refuses an empty file.
- `kuma check` finds a password in a quoted text of a JSON or HTML file, and control characters on a page (K026).
- A claim can name any topic page as its source, also one of a kind that you made.
- `kuma new` writes every accented Latin letter plainly in a file name, such as `lukasz-skoda`.
- `kuma use` refuses a folder without a git repository of its own, and one that `git worktree add` made.
- `kuma list` refuses a kind or a status that does not exist, and names the ones that do.
- `kuma` names the command to use when you type one of another program, such as `search`, `add` or `push`.
- `kuma check` finds a dated line whose source names no file (K025). Correct or delete such lines; until then every save is refused.
- A topic page explains its topic in text that links to its sources (K028), and Claude writes it without your answer. A store made earlier needs revision 2 of the kind `concept`, and every machine needs this `kuma` first.
- A line that is no longer true moves to "Earlier" on the page of a person or a project. A store made earlier needs revision 2 of both kinds.
- `kuma save` prints the lines beside a new one, and each source that left a topic page.
- `kuma links` prints what points to an item and what it points to.
- `kuma log` prints the running record, derived from the git history. It shows an answer only when the change of its commit agrees.
- `kuma start` prints what Claude reads when a session starts: the core, what needs attention, the kinds and the pages with their summaries. It only counts items from outside that you have not confirmed.
- A session starts with the newest saves of your other machines, or says why they can be missing.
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

[Unreleased]: https://github.com/mmedum/kuma/commits/main
