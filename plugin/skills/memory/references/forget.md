# Forget something

When it is about one line and not the whole item, only that line goes.

1. Find everything that holds it: `kuma links <path>`, and a text search in the store for the name and the aliases. Include the items that it replaced or that replaced it, its items in `history/`, the raw file of a source, and the proposals that you drew from it. The search skips PDFs, photos and other binary files: read those that could hold it, and tell the owner which ones you did not read. Read the pages that link to each page that you find, because they can hold the same content in other words.
2. Name exactly what will go, and wait for the yes.
3. Delete the files first, because that step can need the owner's permission.
4. Delete every line, link, field and mention that is left in other items, and its hash in `allowed` of `.kuma.toml` when it was a secret.
5. Add `- YYYY-MM-DD | topic | owner` to `erased.md`, with the topic and not the content.
6. Save all of these files together, the deleted ones too. What goes away needs no answer. A sentence that stays without the forgotten word needs `--yes <path>`, and the yes of step 2 covers it.
7. Tell the owner that the git history still holds the text, and that a browser tab of `kuma view` which is open does too until it is closed.

- When `kuma save` names linked text that used it, rewrite that text without what it took from there, also in other words.
- When `kuma save` names a line whose source is gone, delete that line too, or name `owner` as its source when the owner confirms it.
