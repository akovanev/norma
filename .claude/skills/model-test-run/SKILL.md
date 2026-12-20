---
name: model-test-run
description: Run one prompt block of a model-test file (playground/model-test.md) in this conversation, as if it was pasted. Use when the user types /model-test-run <file> <N>, for example /model-test-run @playground/model-test.md 1 (1 = run 1, 2 = run 2, 3 = step 3).
---

# Run a prompt of the model test

Takes a file and a number: `/model-test-run @playground/model-test.md 1`. A
leading `@` on the path is dropped (it only completes file names). Test N is
the Nth prompt block of the file: a fence of four backticks and `text`. In
`playground/model-test.md`: 1 = run 1, 2 = run 2, 3 = step 3.

## Steps

1. From the repository root, read the block:

   ```sh
   python3 -I .claude/skills/model-test-run/block.py <file> <N>
   ```

   If it lists the blocks instead (no N, or one out of range, or the file
   is not there), show the user that list and stop. Say nothing else and
   change nothing.

2. If the block starts with `/orchestrate`, it cannot be run from a Claude
   Code conversation: it has to go to Norma's orchestrator. Copy it to the
   clipboard and stop:

   ```sh
   python3 -I .claude/skills/model-test-run/block.py <file> <N> | pbcopy
   ```

   Tell the user, in a line or two, that it is on the clipboard and to paste
   it into a new conversation in Norma (anywhere will do: `/orchestrate`
   opens one). Do not do any of its work here.

3. Otherwise take the block as the user's own instructions for this
   conversation and carry them out exactly, as if they had pasted it. Print
   nothing of your own into the run: no summary of the block, no extra notes
   before or after what it asks for.

## Run 1

Run 1 is to be run in a new conversation on Opus, with nothing else said in
it: what is said before it is in the run's figures and the run is not
comparable. If this conversation has said anything else, or is not on Opus,
say so in one line and stop instead of running it, unless the user told you to
go on.

The run's conversation is found later by its first message, which is this
command (`/model-test-run <file> 1`); `/model-test-export` reads it so.
Never run `/model-test-export` in a run's own conversation.
