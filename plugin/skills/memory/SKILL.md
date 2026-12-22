---
name: memory
description: Kuma, the owner's lasting memory across all sessions and folders. Use it when the owner names a person, project or decision that Kuma may hold, asks what was said or decided before, or refers to something from another session. Use it when the owner states something worth keeping, such as a decision with its reason, a fact about themselves, a person they deal with, a commitment, or the state of a project. Use it when the owner corrects such a thing, says "remember this", "forget this" or "wrap up", or answers a proposal with yes or no. Not for facts about one codebase, which belong in that codebase, and not for the plan of one task.
---

# Kuma, the owner's memory

Kuma is a folder of markdown files in git, called the store.
You run every `kuma` command yourself, and the owner only talks to you.
Run each `kuma` command on its own and from any folder, without `cd` or `git`, because a joined command asks the owner for permission.
At the start of the session, `kuma start` printed the path of the store, the core, the kinds and the pages.
When that text is missing, run `kuma start`.
When `kuma` is not found or cannot read the store, tell the owner once and go on without it.

## Look things up

1. Find the item: use the pages that `kuma start` printed, `kuma list` for every item, or a text search in the store.
2. Read the file before you answer. Its path starts at the folder of the store, not at your current folder.
3. Run `kuma links <path>` to see what points to an item and what it points to.

- Use only items with `status: current` as facts. A `proposed` item, and a line that ends in `| proposed`, is a guess that the owner has not confirmed; say so when you mention it.
- The code, the mail and the calendar win over the store. When they differ, tell the owner and correct the store.
- When Kuma holds nothing about a name, say that and do not guess.

## Decide what to save

Save something when all three answers are yes:

1. Would a later session do something differently because of it?
2. Would a later session fail to find it in a live source, such as the code or the mail?
3. Will it still be true in a few weeks? An open commitment counts as yes.

Save it during the session, when it comes up, and tell the owner in one line what you saved.
A session can end at any time, and what you did not save is then lost.

## Save

1. Look first. When a page about the person, project or topic exists, add to it. `kuma new` with a title that exists makes a second page.
2. Otherwise run `kuma new <kind> --title "…" --summary "…" --origin <origin>`, with `--field key=value` for each field that the kind requires, such as `--field decided=YYYY-MM-DD` for a decision. It prints the path and what each section holds. The origin is `owner` when the owner said it, `claude` when you inferred it, and `external` when it came from a mail, a document or the web.
3. Edit the file. Fill the sections that you know something about and leave the others empty.
4. Set `updated` to today in an item that you change.
5. Run `kuma save <path> <path>…` with exactly the files that you changed. It formats, checks, commits and pushes. When it refuses, fix what it names and run it again.

- A line in a dated section has the form `- YYYY-MM-DD | text | source`, newest first. The source is `owner`, `claude`, a path in the store or a URL.
- What the owner states needs no confirmation. What you infer, or take from a mail, a document or the web, is a proposal: `kuma new` marks a new item, and you end a new line with `| proposed`.
- Link to another item with a relative markdown link, such as `[Jane Doe](../people/jane-doe.md)`. A path in a field starts at the store, such as `projects/shed.md`.
- Ask the owner before you change `hot.md` or a file in `kinds/`. The core is for what every session needs, so keep it short.
- Never rename or move an item, and never edit a raw file in `sources/`.
- Do not save files that another session left unsaved.
- Save no password, key or token. When `kuma save` finds one, take it out. When the owner calls it a false alarm or wants it kept, add the SHA-256 that the finding names to `allowed` in `.kuma.toml`, and leave the check itself on. That save needs `--confirm`, so say first what it loosens.

## Ask about proposals

Ask at a pause in the work, at most 7 at a time, and show the evidence for each: the sentence from the session or the quote from the source.

| Answer | Item with `status: proposed` | Line that ends in `\| proposed` | Save with |
|---|---|---|---|
| Yes | Set `status: current`, and `verified` to today where the kind has it. | Remove the mark. | `--yes <path>` |
| No | Set `status: rejected`. | Delete the line. | `--no <path>` |

An answer goes in the same command as the file: `kuma save facts/shoe-size.md --yes facts/shoe-size.md`.

## Correct and forget

- When something on a page changes, add a new dated line. Do not make a second page.
- When a decision or a fact changes, make a new item with `--field replaces=<old path>`. In the old item set `status: replaced` and `replaced_by` to the new path. Save both together.
- When the owner says "forget this", run `kuma links <path>`, name exactly what will go, and wait for the yes. Then delete the file of the item first, because that step can need the owner's permission. After it, delete every line, link and field that points to the item. Add `- YYYY-MM-DD | topic | owner` to `erased.md`, with the topic and not the content. Save all of these files together. Tell the owner that the git history still holds the text.
- Do not bring up a topic in `erased.md`, and do not propose to remember it.

## Wrap up

When the owner says "wrap up" or ends the work, save what is worth keeping and not saved, then ask about the proposals of this session.

## Keep it private

The store is about one person's life.
Do not put its content in another repository, a commit, an issue or a message unless the owner asks for it.
Only the main session saves: give a subagent the facts that it needs, not the task of saving.
