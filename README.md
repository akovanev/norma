# Norma

Norma is my personal IDE project: a small, fast code editor written in Rust. It is being developed within Norma itself, apart from the initial commits.

Norma puts AI agents at its core, bringing Claude, Codex, and local Ollama models directly into your editor. Its built-in orchestrator lets you configure models and task-specific rules, and coordinate different models — from Opus to Astra — to get the job done.

**Small:** a ~16 MB app with no runtime to install.

![Norma: a Claude Code conversation running three agents in parallel, the code
beside it, and the agents at work listed under the sessions](assets/screenshots/norma.png)

## Agents

- **Claude Code in a panel**: your own install, with your settings and hooks.
  One conversation per tab, kept per workspace and listed as sessions.
- **Multi-agent runs, live**: every agent a model starts is shown in a tree
  with its model, tokens and time. Open any agent in its own read-only tab
  to follow what it's doing.
- **You decide what runs**: each tool asks with Allow / Deny, or use
  "Allow all" for the folder until you turn it off.
- **Answers link into the code**: click a path or a name to open the file
  or jump to where it's declared.
- **Local models via Ollama**, with read-only access to the folder.
- Slash commands, effort level, pasted screenshots, export to Markdown/PDF.

## Orchestration

New: tried against stand-ins and one real model test
([result](playground/orchestration/model-test-experiment-result.md)), not yet on
real coding tasks.

- **Orchestrator (Norma)**: pick it first in the model menu or type
  `/orchestrate <task>`. A planner splits the work into tasks shown on a card;
  nothing runs until you click Run.
- **Separate copies**: each task works in its own git copy, never your folder,
  on Claude Code or a local Ollama model, with a default and a fallback model.
- **Changes come back on a card**: compare each file, then Apply (merged with
  what you changed meanwhile, never over it) or Discard. What collides goes to
  an integrator model.
- **Workers live under Agents**: right-click one to stop it or give it to its
  fallback model; a Spent table gives tokens and time per model.
- **Review** in the message input asks the read-only `norma-review` agent
  to append independent findings after Claude Code or Codex changes code.
  In orchestration it reviews the combined changes before Apply.
- **Norma's subagents** for Claude Code and Codex let you choose a model
  for each role, including `norma-simple`, `norma-look`, `norma-medium`,
  `norma-hard` and `norma-review`. Set these in Orchestration before starting
  a new chat. Turn on **Subagents** in the message input to request parallel
  work on independent tasks. The model decides how many agents to start.

## Status

- Runs on macOS and Windows.
- No Run or Debug options — not yet.

## macOS

### Getting started

```sh
cargo run --release                 # launch the IDE
cargo run --release -- <folder>...  # open folders
cargo test                          # run all tests
```

### Install as an app

```sh
scripts/bundle.sh             # build target/release/Norma.app
scripts/bundle.sh --install   # and copy it to /Applications
```

It's then started from Launchpad, Spotlight or the Dock like any other app,
and takes the `PATH` of your login shell, so Claude Code and its tools find
what they find in your terminal.

## Windows

### Build

Install once:

```powershell
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

The C++ tools bring the Windows SDK, whose `fxc.exe` GPUI needs for its
shaders. Then, in a new terminal:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
```

It checks the tools and builds `dist\Norma\norma.exe` (and
`dist\Norma.zip`), a standalone exe. It is unsigned, so SmartScreen warns
on first start (More info → Run anyway).

To run it without making an exe:

```powershell
cargo run --release                  # empty window
cargo run --release -- C:\code\app   # open a folder
```

See [CLAUDE.md](CLAUDE.md) for the project layout, rules and known gaps.
