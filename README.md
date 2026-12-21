# Norma

Plan with one model, write code with another, and choose a third for review.
Norma brings Claude Code, Codex, and local Ollama models together in a
lightweight code editor for macOS and Windows.

![Norma showing a chat, three active agents, and the code editor side by side](assets/screenshots/norma.png)

## Multi-model orchestration (experimental)

1. **Review the plan.** Type `/orchestrate <task>` to break a feature into
   tasks. Change the model and effort level for each task before you click **Run**.
2. **Run agents in parallel.** Each agent works in its own copy of the Git
   repository. Follow its progress, track token usage, or switch it to a
   fallback model.
3. **Get a second opinion.** Turn on **Review** to have another model check
   the combined changes. Inspect the findings and file diffs, then apply or
   discard the changes.

## Models and tools

- **Local models.** Use Ollama to explore your codebase with read-only
  file and search tools, or assign local models to tasks in a plan.
- **MCP servers.** Check connection status, sign in, and reconnect servers
  for Claude Code and Codex from one panel.

## Run from source

Install Rust with [rustup](https://rustup.rs) and the tools for your platform.

- **macOS** — Xcode Command Line Tools (`xcode-select --install`)
- **Windows** — Visual Studio 2022 Build Tools with the C++ workload and Windows SDK

From the repository root, run `cargo run --release` or open a project directly with
`cargo run --release -- <folder>`.
