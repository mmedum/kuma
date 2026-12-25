# Settling the changes of several machines

This plan holds what `kuma sync` does not settle.
[Joining a page](../architecture.md#joining-a-page) and [Settling a question](../architecture.md#settling-a-question) describe what the code has.
Each machine joins its saves with the remote and never with another machine, so the number of machines has no limit.

## What is open

- **A merge that fails a check without a question**, such as a page over its limit or a path to a forgotten item. Claude can correct a file that this machine holds with a save. It needs a way to correct one that only the other machine holds.
- **Two different items with one name.** The question about the whole file prints both, and an answer loses one, so Claude has to save the other one again under another name. The unpushed one could get the next free name by itself. Its raw file and every link to it must follow.
- **Two raw files with one name** follow the same rule. Until then they need git.
- **Saves of two store formats** must be brought over by hand.

## Tests outside CI

In live sessions, Claude settles one made-up conflict of each kind.
No run loses a line, brings back a forgotten one, or skips a question to the owner.

## What changes with the code

What is built moves into `docs/architecture.md`, and the file is deleted with the last part.
