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
cargo test                        # unit tests + the UI test
cargo test --test ui              # the UI test only
cargo clippy --all-targets        # must be clean
cargo fmt
```

Run `cargo fmt`, `cargo clippy --all-targets`, `cargo test` and
`cargo build --release` before calling a step done.

The Rust version is pinned in `rust-toolchain.toml`; GPUI needs it.

## Layout

One crate, split by which way dependencies point.

- `src/model/` — logic and data. **Must not import `gpui`**
  (`grep -rn gpui src/model` stays empty), so all of it is unit-tested
  without a window.
  - `buffer.rs` — text of a file: lines, edits, undo/redo, caret movement,
    loading, exact contents for saving.
  - `file_tree.rs` — the tree of open folders, as a flat list of visible rows.
  - `file_ops.rs` — create, rename, trash, safe write, and write only if
    the file is unchanged on disk. Blocking.
  - `workspace_file.rs` — `.orion-workspace` files (JSON).
  - `text_field.rs`, `paths.rs` — small helpers.
- `src/ui/` — the window.
  - `workspace.rs` — root view: folders, pickers, popups, quitting.
  - `sidebar.rs`, `menu_bar.rs`, `tree_actions.rs` — parts of the workspace
    view (`impl Workspace` blocks).
  - `editor/` — the `Editor` view: `mod.rs` (the open files, opening,
    drawing), `tabs.rs` (the row of tabs above the text), `saving.rs` (auto-save, Save,
    closing, quitting), `commands.rs` (keys, mouse, clipboard), `input.rs`
    (typed text from the system), `display.rs` (how a line is drawn and
    measured).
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
- A tab is read again from disk only when it is clicked. A file changed by
  another program while it is the one shown stays stale, and typing in it
  then leaves it unsaved with a `!`.
- Auto-save is always on; there is no setting for it or for its delay.
- A file with unsaved changes that was changed on disk can only be
  overwritten or discarded; there is no way to compare or merge.
- Tabs can't be reordered by dragging, and the tree's selection does not
  follow the tab being shown. Ctrl+Tab goes round the tabs in order, not by
  most recently used as in VS Code.
- The row of tabs builds every tab, not only the ones in view (GPUI's
  `uniform_list` is vertical only), and has no scrollbar.
- The sidebar's name field (New, Rename) reads raw key presses: no paste, no
  selection, no dead keys or input methods. The editor uses the system input
  handler and does not have these limits.
- The tree does not notice changes made outside the app.
- The `trash` crate describes itself as unmaintained; it is used only in
  `file_ops::trash`.
- Idle memory is about 98 MB in release and has not been profiled.
- Not built yet: find, syntax highlighting, Shift+Tab, word delete,
  double-click word select, drag auto-scroll, file cut/copy/paste.

## Likely next steps

1. Find in file.
2. Make the sidebar its own view, like the editor; then split into crates.
3. Read unchanged tabs again when the window regains focus.
4. The tree following the shown tab; dragging tabs to reorder.
