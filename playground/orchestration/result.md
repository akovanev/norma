# Step 4: the short result

Part of the model test (`test-scenario.md`). Done after step 3
(`compare.md`): it writes the short result of the test into
`model-test-experiment-result.md`, replacing the one of the last test.
`scripts/model-test.sh` runs it last; by hand, open a new Claude Code
conversation on Opus and type

```text
/model-test-run @playground/orchestration/result.md
```

or paste the block below as it is.

````text
You are step 4 of a test that compares runs of the same investigation (see
playground/orchestration/test-scenario.md). Change no file except
playground/orchestration/model-test-experiment-result.md. Do not change any
code.

Find in `investigations/` at the repository root the newest
`<YYYY-MM-DD>-comparison.md` (`ls investigations`), and the reports and
exported conversations of the same date it names (`-run1-opus.md`,
`-run2-orchestrator.md`, `-run3-codex.md` if run 3 was made, and their
`-runN-chat.md`). If there is no comparison, stop: change no file, and say
so.

Read playground/orchestration/model-test-experiment-result.md as it is now:
it is the shape to keep. Then rewrite it for this test, in the same shape and
as short:

- the date of the test and the comparison it comes from;
- the machine line (chip, memory) and the local model line (the Ollama
  model, its size and context) from `investigations/.model-test/<date>-environment.md`
  (written by `scripts/model-test.sh`: the machine, Ollama's version, the
  setup as Norma keeps it, `ollama list`, and `ollama ps` after run 2), the
  newest one; the models that really did the work from run 2's Models used,
  which win over the setup where they differ; "none" if no task ran on
  Ollama. If there is no environment file, keep the last result's machine
  line and say "not checked" beside it;
- what each run was, a line each: run 1, run 2 (which model planned, which
  did the looks and the report), and run 3 if it was made (Codex's model,
  with subagents or without); if run 3 was not made, say so in a line;
- Numbers: a table with a column per run (Claude tokens, local tokens, Codex
  tokens, time, whether the looks ran side by side), from the comparison and
  the conversations' Figures, as they say them; a line on what the ways of
  counting do not share;
- Precision: a table with a column per run (findings, real breaches,
  allowed by CLAUDE.md or not what the rule is for, false), from the
  comparison's verdicts; then a few bullets: what all found, what only one
  found and whether it is real, where the noise came from;
- Conclusion: a short paragraph, from this test only.

Write no figure that is not in those files; where one is missing, write "not
shown". Finish by saying that the file was written and, in two lines, what
changed from the last result.
````
