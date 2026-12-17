# Orion

Orion is my personal IDE project: a small, fast code editor written in Rust, built step by step.

It keeps the feature set deliberately minimal — the essentials of an editor, nothing more — and is meant to grow into an IDE with first-class support for agent workflows.

![Orion with the file tree, two panes of Rust code and a terminal](assets/screenshots/orion.png)

## Status

- Runs on macOS and Windows (Windows has not been built or run yet).
- Editing, tabs and split panes, find and replace, syntax colouring, a file tree, git status, an integrated terminal, and dark and light themes.
- No Run or Debug options — not yet.
- Agent flows are planned, not started.

## Getting started

```sh
cargo run                      # empty window
cargo run -- <folder>...       # open folders
cargo test                     # run all tests
```

See [CLAUDE.md](CLAUDE.md) for the project layout, rules and known gaps.
