# Model test: result in short

2026-12-22. Source: `investigations/2026-12-22-comparison.md`.

**Machine:** Apple M3 Max, 48 GB (not checked: no environment file for this test).
**Local model:** qwen4:35b-a3b-nvfp4 on Ollama (size and context not shown).
The same task three times: find the places where the code breaks three rules
of CLAUDE.md, in four areas of the code.

- **Run 1:** Opus 5.5 as lead, with four `norma-look` subagents on Sonnet 5.5.
- **Run 2:** the orchestrator. Opus 5.5 planned, qwen4 on Ollama (local) did
  the four looks, Sonnet 5.5 did task 5 (check and report). Run 2 is the one
  from 2026-12-21; no newer run 2 was found.
- **Run 3:** Codex, gpt-6-luna as lead, with four `norma-look` subagents on
  gpt-6.2-sol.

## Numbers

| | Run 1 (Opus + Sonnet subagents) | Run 2 (orchestrator) | Run 3 (Codex + subagents) |
|---|---|---|---|
| Claude tokens | **28,426,329** (Opus 1,327,729, Sonnet 27,098,600), mostly cache read | **about 1.9M** (Opus 185.7k, Sonnet 1.7M) | none |
| Local tokens (qwen4) | none | **21.2M** (in 21.1M, out 41.8k) | none |
| Codex tokens | none | none | **9,539,568** (gpt-6-luna 825,852, gpt-6.2-sol 8,713,716); 624,145 without cache reads |
| Time | **8m 31s** | **19m 28s** from when its turn began, plan included | **3m 32s** |
| Looks ran | side by side | side by side, on one local GPU | not shown (the four agents' times add up to more than the run's) |

How the counts were made:

- Runs 1 and 3: exact, every call counted from each tool's own record. Codex's
  input holds its cached tokens, which the export takes apart; its agents
  start from the parent's conversation, so some of their cache reads are that
  context read again.
- Run 2: each worker's own figure, rounded. Claude's cache read and written
  are one number, and Ollama counts no cache, so its whole context is "in" at
  every round. Most of runs 1's and 3's tokens are cache reads, so the totals
  do not compare as cost.

## Precision

| | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| Findings | 16 | 15 rows (7 places) | 10 |
| Real breaches | 4 | 3 (and 6 rows that are their callers) | 3 |
| Allowed by CLAUDE.md or not what the rule is for | 12 | 5 rows (3 places) | 6 |
| False | 0 | 1 | 1 |

- All three found the same three real breaches: opening and saving a
  workspace file on the UI thread (`workspace.rs:1470`, `:1504`) and an
  `is_dir` in `terminal.rs:286`; and all three listed the quit-time saves
  that CLAUDE.md allows.
- Only run 1: `terminal.rs:328`, the `exists()` checks of `Terminal::spawn`,
  which is real (small cost). Only run 2: `markdown.rs:298`, false (it follows
  the code font). Only run 3: `markdown_view.rs:511`, a preview's list-mark
  width, false (a preview is not the code font).
- Run 1's noise was low rows it argued against itself. Run 2's was caller
  rows that repeat the same sites, and allowed quit saves rated high. Run 3's
  was the allowed quit saves (`history.rs:249` among them) rated high, and the
  terminal's program colours (`terminal.rs:1230`, `:1232`) listed low.

## Conclusion

All three runs found the same three real breaches, and only run 1 found a
fourth (`terminal.rs:328`) by following the call into `crates/model`. Run 3,
Codex with subagents, was the fastest and the smallest: 9.5M tokens (0.6M
without cache reads) in 3m 32s, against run 1's 28.4M in 8m 31s; but it rated
the documented quit saves high. Run 2 sent the fewest tokens to a paid model
(about 1.9M), the rest to the local model, but took 19m 28s and filled its
list with caller rows.
