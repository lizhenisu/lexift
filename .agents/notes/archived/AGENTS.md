# AGENTS.md — Archived Agent Notes

Archived Agent Notes under the class directories are frozen historical snapshots, not current authority. Never edit, reformat, translate, repair, delete, or move a sealed artifact; use an active Agent Note or current documentation for new decisions and facts.

The archival change may only relocate a complete note, insert the identical `Archived: YYYY-MM-DD` line below its `Status: implemented` line, re-record the manifest, and repair or delete inbound links. Do not inspect, verify, or repair links out of archived notes.

Run the [`agent-notes`](../../skills/agent-notes/SKILL.md) workflow and append new artifact hashes with:

```sh
node .agents/scripts/verify-agent-notes.mjs --write-manifest
```

The normal verifier rejects changed or missing sealed artifacts, unknown class folders, and invalid archive metadata.
