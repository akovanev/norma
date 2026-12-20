# Model test: result in short

2026-12-20. Source: `investigations/2026-12-20-comparison.md`.

**Machine:** Apple M3 Max, 48 GB.
**Local model:** qwen4:35b-a3b-nvfp4 (MLX), 36 GB, 256K context.

The same task twice: find the places where the code breaks three rules of
CLAUDE.md, in four areas of the code.

- **Run 1:** Opus 5.5 as lead, with four Opus 5.5 subagents.
- **Run 2:** the orchestrator. Sonnet 5.5 planned and did task 5. qwen4 on
  Ollama (local) did the four looks.

Run 3 (Codex, `run-codex.md`) was added after this test and is not in these
numbers; a later test that has it gets a column of its own.

## Numbers

| | Run 1 (Opus) | Run 2 (orchestrator) |
|---|---|---|
| Claude tokens | **8.51M** Opus (7.85M of it cache read) | **0.46M** Sonnet |
| Local tokens (qwen4) | none | **19.1M** (19.0M input) |
| Time | **3m 06s** | **23m 47s** |
| Looks ran | side by side | one after another |

Claude tokens went down about 18 times with the orchestrator. Time went up
about 8 times, and most of the work moved to a local model that costs no
money. The counts are not the same kind: run 1 is exact (cache counted at
every call), run 2 is each worker's own figure, rounded.

## Precision

| | Run 1 | Run 2 |
|---|---|---|
| Findings | 6 | 14 |
| Real breaches | 3 (the same in both) | 3 (the same) |
| Allowed by CLAUDE.md or not what the rule is for | 3 | 4 |
| False | 0 | 7 |

- Both found the same real ones: a workspace file read and written on the UI
  thread (`workspace.rs:1409`, `:1443`) and a `stat` in `terminal.rs:286`.
- Neither found a real breach the other missed. Whether both missed some was
  not checked.
- Run 2's extra 8 rows were all noise: the sidebar's, sessions' and message
  field's own font sizes (CLAUDE.md says they are not the code font), the
  Settings window, a read in `main()` before any window, and one more
  sanctioned save on quit.
- Run 1 had read the same places and put them under "checked and fine" with
  the reason. The local model reported them as findings.

## Conclusion

The orchestrator is far cheaper in Claude tokens and finds the same real
problems, but it is slow (the local model took 22 minutes of the 24) and its
local model over-reports: about half its findings are false. Run 1 is fast
and precise but spends 8.5M Opus tokens.

