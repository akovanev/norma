# Tabs and auto-save — 2026-12-16

Branch: `folder-tree`, last commit `e6a55f8`. Uncommitted: yes — the whole
of this step (tabs, auto-save, tests, CLAUDE.md, the two session skills).

## Asked for
- First "multiple vertical tabs", built as a column of tabs between the
  tree and the text. The user then rejected that: tabs must be horizontal
  and work as in VS Code, with no separate list of open file names. The
  column was replaced by a row of tabs above the text.
- "All changes in the editor saved by default in the edited file." Read as:
  auto-save, always on, with no setting to turn it off.
- Skills to save a session's findings and read them in a later session.

## Done
- `src/ui/editor/mod.rs`: `Editor` holds `files: Vec<OpenFile>` and
  `active`; each file has a `FileId`. `open`, `activate`, `load`,
  `reload_if_changed`, `remove`, `renamed`, `deleted`.
- `src/ui/editor/tabs.rs`: the row of tabs above the text, as wide as their
  names, scrolling sideways. `●` in place of `×` while unsaved, `!` for a
  save problem, the folder name beside files that share a name, middle
  click closes, a new tab opens next to the shown one. `show_neighbour`
  (Ctrl+Tab, Ctrl+Shift+Tab; Cmd+Alt+arrows on macOS, Ctrl+PageUp/Down
  elsewhere) and `tab_bounds` for tests. Notes (read-only, not saved) moved
  to a strip under the text; the file-name header is gone.
- `src/ui/editor/saving.rs`: `schedule_auto_save` (called from `edit` and
  `undo_or_redo` in `commands.rs`), `start_write` / `finish_write`, `save`,
  `write` (overwrite), `close`, `close_shown`, `close_all`, `discard`,
  `save_before_quit`, `save_all`, `SaveProblem`, `AUTO_SAVE_DELAY` (1 s).
- `src/model/file_ops.rs`: `write_file_if_unchanged`, with a unit test.
- `src/app/`: `CloseFile` (Cmd+W / Ctrl+W, File > Close File), `NextTab`,
  `PreviousTab`.
- `src/ui/workspace.rs`: `may_close` saves first and waits for a write in
  flight; `close_folders` calls `Editor::close_all`; `quit_unsaved`.
- Tests: `tests/ui/tabs.rs` (two scenarios); `editing::unsaved_changes`
  rewritten; harness gained `tabs`, `click_tab`, `close_tab`,
  `wait_for_auto_save`.

## Decisions and why
- Auto-save never writes over a file whose `Stamp` differs from the one
  known, nor recreates one that vanished: it sets
  `SaveProblem::ChangedOnDisk` and stops until Save → Overwrite. Reason: the
  "never overwrite or lose user data" rule.
- Auto-save failures show in the tab and header, never as a dialog: one
  dialog per second of typing would be unusable.
- Files are found by `FileId`, not index or path: tabs shift on close and
  paths change on rename while reads, writes and timers finish later. The
  old single `request` counter was dropped; it would have left earlier tabs
  stuck on `Loading`.
- One background write per file; a write asked for meanwhile is queued in
  `next_write`. Two could finish out of order and leave older text on disk.
- The auto-save timer is a `Task` stored on the file; replacing it cancels
  the previous wait. While text is being composed the task loops instead of
  rescheduling, so it never drops itself while running.
- Explicit Save and auto-save share `start_write`; the stamp check moved to
  the background thread (the old `save` did a blocking `stat` on the UI
  thread).
- The row of tabs is as tall as the old header (30 px), so `line_y` in the
  harness did not move. Notes sit under the text, not above it, so the text
  does not jump when one appears.
- The row is a plain scrolling `div`, building every tab: `uniform_list` is
  vertical only.
- Not built on purpose: an auto-save setting, dragging tabs to reorder.

## Findings
- Headless tests: `run_until_parked` does **not** fire timers; call
  `HeadlessAppContext::advance_clock` first
  (`gpui-0.3.0/src/app/headless_app_context.rs`). So `is_dirty` assertions
  right after typing still hold, and auto-save is tested with
  `Ui::wait_for_auto_save`.
- `Context::on_app_quit` runs synchronously from macOS
  `applicationWillTerminate` via `App::shutdown`
  (`gpui-0.3.0/src/app.rs`, `gpui_platform_macos-0.3.0/src/platform.rs`
  `will_terminate`). `cx.quit()` goes through the same path, hence the
  `quitting_unsaved` flag for "Don't Save". Read in source only.
- `background_spawn` on `AsyncWindowContext` needs `use gpui::AppContext`.
- A child's `on_click` with `cx.stop_propagation()` does stop the parent
  row's `on_click` (the `×` inside a tab).
- Typing "Auto " is two undo steps ("Auto", then the space).
- `Buffer::save_point` closes the undo group, so every auto-save ends the
  current undo step.
- GPUI has no per-side border colour (`border_t_color` does not exist); the
  line on the shown tab is an absolutely placed 1 px child.
- A `div` with `overflow_x_scroll` and no vertical scroll turns a vertical
  wheel into sideways scrolling (`gpui-0.3.0/src/elements/div.rs`).
  `ScrollHandle::bounds_for_item` gives unscrolled bounds; add `offset()`.
- Adding a File menu item moves the items below it 29 px down; the menu
  tests click by y coordinate (`tests/ui/menus.rs`, `context_menu.rs`).

## Checked and not checked
- Passed: `cargo fmt`, `cargo clippy --all-targets`, `cargo test` (66 unit
  tests, 18 UI scenarios), `cargo build --release`;
  `grep -rn gpui src/model` is empty.
- Offscreen only, with a simulated clock: the real one-second timer has
  never fired in a live window.
- To try by hand: auto-save after a pause; Cmd+W and File > Close File in
  the native menu; the three prompts (Save on a file changed elsewhere, `×`
  on such a tab, Cmd+Q with one open); Dock → Quit right after typing;
  Ctrl+Tab on a real keyboard; the `×` appearing on hover; wheel and
  trackpad scrolling of a full row of tabs; middle click.
- Windows: still never built.

## Open
- Dock → Quit / logout can't ask or wait: a file that can't be saved at that
  instant can lose its last changes.
- The shown tab is not re-read when another program changes the file; typing
  then gives `!`. Next: re-read unchanged tabs when the window regains focus.
- Tree selection does not follow the shown tab; tabs can't be dragged.
- Then, per CLAUDE.md: find in file; sidebar as its own view.
