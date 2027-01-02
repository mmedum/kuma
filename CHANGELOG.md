# Changelog

This file lists the changes that a user of `kuma` sees.
The format is [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

#### The store

- A store is a private git repository of markdown files on your machine. `kuma init` creates it, and `kuma use` takes one that exists.
- People, projects, decisions, facts, topics and sources each get a file. You can change these kinds and add your own.
- The files follow the [Open Knowledge Format](https://okf.md/) 0.3, so other programs can read them.
- `kuma new` takes a title and a description that start with a dash, such as "-5 degrees is too cold".
- `kuma new` asks for `--name` when the file name would leave out a letter of the title, such as one of another script.
- A link between two items holds the reason why they belong together. `kuma links` prints both directions.
- `kuma new source --file` keeps a file of any type, up to 50 MiB, unchanged beside the notes of Claude.
- `kuma new source --web-page` keeps the text of a web page that Claude downloaded, without its code.
- `kuma` refuses a store whose `.kuma.toml` is a symlink, so an error never shows text from a file outside the store.
- A line that is no longer true moves to "Earlier" on its page, and a decision names the one that replaced it.

#### Claude

- A Claude Code plugin gives every session the memory. Claude saves what is worth keeping without being asked, and says so. The README lists the permissions to add.
- `kuma start` gives a session the core page, the kinds, the pages and what needs attention.
- A long description or title that is cut keeps at least half of its room, also in a script without spaces.
- When Claude writes into its own notes, the plugin reminds it to save a decision in them to Kuma too.
- What Claude guesses waits for your yes, and what an outside text says is marked as a claim. Neither counts as a fact.
- Claude looks again at what you asked it to watch, such as a price in March, and says at the start of a session when that is due.
- Say "forget this", and Claude deletes a text from the pages and does not bring it up again. The git history still holds it.
- `kuma health` prints what to look at in the whole store, such as a proposal older than 30 days or a link to a replaced item.
- Claude calls you by the name that you give to `kuma init --name`, and otherwise "the owner".

#### Saving

- `kuma save` checks the named files, commits them, and sends them to your private repository when you have connected one.
- `kuma save` changes or deletes no fact that you stated without your yes, and says how much went away.
- `kuma save` refuses the keys and tokens of known services. `kuma check` finds them in the whole store.
- `kuma check` reports a store without its front page `index.md`, and `kuma save` refuses to delete that file.
- `kuma save` refuses hidden characters on a page, which can carry an instruction that you do not see, and warns of them in a file that you handed over.
- `kuma save --loosen` is the only way for `kuma save` to take a change that loosens the rules for secrets. The README has the line that makes Claude Code ask you first.
- `kuma save` and `kuma sync` join saves from several places line by line. When two saves changed one thing, both versions stay, and Claude asks you.
- A source that one machine deleted and another changed stays together with the file that it keeps.

#### The view

- `kuma view` opens the whole store in your browser: a map, a list with a search, a page for each item, the history, and what waits for your yes.
- The page of a source in `kuma view` opens its PDF, picture or plain text. For any other file it copies the path.

#### Installing

- `kuma` runs on Linux, macOS and Windows. Each release has finished programs, so an installation needs no Rust.
- `kuma version` says whether a newer release exists. A session asks GitHub once a day, and `look_for_releases = false` in the settings turns that off.

[Unreleased]: https://github.com/mmedum/kuma/commits/main
