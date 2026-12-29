# Join two pages, or shorten one

## Two pages are about the same thing

`kuma new` names a page with the same title or alias. When the new page holds nothing else, delete it and write in the first one. To join two pages that both hold text:

1. Run `kuma links <path>` for the second page, and ask the owner whether to join the two. In the same question, name each relation with a reason that leads to the second page, because the reason is about that page and its link will lead to the first one.
2. Move every line and text to the first page, under the same heading.
3. Add the title and the aliases of the second one to `x-kuma-aliases` of the first, and its `tags`, `sources` and `stale_after`, of which the earlier day stays.
4. Change the links to the second one.
5. When the second page has history items, set their `x-kuma-page` to the first page, give each file the next free number of that page, and correct the links to it and the line at its top. That path has no `/` in front, as in `x-kuma-page: people/jane-doe.md`.
6. Delete the second page, and save all of them together, with `--yes <path>` for each item whose relation with a reason leads to the first page.

When the owner agreed to leave something out, name the page that loses it with `--yes`. Otherwise keep the words.

## A page is too long (K012)

- **A topic page:** shorten it, or split it into two topics.
- **Any other page:** copy `kinds/history.md` of the store to `history/<folder>-<name>-1.md`, such as `history/people-jane-doe-1.md`, or to the next free number. Fill its fields, with the path of the page in `x-kuma-page`, without a `/` in front, and the `x-kuma-origin` of the page. Below the fields, write the line `Older lines of [Jane Doe](../people/jane-doe.md).` with the title and the path of the page. Move the oldest dated lines there word for word, under the same `##` headings, and save both files. Leave the checks, the open commitments, and the lines of "Role", "Context", "How to work with them" and "Current state" on the page.
