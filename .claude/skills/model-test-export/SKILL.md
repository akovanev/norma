---
name: model-test-export
description: Write the conversations of the model test's runs (opus: playground/orchestration/run-claude.md, norma: run-norma.md, codex: run-codex.md) out to investigations/, with their tokens and time, read from disk. Use when the user says a run of the model test is done and asks to export it, or types /model-test-export (optionally opus, norma or codex; 1, 2 and 3 are the same runs).
---

# Export a run of the model test

Writes `investigations/<date>-run1-chat.md`, `-run2-chat.md` and/or
`-run3-chat.md`: the run's conversation as Norma kept it (what was said, a
turn each, with Norma's notes), under a Figures section. Step 3
(`playground/orchestration/compare.md`) reads these beside the reports.

Everything is read from disk. Nothing is said to the run's own conversation,
so its numbers stay as they were. Never run this skill inside a run's own
conversation: that would add a turn to run 1's figures, and in run 2's it
would be a new plan and take the changes card away.

## Which runs

The argument names them: `opus` (run 1), `norma` (run 2), `codex` (run 3);
`1`, `2` and `3` are the same, and several can be given. With nothing, all
three. A run Norma kept no conversation of is said so and passed over (the
script does not fail), so exporting all is fine when only some were made. An
argument that names none is said so and nothing is written for it.

## Steps

1. From the repository root, run the script with the runs asked for:

   ```sh
   python3 -I .claude/skills/model-test-export/export.py [opus|norma|codex ...]
   ```

2. Tell the user the path printed for each run and anything it says is not
   shown. Do not read the files into the conversation, and change nothing
   else.

Mind that the newest conversation that fits a run wins, so after a later
test the files of an earlier one (same date) are replaced; copy those to keep.

## What it finds

- The conversation: the newest one Norma kept for this folder
  (`~/Library/Application Support/Norma/chats/*/*.json`) whose first message
  starts "You are run N of a test" (`/orchestrate` in front is passed over)
  or is `/model-test-run <file>` of the run's file (`run-claude.md` for run 1,
  `run-norma.md` for run 2), or `/model-test-run <file> N` as runs were
  started before (the file with or without `@`). Run 3's must be a
  conversation with Codex (provider `codex`) that starts "You are run 3 of a
  test": it is pasted, never a command.
  Norma keeps a chat when its turn ends, so run 2 can be exported once its
  run is over, before or after Apply.
- Run 1's figures: Claude Code's own record of the session Norma kept for
  the chat (`~/.claude/projects/<folder>/<session>.jsonl` and its
  `subagents/`), from the run's prompt to the next prompt typed. Each
  message's usage is counted once (Claude Code writes a message over
  several lines, each with the same usage). Exact counts per model and per
  subagent, and the time from the prompt to the last line written.
- Run 2's figures: the run's last `**Spent**` message, as Norma said it.
- Run 3's figures: Codex's own record of the thread, `rollout-*-<thread
  id>.jsonl` under `~/.codex/sessions/<year>/<month>/<day>/`, the thread id
  being what Norma kept as the chat's `resume`. Each model call once
  (`token_usage_record`: model and usage; they add up to the thread's
  `token_count` totals, which was checked), from the run's prompt to the next
  message typed; Input is Codex's `input_tokens` less the cached ones (which
  it holds), Output holds the reasoning tokens. The time is from the run's
  first turn beginning to its last turn's end. Only rollout files and
  `session_index.jsonl` (thread names) are read: never `auth.json` or
  anything else of `~/.codex`. What was tried: the figures of a main thread with no agents, against
  two real threads of Codex's (not runs), and a made-up agent. **Not tried: a real run 3, and any agent of
  Codex's** (other threads carrying the run's `root_turn_id`, or named
  in their `session_meta` as children of the thread, are added as agents: a
  guess from the format; with none found the script says so, and Method of
  the report is the place to look for what Codex started).

A file of the same name is replaced. Nothing else is written.

The same script can be run in Norma's terminal panel, with no model at all.

`scripts/model-test.sh` runs it with `NORMA_CHATS` set to
`investigations/.model-test/chats`, where its runs are kept (run 1 and 3 by
`model-test-run/stream.py`, run 2 by the `orchestrate` example): there the
conversations are looked for instead of Norma's own, the figures still
read from Claude Code's and Codex's records.
