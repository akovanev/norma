#!/usr/bin/env python3
"""Writes the conversations of the model test (playground/orchestration/) out to
`investigations/`, with their figures, read from disk: nothing is said in
the runs' own conversations, so their numbers stay as they were.

    python3 -I .claude/skills/model-test-export/export.py [opus|norma|codex] ...

The runs are named `opus` (run 1), `norma` (run 2) and `codex` (run 3);
`1`, `2` and `3` are the same runs (and `orchestrator` is `norma`). With no
argument, all three. A run that is not there is said so and passed over. For
each, the newest conversation Norma kept for this folder whose first message
starts "You are run N of a test" (for run 3 also of the provider Codex), or
is `/model-test-run <file>` of the run's file (`run-claude.md` for 1,
`run-norma.md` for 2) or `/model-test-run <file> N`, is
written to `investigations/<date>-runN-chat.md`, the date being the day it
was begun. Such a file is replaced; no other file is touched.

Run 1's figures are not in what Norma keeps (the line beside Copy is kept
nowhere), so they are read from Claude Code's own record of the session
(`~/.claude/projects/<folder>/<session>.jsonl` and its `subagents/`): each
message's usage once (a message is written on several lines, each with its
usage), from the run's prompt to the next prompt typed, and the subagents
started in between. Run 2's are the run's last `**Spent**` message, which
is part of the conversation. Run 3's are read from Codex's own record of the
thread it was run in (`~/.codex/sessions/**/rollout-*.jsonl`, found by the
thread id Norma kept as the chat's `resume`): see `codex_figures`. Only the
rollout files are read, never anything else of `~/.codex` (its `auth.json`
above all).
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
    if os.environ.get("NORMA_CHATS"):  # only to try the script out
        return os.environ["NORMA_CHATS"]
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


# The file each run's prompt is in (playground/orchestration/).
RUN_FILES = {1: "run-claude.md", 2: "run-norma.md", 3: "run-codex.md"}
# The names a run is asked for by, and the numbers that are the same.
RUN_NAMES = {1: "opus", 2: "norma", 3: "codex"}
ALIASES = {"1": 1, "2": 2, "3": 3, "orchestrator": 2, "claude": 1, **{n: r for r, n in RUN_NAMES.items()}}


def by_command(said, run):
    """The first message is `/model-test-run <file>` of the run's own file
    (with `1` after it or nothing), or, as the test was run before it had a
    file a run, `/model-test-run <file> <run>`. The file with or without a
    leading `@`."""
    words = said.split()
    if not words or words[0] != "/model-test-run" or len(words) not in (2, 3):
        return False
    if os.path.basename(words[1].lstrip("@")) == RUN_FILES.get(run):
        return len(words) == 2 or words[2] == "1"
    return len(words) == 3 and words[2] == str(run)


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
        if run == 3:
            # Pasted into Codex: there is no command to start it by.
            if chat.get("provider") == "codex" and said.startswith(start):
                found.append((chat.get("updated", 0), path, chat))
            continue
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


def codex_sessions():
    return os.path.join(os.environ.get("CODEX_HOME") or os.path.expanduser("~/.codex"), "sessions")


def codex_names():
    """Thread names Codex keeps in `session_index.jsonl` (id -> name). Only
    that file is read, for names; never `auth.json` or anything else."""
    path = os.path.join(os.path.dirname(codex_sessions()), "session_index.jsonl")
    names = {}
    try:
        for one in read_lines(path):
            if one.get("id"):
                names[one["id"]] = one.get("thread_name") or ""
    except OSError:
        pass
    return names


def rollout_of(thread):
    """The rollout file of Codex's thread `thread`: its name ends in the id."""
    hits = glob.glob(os.path.join(codex_sessions(), "*", "*", "*", f"rollout-*-{thread}.jsonl"))
    return hits[0] if hits else None


def codex_figures(thread, prompt):
    """Run 3's figures from Codex's own record of its thread.

    What a rollout holds (seen in codex-cli 0.179.0-alpha.5.1): a line is
    `{"timestamp", "type", "payload"}`. `event_msg`/`item_completed` with an
    item `UserMessage` is a message typed; `event_msg`/`task_started` and
    `task_complete` (with `duration_ms`) begin and end a turn, each with its
    `turn_id` and `root_turn_id`; `token_usage_record` is one model call,
    once (`response_id`, `model`, `usage`: `input_tokens` holding
    `cached_input_tokens`, `output_tokens` holding the reasoning ones,
    `total_tokens` their sum). The calls of a thread add up to the last
    `token_count` event's `total_token_usage`: that was checked. The same
    calls are counted here, from the run's prompt (the first message that
    starts as `prompt` does) to the next message typed.

    Agents Codex started are taken as the other threads whose calls carry the
    `root_turn_id` of one of the run's turns, or whose `session_meta` names
    this thread: UNTESTED, no rollout of a subagent was available. Whether the
    parent's own calls already hold theirs is not known either."""
    main = rollout_of(thread)
    if not main:
        return None, f"Codex's record of the thread `{thread}` was not found under ~/.codex/sessions."
    prompt = prompt.strip()
    turns, roots = set(), set()
    calls = {}  # response_id -> (thread, model, usage, time)
    spans = {}  # thread -> [first, last] time of the run's turns and calls
    state = "before"  # before, in, after
    last_start = None
    before_turn = None  # what was kept when the turn now under way began
    for line in read_lines(main):
        payload = line.get("payload") or {}
        kind = payload.get("type") if line.get("type") == "event_msg" else line.get("type")
        at = stamp(line["timestamp"]) if line.get("timestamp") else None
        if kind == "task_started":
            last_start = at
            if state == "in":
                before_turn = (set(turns), set(roots), spans[thread][1])
        elif kind == "item_completed" and (payload.get("item") or {}).get("type") == "UserMessage":
            item = payload["item"]
            text = "".join(c.get("text", "") for c in item.get("content") or [] if isinstance(c, dict)).strip()
            if state == "before" and text.startswith(prompt):
                state = "in"
                spans[thread] = [last_start or at, last_start or at]
            elif state == "in":
                # The next message typed: its turn (begun a line ago) is not the run's.
                state = "after"
                if before_turn:
                    turns, roots, spans[thread][1] = before_turn
        # Lines of the next turn come before its `task_started`, so only these
        # say what the run's turns and times are.
        if state != "in" or kind not in ("task_started", "task_complete", "token_usage_record", "token_count"):
            continue
        if payload.get("turn_id"):
            turns.add(payload["turn_id"])
        if payload.get("root_turn_id"):
            roots.add(payload["root_turn_id"])
        if at and spans.get(thread):
            spans[thread][1] = max(spans[thread][1], at)
        if line.get("type") == "token_usage_record" and payload.get("usage"):
            calls[payload.get("response_id")] = (thread, payload.get("model") or "?", payload["usage"])
    if state == "before":
        return None, "The run's prompt was not found in Codex's record of the thread."

    # Other threads (agents Codex started): UNTESTED.
    others = []
    if spans:
        begin = spans[thread][0].timestamp() - 5
        for path in glob.glob(os.path.join(codex_sessions(), "*", "*", "*", "rollout-*.jsonl")):
            if path == main or os.path.getmtime(path) < begin:
                continue
            lines = read_lines(path)
            meta = next((l.get("payload") or {} for l in lines if l.get("type") == "session_meta"), {})
            meta = {k: v for k, v in meta.items() if k != "base_instructions"}
            other = meta.get("id") or os.path.basename(path)
            ours = thread in json.dumps(meta) or any(
                (l.get("payload") or {}).get("root_turn_id") in roots for l in lines
            )
            if not ours:
                continue
            named = thread in json.dumps(meta)
            for l in lines:
                p = l.get("payload") or {}
                if p.get("root_turn_id") in roots:
                    pass
                elif named and l.get("timestamp") and (
                    spans[thread][0] <= stamp(l["timestamp"]) <= spans[thread][1] + datetime.timedelta(seconds=30)
                ):
                    pass  # named a child of the thread: what it did while the run went on
                else:
                    continue
                if l.get("timestamp"):
                    t = stamp(l["timestamp"])
                    span = spans.setdefault(other, [t, t])
                    span[0], span[1] = min(span[0], t), max(span[1], t)
                if l.get("type") == "token_usage_record" and p.get("usage"):
                    calls[p.get("response_id")] = (other, p.get("model") or "?", p["usage"])
            others.append(other)

    per_agent = {}
    for who, model, usage in calls.values():
        row = per_agent.setdefault(who, {}).setdefault(model, [0, 0, 0, 0, 0])
        cached = usage.get("cached_input_tokens", 0) or 0
        wrote = usage.get("cache_write_input_tokens", 0) or 0
        row[0] += (usage.get("input_tokens", 0) or 0) - cached - wrote
        row[1] += usage.get("output_tokens", 0) or 0
        row[2] += cached
        row[3] += wrote
        row[4] += 1
    names = codex_names()
    total = {}
    for models in per_agent.values():
        for model, row in models.items():
            kept = total.setdefault(model, [0, 0, 0, 0])
            for i in range(4):
                kept[i] += row[i]

    out = [
        "Read from Codex's own record of the thread "
        f"(`{os.path.relpath(main, os.path.expanduser('~'))}` under the home folder), "
        "from the run's prompt to the next message typed: each model call once "
        "(`token_usage_record`). Exact counts, not rounded. Codex's `input_tokens` "
        "holds the cached ones, so Input here is `input_tokens` less cache read and "
        "cache written; Output holds the reasoning tokens; Total is all four.",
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
    for who in sorted(per_agent, key=lambda w: (w != thread, spans[w][0].timestamp() if w in spans else 0)):
        label = "main conversation" if who == thread else "agent: " + (names.get(who) or who[:8])
        span = spans.get(who)
        time = took((span[1] - span[0]).total_seconds()) if span else "not shown"
        for model in sorted(per_agent[who]):
            i, o, r, w, n = per_agent[who][model]
            out.append(f"| {label} | {model} | {n} | {i} | {o} | {r} | {w} | {i + o + r + w} | {time} |")
    if not others:
        out += ["", "No other thread of Codex's was found for the run (no agents, or none recorded as read here)."]
    first = min(s[0] for s in spans.values())
    last = max(s[1] for s in spans.values())
    out += [
        "",
        f"The whole run: {took((last - first).total_seconds())}, "
        f"from {first.isoformat(timespec='seconds')} to {last.isoformat(timespec='seconds')} (UTC), "
        "from the run's first turn beginning to the last thing written by it or an agent of it.",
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
        how = (
            "(a conversation with Codex)"
            if run == 3
            else f"or is `/model-test-run` of {RUN_FILES.get(run)}"
        )
        return f"run {run} ({RUN_NAMES[run]}): no conversation of Norma's for this folder starts with " \
            f"\"You are run {run} of a test\" {how}."
    path, chat = found
    said = turns(chat)
    begun = datetime.datetime.fromtimestamp(chat.get("created", 0) / 1000)
    if run == 1:
        session = chat.get("resume")
        figures, why = (
            claude_figures(session) if session else (None, "Norma kept no session of Claude Code's for it.")
        )
    elif run == 3:
        thread = chat.get("resume")
        figures, why = (
            codex_figures(thread, first_said(chat))
            if thread
            else (None, "Norma kept no thread of Codex's for it.")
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
    return f"run {run} ({RUN_NAMES[run]}): {os.path.relpath(os.path.join(OUT, name), ROOT)}{note}"


def main():
    runs = []
    for arg in sys.argv[1:]:
        run = ALIASES.get(arg.lower())
        if run is None:
            print(f"Not a run: {arg} (opus or 1, norma or 2, codex or 3)")
        elif run not in runs:
            runs.append(run)
    if not runs and len(sys.argv) > 1:
        return
    for run in runs or [1, 2, 3]:
        print(export(run))


if __name__ == "__main__":
    main()
