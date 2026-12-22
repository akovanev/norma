# Step 3: numbers and comparison

Part of the model test (`test-scenario.md`). Done after runs 1 and 2
(`run-claude.md`, `run-norma.md`) and their exports. Run 3 (`run-codex.md`) is
optional: with its report and export in `investigations/` the step compares
three runs, without them two. It fills the figures into the reports and
writes `investigations/<YYYY-MM-DD>-comparison.md`.

This is not `/model-test-compare`: that skill compares any number of runs'
reports (other models, other dates) into `<date>-compare-….md`, and fills
nothing in.

Open a new Claude Code conversation in Norma, set the model to Opus, and
type:

```text
/model-test-run @playground/orchestration/compare.md
```

or paste the block below as it is: it finds what it needs in
`investigations/` and asks for nothing. Whether run 3 is compared is decided
by what it finds there.

````text
You are step 3 of a test that compares runs of the same investigation (the
rules of CLAUDE.md that the code may break; see
playground/orchestration/test-scenario.md). Change no file except those
named below. Do not change any code.

Find these files in `investigations/` at the repository root, each the
newest of its kind by the date its name starts with (`ls investigations`).
Runs 1 and 2 are required:
- run 1's report, `<YYYY-MM-DD>-run1-opus.md`,
- run 2's report, `<YYYY-MM-DD>-run2-orchestrator.md`,
- run 1's exported conversation, `<YYYY-MM-DD>-run1-chat.md`,
- run 2's exported conversation, `<YYYY-MM-DD>-run2-chat.md`.
Run 3 is optional:
- run 3's report, `<YYYY-MM-DD>-run3-codex.md`,
- run 3's exported conversation, `<YYYY-MM-DD>-run3-chat.md`.
If a conversation is missing, or older than its run's report, run
`python3 -I .claude/skills/model-test-export/export.py` once (it passes over
a run that was not made) and look again. If any of runs 1 and 2's four is
still missing, stop: change no file, and say which. Run 3 is compared when
its report is there; then its conversation must be there too, or stop and say
which is missing. With neither of run 3's files there, compare two runs and
say so: run 3 was not made. Say which files you took.

Read the reports, and the Figures section of each conversation (what is
under it, the conversation itself, is there only to look things up in).
Run 1's figures are exact counts read from Claude Code's own record of the
session, the main conversation and each subagent apart; run 2's are the
run's last "Spent" message as Norma said it, rounded (`140.8k`); run 3's are
exact counts read from Codex's own record of its thread, each agent apart
where there were agents (Input is without the cached tokens, Output holds the
reasoning ones; if its Figures say no agents were found while its report says
it started some, say so as a doubt of the figures).

Do this:

1. In each report, fill every place that says `(step 3)` (Tokens, Time, and
   Models used where it says so) from its conversation's figures. Where a
   figure is not there, write "not shown" and not a guess. Change nothing
   else in the reports.

2. Write `investigations/<YYYY-MM-DD>-comparison.md`, with today's date,
   with these parts:
   - Findings all runs found: matched by `path:line` (a line or two apart
     is the same) and rule. With three runs also those found by two of them
     (say which two).
   - Findings only one run found (name it), for each: read the code at that
     place and say whether the finding is real or not, and why. The same for
     those found by two of three and not the third.
   - Models, tokens and time side by side: a table with a column for each
     run (run 3's is Codex's), per model and in total, and a line saying
     what the ways of counting do not share (run 1's are every call of the
     run's conversation and its subagents, exact; run 2's are each worker's
     as its Claude Code or Ollama said them, rounded, the planner's
     included; run 3's are every model call of its thread and agents, exact,
     with the cached tokens counted apart as Codex says them, which was not
     checked against Claude Code's way).
   - A short verdict: which run found more real places, which found false
     ones, which was cheaper and faster, and what is worth trying next. Keep
     it to a paragraph.

3. Finish by saying where the files are, and whether two runs or three were
   compared.
````

The short result of the last such test is in
`model-test-experiment-result.md`; step 4 (`result.md`) writes it anew from
this comparison.
