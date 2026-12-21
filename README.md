# Norma

Norma is my personal IDE project: a small, fast code editor written in Rust. It is being developed within Norma itself, apart from the initial commits.

Norma puts AI agents at its core, bringing Claude, Codex, and local Ollama models directly into your editor. Its built-in orchestrator lets you configure models and task-specific rules, and coordinate different models — from Opus to Astra — to get the job done.

![Norma: a Claude Code conversation running three agents in parallel, the code beside it, and the agents listed under the sessions](assets/screenshots/norma.png)

## Agents

- **Three providers in one panel**: your own Claude Code and Codex (with your
  settings, hooks and sign-in), and local Ollama models. One conversation per
  tab, kept per workspace and listed as sessions. Ollama gets read-only
  folder tools (list, read, search), each asked once for the folder; files
  that may hold secrets are asked about every time.
- **Every agent a model starts, live**: a tree with its model, tokens and
  time. Open any agent in its own read-only tab to follow what it is doing.
- **You decide what runs**: each tool asks with Allow / Deny, or use
  "Allow all" for the folder until you turn it off.
- **Answers link into the code**: click a path or a name to open the file
  or jump to where it is declared.
- **Profile**: whether each provider is installed and signed in, and how much
  of its usage limits you have used.
- **MCP servers** of Claude Code and Codex in one sheet: connect, reconnect,
  sign in, and add or remove servers (Ollama has none).
- **Around the message**: slash commands, effort level, pasted screenshots,
  `@` files, Add to Chat from the editor, search across all chats, and export
  to Markdown or PDF.

## Orchestration

New: tried against stand-ins and one real model test
([model test: one strong model with subagents vs. Norma's orchestrator](playground/orchestration/model-test-experiment-result.md)),
not yet on real coding tasks.

- **Orchestrator (Norma)**: pick it first in the model menu or type
  `/orchestrate <task>`. A planner splits the work into tasks that wait on a
  card; nothing runs until you click Run.
- **Change a task's model before Run**: Edit on a task of the card picks any
  model from any provider. Discarding a plan asks first.
- **Separate copies**: each task works in its own git copy, never your folder,
  with a default and a fallback model on Claude Code, Codex or Ollama, and a
  limit per provider on how many tasks run at once.
- **Changes come back on a card**: compare each file, then Apply (merged with
  what you changed meanwhile, never over it) or Discard. What collides goes to
  an integrator model.
- **Review** is a switch in the message row. When on, a reviewer model reads
  the combined changes before Apply and its findings are listed; when off, no
  review runs.
- **Spent table**: tokens and time per agent and model after every run,
  including the reviewer when it ran.
- **Workers live under Agents**: right-click one to stop it or give it to its
  fallback model.
- **Norma's subagents** for Claude Code and Codex, with a model for each role
  (`norma-simple`, `norma-look`, `norma-medium`, `norma-hard`, `norma-review`),
  set in ORCHESTRATION before starting a new chat. The **Subagents** switch in
  the message row offers them to the model, which decides how many to start.

## Build and run

### Requirements

Rust through [rustup](https://rustup.rs); the toolchain is pinned in
`rust-toolchain.toml`.

- **macOS**: the Command Line Tools (`xcode-select --install`).
- **Windows**: install once:

  ```powershell
  winget install Rustlang.Rustup
  winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
  ```

  The C++ tools bring the Windows SDK, whose `fxc.exe` GPUI needs for its
  shaders. Then continue in a new terminal.

### Run from source

```sh
cargo run --release                 # launch the IDE
cargo run --release -- <folder>...  # open folders (on Windows, e.g. C:\code\app)
cargo test                          # run all tests
```

### Install on macOS

```sh
scripts/bundle.sh             # build target/release/Norma.app
scripts/bundle.sh --install   # and copy it to /Applications
```

It's then started from Launchpad, Spotlight or the Dock like any other app,
and takes the `PATH` of your login shell, so Claude Code and its tools find
what they find in your terminal.

### Package on Windows

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
```

It checks the tools and builds `dist\Norma\norma.exe` (and
`dist\Norma.zip`), a standalone exe. It is unsigned, so SmartScreen warns
on first start (More info → Run anyway).

See [CLAUDE.md: layout, rules and known gaps](CLAUDE.md) for the project.
