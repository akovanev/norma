# Run 3: Codex

Part of the model test (`test-scenario.md`). The same investigation as run 1,
made by Codex in a Norma conversation with Codex: its strongest model, the
four areas given to Norma's own Codex subagent `norma-look`, on the model
ORCHESTRATION sets for it on the Codex side.
Run 3 is optional: step 3 (`compare.md`) takes it when its report is there.

## Before the run

- Turn Subagents On on the Codex side of ORCHESTRATION (and choose its
  roles' models there), and in the new conversation too: Norma then gives
  that Codex its roles (`norma-look` and the rest). From a terminal,
  `scripts/model-test.sh codex` gives `codex exec` the same roles as `-c
  agents.…` arguments (`crates/model/examples/agents.rs`).
- Open a new conversation with Codex in Norma (the menu of models, Codex's
  section; it is there only where Codex is installed) and choose Codex's
  strongest model in it, with the highest level of effort the model offers.
  Say nothing else in it first: what is said before the run is in its figures.
- Codex runs under the user's own settings; Norma sets neither its approvals
  nor its sandbox. With the usual `on-request` and a sandbox that only
  reads, writing the report (and making `investigations/`) asks leave: allow
  it on the card Norma shows. Allow nothing else; the run changes no other
  file.
- `/model-test-run` is a Claude Code skill and cannot run in Codex. Put the
  block on the clipboard from any Claude Code conversation:

```text
/model-test-run @playground/orchestration/run-codex.md
```

  (it copies the block, as it does for run 2's `/orchestrate`, and does none
  of its work), then paste it as the first message of the Codex conversation.
  Or copy the block below as it is.

````text
You are run 3 of a test that compares ways of making the same
investigation. Work in this repository. Change no file except the report
named at the end.

THE INVESTIGATION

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

For each finding give: `path:line`, the rule (a, b or c), a one-line quote of
the code, why it may break the rule, and confidence (high, medium or low).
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

HOW TO DO IT

1. Start four subagents of the role `norma-look` with your `spawn_agent` tool
   (its agent type `norma-look`, named in that tool's own description; try it
   before deciding it is not there), one per area, all four at
   once so that they run side by side. It only reads, and its model is the
   one ORCHESTRATION set for it. Tell each one: its area (and that it looks at
   no other), the three rules exactly as written above, that it changes
   nothing, and that it is to answer with its findings only: for each finding
   the five items above, then the candidates it checked and found fine. Tell
   it to read CLAUDE.md first. Start exactly four, not fewer. If the role `norma-look`
   is not there, or one will not start, do not use another kind: do the area
   (or all four) yourself, one after another, in the order above, and say so
   in Method and Notes.
   Do not end your turn while a subagent is still working: wait for each
   one (`wait_agent`) until it has answered. The run ends when your turn
   does, and any subagent still working ends with it, so a turn ended early
   leaves no report.
2. When all four areas are done, gather the findings. Check every
   high-confidence finding yourself by reading the line it names, and say in
   the report whether it holds. Drop a finding that does not.
3. Write the report to `investigations/<YYYY-MM-DD>-run3-codex.md`, with
   today's date, creating the folder if it is not there. It is in this
   shape, with these headings in this order: a title and the date; Run (run
   3, Codex, with subagents or without: say which); Summary (a table of the
   counts of high, medium and low findings for each rule, and a few
   sentences); Findings (a table for each rule: where, code, why,
   confidence); Checked and fine; Method (which subagent, or which step of
   yours, looked at which area, and what you checked yourself); Models used
   (a table: agent or task, provider, model); Tokens (a table: model, input,
   output, cache read, cache written, total); Time (a table: the whole run
   and each subagent or area); Notes.
4. In Models used, list yourself and each subagent (`norma-look`) with its
   model, provider Codex. In Tokens and Time write `(step 3)` in every place a number would
   go, for you and for each subagent: whatever you may be told of your own
   use, it is read from Codex's own record afterwards.
5. Finish by saying where the report is and the number of findings for each
   rule.
````

## When it is done

Say nothing more in that conversation. Export it from a Claude Code
conversation or from Norma's terminal panel:

```sh
python3 -I .claude/skills/model-test-export/export.py codex
```

This writes `investigations/<YYYY-MM-DD>-run3-chat.md`: the conversation and
its figures, read from Codex's own record of the thread
(`~/.codex/sessions/`, found by the thread id Norma kept for the chat).
Nothing is said to the run.

Then step 3 (`compare.md`).
