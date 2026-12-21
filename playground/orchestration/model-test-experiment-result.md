# Model test: result in short

2026-12-21. Source: `investigations/2026-12-21-comparison.md`.

**Machine:** Apple M3 Max, 48 GB.
**Local model:** qwen4:35b-a3b-nvfp4 (MLX), 35 GB, 256K context.
The same task three times: find the places where the code breaks three rules
of CLAUDE.md, in four areas of the code.

- **Run 1:** Opus 5.5 as lead, with four Opus 5.5 subagents.
- **Run 2:** the orchestrator. Sonnet 5.5 planned and did task 5 (check and
  report). qwen4 on Ollama (local) did the four looks.
- **Run 3:** Codex, gpt-6-luna, with subagents (three agents; it did
  `src/app/` and `main.rs` itself).

## Numbers

| | Run 1 (Opus) | Run 2 (orchestrator) | Run 3 (Codex) |
|---|---|---|---|
| Claude tokens | **10.55M** Opus (9.86M of it cache read) | **0.48M** Sonnet | none |
| Local tokens (qwen4) | none | **17.8M** (in ≈17.8M, out 49.7k) | none |
| Codex tokens | none | none | **0.79M** gpt-6-luna (0.73M of it cache read) |
| Time | **3m 54s** | **30m 22s** | **1m 06s** |
| Looks ran | side by side | one after another (Ollama one at a time) | not shown |

How the counts were made:

- Runs 1 and 3: exact. Every call is counted from each tool's own record.
- Run 2: each worker's own figure, rounded. Claude's cache read and written
  are one number, and Ollama counts no cache, so its whole context is "in"
  at every call.

**Sleep:** the laptop slept for about 3 minutes during run 2 (Ollama's log
shows 3m 03s with no progress in one request, while its own timer counted
20 s). The times above are not reduced for it, because they already leave it
out: run 2's log file spans 34m 01s of wall clock, the script reports
"Over in 30m 58s", and the run's own time (30m 22s) is the sum of its steps.
The 3m 03s is the difference. Tokens are not affected.

## Precision

| | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| Findings | 8 | 6 | 0 |
| Real breaches | 3 | 0 | 0 |
| Allowed by CLAUDE.md or not what the rule is for | 5 | 5 | 0 |
| False | 0 | 1 | 0 |

- No finding was in all three runs. Runs 1 and 2 both named the settings
  read in `main.rs:27-31`, which is before any window and allowed.
- Only run 1 found the real ones: opening and saving a workspace file read
  and write the disk on the UI thread (`workspace.rs:1445`, `:1479`), and a
  small `is_dir` in `terminal.rs:286`. Runs 2 and 3 missed all three.
- Run 2's noise: terminal colours a program asked for (`terminal.rs:1230`,
  `:1232`), a drag ghost's text size (`sidebar.rs:543`), and a `home_dir`
  read put at the wrong line (`menus.rs:236`), the one false row. Its
  checker had already dropped all seven of qwen4's high findings.
- Run 1's other five were the quit-time saves CLAUDE.md allows, the
  `main.rs` read and a preview width, all labelled low.

## Conclusion

Only run 1 (Opus with subagents) found the real breaches, at 10.6M Opus
tokens and under four minutes. The orchestrator cut Claude tokens to 0.5M
but took 30 minutes and found none of them; what it kept was noise. Codex
was the cheapest and fastest (0.8M tokens, 1m 06s) and found nothing at all,
missing the two real breaches.
