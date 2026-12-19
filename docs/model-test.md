# Model test

A document to copy prompts from, to test models inside Norma. The same
investigation is run twice, once by a single strong model with subagents
(run 1) and once by the orchestrator (run 2), and the two are compared.

How to use it: read section 1, then paste the block of section 4 into a
Claude Code conversation in Norma, the block of section 5 into another, and
the block of section 6 into a third, one after the other.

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

Models, Tokens and Time are filled in step 3 (section 6) from the numbers
Norma shows, unless the run can see them itself. Claude Code's Agent tool
results tell the main model each subagent's `total_tokens` and `duration_ms`;
run 1 copies those in. Whatever a run cannot see is left as `(step 3)`.

## 4. Run 1: Opus with subagents

In Norma, open a Claude Code conversation, set its model to Opus in the menu
of models, and paste this:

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

Then open a conversation with the orchestrator (the first row of the menu of
models, or paste the block below into any conversation; it starts with
`/orchestrate `) and paste this:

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

Task 5 fills Method and Models used from what the four tasks said and from the plan. In Tokens and Time it writes `(step 3)` in every place a number would go: it cannot see them.
````

When the run is done, the changes card lists the report as a file added. Click
Apply, or the report never reaches the folder (see section 7).

## 6. Step 3: numbers and comparison

Done by hand after both runs. Open a new Claude Code conversation in Norma,
set the model to Opus, copy the figures Norma showed, and paste this with the
figures in place of the two lines in angle brackets:

````text
You are step 3 of a test that compares two runs of the same investigation
(the rules of CLAUDE.md that the code may break; see docs/model-test.md).
Both runs wrote a report in `investigations/` at the repository root:
`<YYYY-MM-DD>-run1-opus.md` and `<YYYY-MM-DD>-run2-orchestrator.md`. Read
both. Change no file except those named below. Do not change any code.

These are the figures Norma showed.

Run 1 (the line under the turn beside Copy: time and tokens per model, what
the conversation's Claude Code spent so far, its subagents included):
<paste the line here>

Run 2 (the run's "Spent" message: each planner, task and integrator with its
model, tokens and time, and the totals per model):
<paste the message here>

Do this:

1. In each report, fill every place that says `(step 3)` (Tokens, Time, and
   Models used where it says so) from the figures above. Where a figure is
   not there, write "not shown" and not a guess. Change nothing else in the
   two reports.

2. Write `investigations/<YYYY-MM-DD>-comparison.md`, with today's date,
   with these parts:
   - Findings both runs found: matched by `path:line` (a line or two apart
     is the same) and rule.
   - Findings only run 1 found, and findings only run 2 found: for each,
     read the code at that place and say whether the finding is real or not,
     and why.
   - Models, tokens and time side by side: a table with a column for each
     run, per model and in total, and a line saying what the two ways of
     counting do not share (run 1's figures are the conversation's, run 2's
     are of the run).
   - A short verdict: which run found more real places, which found false
     ones, which was cheaper and faster, and what is worth trying next. Keep
     it to a paragraph.

3. Finish by saying where the three files are.
````

## 7. What to check by hand

- Both reports exist in `investigations/`: `<YYYY-MM-DD>-run1-opus.md` and
  `<YYYY-MM-DD>-run2-orchestrator.md`, and after step 3 the comparison,
  `<YYYY-MM-DD>-comparison.md`.
- Run 2's report reached the folder through Apply on the changes card. The
  report is in a folder git ignores, so look for the file itself, not in
  `git status`. If it is not there, the last task did not name the path in
  its `files`, or Apply was not clicked.
- Nothing else in the repository changed: `git status` is clean apart from
  ignored files. Neither run was to change code, so any other file listed is
  a fault of the run.
- Step 3 left no `(step 3)` in the two reports.
