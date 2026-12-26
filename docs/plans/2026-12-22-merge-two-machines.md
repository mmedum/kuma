# Settling the changes of several machines

This plan holds what `kuma sync` does not settle.
[Joining two machines](../architecture.md#joining-two-machines) and the parts after it describe what the code has.
Each machine joins its saves with the remote and never with another machine, so the number of machines has no limit.

## What is open

- **Saves of two store formats** must be brought over by hand. Only one format exists.
- **A second real machine**, also a Mac: two copies with a conflict end up equal without a git command from the owner.

## What changes with the code

What is built moves into `docs/architecture.md`, and the file is deleted with the last part.
