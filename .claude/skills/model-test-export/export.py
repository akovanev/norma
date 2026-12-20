#!/usr/bin/env python3
"""Writes the conversations of the model test (playground/model-test.md) out to
`investigations/`, with their figures, read from disk: nothing is said in
the runs' own conversations, so their numbers stay as they were.

    python3 -I .claude/skills/model-test-export/export.py [1|2] ...

With no argument, both runs. For each, the newest conversation Norma kept
for this folder whose first message starts "You are run N of a test" or is `/model-test-run <file> N` is
written to `investigations/<date>-runN-chat.md`, the date being the day it
was begun. Such a file is replaced; no other file is touched.

Run 1's figures are not in what Norma keeps (the line beside Copy is kept
nowhere), so they are read from Claude Code's own record of the session
(`~/.claude/projects/<folder>/<session>.jsonl` and its `subagents/`): each
message's usage once (a message is written on several lines, each with its
usage), from the run's prompt to the next prompt typed, and the subagents
started in between. Run 2's are the run's last `**Spent**` message, which
is part of the conversation.
"""

import datetime
import glob
import json
import os
import sys

ROOT = os.getcwd()
# Elsewhere only to try the script out.
OUT = os.environ.get("MODEL_TEST_OUT") or os.path.join(ROOT, "investigations")


def norma_chats():
    """Where Norma keeps conversations: beside its settings."""
    if sys.platform == "darwin":
        base = os.path.expanduser("~/Library/Application Support/Norma")
    elif os.name == "nt":
        base = os.path.join(os.environ.get("APPDATA", ""), "Norma")
    else:
        base = os.path.join(
            os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")), "Norma"
        )
    return os.path.join(base, "chats")


def first_said(chat):
    for part in chat.get("parts", []):
        if part.get("kind") == "mine":
            return part.get("text", "")
    return ""


def by_command(said, run):
    """The first message is `/model-test-run <file> <run>`, the file with or
    without a leading `@`."""
    words = said.split()
    return (
        len(words) == 3
        and words[0] == "/model-test-run"
        and words[2] == str(run)
    )


def find_chat(run):
    """The newest kept conversation of run `run` in this folder."""
    start = f"You are run {run} of a test"
    found = []
    for path in glob.glob(os.path.join(norma_chats(), "*", "*.json")):
        try:
            with open(path, encoding="utf-8") as f:
                chat = json.load(f)
        except (OSError, ValueError):
            continue
        folders = [os.path.realpath(p) for p in chat.get("folders", [])]
        if os.path.realpath(ROOT) not in folders:
            continue
        said = first_said(chat).lstrip()
        if said.startswith("/orchestrate"):
            said = said[len("/orchestrate") :].lstrip()
        if said.startswith(start) or by_command(said, run):
            found.append((chat.get("updated", 0), path, chat))
    if not found:
        return None
    found.sort(key=lambda one: one[0])
    return found[-1][1], found[-1][2]


def turns(chat):
    """What was said, a turn each, as Norma exports it, with its notes."""
    out = []
    for part in chat.get("parts", []):
        kind = part.get("kind")
        text = (part.get("text") or "").strip("\n")
        if kind == "mine":
            if not text and part.get("pictures"):
                text = "(a picture)"
            out.append(["You", text])
        elif kind == "answer" and text.strip():
            if out and out[-1][0] == "Assistant":
                out[-1][1] += "\n\n" + text
            else:
                out.append(["Assistant", text])
        elif kind == "note" and text.strip():
            out.append(["Note", text])
    return out


def stamp(text):
    return datetime.datetime.fromisoformat(text.replace("Z", "+00:00"))


def took(seconds):
    """As Norma says it: 12s, 1m 05s, 1h 02m."""
    seconds = int(round(seconds))
    if seconds < 60:
        return f"{seconds}s"
    if seconds < 3600:
        return f"{seconds // 60}m {seconds % 60:02d}s"
    return f"{seconds // 3600}h {seconds % 3600 // 60:02d}m"


def is_prompt(line):
    """A message typed to the model, not a tool's answer, a note of Claude
    Code's own or the news that an agent in the background is done."""
    if line.get("type") != "user" or line.get("isMeta") or line.get("isSidechain"):
        return False
    content = line.get("message", {}).get("content")

    def typed(text):
        # A slash command typed (`/model-test-run …`) is written as
        # `<command-name>/…</command-name>`: a prompt all the same.
        text = text.lstrip()
        return not text.startswith("<") or "<command-name>" in text[:200]

    if isinstance(content, str):
        return typed(content)
    return any(
        block.get("type") == "text" and typed(block.get("text", ""))
        for block in content or []
    )


def read_lines(path):
    lines = []
    with open(path, encoding="utf-8") as f:
        for raw in f:
            try:
                lines.append(json.loads(raw))
            except ValueError:
                continue
    return lines


def usage_of(lines):
    """Each model's tokens in `lines`, each message counted once (its
    last line, which has the whole of its output), and the first and last
    time written."""
    messages = {}
    times = []
    for line in lines:
        if line.get("timestamp"):
            times.append(stamp(line["timestamp"]))
        message = line.get("message")
        if line.get("type") == "assistant" and isinstance(message, dict) and message.get("usage"):
            messages[message.get("id")] = (message.get("model") or "?", message["usage"])
    per_model = {}
    for model, usage in messages.values():
        row = per_model.setdefault(model, [0, 0, 0, 0])
        row[0] += usage.get("input_tokens", 0) or 0
        row[1] += usage.get("output_tokens", 0) or 0
        row[2] += usage.get("cache_read_input_tokens", 0) or 0
        row[3] += usage.get("cache_creation_input_tokens", 0) or 0
    return per_model, (min(times), max(times)) if times else None, len(messages)


def claude_figures(session):
    """Run 1's figures from Claude Code's record of `session`."""
    folder = os.path.join(
        os.path.expanduser("~/.claude/projects"),
        ROOT.replace(os.sep, "-").replace(".", "-"),
    )
    main = os.path.join(folder, session + ".jsonl")
    if not os.path.exists(main):
        hits = glob.glob(os.path.expanduser(f"~/.claude/projects/*/{session}.jsonl"))
        if not hits:
            return None, f"Claude Code's record of the session `{session}` was not found."
        main = hits[0]
    lines = read_lines(main)
    prompts = [at for at, line in enumerate(lines) if is_prompt(line)]
    if not prompts:
        return None, "No prompt was found in Claude Code's record of the session."
    end = prompts[1] if len(prompts) > 1 else len(lines)
    run = lines[prompts[0] : end]
    started = set()
    for line in run:
        message = line.get("message")
        if line.get("type") == "assistant" and isinstance(message, dict):
            for block in message.get("content") or []:
                if isinstance(block, dict) and block.get("type") == "tool_use":
                    started.add(block.get("id"))

    rows = []  # (who, per_model, span, calls)
    main_usage, main_span, main_calls = usage_of(run)
    rows.append(("main conversation", main_usage, main_span, main_calls))
    sub_folder = os.path.join(main[: -len(".jsonl")], "subagents")
    for path in sorted(glob.glob(os.path.join(sub_folder, "*.jsonl"))):
        meta_path = path[: -len(".jsonl")] + ".meta.json"
        try:
            with open(meta_path, encoding="utf-8") as f:
                meta = json.load(f)
        except (OSError, ValueError):
            meta = {}
        if meta.get("toolUseId") not in started:
            continue
        usage, span, calls = usage_of(read_lines(path))
        who = "subagent: " + (meta.get("description") or os.path.basename(path))
        rows.append((who, usage, span, calls))

    spans = [span for _, _, span, _ in rows if span]
    whole = (min(s[0] for s in spans), max(s[1] for s in spans)) if spans else None
    total = {}
    for _, usage, _, _ in rows:
        for model, row in usage.items():
            kept = total.setdefault(model, [0, 0, 0, 0])
            for i in range(4):
                kept[i] += row[i]

    out = [
        "Read from Claude Code's own record of the session "
        f"(`{os.path.relpath(main, os.path.expanduser('~'))}` under the home folder), "
        "from the run's prompt to the next prompt typed: each message's usage once, "
        "the subagents it started included. Exact counts, not rounded.",
        "",
        "### Tokens by model",
        "",
        "| Model | Input | Output | Cache read | Cache written | Total |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for model in sorted(total):
        i, o, r, w = total[model]
        out.append(f"| {model} | {i} | {o} | {r} | {w} | {i + o + r + w} |")
    out += [
        "",
        "### By agent",
        "",
        "| Agent | Model | Calls | Input | Output | Cache read | Cache written | Total | Time |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for who, usage, span, calls in rows:
        time = took((span[1] - span[0]).total_seconds()) if span else "not shown"
        for model in sorted(usage) or ["?"]:
            i, o, r, w = usage.get(model, [0, 0, 0, 0])
            out.append(
                f"| {who} | {model} | {calls} | {i} | {o} | {r} | {w} | {i + o + r + w} | {time} |"
            )
    if whole:
        out += [
            "",
            f"The whole run: {took((whole[1] - whole[0]).total_seconds())}, "
            f"from {whole[0].isoformat(timespec='seconds')} to "
            f"{whole[1].isoformat(timespec='seconds')} (UTC), from the prompt to the "
            "last thing written by it or a subagent.",
        ]
    return "\n".join(out), None


def spent_figures(said):
    """Run 2's figures: its last `**Spent**` message, as it was said."""
    for who, text in reversed(said):
        if who != "Assistant":
            continue
        at = text.rfind("**Spent**")
        if at >= 0:
            return (
                "The run's last `**Spent**` message, as Norma said it (it is in the "
                "conversation below too). Tokens are rounded as Norma shows them.\n\n"
                + text[at:].strip()
            ), None
    return None, "No `**Spent**` message was found in the conversation."


def export(run):
    found = find_chat(run)
    if not found:
        return f"run {run}: no conversation of Norma's for this folder starts with " \
            f"\"You are run {run} of a test\"."
    path, chat = found
    said = turns(chat)
    begun = datetime.datetime.fromtimestamp(chat.get("created", 0) / 1000)
    if run == 1:
        session = chat.get("resume")
        figures, why = (
            claude_figures(session) if session else (None, "Norma kept no session of Claude Code's for it.")
        )
    else:
        figures, why = spent_figures(said)

    model = chat.get("model") or {}
    lines = [
        f"# Run {run}: the conversation, exported",
        "",
        f"Conversation: {chat.get('title', '')}",
        f"Provider: {chat.get('provider', '?')}"
        + (f", model {model.get('resolved') or model.get('id')}" if model else ""),
        f"Begun: {begun.isoformat(timespec='seconds')} (local time)",
        f"Kept by Norma as: `{os.path.basename(path)}`",
        f"Written by `.claude/skills/model-test-export/export.py`, nothing said to the run.",
        "",
        "## Figures",
        "",
        figures if figures else f"Not shown: {why}",
        "",
        "## Conversation",
    ]
    for who, text in said:
        lines += ["", "---", "", f"## {who}", "", text]
    os.makedirs(OUT, exist_ok=True)
    name = f"{begun.date().isoformat()}-run{run}-chat.md"
    with open(os.path.join(OUT, name), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    note = "" if figures else f" (figures not shown: {why})"
    return f"run {run}: {os.path.relpath(os.path.join(OUT, name), ROOT)}{note}"


def main():
    runs = [int(arg) for arg in sys.argv[1:] if arg in ("1", "2")] or [1, 2]
    for run in runs:
        print(export(run))


if __name__ == "__main__":
    main()
