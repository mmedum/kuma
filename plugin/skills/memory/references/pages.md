# Join two pages, or shorten one

## Two pages are about the same thing

`kuma new` names a page with the same title or alias. When the new page holds nothing else, delete it and write in the first one. To join two pages that both hold text:

1. Move every line and text to the first page, under the same heading.
2. Add the title and the aliases of the second one to `aliases` of the first.
3. Change the links to the second one, which `kuma links <path>` shows.
4. When the second page has history items, set their `page` to the first page, give each file the next free number of that page, and correct the links to it.
5. Delete the second page, and save all of them together.

When the owner agreed to leave something out, name the page that loses it with `--yes`. Otherwise keep the words.

## A page is too long (K012)

- **A topic page:** shorten it, or split it into two topics.
- **Any other page:** copy `kinds/history.md` of the store to `history/<folder>-<name>-1.md`, such as `history/people-jane-doe-1.md`, or to the next free number. Fill its fields, with the path of the page in `page` and the `origin` of the page. Move the oldest dated lines there word for word, under the same `##` headings, and save both files. Leave the checks, the open commitments, and the lines of "Role", "Context", "How to work with them" and "Current state" on the page.
