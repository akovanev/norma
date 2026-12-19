# Norma

Norma is my personal IDE project: a small, fast code editor written in Rust.

It keeps the feature set deliberately minimal and puts agents first: Claude Code
and local models through Ollama work right beside the code.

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
- **Model chains**: let Claude Code hand simple tasks to a local model, with
  a fallback model if it fails ([how it works](docs/model-chains.md)).
- Slash commands, effort level, pasted screenshots, export to Markdown/PDF.

## Status

- Runs on macOS and Windows (Windows has not been built or run yet).
- No Run or Debug options — not yet.

## Getting started

```sh
cargo run --release                 # launch the IDE
cargo run --release -- <folder>...  # open folders
cargo test                          # run all tests
```

## Install as an app (macOS)

```sh
scripts/bundle.sh             # build target/release/Norma.app
scripts/bundle.sh --install   # and copy it to /Applications
```

It's then started from Launchpad, Spotlight or the Dock like any other app,
and takes the `PATH` of your login shell, so Claude Code and its tools find
what they find in your terminal. The app is signed only for the Mac it was
built on.

See [CLAUDE.md](CLAUDE.md) for the project layout, rules and known gaps.
