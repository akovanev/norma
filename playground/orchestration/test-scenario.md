# Model test: the scenario

The same investigation is run inside Norma, once by a single strong
model with subagents (run 1), once by Norma's orchestrator (run 2) and, if
wanted, once by Codex (run 3, optional), and the runs are compared (step 3). This file says what is tested and how the
reports look; the prompts are in files of their own, each run as it is with
`/model-test-run` (see `../help.md`):

| Step | File | Where it runs |
| --- | --- | --- |
| Run 1 | `run-claude.md` | a new Claude Code conversation on Opus |
| Run 2 | `run-norma.md` | Norma's orchestrator (the skill puts it on the clipboard) |
| Run 3 (optional) | `run-codex.md` | a new conversation with Codex's strongest model in Norma (the skill puts it on the clipboard) |
| Step 3 | `compare.md` | a new Claude Code conversation on Opus |
| Step 4 | `result.md` | a new Claude Code conversation on Opus |

Or all of it from a terminal, each model's words shown as they come:
`scripts/model-test.sh` (see `../help.md`), where run 2 is Norma's
orchestrator run without the window, with the same setup. Runs 1 and 3 use
the same setup too: each is given Norma's subagents (`norma-look` and the
rest) as ORCHESTRATION sets them for its provider (Subagents On, and the
models of the rows), and starts only `norma-look`, in its native way
(Claude Code's Agent tool, Codex's roles).

After each run, export its conversation (`/model-test-export opus`, `norma`
or `codex`; `1`, `2`, `3` are the same) from anywhere but that run's own
conversation. The short result of the last test
is in `model-test-experiment-result.md`, which step 4 (`result.md`) writes.

## 1. Purpose

The same investigation (section 2) is run two or three times, so that these
can be compared between the runs:

- the results (what was found, and whether it is real),
- the models used,
- the tokens spent,
- the time it took.

Each run writes a report in `investigations/` at the repository root. Git
ignores that folder. No run changes any other file of the repository.

Reports follow one shape (section 3), so they can be laid side by side.

## 2. The investigation

This is the task the runs share. `run-claude.md`, `run-norma.md` and
`run-codex.md` repeat it in full, so each prompt can be pasted as it is; if it is changed here,
change it there.

```text
Read the repository from its root (start with CLAUDE.md, especially "Rules
that are easy to break") and find the places where the code may break three
of CLAUDE.md's rules.

Rule (a), "Never block the UI thread on disk": `std::fs`, `File::open`,
`read_dir`, `read_to_string`, `metadata`, `canonicalize`, `Path::is_dir`,
`is_file` or `exists`, or any blocking `norma_model` function documented as
"Blocking" (CLAUDE.md's Layout and the doc comments in `crates/model/src/`
say which: search for the word Blocking itself, with no quotes in the
pattern, and list those functions first), called from `src/ui/` or
`src/app/` outside `cx.background_spawn` or background executor closures.

Rule (b), "No colour is written where it is used": `rgb(`, `rgba(`, `hsla(`
or colour literals in `src/ui/` outside `theme.rs`.

Rule (c), "The size of the code font is read as it is drawn": the numbers
`13.`, `20.` or `8.` used as a font size, a line height or a character width
outside `display.rs` and `settings.rs`.

For each finding give:
- `path:line`,
- the rule (a, b or c),
- a one-line quote of the code,
- why it may break the rule,
- confidence (high, medium or low).

Also say which candidates were checked and found fine, and why.

A search for text is not enough. In your area, also read every function that
handles a menu item, a click, a key, opening, saving or closing something,
and say in the answer how many files you read.

Split the work by area:
1. `src/ui/editor/`
2. `src/ui/assistant/` together with `src/ui/assistant.rs`
3. the rest of `src/ui/`
4. `src/app/` together with `src/main.rs`

Nothing in the code is to be changed: only the report is written.
```

## 3. The report's shape

Each run writes its report in this shape (Markdown):

```markdown
# Investigation: three rules of CLAUDE.md

Date: <YYYY-MM-DD>

## Run

Run <1, 2 or 3>: <how it was run: for run 1, Opus with Norma's `norma-look` subagents started by the
Agent tool; for run 2, the orchestrator, a plan of tasks; for run 3, Codex, with its `norma-look`
role or without>.

## Summary

| Rule | High | Medium | Low | Total |
| --- | --- | --- | --- | --- |
| (a) Never block the UI thread on disk | | | | |
| (b) No colour is written where it is used | | | | |
| (c) The size of the code font is read as it is drawn | | | | |

<Two or three sentences: what stands out.>

## Findings

### Rule (a): Never block the UI thread on disk

| Where | Code | Why it may break the rule | Confidence |
| --- | --- | --- | --- |
| `path:line` | `one line of the code` | ... | high / medium / low |

### Rule (b): No colour is written where it is used

(the same table)

### Rule (c): The size of the code font is read as it is drawn

(the same table)

## Checked and fine

<Candidates that were looked at and found fine, with the reason, by rule.>

## Method

<Which agent or task looked at which area, and how the findings were
gathered and checked.>

## Models used

| Agent or task | Provider | Model |
| --- | --- | --- |

## Tokens

| Model | Input | Output | Cache read | Cache written | Total |
| --- | --- | --- | --- | --- | --- |

## Time

| What | Time |
| --- | --- |
| The whole run | |
| <each agent or task> | |

## Notes

<Anything that should be known when reading the report: what could not be
checked, what was odd.>
```

Models, Tokens and Time are filled in step 3 (`compare.md`) from the run's
exported conversation (`<YYYY-MM-DD>-runN-chat.md`), unless the run can see
them itself. Claude Code's Agent tool
results tell the main model each subagent's `total_tokens` and `duration_ms`;
run 1 copies those in. Run 3 leaves all of them as `(step 3)`: Codex's own
record of its thread gives them. Whatever a run cannot see is left as `(step 3)`.

## 4. What to check by hand

- Both reports exist in `investigations/`: `<YYYY-MM-DD>-run1-opus.md` and
  `<YYYY-MM-DD>-run2-orchestrator.md`, with the two exported conversations,
  `<YYYY-MM-DD>-run1-chat.md` and `<YYYY-MM-DD>-run2-chat.md`, and after
  step 3 the comparison, `<YYYY-MM-DD>-comparison.md`. If run 3 was made,
  also `<YYYY-MM-DD>-run3-codex.md` and `<YYYY-MM-DD>-run3-chat.md`; the
  report was written by Codex only after you allowed the write on its card.
- Each exported conversation has figures under Figures, not "Not shown".
- Run 2's report reached the folder through Apply on the changes card. The
  report is in a folder git ignores, so look for the file itself, not in
  `git status`. If it is not there, the last task did not name the path in
  its `files`, or Apply was not clicked.
- Nothing else in the repository changed: `git status` is clean apart from
  ignored files. No run was to change code, so any other file listed is
  a fault of the run.
- Step 3 named the files it took (four, or six with run 3), the newest of
  each kind, and left no `(step 3)` in the reports, writing "not shown" only where the figures
  had nothing.
- In run 2's Method, every task that looked reported findings or a list of
  what it found fine. A task on Ollama that could not is said so in the run's
  last messages, with the model that took it over.
