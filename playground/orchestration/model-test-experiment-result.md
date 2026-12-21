# Model test: result in short

2026-12-21. Source: `investigations/2026-12-21-comparison.md`.

**Machine:** Apple M3 Max, 48 GB.
**Local model:** qwen4:35b-a3b-nvfp4 (MLX), 35 GB, 256K context.
The same task three times: find the places where the code breaks three rules
of CLAUDE.md, in four areas of the code.

- **Run 1:** Opus 5.5 as lead, with four Opus 5.5 subagents.
- **Run 2:** the orchestrator. Opus 5.5 planned, qwen4 on Ollama (local) did
  the four looks, Sonnet 5.5 did task 5 (check and report).
- **Run 3:** Codex, gpt-6-luna, without subagents (none could be started; it
  went through the areas itself).

## Numbers

| | Run 1 (Opus) | Run 2 (orchestrator) | Run 3 (Codex) |
|---|---|---|---|
| Claude tokens | **22.71M** Opus (21.61M of it cache read) | **about 1.9M** (Opus 185.7k, Sonnet 1.7M) | none |
| Local tokens (qwen4) | none | **21.2M** (in ≈21.1M, out ≈41.8k) | none |
| Codex tokens | none | none | **171.0k** gpt-6-luna (150.5k of it cache read) |
| Time | **4m 15s** | **19m 28s** from Run (planner's 1m 13s before it not counted) | **29s** |
| Looks ran | side by side | most likely one after another (Ollama one at a time) | no looks: one conversation |

How the counts were made:

- Runs 1 and 3: exact. Every call is counted from each tool's own record;
  Codex reports its cached tokens apart, not checked against Claude Code's way.
- Run 2: each worker's own figure, rounded. Claude's cache read and written
  are one number, and Ollama counts no cache, so its whole context is "in"
  at every call. Most of run 1's tokens are cheap cache reads, so the totals
  do not compare as cost.

## Precision

| | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| Findings | 10 | 15 rows (7 places) | 0 |
| Real breaches | 3 | 3 (and 6 rows that are their callers) | 0 |
| Allowed by CLAUDE.md or not what the rule is for | 7 | 5 rows (3 places) | 0 |
| False | 0 | 1 | 0 |

- No finding was in all three runs: run 3 found nothing. Runs 1 and 2 both
  found the same three real breaches: opening and saving a workspace file on
  the UI thread (`workspace.rs:1470`, `:1504`) and an `is_dir` in
  `terminal.rs:286`; and both listed the quit-time saves CLAUDE.md allows.
- Neither run 1 nor run 2 found a real place the other missed. Only run 1:
  `main.rs:30`, `shell_path.rs`, `composer.rs`, `plan.rs`/`search.rs`, none
  real. Only run 2: `markdown.rs:298`, false (it follows the code font).
- Run 1's noise was five low rows it argued against itself. Run 2's was
  caller rows repeating the same sites and the allowed quit saves rated high.
  Run 3's zeros are not a result: its report says it did not read the handlers.

## Conclusion

Runs 1 and 2 found the same three real breaches. The orchestrator sent about
1.9M tokens to Claude against run 1's 22.7M, the rest local, but took 19m 28s
against 4m 15s, most likely because its four Ollama looks ran one after
another, and it padded its list with caller rows. Codex was the cheapest and
fastest (171k tokens, 29s) only because it did not do the work, and found
nothing.
