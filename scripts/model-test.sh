#!/usr/bin/env bash
# The model test (playground/orchestration/) from a terminal, start to end:
# run 1 (Opus with subagents), run 2 (Norma's orchestrator), run 3 (Codex),
# the export of each, step 3 (compare.md) and step 4 (result.md, which
# rewrites model-test-experiment-result.md). What each model says is shown
# as it comes.
#
#   scripts/model-test.sh [options] [step...]
#
# Steps, in the order they run whatever order they are given in:
#   opus     run 1: `claude -p` on Opus, the block of run-claude.md, given
#            Norma's subagents as ORCHESTRATION sets them up (`--agents`,
#            norma-look and the rest, on the models chosen there)
#   norma    run 2: Norma's orchestrator without the window
#            (crates/model/examples/orchestrate.rs), the block of
#            run-norma.md, planned, run and applied, with the setup the
#            ORCHESTRATION sheet keeps
#   codex    run 3: `codex exec` (workspace-write sandbox, subagents on),
#            the block of run-codex.md, given the roles ORCHESTRATION sets
#            up for Codex (norma-look and the rest, as `-c agents.…`)
#   export   .claude/skills/model-test-export/export.py of the runs made
#   compare  step 3: `claude -p` on Opus, the block of compare.md
#   result   step 4: `claude -p` on Opus, the block of result.md
# With none: all of them (codex only where Codex is installed).
# Runs 1 and 3 need "Subagents" On on the Claude Code and Codex sides of
# ORCHESTRATION (`claude_agents`, `codex_agents` in the setup); else they
# are refused. NORMA_SETUP names another setup file.
#
# Options:
#   --yes                 allow what run 2's workers ask (Bash above all)
#                         without asking; never what may hold secrets
#   --codex-model MODEL   run 3's model (Codex's default without)
#   --codex-effort LEVEL  run 3's effort, e.g. xhigh (Codex's own without)
#   --planner MODEL       run 2's planner (the setup's without)
#   --dry-run             say what would be run, run nothing
#
# The runs' conversations are kept in investigations/.model-test/chats
# (not among Norma's own), and the export reads them from there
# (NORMA_CHATS); each run's terminal output goes to
# investigations/.model-test/<date>-<step>.log as well. Everything lands in
# investigations/, which git ignores.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SCRIPT="$ROOT/scripts/model-test.sh"
cd "$ROOT"
SKILLS=.claude/skills
TEST=playground/orchestration
WORK=investigations/.model-test
CHATS="$WORK/chats"
DATE="$(date +%F)"

YES=""
CODEX_MODEL=""
CODEX_EFFORT=""
PLANNER=""
DRY=""
STEPS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --codex-model|--codex-effort|--planner)
      if [ -z "${2:-}" ] || [[ "$2" = -* ]]; then
        echo "Missing value for $1 (see --help)" >&2
        exit 64
      fi ;;
  esac
  case "$1" in
    --yes) YES=1 ;;
    --codex-model) CODEX_MODEL="$2"; shift ;;
    --codex-effort) CODEX_EFFORT="$2"; shift ;;
    --planner) PLANNER="$2"; shift ;;
    --dry-run) DRY=1 ;;
    -h|--help) sed -n '2,/^set -/ { /^#/p; }' "$SCRIPT" | sed 's/^# \{0,1\}//'; exit 0 ;;
    opus|claude|1) STEPS+=(opus) ;;
    norma|orchestrator|2) STEPS+=(norma) ;;
    codex|3) STEPS+=(codex) ;;
    export|compare|result) STEPS+=("$1") ;;
    *) echo "Not a step or option: $1 (see --help)" >&2; exit 64 ;;
  esac
  shift
done

codex_program() {
  command -v codex 2>/dev/null && return
  local app=/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex
  [ -x "$app" ] && echo "$app"
}
CODEX="$(codex_program || true)"

if [ ${#STEPS[@]} -eq 0 ]; then
  STEPS=(opus norma)
  if [ -n "$CODEX" ]; then STEPS+=(codex); else echo "Codex is not installed: run 3 is left out."; fi
  STEPS+=(export compare result)
fi
wants() { local s; for s in "${STEPS[@]}"; do [ "$s" = "$1" ] && return 0; done; return 1; }

say() { printf '\n\033[1;35m==== %s ====\033[0m\n' "$*"; }
run() {
  # Shows the command; runs it unless dry.
  printf '\033[2m$ %s\033[0m\n' "$*"
  [ -n "$DRY" ] || "$@"
}

[ -n "$DRY" ] || mkdir -p "$WORK" "$CHATS"
export NORMA_CHATS="$ROOT/$CHATS"
# Validate prompts in previews too, without replacing an earlier run's files.
prepare_prompt() {
  local prompt
  prompt="$(python3 -I "$SKILLS/model-test-run/block.py" "$1")" || {
    echo "$prompt" >&2
    return 1
  }
  if [[ ! "$prompt" =~ [^[:space:]] ]]; then
    echo "Empty prompt in $1" >&2
    return 1
  fi
  [ -n "$DRY" ] || printf '%s\n' "$prompt" > "$2"
}

# The tools a `claude -p` step may use without asking (anything else is
# refused, there being nobody to ask): reading, its subagents, and writing
# under investigations/.
READ_TOOLS="Read,Glob,Grep,Agent,Task,TodoWrite,Bash(ls:*),Bash(grep:*),Bash(rg:*),Bash(wc:*),Bash(date:*),Bash(mkdir -p investigations:*)"
WRITE_REPORTS="Edit(/$ROOT/investigations/**)"

# The subagents ORCHESTRATION sets up, as the providers are given them
# (crates/model/examples/agents.rs). Both say nothing and fail when the
# provider's subagents are off in the setup.
SETUP_ARGS=()
[ -n "${NORMA_SETUP:-}" ] && SETUP_ARGS=(--setup "$NORMA_SETUP")
agents_example() {
  cargo build --release -q -p norma-model --example agents || return 1
  target/release/examples/agents "$@" ${SETUP_ARGS[@]+"${SETUP_ARGS[@]}"}
}
SWITCH_HINT="turn Subagents On on that side of ORCHESTRATION in Norma (or give NORMA_SETUP another setup)"

# claude -p on Opus with the block of $1 as its prompt; more tools in $3;
# $5, if given, is the value of --agents.
claude_step() {
  local file="$1" log="$2" tools="$3" keep="${4:-}" agents="${5:-}"
  local prompt="$WORK/prompt-$(basename "$file" .md).txt"
  prepare_prompt "$file" "$prompt" || return 1
  local keep_args=()
  [ -n "$keep" ] && keep_args=(--keep "$CHATS" --prompt "$prompt")
  local agent_args=()
  [ -n "$agents" ] && agent_args=(--agents "$agents")
  printf '\033[2m$ claude -p --model opus %s--output-format stream-json --verbose --allowedTools %s < %s\033[0m\n' "${agents:+--agents <norma subagents> }" "$tools" "$prompt"
  [ -n "$DRY" ] && return 0
  # One argument a rule: some have spaces in them.
  local rules=()
  IFS=, read -r -a rules <<< "$tools"
  claude -p --model opus ${agent_args[@]+"${agent_args[@]}"} --output-format stream-json --verbose \
      --allowedTools "${rules[@]}" < "$prompt" \
    | python3 -I "$SKILLS/model-test-run/stream.py" claude ${keep_args[@]+"${keep_args[@]}"} \
    | tee "$log"
}

# What the test ran on, written for step 4 (result.md) to read: the machine,
# Ollama, and the setup as Norma keeps it (orchestration.json), so the result
# need not be told them by hand. Anything not found is left out.
ENVIRONMENT="$WORK/$DATE-environment.md"
write_environment() {
  {
    echo "# Environment of the test of $DATE"
    echo
    case "$(uname -s)" in
      Darwin)
        local cpu memory cores
        if cpu="$(sysctl -n machdep.cpu.brand_string 2>/dev/null)" &&
           memory="$(sysctl -n hw.memsize 2>/dev/null)" &&
           cores="$(sysctl -n hw.ncpu 2>/dev/null)" && [[ "$memory" =~ ^[0-9]+$ ]]; then
          echo "- Machine: $cpu, $(( memory / 1073741824 )) GB memory, $cores cores, macOS $(sw_vers -productVersion)"
        else
          echo "- Machine: $(uname -m), macOS $(sw_vers -productVersion)"
        fi ;;
      Linux)
        echo "- Machine: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | xargs), $(( $(awk '/MemTotal/ {print $2}' /proc/meminfo) / 1048576 )) GB memory, $(nproc) cores, $(uname -sr)" ;;
      *) echo "- Machine: $(uname -sm)" ;;
    esac
    if command -v ollama >/dev/null 2>&1; then
      echo "- Ollama: $(ollama --version 2>&1 | tail -1)"
    fi
    echo
    if [ -n "$PLANNER" ]; then echo "- Planner override: $PLANNER"; fi
    echo "## Setup (ORCHESTRATION, what was chosen; unset places go as Norma starts)"
    python3 -I - "${NORMA_SETUP:-}" <<'PY'
import json, os, sys
path = sys.argv[1] or next((p for p in (
    os.path.expanduser("~/Library/Application Support/Norma/orchestration.json"),
    os.path.join(os.environ.get("APPDATA", ""), "Norma", "orchestration.json"),
    os.path.expanduser("~/.config/Norma/orchestration.json")) if os.path.exists(p)), None)
if not path:
    print("- No setup file: every place is as Norma starts."); raise SystemExit
try:
    setup = json.load(open(path))
except Exception as error:
    print(f"- The setup could not be read: {error}"); raise SystemExit
def pick(slot):
    if slot is None:
        return "none"
    if not isinstance(slot, dict) or not slot.get("provider"):
        return "as Norma starts"
    return f'{slot.get("name") or slot.get("id")} ({slot["provider"]})'
for work, slots in (setup.get("work") or {}).items():
    print(f'- {work}: {pick(slots.get("default", "unset"))}; fallback {pick(slots.get("fallback", "unset"))}')
for key in ("at_once", "ollama_minutes", "ollama_context", "claude_agents", "agent_models", "codex_agents", "codex_agent_models"):
    if key in setup:
        print(f"- {key}: {json.dumps(setup[key])}")
PY
    if command -v ollama >/dev/null 2>&1; then
      echo
      echo "## Ollama's models on this machine (ollama list)"
      echo '```'
      ollama list 2>&1 | head -20 || true
      echo '```'
    fi
  } > "$ENVIRONMENT"
  cat "$ENVIRONMENT"
}

# What Ollama holds loaded (its context among it), right after run 2.
note_loaded() {
  command -v ollama >/dev/null 2>&1 || return 0
  { echo; echo "## Ollama after run 2 (ollama ps)"; echo '```'; ollama ps 2>&1 | head -10; echo '```'; } >> "$ENVIRONMENT"
}

FAILED=()
step() {
  # Runs step $1 (a function), going on to the next if it fails.
  local name="$1"; shift
  if ! "$@"; then
    printf '\033[1;31m%s failed\033[0m\n' "$name"
    FAILED+=("$name")
  fi
}

run_opus() {
  say "Run 1: Opus with Norma's subagents ($TEST/run-claude.md)"
  local agents
  if ! agents="$(agents_example claude)"; then
    echo "No Norma subagents for Claude Code: $SWITCH_HINT." >&2
    [ -n "$DRY" ] || return 1
    agents=""
  fi
  claude_step "$TEST/run-claude.md" "$WORK/$DATE-run1.log" "$READ_TOOLS,$WRITE_REPORTS" keep "$agents"
}

run_norma() {
  say "Run 2: Norma's orchestrator ($TEST/run-norma.md)"
  echo "Setup: ${NORMA_SETUP:-ORCHESTRATION in Norma}"
  local prompt="$WORK/prompt-run-norma.txt"
  prepare_prompt "$TEST/run-norma.md" "$prompt" || return 1
  # step invokes us in a conditional, where Bash ignores errexit.
  run cargo build --release -q -p norma-model --example orchestrate || return 1
  local args=(--folder "$ROOT" --chats "$CHATS" --review)
  [ -n "$YES" ] && args+=(--yes)
  [ -n "${NORMA_SETUP:-}" ] && args+=(--setup "$NORMA_SETUP")
  [ -n "$PLANNER" ] && args+=(--planner "$PLANNER")
  printf '\033[2m$ target/release/examples/orchestrate %s %s\033[0m\n' "${args[*]}" "$prompt"
  [ -n "$DRY" ] && return 0
  write_environment || return 1
  target/release/examples/orchestrate "${args[@]}" "$prompt" 2>&1 | tee "$WORK/$DATE-run2.log"
  local status=$?
  note_loaded
  return "$status"
}

run_codex() {
  say "Run 3: Codex ($TEST/run-codex.md)"
  if [ -z "$CODEX" ]; then echo "Codex is not installed."; return 1; fi
  local prompt="$WORK/prompt-run-codex.txt"
  prepare_prompt "$TEST/run-codex.md" "$prompt" || return 1
  # Codex's own limit on agent threads lets only three start by default
  # ("agent thread limit reached" for the fourth); the prompt asks for four.
  # 6 is enough whether or not the root thread counts.
  local args=(exec --json -C "$ROOT" --sandbox workspace-write --subagents
    -c agents.max_concurrent_threads_per_session=6)
  # The roles ORCHESTRATION sets up for Codex, as its own conversations get them.
  local roles
  if roles="$(agents_example codex "$ROOT/$WORK/codex-agents")"; then
    local line
    while IFS= read -r line; do args+=(-c "$line"); done <<< "$roles"
  else
    echo "No Norma subagents for Codex: $SWITCH_HINT." >&2
    [ -n "$DRY" ] || return 1
  fi
  [ -n "$CODEX_MODEL" ] && args+=(--model "$CODEX_MODEL")
  [ -n "$CODEX_EFFORT" ] && args+=(-c "model_reasoning_effort=\"$CODEX_EFFORT\"")
  printf '\033[2m$ codex %s - < %s\033[0m\n' "${args[*]}" "$prompt"
  [ -n "$DRY" ] && return 0
  "$CODEX" "${args[@]}" - < "$prompt" \
    | python3 -I "$SKILLS/model-test-run/stream.py" codex --keep "$CHATS" --prompt "$prompt" \
    | tee "$WORK/$DATE-run3.log"
}

run_export() {
  say "Export"
  local runs=()
  wants opus && runs+=(opus)
  wants norma && runs+=(norma)
  wants codex && runs+=(codex)
  # With no run among the steps, every run kept here.
  run python3 -I "$SKILLS/model-test-export/export.py" ${runs[@]+"${runs[@]}"}
}

run_compare() {
  say "Step 3: compare ($TEST/compare.md)"
  claude_step "$TEST/compare.md" "$WORK/$DATE-compare.log" \
    "$READ_TOOLS,$WRITE_REPORTS,Bash(python3 -I .claude/skills/model-test-export/export.py:*)"
}

run_result() {
  say "Step 4: the short result ($TEST/result.md)"
  claude_step "$TEST/result.md" "$WORK/$DATE-result.log" \
    "$READ_TOOLS,Edit(/$ROOT/$TEST/model-test-experiment-result.md)"
}

for s in opus norma codex export compare result; do
  wants "$s" || continue
  # The later steps pick the newest files, which could be from an older test.
  if [ ${#FAILED[@]} -gt 0 ] && [[ "$s" = export || "$s" = compare || "$s" = result ]]; then
    echo "Skipping $s because a previous step failed."
    continue
  fi
  step "$s" "run_$s"
done

say "Done"
ls -1 investigations/ 2>/dev/null | grep "^$DATE" || true
if [ ${#FAILED[@]} -gt 0 ]; then
  echo "Failed: ${FAILED[*]}"
  exit 1
fi
echo "Check by hand what $TEST/test-scenario.md lists at its end (git status above all)."
