---
paths:
  - "plugin/**"
  - ".claude-plugin/**"
  - "kinds/**"
  - "src/cli.rs"
  - "src/page/defaults.rs"
---

# The plugin and the kinds

- Keep `SKILL.md` under 16,000 characters, because Claude Code keeps only the first 5,000 tokens of a skill after a compaction. Put the rules for one rarer task in a file under `references/`.
- Check a change to the plugin with `claude plugin validate plugin` and a real session on a throwaway store.
- `kinds/` holds the default kinds that `kuma init` copies into a store, and `kinds/README.md` defines the keys of a kind.
  A change to a default raises its revision, also in `src/page/defaults.rs`, because stores hold copies of the older one.
