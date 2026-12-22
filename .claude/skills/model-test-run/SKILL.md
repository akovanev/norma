---
name: model-test-run
description: Run the prompt block of a model-test file (playground/orchestration/run-claude.md, run-norma.md, run-codex.md, compare.md, result.md) in this conversation, as if it was pasted. Use when the user types /model-test-run <file> [N], for example /model-test-run @playground/orchestration/run-claude.md (N only for a file of several blocks).
---

# Run a prompt of the model test

Takes a file and, for a file of several blocks, a number:
`/model-test-run @playground/orchestration/run-claude.md`. A leading `@` on the
path is dropped (it only completes file names). A prompt block is a fence of
four backticks and `text`; a file of one block needs no number, and N is the
Nth block of a file of several. The files of the model test
(`playground/orchestration/`) have one each: `run-claude.md` (run 1),
`run-norma.md` (run 2), `run-codex.md` (run 3), `compare.md` (step 3),
`result.md` (step 4).

`stream.py` beside this file is not for this skill: `scripts/model-test.sh`
pipes `claude -p` and `codex exec` through it, to show their words as they
come and keep the run as a chat of Norma's for the export.

## Steps

1. From the repository root, read the block:

   ```sh
   python3 -I .claude/skills/model-test-run/block.py <file> [N]
   ```

   If it lists the blocks instead (no N for a file of several, or one out of
   range, or the file is not there), show the user that list and stop. Say nothing else and
   change nothing.

2. If the block is not for a Claude Code conversation, do not run it here:
   put it on the clipboard and stop. That is a block that starts with
   `/orchestrate` (run 2: it has to go to Norma's orchestrator), and a block
   that starts "You are run 3 of a test" (`run-codex.md`: it is for a
   conversation with Codex, which this skill cannot run in). Copy it:

   ```sh
   python3 -I .claude/skills/model-test-run/block.py <file> [N] | pbcopy
   ```

   Tell the user, in a line or two, that it is on the clipboard and where to
   paste it: for `/orchestrate`, into a new conversation in Norma (anywhere
   will do: `/orchestrate` opens one); for run 3, as the first message of a
   new conversation with Codex's strongest model in Norma (the file's "Before
   the run" says how to set it up). Do not do any of its work here.

3. Otherwise take the block as the user's own instructions for this
   conversation and carry them out exactly, as if they had pasted it. Print
   nothing of your own into the run: no summary of the block, no extra notes
   before or after what it asks for.

## Run 1

Run 1 (`run-claude.md`) is to be run in a new conversation on Opus, with nothing else said in
it: what is said before it is in the run's figures and the run is not
comparable. If this conversation has said anything else, or is not on Opus,
say so in one line and stop instead of running it, unless the user told you to
go on.

The run's conversation is found later by its first message, which is this
command (`/model-test-run <file>`, the file `run-claude.md`);
`/model-test-export` reads it so. Keep the command as it is: no words after
the file but `1`.
Never run `/model-test-export` in a run's own conversation.

## Run 3

Run 3 (`run-codex.md`) is never run in a Claude Code conversation (step 2
puts it on the clipboard). It is found later by its first message, "You are
run 3 of a test", in a conversation with Codex: it is pasted, not typed as a
command. Never run `/model-test-export` in its conversation either.
