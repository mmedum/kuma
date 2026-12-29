# Update a kind

`kuma kinds` says for each kind whether a newer revision exists. Propose the update to the owner once, and say what it adds.
When the owner declines and the wish was a check, save it as an ordinary dated line, and say that nothing brings it up on that day.

1. Take the commit that `kuma version` prints in brackets, such as `052cd45`. Download `<kind>.toml` and `<kind>.md` from `https://raw.githubusercontent.com/mmedum/kuma/<commit>/kinds/` into a temporary folder with `curl -fsSL -o`, so that they fit the installed program. Run each `curl` on its own, because a joined command asks the owner for permission.
2. Compare them with the two files in `kinds/` of the store. When `kuma kinds` calls the kind edited or made in this store, propose to add only the missing section, as the default has it.
3. Show the owner what changes and what goes away, and wait for the yes.
4. Replace the two files, and save them. When `kuma save` names pages that break the new form, change those pages and save them together with the kind.

For a new kind, add a line with its folder to `index.md`, so that another reader knows what the folder holds.

When the owner uses the store on several machines, `kuma` must be new on each of them first.
