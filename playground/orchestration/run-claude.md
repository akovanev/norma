# Run 1: Opus with Norma's subagents

Part of the model test (`test-scenario.md`). One strong model makes the
investigation with four subagents side by side, Norma's own (`norma-look`
and the rest), on the models ORCHESTRATION sets for them.

In Norma, turn Subagents On on the Claude Code side of ORCHESTRATION (and
choose the models of its rows there), open a new Claude Code conversation,
set its model to Opus in the menu of models, turn Subagents on in it, and
with nothing else said in it type:

```text
/model-test-run @playground/orchestration/run-claude.md
```

or paste the block below as it is. `scripts/model-test.sh opus` does the same
from a terminal, giving `claude -p` the subagents the setup has
(`--agents`, from `crates/model/examples/agents.rs`).

````text
You are run 1 of a test that compares two ways of making the same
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

1. Start four subagents with the Agent tool, one per area, all four in one
   message so that they run side by side. They are to be Norma's own
   subagent `norma-look` (`subagent_type: "norma-look"`): it only reads, and
   its model is the one ORCHESTRATION set for it. Use no other kind. If
   `norma-look` is not among the agents you can start, say so in Notes and
   stop: do not use a general-purpose agent in its place. Tell each one: its area (and that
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
   1, Opus with Norma's subagents); Summary (a table of the counts of high, medium
   and low findings for each rule, and a few sentences); Findings (a table
   for each rule: where, code, why, confidence); Checked and fine; Method
   (which subagent looked at which area, and what you checked yourself);
   Models used (a table: agent or task, provider, model); Tokens (a table:
   model, input, output, cache read, cache written, total); Time (a table:
   the whole run and each subagent); Notes.
4. In Models used, list yourself and each subagent (its name, `norma-look`)
   with the model its tool result or its record names; if none is named, the
   model its definition gave it, said so in Notes. In
   Tokens and Time, list each subagent's model, `total_tokens` and
   `duration_ms` exactly as its tool result gave them. Write `(step 3)` for
   your own tokens and for the total time of the run: you cannot see them.
5. Finish by saying where the report is and the number of findings for each
   rule.
````

## When it is done

Say nothing more in that conversation. Export it from a new Claude Code
conversation (`/model-test-export 1`) or from Norma's terminal panel:

```sh
python3 -I .claude/skills/model-test-export/export.py 1
```

This writes `investigations/<YYYY-MM-DD>-run1-chat.md`: the conversation and
its figures, read from Claude Code's own record of the session (each
message's tokens once, the subagents included, and the time from the prompt
to the last line written). Nothing is said to the run, so its numbers stay as
they were.

Then run 2 (`run-norma.md`).
