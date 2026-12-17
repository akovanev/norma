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
    JavaScript, TypeScript, JSON, HTML, Markdown; Rust, C# and Go in
    `syntax/`) that reads one line and hands on what the next line starts
    inside; `Highlighter` keeps those.
  - `find.rs` — every place some text is in a buffer, with or without
    regard to capitals and whole words.
  - `wrap.rs` — which rows each line takes when long lines are wrapped,
    or folded away.
  - `diff.rs` — what differs between two texts by line: hunks (Myers,
    hand-written), the marks for the lines of the newer text, and the rows
    of a unified view. Lines are counted as `Buffer` counts them.
  - `fold.rs` — what can be folded away under a line (by how the lines
    are indented), and which lines are folded.
  - `watch.rs` — hears of changes other programs make in the open folders
    (the `notify` crate), on a thread of its own.
  - `file_tree.rs` — the tree of open folders, as a flat list of visible rows.
  - `file_icon.rs` — which icon a name gets (`FileIcon::of`): whole names
    first, then what follows the last dot; kept in the tree's `Row` when
    it is listed.
  - `file_ops.rs` — create, rename, trash, safe write, and write only if
    the file is unchanged on disk. Blocking.
  - `workspace_file.rs` — `.orion-workspace` files (JSON).
  - `settings.rs` — what the user chose for the whole app (the theme), kept
    in a JSON file between runs.
  - `git.rs` — what git says of a folder: runs the `git` program
    (`status --porcelain=v2`), and stages, unstages, discards, commits
    and pushes; and the text git keeps of a file, staged or committed
    (`file_text`, through `cat-file --batch`), and of the file on disk
    (`working_text`). Blocking.
  - `session.rs` — what was left open in a workspace, kept between runs:
    its terminals (number, name, folder, which is shown, whether the panel
    is, its height). One JSON file per workspace file or set of folders,
    in `sessions/` beside the settings; `Store` writes them, newest turn
    wins. Blocking.
  - `terminal.rs` and `terminal/` — a shell and the screen it draws on
    (the `alacritty_terminal` crate: pty, ConPTY, the grid), with a thread
    of its own per terminal; keys as the bytes a terminal sends; `folder()`
    says where the shell is now (macOS only).
  - `text_field.rs`, `paths.rs` — small helpers.
- `src/ui/` — the window.
  - `workspace.rs` — root view: the workspace file, pickers, the title,
    watching the disk, quitting. `menu_bar.rs` is its in-window menu bar.
  - `sidebar.rs` — the `Sidebar` view: the row that switches between
    Explorer and Git, the tree, its selection (which follows the file
    being shown), reading folders, the New File and New Folder buttons
    above the tree and the icon beside each name. `tree_actions.rs` is its context menu
    and what the items do. `git_view.rs` is the colours git gives the
    names in the tree, the list of staged and changed files with its own
    items of that menu, and the message and buttons that commit and push;
    a click on a row shows what changed in its file (`open_git_row`), a
    double click or the menu shows the file.
  - `icons.rs` — the icons: SVG files in `assets/icons/`, kept inside the
    program (`Assets`, GPUI's `AssetSource`), the file each kind is drawn
    from (`icon_path`), and `icon()` which draws one.
  - `terminal.rs` — the `TerminalPanel` view under the text: tabs (double
    click or right click to name one; `session`/`restore` remember them), the +
    and × buttons, the `Screen` element that draws a terminal, keys,
    selection.
  - `resize.rs` — the strips along the lines between parts of the window
    (`grip`) and hearing the mouse while one is dragged (`follow`).
  - `theme.rs` — the dark and the light colours, and which is in use.
  - `settings.rs` — the `SettingsPanel` view, the root of the Settings
    window (Orion → Settings… on macOS, File → Settings… elsewhere): the
    list of themes.
  - `editor/` — the `Editor` view: `mod.rs` (the open files, the panes
    and their tabs, opening, drawing), `panes.rs` (splitting, going from
    pane to pane, moving tabs between them), `tabs.rs` (the row of tabs
    above the text, and dragging them), `rows.rs` (the rows the text is
    drawn in, wrapped or not, and places on screen), `saving.rs`
    (auto-save, Save, closing, quitting), `commands.rs` (keys, mouse,
    clipboard), `find.rs` (the find and replace bar), `folding.rs`
    (folding from the gutter, the menu and the keyboard), `input.rs`
    (typed text from the system), `display.rs` (how a line is drawn and
    measured, and the gutter), `changes.rs` (the staged text of each open
    file, the marks beside the lines that differ from it, and the one
    queue git is asked through), `diff_view.rs` (the tab that shows what
    changed in a file).
- `src/app/` — actions, menus, key bindings, and the handlers behind them.
  `system_menu.rs` keeps macOS from adding AutoFill and Start Dictation to
  the Edit menu; `icon.rs` shows the app's icon in the Dock (the two uses
  of `objc2`).
- `assets/` — `icons/` (the SVGs of the tree) and `icon/` (the app's icon:
  `draw.swift` draws it, `make.sh` makes `orion-512.png` for the Dock and
  `orion.ico`, which `build.rs` puts into the Windows executable as icon 1,
  the one GPUI's windows load).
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
  runs at a time, and Cmd+Q and the close button wait for it. Anything
  else that writes or moves an open file (discard, rename) first holds its
  writes (`Editor::hold_writes`), waits for the one going on
  (`writes_settled`), and lets them go after (`release_writes`). "Changed
  on disk" is told by size, time and which file it is (`file_ops::Stamp`),
  not by what is in it.
- **Open files are identified by `FileId`, not by tab position or path.**
  Tabs shift when one is closed and paths change on rename, while reads,
  writes and auto-save timers finish later.
- **A file is open once, however many tabs show it.** `OpenFile` holds
  the text and everything about saving; a `Tab` holds what one pane sees
  of it (selection, scroll, rows). Two `OpenFile`s for one path would
  save over each other. Closing a tab closes the file only if it is the
  file's last tab. After any change to the text, the selections of its
  other tabs are brought back inside it (`clamp_selections`).
- **Panes are identified by `PaneId`, not by position**, and commands go
  to `active_pane`, which stays put while the keyboard is in the find
  bar, the tree or a menu. Element ids and hover groups inside a pane
  must include the pane, or two panes share state.
- **Places on screen go through `Rows`** (`place_of`, `position_at`), never
  `LINE_HEIGHT * line`: with word wrap a line takes several rows, and one
  that is folded away takes none. Call `rows.refresh` first when the text
  may have changed since the last frame.
- **Which lines are folded is kept by the `Tab`, in its `Rows`**, as the
  first line of each folded part; what is under it is worked out from the
  text each time (`fold::region_end`). The folds follow the text through
  `Buffer::line_edits_since`, which `Buffer::splice` feeds. **The caret is
  never left in a line that is folded away**: the arrows go past it
  (`move_caret`), folding moves the caret out (`change_folds`), and
  anything else that puts it there unfolds the line (`Rows::reveal`, in
  `reveal_caret` and when drawing).
- The marks that fold are drawn in the gutter's right padding and clicked
  by position (`fold_mark_at`); the gutter is no wider for them, so the
  places the tests click in the text stay where they were.
- **How lines wrap depends on the pane's width, known only after
  layout.** That is why the list of rows is built in `TextArea::prepaint`
  and not in `render`.
- **Changes on disk arrive on the watcher's thread** and are handed to the
  main thread through a channel; everything they lead to starts in
  `Workspace::disk_changed`, which tests call directly. Only `main.rs`
  starts the watcher (`watch_disk`), so the UI test decides what the disk
  is heard to do. A folder whose listing is as shown is left alone
  (`FileTree::shows`), or the tree would be rebuilt at every auto-save. A
  file with unsaved changes is never read again from disk.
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
  which is what tells the colours, the rows and the find bar that they are
  out of date.
- **Wrapping and replacing never change line endings.** Wrapping is only
  how the text is drawn. Replace All goes through `Buffer::replace_each`,
  which leaves everything between the places byte for byte.
- **A text field outside the text must not be drawn inside the element with
  the `Editor` key context**, or keys typed in it also edit the file (the
  find bar is a sibling of the text for this reason).
- The find bar's buttons are clicked by position in `tests/ui/finding.rs`;
  adding one moves the others.
- A popup menu of a nested view still needs the whole window covered to
  swallow clicks; the workspace draws that cover for the sidebar's menu.
- **No colour is written where it is used.** Everything reads
  `theme()` as it is drawn, so a change of theme is `set_dark` and
  `window.refresh()`; a colour kept in a field would stay as it was. A
  new colour needs a dark and a light value.
- **Only `main.rs` gives the workspace a settings file** (`use_settings`),
  so the UI test never reads or writes the settings of whoever runs it;
  the harness sets the dark theme whatever the system is.
- **Discarding asks first, and what it can it keeps.** A changed file goes
  back as git has it, which can't be undone, so there is a confirmation
  (`confirm_discard`, a thin wrapper around `discard`); a new file goes to
  the Trash, never `git clean`. Before git writes a file that is open,
  `Editor::drop_changes` stops what was typed in it from being saved over
  what git puts there, and `read_again` shows the result.
- **The message of a commit is typed outside any text**, in the key
  context `CommitMessage`: the shortcuts that edit a file do nothing
  there (`menus.rs`), and Paste goes into the field.
- **Git is asked on a background thread, one question at a time**
  (`Sidebar::refresh_git`), when the folders change and when the disk is
  heard to change. Changes inside `.git` count only if
  `git::is_status_file` says so, or asking git would itself be news and
  it would be asked for ever.
- **A terminal's thread only says that there is news** (a channel);
  the screen is read on the main thread when drawn (`snapshot`, which
  also lets the next news through). The size of a terminal is set while
  laying out (`Screen::lay_out`), as with word wrap.
- **The terminal has its own key context, `Terminal`, outside `Editor`.**
  Keys go to the shell from `on_key_down`; actions that mean something
  only to a file (Undo, Find…) are swallowed there, or they would be done
  to the file behind the panel. Where the main modifier is Ctrl, the
  global shortcuts are bound to `NoAction` in that context so that
  Ctrl+C reaches the shell.
- **Sizes that are dragged are clamped when drawn too**, not only while
  dragging: the window may have been made smaller since. A grip must be
  the last child of a `relative` element, and is `occlude`d so that the
  press does not also select text under it.
- The buttons of the terminal panel, the sidebar's switch, the git rows,
  the split button at the end of a row of tabs and the rows of the
  Settings window are clicked by position in `tests/ui/`; moving them
  moves those.
- **There are two kinds of window.** The main one is found by its root,
  `Workspace` (`in_workspace`); the Settings window holds nothing of its
  own and reads the choice from the workspace. A change of theme redraws
  every window (`cx.refresh_windows()`). The app quits when the main
  window closes, not when the Settings window does (`main.rs`). Its own
  key context, `Settings`, closes it on Escape and on the key that closes
  a file, and binds the shortcuts that change the text to `NoAction`;
  for the same items chosen from the menu bar, `in_editor` drops actions
  while the Settings window is the active one. In the headless test the
  window opened last stays "active" until it is closed, whichever the
  events are sent to.
- **The split button is beside the row of tabs, not in it**: the row
  scrolls, and `pane_tab_bounds` counts its children.

- **A tab may show a comparison, not a file.** Its `Tab::file` is then the
  id of a `DiffView` in `Editor::diffs`, which no `OpenFile` has, so
  everything that walks `files` skips it. Anything that walks `pane.tabs`
  or takes a tab's id must handle both (`is_diff`); `shown()` and `file()`
  are `None` on such a tab. A comparison is never saved or dirty, and
  nothing typed reaches it: its body has the key context `Diff`, not
  `Editor`.
- **The marks beside the lines are against what is staged, and against the
  buffer, not the file on disk.** They are worked out on a background
  thread when a shown file's `revision` is not the one they are for
  (`mark_changes`, called as the file is drawn). A result is dropped
  unless the file's generation and staged text are still the same:
  revisions start over when a file is read again. "Nothing to compare
  with" is a settled state, or git would be asked at every frame. Added
  and modified lines are both green (the owner's choice); the model still
  tells them apart.
- **The editor asks git through one queue (`ask_git`)**, one process at a
  time: staged texts and comparisons. It is fed when a file is read or
  renamed and when `Sidebar::refresh_git` is done (`git_changed`,
  `refresh_diffs`). The sidebar's own questions are apart.
- The strip for a changed line is in the fold-mark strip's left edge; the
  gutter is no wider for it. The fold mark has a hitbox only for the
  cursor; clicks are still taken by position (`fold_mark_at`).
- "Open File" in the header of a comparison is clicked by position in
  `tests/ui/changes.rs` (`DIFF_OPEN_WIDTH`, `DIFF_OPEN_RIGHT`), and the
  git rows there too.
- **An SVG is drawn as a mask in one colour.** The colour has to be set on
  the svg itself (`icons::icon`), from the theme; it does not take the
  colour of the text around it, and colours inside the file are ignored.
  Icons differ by shape; no `<text>` in an SVG. They are asked for by a
  static path (`svg().path`), not `svg().data`, which copies and hashes
  the bytes each time a row is drawn.
- **The app must be given `Assets`** in both `main.rs` (`with_assets`) and
  the UI test's harness, or nothing is drawn where an icon should be and
  nothing fails. A new `FileIcon` needs `FileIcon::ALL`,
  `icons::icon_path`, the file in `ICONS` and `theme::icon_color`. Icons
  are in the tree only, not in the row of tabs.
- **The buttons above the tree are clicked by position** in
  `tests/ui/tree.rs` (`layout::tree_button_center`), and act on the click,
  not the press, which is what closes a name field that is open. They
  make things where `Sidebar::new_item_target` says, which reads the
  tree's rows, never the disk.
- Remove Folder from Workspace on the empty part of the sidebar takes out
  the folder of the selected row, or the only one (`folder_to_remove`);
  with several and nothing selected the item is not there.
- **The terminals of a workspace are remembered in the app's own folder,
  never in the `.orion-workspace` file.** Only `main.rs` says where
  (`use_sessions`), so the UI test never reads or writes what is
  remembered for whoever runs it; without it, terminals stay when
  something else is opened.
- **Opening something else (`open_folders`, `open_workspace`, the first
  folders of an empty window) leaves one session and enters another**:
  `leave_session` ends the terminals, `enter_session` saves the old and
  reads the new on one background task. Adding or removing a folder and
  saving the workspace keep the terminals and only re-save. While
  `restoring`, nothing is saved, and only `TerminalEvent::Changed` may
  save "no terminals", or a remembered session is erased before it is
  read.
- **What is remembered is saved on `TerminalEvent::Changed`, not on the
  panel's `notify`**, which fires on every byte a shell writes. The quit
  hook and `may_close` save synchronously; the panel keeps what it had
  (`at_quit`) because its shells are dropped in its own quit hook.
- **Restoring does not go through `show`**: it keeps numbers, sets
  `active` and `open` once, and takes no keyboard. A panel that was hidden
  keeps its terminals `waiting` until first shown.
- **The name of a terminal is typed in the panel's header, outside
  `Terminal` and `Editor`**, in the sidebar's key context `NameInput`. A
  click in the field must not reach the tab (`stop_propagation`), or the
  terminal takes the keyboard back. The first tab of the panel and the
  items of its menu are clicked by position in `tests/ui/terminals.rs`.
- **The app's icon is set as the app starts** (`app::show_in_dock`, from
  `main.rs` only), since there is no bundle to take it from.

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
- An element takes one `.hover(…)`; a second one panics in debug builds.
  Choose the colour first.
- `runtime_shaders` is on by default so the Mac build needs only the Command
  Line Tools, not full Xcode.

## Git

- **`main` changes only through a pull request that the owner
  (@akovanev) approves and merges.** Never commit to `main`, push to it,
  or merge into it, and never merge a pull request, whoever asks: open
  one and leave the merge to the owner. Claude acts with the owner's
  GitHub account, so GitHub's rules may not tell Claude's actions from
  the owner's; this rule has to hold on its own.
- Any other branch is open to work on. Work on the current branch; if it
  is `main`, make a new branch off it first.
- Commit and push only when asked; leave the newest step uncommitted and
  say so.

## Known gaps

- **Windows has never been built or run.** Cross-checking from the Mac stops
  in GPUI's build script for want of `llvm-rc`; the model crate alone
  does check for Windows (`cargo check -p orion-model --target
  x86_64-pc-windows-msvc`), git and terminal included. There the terminal
  runs `powershell` under ConPTY, and Ctrl+K is likely to wait for the
  second key of the pane shortcuts before it reaches the shell.
- Git: the list shows, stages, unstages and discards, and what is staged
  (or everything, when nothing is) is committed and pushed. There is no
  pull or fetch and no amending. What changed in a file is a read-only
  unified view with no selection, copy or find, read again when git is
  (not at each key); the marks in the gutter are against the raw staged
  text (no filters or LFS), lag typing by one comparison, and a new file
  has none. The
  message of a commit is one line, typed in a field with the limits of
  the sidebar's name field. A commit is made with the user's own git
  settings (identity, signing, hooks); what git says when it fails is
  shown as it is. A push that needs a name or a password that is kept
  nowhere fails instead of asking; one over ssh with a passphrase and no
  agent may ask in the terminal the app was started from, or fail. Only
  the commit and push to a local repository were tried, in the headless
  window. A file changed in the last second, not yet saved by itself, is
  committed as it is on disk. What is staged can be unstaged but not
  discarded in one go. Discard All leaves a new folder that is a
  repository of its own, and conflicts. Only `.git/index`, `HEAD` and refs inside
  the open folders are watched, so with a linked worktree, or a folder
  that is a subfolder of its repository, what is done to the repository
  elsewhere shows only after a file in the folder changes. A deleted file
  is in the list but not in the tree. Without `git` installed there are
  no colours and the list says there is no repository.
- Terminal: keys are read raw, so no dead keys or input methods; Option
  types the character of the layout when it has one (so Option+B is not
  Meta-B). Programs that ask for the mouse don't get it; the wheel only
  scrolls the history. No scrollbar, no search, no links, no blinking
  caret. A selection is in cells of what is in view and is dropped when
  the view scrolls or a key is typed. The user's own shell (a login
  shell through `/usr/bin/login` on macOS) was never run by the tests,
  nor a full-screen program such as vim; both need trying by hand.
  Each terminal's thread holds a 1 MiB read buffer. Terminals come
  back with the workspace (names, order, folder, the panel's height), not
  their scrollback or what ran in them. The folder is where the shell was
  at the last save or at quitting, on macOS; elsewhere, where it was
  started. Opening another folder or workspace ends the running terminals
  without asking. Session files are never removed. Cmd/Ctrl+V does not
  paste into the name field (Edit → Paste does). Restoring at start, the
  real login shell and Dock → Quit were not tried by hand.
- Theme: one dark and one light set, after VS Code's; the choice is the
  only setting, in `~/Library/Application Support/Orion/settings.json`
  (`%APPDATA%\Orion` on Windows). Following the system while the app
  runs depends on GPUI's appearance observer, which the headless test
  can't fire; on Windows the frame of the window keeps the system's
  colours whatever is chosen.
- Folding goes by how the lines are indented, not by brackets or what
  the language means: a closing brace stays in view under the folded
  line (an opening brace on a line of its own under a heading is folded
  away with the body), a function whose heading takes several lines folds in two parts,
  and a line that starts at the left edge inside a part (a raw string
  carried on, a `#if`) ends it. The marks in the gutter are always shown,
  not only under the mouse. Which lines are folded is per tab and not
  remembered when the file is closed; a file read again after something
  else changed it keeps the folds at the same line numbers. With lines
  folded, every line is looked at again after each change, as with Word
  Wrap. After more than 256 changes to the lines between two frames
  (never by typing) the folds are dropped.
- The sizes dragged out (sidebar, panes) are not remembered.
- Icons in the tree: one colour each, told from the name alone; none in
  tabs or the git list. The New File and New Folder buttons have no
  tooltip and are always shown. Only seen in the headless window; `main.rs`
  giving the app its `Assets` is only compile-checked.
- The mouse cursor over the fold marks was never seen (the headless test
  can't read it). Neither was the app's icon in the Dock. The icon in the
  Windows executable is untried, and its small sizes are PNG inside the
  `.ico`, which an old resource compiler may refuse. There is no `.app`
  bundle, so Finder shows no icon for the program itself.
- Dock → Quit and logout save through GPUI's quit hook (macOS
  `applicationWillTerminate`; read in the source, not tried by hand), but
  can't ask or wait: a file that can't be saved there (changed on disk,
  write error, or a background save of it in flight at that instant) can
  lose its last changes. Cmd+Q and the close button ask and wait.
- Changes made by other programs are noticed in the open folders: the
  tree lists what is there and an open file with no changes of its own is
  read again (tested with the real watcher on macOS, in the headless
  window). An open file outside the open folders is only looked at when
  its tab is clicked or the window comes back to the front (tested by
  calling the method; the activation itself is not simulated). A file
  that vanished from disk keeps showing what it held; one renamed by
  another program keeps its old name in its tab. A folder that was
  missing when it was opened is not watched once it appears. If the
  system refuses to watch, nothing says so. Every save of the editor's
  own makes one more reading of that folder.
- Auto-save is always on; there is no setting for it or for its delay.
- A file with unsaved changes that was changed on disk can only be
  overwritten or discarded; there is no way to compare or merge.
- Ctrl+Tab goes round the tabs in order, not by most recently used as in
  VS Code. A dragged tab can't be dropped between two tabs, only onto one,
  and the row does not scroll while dragging.
- The row of tabs builds every tab, not only the ones in view (GPUI's
  `uniform_list` is vertical only), and has no scrollbar.
- Panes split to the right only. A tab can be dragged to another pane's row of tabs but not onto
  its text to make a new pane. Word Wrap and Wrap Tabs are for the whole
  window, start off, and are not remembered; neither are the panes.
- Two panes showing one file: a change made in one leaves the other's
  caret at the same line and offset, not on the same text, when it was
  after the change.
- With Word Wrap on, every line is looked at again after each change, on
  the UI thread (only lines too long for a row are measured). Wrapped rows
  are not indented like the start of their line. Home and End go to the
  ends of the line, not of the row. Text of a width the fonts give no
  exact answer for (some scripts) may wrap a little early or late.
- The sidebar's name field (New, Rename) and the find bar's field read raw
  key presses: no selection, no dead keys or input methods, and paste only
  in the find bar. The editor uses the system input handler and does not
  have these limits.
- Find has no regular-expression search, and matches never span lines. It
  searches the whole file on the UI thread each time the words or the text
  change, and stops counting at 10,000 (Replace All replaces them all).
  Replace does not keep the capitals of what it replaces.
- Syntax colouring is shallow: lexers, not parsers. No JSX; f-string
  braces, fenced code in Markdown and CSS in `<style>` get little or one
  colour; a `/` after `}` is taken as division. In Rust, a turbofish call
  is a name and an attribute over several lines is not coloured; in C#,
  an interpolated string is one colour and ends at a quote inside its
  braces; in Go, a capitalised name is a type unless a type or a colon
  follows it (so an exported value is a type), a type of another package
  is told from a field only by what is around it, and a conversion is a
  function. Only the nine languages listed under Layout.
- The first time a line far down a large file is drawn, every line above it
  is lexed on the UI thread (once; edits only redo from the changed line
  to what is on screen). Lines over 20,000 bytes are not coloured.
- The `trash` crate describes itself as unmaintained; it is used only in
  `file_ops::trash`.
- Idle memory is about 98 MB in release and has not been profiled.
- Not built yet: Shift+Tab, word delete, double-click word select, drag
  auto-scroll, file cut/copy/paste.

## Likely next steps

1. Build and run on Windows (never done; it needs a Windows machine or
   `llvm-rc` for cross-checking). The watcher, the key bindings and the
   in-window menu are the parts most likely to differ there.
2. Remember the layout: panes, open files, the sizes dragged out, Word
   Wrap and Wrap Tabs, in the workspace file or beside it.
3. More languages for the colouring; the search, the first lexing and the
   wrapping of a large file off the UI thread.
4. Git: pull and fetch, a message of several lines, selection and find in
   the view of what changed. Split downwards.
