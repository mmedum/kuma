# Default kinds

`kuma init` copies these kinds into `kinds/` of a new store, and `src/page/defaults.rs` embeds them.
A kind is two files: `<kind>.toml`, the definition, and `<kind>.md`, the template of a new item.
The name of the files is the name of the kind and the value of `type` in its items.

A copy in a store is the owner's file. kuma never changes it.
`kuma kinds` reports whether each copy is the latest default, comes from an older one, or was edited.

## Revisions

A change to a default raises its revision in the `.toml` file and in `src/page/defaults.rs`, so that `kuma kinds` can name an older copy.

## The definition

kuma rejects a key that this table does not list.

| Key | Value |
|---|---|
| `[stamp] default`, `revision` | The default and the revision that the kind was copied from. A kind that the owner made has no stamp. |
| `[texts] what` | What the kind is, naming the neighboring kind to use instead. |
| `[texts] when` | When Claude creates one. |
| `[texts] name` | The file name rule, in words. |
| `[kind] folder` | The folder of its items: lowercase letters, digits and hyphens. Not `kinds`, and not the folder of another kind. |
| `[kind] page` | `true` for a page: a short current part on top and dated lines below, with the size limits of a page. A page kind with linked text, no free text and no single text or date field holds topic pages, which Claude makes `current` without an answer. |
| `[kind] status`, `verified` | Whether its items carry `status` and `verified`. The words of an item without `status` change only with the owner's yes, as those of a `current` item; `history` and `source` have their own rules. `verified` is required when `status` is `current`. |
| `[kind] file_name` | `short-name`, `dated` or `numbered`. `numbered` is for `history` only. |
| `[kind] date_field` | For `dated`: `created`, or a required date field of the kind. |
| `[fields.<name>]` | A field beyond the common ones. An empty table is an optional text field. |
| `type` | `text` (the default), `date`, `path` or `sha256`. |
| `list` | `true` for a list, such as `[a, b]`. |
| `required` | `true` when an item must give it a value. |
| `values` | For text: the allowed values. |
| `target` | For a path: `item` (the default), `same` for the same kind, `page`, `raw`, or the name of a kind. |
| `[[sections]] name` | The text of a `##` heading. A kind that declares sections allows no other `##` heading in its items. |
| `lines` | `free` (the default), `linked`, `dated` or `commitments`. In `linked` text, each paragraph and list item links to another item or starts with `No source:`. |
| `moves_to` | For dated lines: the other section of dated lines that takes the ones which are no longer true, such as "Earlier". |
| `due` | For dated lines: `true` when the date of a line is the day of the next look, so that `kuma start` counts the line from that day on. |
| `order` | For dated lines and commitments: `newest-first` (the default) or `oldest-first`, by the first date of each line. |
| `links` | The most links that the section holds. |
| `lists_rests_on` | `true` for the one section of links that names every path in `rests_on`. The kind needs a field `rests_on`. |
| `about` | What goes in the section, for Claude. |

The common fields `type`, `title`, `summary`, `created`, `updated` and `origin` are on every item, and no kind declares them.

`history` and `source` keep the form of their default, because the size limit of a page and the raw files depend on them.
They may add fields.
In `source`, the field `body` with the value `notes` says that the body holds notes and not the raw text.
Only `source` names raw files and holds a SHA-256.

## The template

The template holds the field block of a new item and the `##` headings of its sections.
It holds no comments, because every item would copy them; the guidance lives in the definition.
