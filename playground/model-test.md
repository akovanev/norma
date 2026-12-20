# Model test

A document to copy prompts from, to test models inside Norma. The same
investigation is run twice, once by a single strong model with subagents
(run 1) and once by the orchestrator (run 2), and the two are compared.

How to use it: read section 1, then paste the block of section 4 into a
Claude Code conversation in Norma, the block of section 5 into another, and
the block of section 6 into a third, one after the other. After each run,
export its conversation (`/model-test-export`, section 4 and 5) from
anywhere but that run's own conversation. Instead of pasting, a block can be
run with `/model-test-run @playground/model-test.md N` (N: 1 = run 1, 2 =
run 2, 3 = step 3, the blocks in this file's order); run 2's starts with
`/orchestrate`, so that skill only copies it to the clipboard to paste into
Norma.

## 1. Purpose

The same investigation (section 2) is run twice, so that these can be
compared between the runs:

- the results (what was found, and whether it is real),
- the models used,
- the tokens spent,
- the time it took.

Each run writes a report in `investigations/` at the repository root. Git
ignores that folder. Neither run changes any other file of the repository.

Reports follow one shape (section 3), so they can be laid side by side.

## 2. The investigation

This is the task both runs share. Sections 4 and 5 repeat it in full, so
each prompt can be pasted as it is; if it is changed here, change it there.

```text
Read the repository from its root (start with CLAUDE.md, especially "Rules
that are easy to break") and find the places where the code may break three
of CLAUDE.md's rules.

Rule (a), "Never block the UI thread on disk": `std::fs`, `File::open`,
`read_dir`, `read_to_string`, `metadata`, `canonicalize`, or any blocking
`norma_model` function documented as "Blocking", called from `src/ui/` or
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

Run <1 or 2>: <how it was run: for run 1, Opus with subagents started by the
Agent tool; for run 2, the orchestrator, a plan of tasks>.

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

Models, Tokens and Time are filled in step 3 (section 6) from the run's
exported conversation (`<YYYY-MM-DD>-runN-chat.md`), unless the run can see
them itself. Claude Code's Agent tool
results tell the main model each subagent's `total_tokens` and `duration_ms`;
run 1 copies those in. Whatever a run cannot see is left as `(step 3)`.

## 4. Run 1: Opus with subagents

In Norma, open a Claude Code conversation, set its model to Opus in the menu
of models, and paste this (or, in a new conversation on Opus with nothing
else said in it, type `/model-test-run @playground/model-test.md 1`):

````text
You are run 1 of a test that compares two ways of making the same
investigation. Work in this repository. Change no file except the report
named at the end.

THE INVESTIGATION

Read the repository from its root (start with CLAUDE.md, especially "Rules
that are easy to break") and find the places where the code may break three
of CLAUDE.md's rules.

Rule (a), "Never block the UI thread on disk": `std::fs`, `File::open`,
`read_dir`, `read_to_string`, `metadata`, `canonicalize`, or any blocking
`norma_model` function documented as "Blocking", called from `src/ui/` or
`src/app/` outside `cx.background_spawn` or background executor closures.

Rule (b), "No colour is written where it is used": `rgb(`, `rgba(`, `hsla(`
or colour literals in `src/ui/` outside `theme.rs`.

Rule (c), "The size of the code font is read as it is drawn": the numbers
`13.`, `20.` or `8.` used as a font size, a line height or a character width
outside `display.rs` and `settings.rs`.

For each finding give: `path:line`, the rule (a, b or c), a one-line quote of
the code, why it may break the rule, and confidence (high, medium or low).
Also say which candidates were checked and found fine, and why.

Split the work by area:
1. `src/ui/editor/`
2. `src/ui/assistant/` together with `src/ui/assistant.rs`
3. the rest of `src/ui/`
4. `src/app/` together with `src/main.rs`

Nothing in the code is to be changed: only the report is written.

HOW TO DO IT

1. Start four subagents with the Agent tool, one per area, all four in one
   message so that they run side by side. Tell each one: its area (and that
   it looks at no other), the three rules exactly as written above, that it
   changes nothing, and that it is to answer with its findings only: for
   each finding the five items above, then the candidates it checked and
   found fine. Tell it to read CLAUDE.md first.
2. When all four have answered, gather their findings. Check every
   high-confidence finding yourself by reading the line it names, and say
   in the report whether it holds. Drop a finding that does not.
3. Write the report to `investigations/<YYYY-MM-DD>-run1-opus.md`, with
   today's date, creating the folder if it is not there. It is in this
   shape, with these headings in this order: a title and the date; Run (run
   1, Opus with subagents); Summary (a table of the counts of high, medium
   and low findings for each rule, and a few sentences); Findings (a table
   for each rule: where, code, why, confidence); Checked and fine; Method
   (which subagent looked at which area, and what you checked yourself);
   Models used (a table: agent or task, provider, model); Tokens (a table:
   model, input, output, cache read, cache written, total); Time (a table:
   the whole run and each subagent); Notes.
4. In Models used, list yourself and each subagent with its model. In
   Tokens and Time, list each subagent's model, `total_tokens` and
   `duration_ms` exactly as its tool result gave them. Write `(step 3)` for
   your own tokens and for the total time of the run: you cannot see them.
5. Finish by saying where the report is and the number of findings for each
   rule.
````

When it is done, say nothing more in that conversation. Export it from a new
Claude Code conversation (`/model-test-export 1`) or from Norma's terminal
panel:

```sh
python3 -I .claude/skills/model-test-export/export.py 1
```

This writes `investigations/<YYYY-MM-DD>-run1-chat.md`: the conversation and
its figures, read from Claude Code's own record of the session (each
message's tokens once, the subagents included, and the time from the prompt
to the last line written). Nothing is said to the run, so its numbers stay as
they were.

## 5. Run 2: the orchestrator

Before the run, open ORCHESTRATION in the list of sessions and set the
models. Which provider each task runs on (Ollama or Claude Code) is decided
by the setup, through the kind the planner gives the task: for each kind of
work (planner, simple, look, medium, hard, integrator) there is a default and
a fallback model. So set `look` and `simple` to an Ollama model, and
`medium`, `hard` and the planner to Claude Code (for example Sonnet or Opus),
and the kinds in the plan decide between the two: the four tasks that look
go to Ollama, the one that writes the report to Claude Code. Ollama has to be
running for that.

Two more things in that sheet decide whether the tasks on Ollama can do their
work:

- CONTEXT: what a model of Ollama's is given at once. A task here reads
  CLAUDE.md (about 40,000 tokens) and then the files of its area, so "auto"
  (Ollama's own: 32,768 tokens on the owner's machine) is not enough:
  the task is refused once what it read no longer fits, and goes to its
  fallback. A larger size takes more memory, and no size was tried on this
  test yet: an area with large files (`src/ui/assistant.rs` alone is about
  45,000 tokens) may go to the fallback at 64k too.
- The fallback of `look`: a task that is refused, takes too long, or ends
  without the line `REPORT` over what it found goes to it. Set it to a model
  of Claude Code's (Haiku), or such a task simply fails and the report task
  is not started.

Norma itself tells each task that looks to write `REPORT` over what it found,
and tells each task which model planned, which it is given to, and which did
the tasks it needs: the prompt below need not say so.

Then open a conversation with the orchestrator (the first row of the menu of
models, or paste the block below into any conversation; it starts with
`/orchestrate `) and paste this (`/model-test-run @playground/model-test.md 2` copies it to the
clipboard):

````text
/orchestrate You are run 2 of a test that compares two ways of making the same investigation. Change no file except the report named at the end.

THE INVESTIGATION

Read the repository from its root (start with CLAUDE.md, especially "Rules that are easy to break") and find the places where the code may break three of CLAUDE.md's rules.

Rule (a), "Never block the UI thread on disk": `std::fs`, `File::open`, `read_dir`, `read_to_string`, `metadata`, `canonicalize`, or any blocking `norma_model` function documented as "Blocking", called from `src/ui/` or `src/app/` outside `cx.background_spawn` or background executor closures.

Rule (b), "No colour is written where it is used": `rgb(`, `rgba(`, `hsla(` or colour literals in `src/ui/` outside `theme.rs`.

Rule (c), "The size of the code font is read as it is drawn": the numbers `13.`, `20.` or `8.` used as a font size, a line height or a character width outside `display.rs` and `settings.rs`.

For each finding give: `path:line`, the rule (a, b or c), a one-line quote of the code, why it may break the rule, and confidence (high, medium or low). Also say which candidates were checked and found fine, and why.

Split the work by area:
1. `src/ui/editor/`
2. `src/ui/assistant/` together with `src/ui/assistant.rs`
3. the rest of `src/ui/`
4. `src/app/` together with `src/main.rs`

Nothing in the code is to be changed: only the report is written.

HOW TO PLAN IT

Make a plan of five tasks.

Tasks 1 to 4: one for each area, each of kind `look`. A task of this kind only reads: it changes no file. Tell each one its area (and that it looks at no other), the three rules exactly as written above, to read CLAUDE.md first, and to answer with its findings only: for each finding the five items above, then the candidates it checked and found fine. Each has no task it needs, and expects to touch no files.

Task 5: of kind `medium`, and it needs all of tasks 1 to 4. It gathers what the four said, checks every high-confidence finding by reading the line it names (dropping one that does not hold), and writes the report to `investigations/<YYYY-MM-DD>-run2-orchestrator.md`, with today's date, creating the folder if it is not there. Its `files` MUST list exactly that path, with today's date written in it, and no other file: Norma carries a file that git ignores into the changes only when the task names it.

The report has these headings in this order: a title and the date; Run (run 2, the orchestrator, a plan of five tasks); Summary (a table of the counts of high, medium and low findings for each rule, and a few sentences); Findings (a table for each rule: where, code, why, confidence); Checked and fine; Method (which task looked at which area, and what task 5 checked itself); Models used (a table: agent or task, provider, model); Tokens (a table: model, input, output, cache read, cache written, total); Time (a table: the whole run and each task); Notes.

Task 5 fills Method from what the four tasks said and from the plan, and Models used from what it is told of the models: which one planned, which did each of the four tasks, and which it is given to itself. In Tokens and Time it writes `(step 3)` in every place a number would go: it cannot see them.
````

When the run is done, the changes card lists the report as a file added. Click
Apply, or the report never reaches the folder (see section 7).

Say nothing more in that conversation: a message there is a new plan. Export
it as run 1's was (`/model-test-export 2`, or the script with `2`), which
writes `investigations/<YYYY-MM-DD>-run2-chat.md` with the run's last
**Spent** message as its figures.

## 6. Step 3: numbers and comparison

Done after both runs and both exports. Open a new Claude Code conversation
in Norma, set the model to Opus, and paste this as it is (or type
`/model-test-run @playground/model-test.md 3`): it finds what it needs in
`investigations/` and asks for nothing.

````text
You are step 3 of a test that compares two runs of the same investigation
(the rules of CLAUDE.md that the code may break; see playground/model-test.md).
Change no file except those named below. Do not change any code.

Find these four files in `investigations/` at the repository root, each the
newest of its kind by the date its name starts with (`ls investigations`):
- run 1's report, `<YYYY-MM-DD>-run1-opus.md`,
- run 2's report, `<YYYY-MM-DD>-run2-orchestrator.md`,
- run 1's exported conversation, `<YYYY-MM-DD>-run1-chat.md`,
- run 2's exported conversation, `<YYYY-MM-DD>-run2-chat.md`.
If a conversation is missing, or older than its run's report, run
`python3 -I .claude/skills/model-test-export/export.py` once and look again.
If any of the four is still missing, stop: change no file, and say which.
Say which four files you took.

Read both reports, and the Figures section of each conversation (what is
under it, the conversation itself, is there only to look things up in).
Run 1's figures are exact counts read from Claude Code's own record of the
session, the main conversation and each subagent apart; run 2's are the
run's last "Spent" message as Norma said it, rounded (`140.8k`).

Do this:

1. In each report, fill every place that says `(step 3)` (Tokens, Time, and
   Models used where it says so) from its conversation's figures. Where a
   figure is not there, write "not shown" and not a guess. Change nothing
   else in the two reports.

2. Write `investigations/<YYYY-MM-DD>-comparison.md`, with today's date,
   with these parts:
   - Findings both runs found: matched by `path:line` (a line or two apart
     is the same) and rule.
   - Findings only run 1 found, and findings only run 2 found: for each,
     read the code at that place and say whether the finding is real or not,
     and why.
   - Models, tokens and time side by side: a table with a column for each
     run, per model and in total, and a line saying what the two ways of
     counting do not share (run 1's are every call of the run's
     conversation and its subagents, exact; run 2's are each worker's as
     its Claude Code or Ollama said them, rounded, the planner's included).
   - A short verdict: which run found more real places, which found false
     ones, which was cheaper and faster, and what is worth trying next. Keep
     it to a paragraph.

3. Finish by saying where the three files are.
````

## 7. What to check by hand

- Both reports exist in `investigations/`: `<YYYY-MM-DD>-run1-opus.md` and
  `<YYYY-MM-DD>-run2-orchestrator.md`, with the two exported conversations,
  `<YYYY-MM-DD>-run1-chat.md` and `<YYYY-MM-DD>-run2-chat.md`, and after
  step 3 the comparison, `<YYYY-MM-DD>-comparison.md`.
- Each exported conversation has figures under Figures, not "Not shown".
- Run 2's report reached the folder through Apply on the changes card. The
  report is in a folder git ignores, so look for the file itself, not in
  `git status`. If it is not there, the last task did not name the path in
  its `files`, or Apply was not clicked.
- Nothing else in the repository changed: `git status` is clean apart from
  ignored files. Neither run was to change code, so any other file listed is
  a fault of the run.
- Step 3 named the four files it took, the newest of each kind, and left no
  `(step 3)` in the two reports, writing "not shown" only where the figures
  had nothing.
- In run 2's Method, every task that looked reported findings or a list of
  what it found fine. A task on Ollama that could not is said so in the run's
  last messages, with the model that took it over.
