---
name: model-test-export
description: Write the conversations of the model test's run 1 and run 2 (playground/model-test.md) out to investigations/, with their tokens and time, read from disk. Use when the user says run 1 or run 2 of the model test is done and asks to export it, or types /model-test-export (optionally 1 or 2).
---

# Export a run of the model test

Writes `investigations/<date>-run1-chat.md` and/or
`investigations/<date>-run2-chat.md`: the run's conversation as Norma kept it
(what was said, a turn each, with Norma's notes), under a Figures section.
Step 3 of `playground/model-test.md` reads these beside the two reports.

Everything is read from disk. Nothing is said to the run's own conversation,
so its numbers stay as they were. Never run this skill inside a run's own
conversation: that would add a turn to run 1's figures, and in run 2's it
would be a new plan and take the changes card away.

## Steps

1. From the repository root, run the script with the runs asked for (`1`,
   `2`, or nothing for both):

   ```sh
   python3 -I .claude/skills/model-test-export/export.py [1|2]
   ```

2. Tell the user the path printed for each run and anything it says is not
   shown. Do not read the files into the conversation, and change nothing
   else.

## What it finds

- The conversation: the newest one Norma kept for this folder
  (`~/Library/Application Support/Norma/chats/*/*.json`) whose first message
  starts "You are run N of a test" (`/orchestrate` in front is passed over)
  or is `/model-test-run <file> N` (the file with or without `@`).
  Norma keeps a chat when its turn ends, so run 2 can be exported once its
  run is over, before or after Apply.
- Run 1's figures: Claude Code's own record of the session Norma kept for
  the chat (`~/.claude/projects/<folder>/<session>.jsonl` and its
  `subagents/`), from the run's prompt to the next prompt typed. Each
  message's usage is counted once (Claude Code writes a message over
  several lines, each with the same usage). Exact counts per model and per
  subagent, and the time from the prompt to the last line written.
- Run 2's figures: the run's last `**Spent**` message, as Norma said it.

A file of the same name is replaced. Nothing else is written.

The same script can be run in Norma's terminal panel, with no model at all.
