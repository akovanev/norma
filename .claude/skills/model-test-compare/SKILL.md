---
name: model-test-compare
description: Compare runs of the model test made with different models or on different dates (their reports and exported conversations in investigations/), and write the comparison to investigations/. Use when the user types /model-test-compare, with report files (for example /model-test-compare @investigations/2026-12-20-run1-opus.md @investigations/2026-12-21-run2-orchestrator.md; run 3's is `<date>-run3-codex.md`) or none for every report there.
---

# Compare runs of the model test

Writes `investigations/<today>-compare-<short names>.md` from any number of
runs' reports. Every `@` on a path is dropped. With no arguments, every
`investigations/*-run*-*.md` that is not a `-chat.md`. Changes no other file
and no code. Do not run it inside a run's own conversation.

The shape is that of `investigations/2026-12-20-comparison.md` (if it is
there) and `playground/orchestration/model-test-experiment-result.md`.

## Steps

1. From the repository root gather the facts, which is mechanical:

   ```sh
   python3 -I .claude/skills/model-test-compare/gather.py [report.md ...]
   ```

   It prints the files read, a table of runs (models and tokens, time,
   findings by confidence and rule, from each report and from the Figures of
   the exported conversation `<date>-runN-chat.md` beside it), and the
   findings matched across the reports by rule, file and line (within 2),
   split into those every run has and those only some have. If it says a
   report or a conversation is missing, say which and stop, or go on without
   the figures if the user asks. Run 3 (Codex) is just one more report, with its exported conversation
   `<date>-run3-chat.md` beside it; its figures are exact, from Codex's own
   record. It needs at least two reports to compare;
   with one, say so and stop.

2. For each finding only some runs have, read the code at that place (and
   the report's own reason for it, and what the other runs said of the same
   place under Checked and fine) and say whether it is real, allowed by
   CLAUDE.md, or false, in a line with why. Also say, for the findings every
   run has, which are real (read them once; the rules' own exceptions are in
   CLAUDE.md). Change no code.

3. Write `investigations/<today>-compare-<short names>.md`, today's date and
   short names such as `run1-opus-vs-run2-qwen4` or `run1-opus-vs-run2-norma-vs-run3-codex` (made from the reports'
   names; replaced if it is there), with:
   - a title and the date, and the files taken;
   - a table of runs: models, Claude tokens, other tokens (a model that is
     not Claude's: Ollama's local ones, Codex's GPT, each said apart), time, findings by confidence and by rule (from the
     script's table; keep the figures as the Figures say them, and say which
     are exact and which are rounded);
   - findings every run has, with whether each is real;
   - findings only some runs have, each with its verdict and why;
   - a precision table per run: findings, real, allowed or not what the rule
     is for, false;
   - a short verdict: what each run cost, what each found that the others
     missed, how many of its findings were false, and what that says of the
     model or way of working.

4. Tell the user the path written and the verdict in two or three lines.

Say plainly what was not checked (a place not read, a run with no figures).
