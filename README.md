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

## Build on Windows

Windows has never been built or run yet, so expect rough edges; please
report what breaks.

**Install once** (PowerShell, Windows 10/11 x64):

```powershell
winget install Git.Git
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

- **Rust** through rustup. The exact version is pinned in
  `rust-toolchain.toml` and fetched by the first `cargo` command.
- **Visual Studio Build Tools** with *Desktop development with C++*: the
  linker, and `rc.exe`, which puts the icon into the exe. Its
  recommended parts include the **Windows 10/11 SDK**, which has
  `fxc.exe`; GPUI compiles its shaders with it, so the build fails
  without it.
- **Git**, which Norma's Git view runs. For the assistant: Claude Code
  (`claude`) and/or Ollama, if you use them.

Open a new terminal afterwards so `PATH` is up to date.

**Build the exe:**

```powershell
git clone https://github.com/akovanev/norma.git
cd norma
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
```

The script checks the tools above, runs `cargo build --release` (the
first build takes several minutes) and puts the result in
`dist\Norma\norma.exe` and `dist\Norma.zip`. The exe stands alone: copy
it anywhere, or pin it to the taskbar. It is not code-signed, so
SmartScreen warns on first start (More info → Run anyway).

Without the script: `cargo run --release` or
`cargo run --release -- <folder>` runs it, and `cargo build --release`
makes `target\release\norma.exe`.

**No Windows PC?** On GitHub, Actions → *Windows build* → Run workflow
builds it on a Windows runner; download `Norma-windows` from the run's
page.

In the terminal panel the shell is `powershell`. The menu bar is drawn in
the window (Windows has no native one in GPUI), and Ctrl is the main
modifier.

See [CLAUDE.md](CLAUDE.md) for the project layout, rules and known gaps.
