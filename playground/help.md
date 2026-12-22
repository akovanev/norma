# Playground: commands

The playground holds tests of models made by hand in Norma. Each is a folder;
the commands below are Claude Code skills of this repository
(`.claude/skills/`), typed in a Claude Code conversation (in Norma or
anywhere). A leading `@` on a path only completes file names and is dropped.

What the tests write goes to `investigations/` at the repository root, which
git ignores.

## Folders

- `orchestration/` — the model test: one strong model with subagents
  against Norma's orchestrator, on one investigation (`test-scenario.md`).
  - `run-claude.md` — run 1, Opus with subagents.
  - `run-norma.md` — run 2, the orchestrator.
  - `run-codex.md` — run 3 (optional), Codex in a Norma conversation.
  - `compare.md` — step 3, the figures filled in and the runs compared (two,
    or three when run 3's report and export are there).
  - `result.md` — step 4, `model-test-experiment-result.md` rewritten from
    the comparison.
  - `model-test-experiment-result.md` — the short result of the last test.

## Commands

### `/model-test-run <file> [N]`

Carries out the prompt block of a file in this conversation, as if it was
pasted. A block is a fence of four backticks and `text`; a file of one block
needs no number, N picks the Nth of a file of several. With no N for a file of
several, or one out of range, it lists the blocks and does nothing.

```text
/model-test-run @playground/orchestration/run-claude.md
/model-test-run @playground/orchestration/run-norma.md
/model-test-run @playground/orchestration/run-codex.md
/model-test-run @playground/orchestration/compare.md
/model-test-run @playground/orchestration/result.md
```

- Run 1 is to be typed as the first message of a new conversation on Opus,
  with nothing after the file: that is how `/model-test-export` finds it,
  and anything said before would be in its figures.
- A block that starts with `/orchestrate` (run 2) is not run here: it is put
  on the clipboard, to be pasted into a conversation in Norma.
- The same for run 3 (a block that starts "You are run 3 of a test"): it is
  for Codex, which this skill cannot run in, so it is put on the clipboard, to
  be pasted as the first message of a new conversation with Codex's strongest
  model in Norma.

### `/model-test-export [opus|norma|codex]`

Writes the conversation of run 1 (`opus`), run 2 (`norma`) and/or run 3
(`codex`) to `investigations/<date>-run1-chat.md` / `-run2-chat.md` /
`-run3-chat.md`, with the run's tokens and time under Figures, all read from
disk (nothing is said to the run): run 1's from Claude Code's record of its
session, run 2's from its last Spent message, run 3's from Codex's record of
its thread (`~/.codex/sessions`). `1`, `2`, `3` are the same as the names.
With nothing, all three; a run that was not made is said so and passed over.
Run it anywhere but in the run's own conversation. The same without a model,
from Norma's terminal:

```sh
python3 -I .claude/skills/model-test-export/export.py [opus|norma|codex]
```

A run is found by its first message: "You are run N of a test" (run 3 also
in a conversation with Codex), or `/model-test-run` of `run-claude.md` (run 1)
or `run-norma.md` (run 2). The newest that fits wins, and a file of the same
name is replaced: copy an earlier export first if you want it kept.

### `/model-test-compare [report.md ...]`

Compares any number of runs' reports (other models, other dates) and writes
`investigations/<today>-compare-<short names>.md`, with whether each finding
is real. With no files, every report in `investigations/`.

```text
/model-test-compare @investigations/2026-12-20-run1-opus.md @investigations/2026-12-20-run2-orchestrator.md
```

It is not step 3 (`compare.md`): that one fills the `(step 3)` places of the
reports of one test and writes `<date>-comparison.md`.

## The whole test from a terminal

```sh
scripts/model-test.sh [--yes] [--codex-model M] [--codex-effort E] [--planner M] [--dry-run] [step...]
```

Runs every step one after another, each model's words shown as they come
(and kept in `investigations/.model-test/<date>-<step>.log`): run 1 with
`claude -p` on Opus, run 2 with Norma's orchestrator without the window
(`cargo run --release -p norma-model --example orchestrate`: planned, run
and applied, with the setup the ORCHESTRATION sheet keeps), run 3 with
`codex exec` (where Codex is installed), the export, step 3 and step 4.
Steps are `opus`, `norma`, `codex`, `export`, `compare`, `result` (or `1`,
`2`, `3`); with none, all. What run 2's workers ask leave for is asked on
the terminal (`y`, `n`, `a` for all from now on); `--yes` allows it all but
what may hold secrets. Set ORCHESTRATION in Norma first, as `run-norma.md`
says. To use a different setup for run 2, set `NORMA_SETUP` to the path of
an orchestration JSON file. The run and its environment record use that file.

Use `--dry-run` to validate prompts and preview commands without writing
files. If a run fails, the remaining runs still go ahead. The script skips
export, comparison and the result after a failure so an earlier test's
files cannot stand in for a failed run. Rerun the failed step and any
skipped steps when ready.

The runs' conversations are kept in `investigations/.model-test/chats`, not
among Norma's, and the export reads them there (`NORMA_CHATS`); the figures
come from Claude Code's and Codex's own records, as for runs made in Norma.
`claude -p` may use only what reads, its subagents and writing under
`investigations/` (step 4: the result file); anything else it is refused.
Run 3 writes in the `workspace-write` sandbox, its approvals as Codex has
them for `exec`.

## The order of a test by hand

1. `/model-test-run @playground/orchestration/run-claude.md` in a new
   conversation on Opus; when it is done, `/model-test-export 1` elsewhere.
2. Set up ORCHESTRATION as `run-norma.md` says, then
   `/model-test-run @playground/orchestration/run-norma.md` and paste into
   Norma; Apply the changes card; `/model-test-export 2`.
3. Optional, run 3: `/model-test-run @playground/orchestration/run-codex.md`
   (puts the block on the clipboard), paste it as the first message of a new
   conversation with Codex's strongest model in Norma, allow its report's
   write; `/model-test-export codex`.
4. `/model-test-run @playground/orchestration/compare.md` in a new
   conversation on Opus.
5. `/model-test-run @playground/orchestration/result.md` in a new
   conversation on Opus: `model-test-experiment-result.md` rewritten.
6. Check by hand what `test-scenario.md` lists at its end.

The reports keep their names (`<date>-run1-opus.md`,
`<date>-run2-orchestrator.md`, `<date>-run3-codex.md`), which the scripts read.
