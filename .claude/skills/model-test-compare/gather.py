#!/usr/bin/env python3
"""Gathers, mechanically, what the reports of the model test say, for
`/model-test-compare`. Prints Markdown on stdout; writes no file.

    python3 -I .claude/skills/model-test-compare/gather.py [report.md ...]

A leading `@` on a path is dropped. With no report, every
`investigations/*-run*-*.md` that is not a `-chat.md`, oldest name first.
Reports are read from `investigations/` at the repository root, or the
folder in MODEL_TEST_OUT (to try the script on copies).

For each report it reads the findings (rows of the tables under a
`Rule (x)` heading: where, rule, confidence) and, from the exported
conversation beside it (`<date>-runN-chat.md`), the Figures: tokens by
model and the time. Findings of different reports are matched by rule, file
and line (within 2). Judging which are real is left to the reader.
"""

import glob
import os
import re
import sys

ROOT = os.getcwd()
DIR = os.environ.get("MODEL_TEST_OUT") or os.path.join(ROOT, "investigations")
LINE = re.compile(r"([\w./+-]+\.\w+):(\d+)")
NAME = re.compile(r"^(\d{4}-\d{2}-\d{2})-run(\d+)-(.+)\.md$")


def cells(row):
    """The cells of a table row, `\\|` kept as a `|` inside a cell."""
    row = row.strip().strip("|").replace("\\|", "\x00")
    return [c.strip().replace("\x00", "|") for c in row.split("|")]


def findings(text):
    """(rule, file, line, confidence, where) for each row of a Rule table."""
    out = []
    rule = None
    for line in text.split("\n"):
        heading = re.match(r"#{2,4}\s.*?rule\s*\(([a-z])\)", line, re.I)
        if heading:
            rule = heading.group(1).lower()
            continue
        if re.match(r"#{1,4}\s", line):
            rule = None if "rule" not in line.lower() else rule
            continue
        if rule and line.lstrip().startswith("|"):
            row = cells(line)
            if len(row) < 2:
                continue
            places = LINE.findall(row[0])
            if not places:
                continue
            conf = (row[-1].split() or ["?"])[0].strip("*").lower()
            for path, number in places:
                out.append((rule, path, int(number), conf, row[0]))
    return out


def figures(chat):
    """What the conversation's Figures say: a list of lines."""
    if chat is None:
        return None
    with open(chat, encoding="utf-8") as f:
        text = f.read()
    part = text.split("## Conversation")[0]
    got = {"models": [], "time": None}
    in_models = False
    for line in part.split("\n"):
        if line.startswith("### Tokens by model"):
            in_models = True
            continue
        if line.startswith("#"):
            in_models = False
        if in_models and line.startswith("|") and not line.startswith("| ---"):
            row = cells(line)
            if row[0] != "Model" and len(row) >= 6:
                got["models"].append((row[0], f"{int(row[5]):,}"))
        whole = re.match(r"The whole run: ([^,]+),", line)
        if whole:
            got["time"] = whole.group(1)
        by = re.match(r"\*\*By model:\*\* (.*) — \*\*all\*\* (\S+) in (.+)$", line)
        if by:
            for piece in by.group(1).split(" · "):
                model, _, tokens = piece.rpartition(" ")
                got["models"].append((model, tokens))
            got["time"] = by.group(3).strip()
            got["all"] = by.group(2)
    return got


def label(path):
    m = NAME.match(os.path.basename(path))
    return f"run{m.group(2)}-{m.group(3)} ({m.group(1)})" if m else os.path.basename(path)


def main():
    args = [a.lstrip("@") for a in sys.argv[1:]]
    if args:
        reports = [a if os.path.exists(a) else os.path.join(DIR, os.path.basename(a)) for a in args]
    else:
        reports = sorted(
            p
            for p in glob.glob(os.path.join(DIR, "*-run*-*.md"))
            if NAME.match(os.path.basename(p)) and not p.endswith("-chat.md")
        )
    reports = [r for r in reports if not r.endswith("-chat.md")]
    if not reports:
        print("No reports found.")
        return 1
    missing = [r for r in reports if not os.path.exists(r)]
    if missing:
        print("Not found: " + ", ".join(missing))
        return 1

    names, found, figs = [], [], []
    for path in reports:
        with open(path, encoding="utf-8") as f:
            found.append(findings(f.read()))
        names.append(label(path))
        m = NAME.match(os.path.basename(path))
        chat = os.path.join(os.path.dirname(path), f"{m.group(1)}-run{m.group(2)}-chat.md") if m else None
        figs.append(figures(chat if chat and os.path.exists(chat) else None))

    print("## Files read\n")
    for path, fig in zip(reports, figs):
        shown = os.path.relpath(path, ROOT)
        shown = path if shown.startswith("..") else shown
        print(f"- `{shown}`" + ("" if fig else " (no exported conversation beside it: no figures)"))

    print("\n## Runs\n")
    print("| Run | Models and tokens (as the Figures say them) | Time | Findings (high/medium/low) | By rule |")
    print("|---|---|---|---|---|")
    for name, rows, fig in zip(names, found, figs):
        models = "; ".join(f"{m} {t}" for m, t in fig["models"]) if fig and fig["models"] else "not shown"
        time = (fig or {}).get("time") or "not shown"
        counts = [sum(1 for r in rows if r[3] == c) for c in ("high", "medium", "low")]
        rules = ", ".join(f"({r}) {sum(1 for x in rows if x[0] == r)}" for r in "abc") if rows else "none read"
        print(f"| {name} | {models} | {time} | {len(rows)} ({counts[0]}/{counts[1]}/{counts[2]}) | {rules} |")
    print("\nCounts are of places (a row naming two lines counts twice).")

    clusters = []  # {rule, file, lines, seen: {report index: conf}, where}
    for i, rows in enumerate(found):
        for rule, path, number, conf, where in rows:
            for c in clusters:
                if (
                    c["rule"] == rule
                    and c["file"] == path
                    and any(abs(number - n) <= 2 for n in c["lines"])
                ):
                    c["lines"].append(number)
                    c["seen"].setdefault(i, conf)
                    break
            else:
                clusters.append({"rule": rule, "file": path, "lines": [number], "seen": {i: conf}, "where": where})
    clusters.sort(key=lambda c: (c["rule"], c["file"], min(c["lines"])))

    def row(c):
        place = f"`{c['file']}:{min(c['lines'])}`"
        marks = " | ".join(c["seen"].get(i, "-") for i in range(len(names)))
        return f"| {place} | {c['rule']} | {marks} |"

    head = "| Where | Rule | " + " | ".join(names) + " |\n|---|---|" + "---|" * len(names)
    every = [c for c in clusters if len(c["seen"]) == len(names)]
    some = [c for c in clusters if len(c["seen"]) < len(names)]
    print("\n## Found by every run\n")
    print(head)
    for c in every:
        print(row(c))
    if not every:
        print("| (none) |")
    print("\n## Found by some runs only (read the code at each place: real or not)\n")
    print(head)
    for c in some:
        print(row(c))
    if not some:
        print("| (none) |")
    return 0


if __name__ == "__main__":
    sys.exit(main())
