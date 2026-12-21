# Run 2: the orchestrator (Norma)

Part of the model test (`test-scenario.md`). Norma's orchestrator makes the
same investigation as run 1: a planner, four tasks that look, and one that
writes the report.

## Before the run

Open ORCHESTRATION in the list of sessions and set the models. Which provider
each task runs on (Ollama or Claude Code) is decided by the setup, through the
kind the planner gives the task: for each kind of work (planner, simple, look,
medium, hard, integrator) there is a default and a fallback model. So set
`look` and `simple` to an Ollama model, and `medium`, `hard` and the planner
to Claude Code (for example Sonnet or Opus), and the kinds in the plan decide
between the two: the four tasks that look go to Ollama, the one that writes
the report to Claude Code. Ollama has to be running for that.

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

## The run

From a terminal, `scripts/model-test.sh norma` runs this block with the
same orchestrator and setup, without the window (planned, run and applied,
the words of the planner and each task shown as they come), and keeps the
conversation where `scripts/model-test.sh export` finds it. In Norma:

The block starts with `/orchestrate`, so it goes to Norma, not to a Claude
Code conversation. In any Claude Code conversation type

```text
/model-test-run @playground/orchestration/run-norma.md
```

which puts the block on the clipboard; then paste it into any conversation in
Norma (`/orchestrate` opens one with the orchestrator), or copy it from here.

````text
/orchestrate You are run 2 of a test that compares two ways of making the same investigation. Change no file except the report named at the end.

THE INVESTIGATION

Read the repository from its root (start with CLAUDE.md, especially "Rules that are easy to break") and find the places where the code may break three of CLAUDE.md's rules.

Rule (a), "Never block the UI thread on disk": `std::fs`, `File::open`, `read_dir`, `read_to_string`, `metadata`, `canonicalize`, `Path::is_dir`, `is_file` or `exists`, or any blocking `norma_model` function documented as "Blocking" (CLAUDE.md's Layout and the doc comments in `crates/model/src/` say which: search for the word Blocking itself, with no quotes in the pattern, and list those functions first), called from `src/ui/` or `src/app/` outside `cx.background_spawn` or background executor closures.

Rule (b), "No colour is written where it is used": `rgb(`, `rgba(`, `hsla(` or colour literals in `src/ui/` outside `theme.rs`.

Rule (c), "The size of the code font is read as it is drawn": the numbers `13.`, `20.` or `8.` used as a font size, a line height or a character width outside `display.rs` and `settings.rs`.

For each finding give: `path:line`, the rule (a, b or c), a one-line quote of the code, why it may break the rule, and confidence (high, medium or low). Also say which candidates were checked and found fine, and why.

A search for text is not enough. In your area, also read every function that handles a menu item, a click, a key, opening, saving or closing something, and say in the answer how many files you read.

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

## When it is done

The changes card lists the report as a file added. Click Apply, or the report
never reaches the folder (see "What to check by hand" in `test-scenario.md`).

Say nothing more in that conversation: a message there is a new plan. Export
it as run 1's was (`/model-test-export 2`, or the script with `2`), which
writes `investigations/<YYYY-MM-DD>-run2-chat.md` with the run's last
**Spent** message as its figures.

Then step 3 (`compare.md`).
