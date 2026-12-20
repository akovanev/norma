#!/usr/bin/env python3
"""Shows a run of the model test as it goes, and keeps it as Norma keeps a
conversation, for `scripts/model-test.sh`.

    claude -p --output-format stream-json --verbose … | stream.py claude [--keep DIR --prompt FILE]
    codex exec --json …                                | stream.py codex  [--keep DIR --prompt FILE]

Reads the program's JSON lines from stdin and writes what the model and its
subagents say and do to the terminal, as it comes. With `--keep`, the
conversation is written at the end into DIR as a chat of Norma's would be
(`<DIR>/script/<id>.json`: the prompt, the answers, the folder, and as
`resume` Claude Code's session or Codex's thread), which is all
`model-test-export/export.py` reads of it (`NORMA_CHATS=DIR`); the figures it
reads from the programs' own records, as for a run made in Norma.

Exits 1 when the program said it failed or said nothing that ends a turn.
"""

import glob
import json
import os
import sys
import time

COLOUR = sys.stdout.isatty() and not os.environ.get("NO_COLOR")


def paint(code, text):
    return f"\x1b[{code}m{text}\x1b[0m" if COLOUR else text


def short(text, most=110):
    line = (text or "").strip().splitlines()[0] if (text or "").strip() else ""
    return line if len(line) <= most else line[:most] + "…"


def out(text=""):
    print(text, flush=True)


def note(text):
    out(paint("1;36", "» " + text))


class Run:
    def __init__(self):
        self.resume = None
        self.answers = []  # what the model itself said, in order
        self.ok = None  # None: no end heard
        self.why = None

    def said(self, text):
        if text and text.strip():
            self.answers.append(text.strip("\n"))


# ---- Claude Code (stream-json) ----


def claude(lines, run):
    agents = {}  # tool_use id of an Agent/Task → its label

    for raw in lines:
        try:
            line = json.loads(raw)
        except ValueError:
            out(raw.rstrip())
            continue
        kind = line.get("type")
        parent = line.get("parent_tool_use_id")
        prefix = paint("2", f"  [{agents.get(parent, 'agent')}] ") if parent else ""
        if kind == "system" and line.get("subtype") == "init":
            run.resume = line.get("session_id")
            note(f"Claude Code {line.get('claude_code_version', '')} on {line.get('model', '?')}, session {run.resume}")
        elif kind == "assistant":
            for block in (line.get("message") or {}).get("content") or []:
                if block.get("type") == "text":
                    for text_line in block.get("text", "").splitlines():
                        out(prefix + text_line)
                    if not parent:
                        run.said(block.get("text", ""))
                elif block.get("type") == "tool_use":
                    name, given = block.get("name"), block.get("input") or {}
                    if name in ("Agent", "Task"):
                        label = given.get("description") or given.get("subagent_type") or "agent"
                        agents[block.get("id")] = label
                        note(f"{prefix.strip()} agent began: {label} ({given.get('subagent_type', 'general')}"
                             f"{', ' + given['model'] if given.get('model') else ''})".replace("  ", " ").strip())
                    else:
                        what = (given.get("file_path") or given.get("pattern") or given.get("command")
                                or given.get("path") or json.dumps(given)[:100])
                        out(prefix + paint("2", f"→ {name} {short(str(what))}"))
        elif kind == "user":
            for block in (line.get("message") or {}).get("content") or []:
                if not isinstance(block, dict) or block.get("type") != "tool_result":
                    continue
                if block.get("tool_use_id") in agents:
                    note(f"agent done: {agents[block['tool_use_id']]}")
                elif block.get("is_error"):
                    content = block.get("content")
                    if isinstance(content, list):
                        content = " ".join(c.get("text", "") for c in content if isinstance(c, dict))
                    out(prefix + paint("31", f"✗ {short(str(content))}"))
        elif kind == "result":
            run.ok = not line.get("is_error") and line.get("subtype") == "success"
            if not run.ok:
                run.why = line.get("result") or line.get("subtype")
            seconds = (line.get("duration_ms") or 0) / 1000
            usage = line.get("modelUsage") or {}
            spent = " · ".join(
                f"{model} {u.get('inputTokens', 0) + u.get('outputTokens', 0) + u.get('cacheReadInputTokens', 0) + u.get('cacheCreationInputTokens', 0):,}"
                for model, u in usage.items()
            )
            note(f"Over in {int(seconds // 60)}m {int(seconds % 60):02d}s" + (f" · tokens {spent}" if spent else ""))


# ---- Codex (exec --json) ----


def codex(lines, run):
    for raw in lines:
        try:
            line = json.loads(raw)
        except ValueError:
            out(raw.rstrip())
            continue
        kind = line.get("type", "")
        item = line.get("item") or {}
        what = item.get("type") or item.get("item_type") or ""
        if kind == "thread.started":
            run.resume = line.get("thread_id")
            note(f"Codex thread {run.resume}")
        elif kind == "turn.started":
            note("Turn began")
        elif kind == "item.started" and what == "command_execution":
            out(paint("2", f"→ $ {short(item.get('command', ''))}"))
        elif kind == "item.completed":
            if what in ("agent_message", "assistant_message"):
                text = item.get("text", "")
                out(text)
                run.said(text)
            elif what == "reasoning":
                out(paint("2;3", "· " + short(item.get("text", ""), 140)))
            elif what == "command_execution":
                code = item.get("exit_code")
                if code not in (0, None):
                    out(paint("31", f"  ✗ exit {code}: {short(item.get('command', ''))}"))
            elif what == "file_change":
                for change in item.get("changes") or []:
                    out(paint("33", f"  {change.get('kind', 'change')} {change.get('path', '')}"))
            elif what in ("mcp_tool_call", "web_search", "todo_list"):
                out(paint("2", f"→ {what} {short(json.dumps({k: v for k, v in item.items() if k not in ('id', 'type')}))}"))
            elif what:
                # A subagent's call, or anything else Codex says it did.
                out(paint("2", f"→ {what} {short(json.dumps({k: v for k, v in item.items() if k not in ('id', 'type')}))}"))
        elif kind == "turn.completed":
            run.ok = True
            usage = line.get("usage") or {}
            if usage:
                note("Turn over · " + ", ".join(f"{k} {v:,}" for k, v in usage.items() if isinstance(v, int)))
        elif kind == "turn.failed":
            run.ok = False
            run.why = (line.get("error") or {}).get("message") or "the turn failed"
            out(paint("31", f"✗ {run.why}"))
        elif kind == "error":
            out(paint("31", f"✗ {line.get('message', '')}"))


def newest_thread(since):
    """The thread of the newest rollout Codex wrote since `since`, should
    `thread.started` not have named it."""
    home = os.environ.get("CODEX_HOME") or os.path.expanduser("~/.codex")
    files = [p for p in glob.glob(os.path.join(home, "sessions", "*", "*", "*", "rollout-*.jsonl"))
             if os.path.getmtime(p) >= since]
    if not files:
        return None
    name = os.path.basename(max(files, key=os.path.getmtime))[: -len(".jsonl")]
    # rollout-<date>T<time>-<uuid>: the uuid is the last five parts.
    return "-".join(name.split("-")[-5:])


def keep(run, provider, folder, prompt, began):
    now = int(time.time() * 1000)
    chat = {
        "id": f"{int(time.time() * 1e6):x}-0",
        "title": short(prompt, 60),
        "provider": provider,
        "model": None,
        "effort": None,
        "resume": run.resume,
        "created": began,
        "updated": now,
        "parts": [{"kind": "mine", "text": prompt}]
        + [{"kind": "answer", "text": text} for text in run.answers]
        + ([{"kind": "note", "text": run.why, "error": True}] if run.why else []),
        "folders": [os.path.realpath(os.getcwd())],
    }
    os.makedirs(os.path.join(folder, "script"), exist_ok=True)
    path = os.path.join(folder, "script", chat["id"] + ".json")
    with open(path, "w", encoding="utf-8") as f:
        json.dump(chat, f)
        f.write("\n")
    return path


def main():
    args = sys.argv[1:]
    if not args or args[0] not in ("claude", "codex"):
        sys.exit(__doc__)
    which, keep_in, prompt = args[0], None, None
    if "--keep" in args:
        keep_in = args[args.index("--keep") + 1]
    if "--prompt" in args:
        with open(args[args.index("--prompt") + 1], encoding="utf-8") as f:
            prompt = f.read().strip()
    began = int(time.time() * 1000)
    run = Run()
    try:
        (claude if which == "claude" else codex)(sys.stdin, run)
    except KeyboardInterrupt:
        run.ok, run.why = False, "stopped"
    if which == "codex" and not run.resume:
        run.resume = newest_thread(began / 1000 - 1)
    if keep_in and prompt is not None:
        path = keep(run, which, keep_in, prompt, began)
        note(f"kept as {os.path.relpath(path)}")
    if run.ok is None:
        out(paint("31", "✗ the run did not say it ended"))
    sys.exit(0 if run.ok else 1)


if __name__ == "__main__":
    main()
