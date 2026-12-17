---
name: save-session
description: Save what this session found out and decided to .claude/sessions/, so a later session can pick it up. Use when the user asks to save, record or hand over the session's findings, or types /save-session.
---

# Save the session's findings

Write one Markdown file for this session in `.claude/sessions/`, then add it
to the index. The reader is a future session that has the code and
`CLAUDE.md` but none of this conversation.

## Steps

1. Name the file `YYYY-MM-DD-<short-topic>.md` (today's date, kebab-case
   topic). If this session already saved one, update that file instead of
   adding another.
2. Fill in the sections below. Leave a section out if it would be empty.
3. Add or update one line at the top of the list in
   `.claude/sessions/INDEX.md`: `- [YYYY-MM-DD topic](file.md) — one-line summary`.
   Newest first. Create the index if it is missing.
4. Tell the user the path of the file. Do not commit it unless asked.

## Sections

```markdown
# <Topic> — <YYYY-MM-DD>

Branch: <branch>, last commit <short hash>. Uncommitted: <yes/no, what>.

## Asked for
What the user wanted, in their terms, including how ambiguous requests
were read.

## Done
What was built or changed, by behaviour, with the files that hold it.

## Decisions and why
Each choice that was not obvious, the alternative, and the reason.

## Findings
Facts learned that the code does not show: how a library really behaves
(with the source file that proves it), traps hit, why something failed.

## Checked and not checked
What was run and passed. What was only checked offscreen. What the user
should try by hand.

## Open
Known gaps, risks, and the next steps in order.
```

## Rules

- Write what a later session cannot get from the code, `git log` or
  `CLAUDE.md`. Do not repeat those.
- Give exact names: files, functions, commands, error text.
- Say plainly what is unverified. Never record a guess as a fact.
- No secrets, tokens, or personal details.
- If a finding is a standing rule for the project, also propose adding it to
  `CLAUDE.md`; do not edit `CLAUDE.md` without the user agreeing.
