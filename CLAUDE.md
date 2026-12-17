# Orion

A small code editor in Rust, in the spirit of VS Code, built step by step.

## Goals

- Runs on **macOS and Windows**.
- **Efficient in performance and memory.** Do work lazily and off the UI
  thread; build only what is on screen.
- Grows in small steps. The owner reviews each step before the next.

## Commands

```sh
cargo run                         # empty window
cargo run -- <folder>...          # open folders
cargo run -- x.orion-workspace    # open a workspace file
cargo test                        # unit tests of both crates + the UI test
cargo test --test ui              # the UI test only
cargo clippy --all-targets        # must be clean
cargo fmt
```

Run `cargo fmt`, `cargo clippy --all-targets`, `cargo test` and
`cargo build --release` before calling a step done.

The Rust version is pinned in `rust-toolchain.toml`; GPUI needs it.

## Layout

Two crates, split by which way dependencies point. Cargo's commands cover
both (`default-members`).

- `crates/model/` (`orion-model`) — logic and data. **Does not depend on
  `gpui`** (`grep -rn gpui crates/model` stays empty), so all of it is
  unit-tested without a window. The app reaches it as `crate::model`.
  - `buffer.rs` — text of a file: lines, edits, undo/redo, caret movement,
    loading, exact contents for saving. Counts its changes (`revision`) and
    remembers the first line changed (`take_changed_from`).
  - `syntax.rs` — colouring: a hand-written lexer per language (Python,
    JavaScript, TypeScript, JSON, HTML, Markdown) that reads one line and
    hands on what the next line starts inside; `Highlighter` keeps those.
  - `find.rs` — every place some text is in a buffer.
  - `file_tree.rs` — the tree of open folders, as a flat list of visible rows.
  - `file_ops.rs` — create, rename, trash, safe write, and write only if
    the file is unchanged on disk. Blocking.
  - `workspace_file.rs` — `.orion-workspace` files (JSON).
  - `text_field.rs`, `paths.rs` — small helpers.
- `src/ui/` — the window.
  - `workspace.rs` — root view: the workspace file, pickers, the title,
    quitting. `menu_bar.rs` is its in-window menu bar.
  - `sidebar.rs` — the `Sidebar` view: the tree, its selection (which
    follows the file being shown), reading folders. `tree_actions.rs` is
    its context menu and what the items do.
  - `editor/` — the `Editor` view: `mod.rs` (the open files, opening,
    drawing), `tabs.rs` (the row of tabs above the text, and dragging
    them), `saving.rs` (auto-save, Save, closing, quitting), `commands.rs`
    (keys, mouse, clipboard), `find.rs` (the find bar), `input.rs` (typed
    text from the system), `display.rs` (how a line is drawn and measured).
- `src/app/` — actions, menus, key bindings, and the handlers behind them.
- `tests/ui/` — the UI test: `harness.rs` plus one file per area.

## Rules that are easy to break

- **Never block the UI thread on disk.** Read directories and files with
  `cx.background_spawn`, then apply the result on the main thread.
- **Never overwrite or lose user data.** Creating and renaming refuse an
  existing name. Delete goes to the Trash after a confirmation. An unedited
  file must save back byte for byte. Closing a file, opening other folders
  and quitting save first; a file that can't be saved stays open.
- **Changes are saved by themselves** a second after the last one
  (`saving.rs`). Auto-save never replaces a file that something else changed
  or removed on disk since it was read: it stays unsaved, marked `!`, until
  the user chooses Save → Overwrite. Only one background write per file
  runs at a time, and Cmd+Q and the close button wait for it.
- **Open files are identified by `FileId`, not by tab position or path.**
  Tabs shift when one is closed and paths change on rename, while reads,
  writes and auto-save timers finish later.
- **Root folders are identified by `RootId`, not by position.** Positions
  shift when a folder is removed, and late directory reads would land in the
  wrong place.
- **Global actions are handled in `app/mod.rs` through `in_workspace`, which
  defers.** An action can arrive while the window is mid-update; updating it
  again right then fails silently.
- **The editor's font is set on the parent of its list.** GPUI measures the
  widest row before applying the list's own text style.
- Lists (`uniform_list`) must read through the view, not capture a copy of
  the data.
- **Syntax colour is colour only.** The caret and selection are measured
  with one plain run of the font (`display::shape`), so bold or italic
  pieces would put them in the wrong place. Token ranges are in bytes of
  the line; what is drawn has tabs as spaces, so they go through
  `display_colors`.
- **Everything that changes a buffer's text goes through `Buffer::splice`**,
  which is what tells the colours and the find bar that they are out of date.
- **A text field outside the text must not be drawn inside the element with
  the `Editor` key context**, or keys typed in it also edit the file (the
  find bar is a sibling of the text for this reason).
- A popup menu of a nested view still needs the whole window covered to
  swallow clicks; the workspace draws that cover for the sidebar's menu.

## Checking UI work

The live window cannot be seen or clicked from a Claude session on this
machine (screen capture and accessibility are denied). Instead:

```sh
ORION_SCREENSHOTS=<dir> cargo test --test ui
```

The UI test drives the real UI in a headless window with simulated mouse and
key events, and saves PNGs to look at. Add a scenario in `tests/ui/` for new
behaviour. System dialogs can't be answered there, so keep each one a thin
wrapper around a method the test can call directly.

Say plainly in reports what was only checked offscreen, and list what the
owner should try by hand (native menu bar, system dialogs, real keyboard,
Trash).

## GPUI

GPUI 0.3's API differs from what you may remember. Before using an API, read
the pinned source: `~/.cargo/registry/src/*/gpui-0.3.0/` (`examples/` and
`src/`), and `gpui_platform_macos-0.3.0` / `gpui_platform_windows-0.3.0` for
platform behaviour.

- macOS draws the menus natively. **Windows has no native menu bar in GPUI**,
  so the workspace draws one in the window. `ORION_MENU_BAR=1` forces it on
  macOS.
- The `font-kit` feature is required on macOS or no text is drawn.
- `runtime_shaders` is on by default so the Mac build needs only the Command
  Line Tools, not full Xcode.

## Git

Work is on the `folder-tree` branch. Commit and push only when the owner asks;
leave the newest step uncommitted and say so.

## Known gaps

- **Windows has never been built or run.** Cross-checking from the Mac stops
  in GPUI's build script for want of `llvm-rc`.
- Dock → Quit and logout save through GPUI's quit hook (macOS
  `applicationWillTerminate`; read in the source, not tried by hand), but
  can't ask or wait: a file that can't be saved there (changed on disk,
  write error, or a background save of it in flight at that instant) can
  lose its last changes. Cmd+Q and the close button ask and wait.
- Open files are read again from disk when their tab is clicked and when
  the window comes back to the front (read in the source and tested by
  calling the method; the activation itself is not simulated). A file
  changed by another program while Orion stays in front goes unnoticed
  until then. A file that vanished from disk keeps showing what it held.
- Auto-save is always on; there is no setting for it or for its delay.
- A file with unsaved changes that was changed on disk can only be
  overwritten or discarded; there is no way to compare or merge.
- Ctrl+Tab goes round the tabs in order, not by most recently used as in
  VS Code. A dragged tab can't be dropped between two tabs, only onto one,
  and the row does not scroll while dragging.
- The row of tabs builds every tab, not only the ones in view (GPUI's
  `uniform_list` is vertical only), and has no scrollbar.
- The sidebar's name field (New, Rename) and the find bar's field read raw
  key presses: no selection, no dead keys or input methods, and paste only
  in the find bar. The editor uses the system input handler and does not
  have these limits.
- Find has no replace, no whole-word or regular-expression search, and
  matches never span lines. It searches the whole file on the UI thread
  each time the words or the text change, and stops counting at 10,000.
- Syntax colouring is shallow: lexers, not parsers. No JSX; f-string
  braces, fenced code in Markdown and CSS in `<style>` get little or one
  colour; a `/` after `}` is taken as division. Only the six languages
  listed under Layout; one fixed dark theme.
- The first time a line far down a large file is drawn, every line above it
  is lexed on the UI thread (once; edits only redo from the changed line
  to what is on screen). Lines over 20,000 bytes are not coloured.
- The tree does not notice changes made outside the app.
- The `trash` crate describes itself as unmaintained; it is used only in
  `file_ops::trash`.
- Idle memory is about 98 MB in release and has not been profiled.
- Not built yet: replace, Shift+Tab, word delete, double-click word
  select, drag auto-scroll, file cut/copy/paste.

## Likely next steps

1. Replace in file, and whole-word and case options next to it.
2. Watch the disk: the tree and the file being shown notice changes made
   outside the app.
3. Build and run on Windows.
4. More languages for the colouring; the search and the first lexing of a
   large file off the UI thread.
