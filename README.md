# Norma

Norma is my personal IDE project: a small, fast code editor written in Rust.

It keeps the feature set deliberately minimal, focusing on the essentials of an editor while prioritizing first-class support for agent workflows.

![Norma with the file tree, two panes of Rust code and a terminal](assets/screenshots/norma.png)

## Status

- Runs on macOS and Windows (Windows has not been built or run yet).
- No Run or Debug options — not yet.

## Getting started

```sh
cargo run --release                 # launch the IDE
cargo run --release -- <folder>...  # open folders
cargo test                          # run all tests
```

See [CLAUDE.md](CLAUDE.md) for the project layout, rules and known gaps.
