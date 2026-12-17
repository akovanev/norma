//! The panel under the text: one or more terminals, each a shell of its
//! own, with a row of tabs to go between them, add one and close one.
//!
//! The shell and the screen it writes on are in the model
//! (`model::terminal`); this draws the screen and passes on the keys.

use std::{cell::Cell, io, path::PathBuf, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, Div, Element, ElementId, Entity,
    EventEmitter, FocusHandle, FontWeight, GlobalElementId, Hsla, InspectorElementId, KeyDownEvent,
    LayoutId, MouseButton, MouseDownEvent, Pixels, Point, ScrollEvent, ShapedLine, SharedString,
    Stateful, Style, Task, TextAlign, TextRun, UnderlineStyle, Window, anchored, deferred, div,
    fill, font, outline, point, prelude::*, px, relative, rgb, size,
};

use super::{
    alert,
    editor::display::{CODE_FONT, font_size, line_height},
    layout::PANEL_HEADER_HEIGHT,
    resize::follow,
    theme::theme,
};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, Undo,
    },
    model::{
        session::{Session, TerminalEntry},
        terminal::{self, Color, CursorShape, Mods, Options, Snapshot, Terminal},
        text_field::TextField,
    },
};

/// Room kept free to the left and right of the screen.
const PADDING: f32 = 8.;
/// How many lines that have scrolled off the top are kept.
const SCROLLBACK: usize = 5_000;
/// The size a terminal starts at, until it has been drawn and takes the
/// size of the panel.
const FIRST_SIZE: (u16, u16) = (80, 24);
/// The longest name a terminal can be given, in characters.
const LONGEST_NAME: usize = 100;

/// What the panel tells whoever is listening.
pub enum TerminalEvent {
    /// The last terminal was closed, or the panel was hidden: the keyboard
    /// is free for something else. With the keyboard focus of a terminal
    /// that ended by itself, which may be the one that had the keyboard.
    Left(Option<FocusHandle>),
    /// Something that is remembered for the next time changed: which
    /// terminals there are, their names, which is shown, whether the
    /// panel is.
    Changed,
}

/// What the menu of a tab can do to its terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabCommand {
    Rename,
    Close,
}

impl TabCommand {
    /// The items of the menu, top to bottom.
    pub const ALL: [TabCommand; 2] = [TabCommand::Rename, TabCommand::Close];

    pub fn label(self) -> &'static str {
        match self {
            TabCommand::Rename => "Rename…",
            TabCommand::Close => "Close",
        }
    }
}

/// Names a terminal for as long as it is there: its place in the row of
/// tabs shifts when one before it is closed, while its shell reports later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ShellId(u64);

/// A place on the screen of a terminal: the row, counting from the top of
/// what is in view, and the column.
type Cell2 = (usize, usize);

/// One terminal.
struct Shell {
    id: ShellId,
    /// The number in its tab. Not reused while the panel has terminals.
    number: usize,
    /// What it runs, for its tab until the program names itself.
    program: String,
    /// The name the user gave it, which its tab then says instead.
    custom: Option<String>,
    /// The folder its shell was started in.
    folder: Option<PathBuf>,
    terminal: Terminal,
    /// Keyboard focus of its screen.
    focus: FocusHandle,
    /// Where its screen was last drawn, to tell which cell the mouse is on.
    place: Rc<Cell<Place>>,
    /// What is selected, from where the mouse was pressed to where it is.
    selection: Option<(Cell2, Cell2)>,
    /// What is left of the scrolling after whole lines were taken from it.
    scroll_rest: f32,
    /// Hears from the shell's thread that there is something new to draw.
    _woken: Option<Task<()>>,
}

/// Where the screen of a terminal is in the window, and how big a cell is.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    origin: Point<Pixels>,
    cell_width: Pixels,
}

pub struct TerminalPanel {
    /// In the order of their tabs.
    shells: Vec<Shell>,
    /// Index in `shells` of the one being shown.
    active: usize,
    /// The panel is shown. Hiding it keeps the shells running.
    open: bool,
    next_id: u64,
    /// The program to run and what to pass it, or `None` for the user's
    /// own shell. Tests set it, to not depend on whose machine they run on.
    program: Option<(String, Vec<String>)>,
    /// The folder new terminals start in.
    folder: Option<PathBuf>,
    /// A selection is being dragged out with the mouse.
    selecting: bool,
    /// The terminal that is being given a name, and the name as typed so
    /// far.
    renaming: Option<(ShellId, TextField)>,
    /// Keyboard focus of the field the name is typed in.
    name_focus: FocusHandle,
    /// The terminal whose tab was right-clicked, and where: its menu is
    /// open there.
    menu: Option<(ShellId, Point<Pixels>)>,
    /// The terminals of last time, when the panel was hidden then: they
    /// are started when it is first shown, as a first terminal is.
    waiting: Option<Session>,
    /// What there was when the app began to quit, after which there are
    /// no shells to ask.
    at_quit: Option<Session>,
}

impl EventEmitter<TerminalEvent> for TerminalPanel {}

impl TerminalPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // The shells go with the app, however it is quit.
        cx.on_app_quit(|this, _| {
            // Whoever remembers them for the next time may ask after this.
            this.at_quit = Some(this.session());
            this.shells.clear();
            async {}
        })
        .detach();
        Self {
            shells: Vec::new(),
            active: 0,
            open: false,
            next_id: 0,
            program: None,
            folder: None,
            selecting: false,
            renaming: None,
            name_focus: cx.focus_handle(),
            menu: None,
            waiting: None,
            at_quit: None,
        }
    }

    /// Whether the panel is to be drawn: it is shown and has a terminal.
    pub fn is_open(&self) -> bool {
        self.open && !self.shells.is_empty()
    }

    /// How many terminals there are.
    pub fn count(&self) -> usize {
        self.shells.len()
    }

    /// Which terminal is shown, counting from the left of the tabs.
    pub fn active(&self) -> usize {
        self.active
    }

    /// The names on the tabs.
    pub fn names(&self) -> Vec<String> {
        self.shells.iter().map(Shell::name).collect()
    }

    /// Runs `program` with `arguments` in the terminals opened from now
    /// on, instead of the user's shell.
    pub fn set_program(&mut self, program: &str, arguments: &[&str]) {
        self.program = Some((
            program.to_string(),
            arguments
                .iter()
                .map(|argument| argument.to_string())
                .collect(),
        ));
    }

    /// Starts the terminals opened from now on in `folder`.
    pub fn set_folder(&mut self, folder: Option<PathBuf>) {
        self.folder = folder;
    }

    /// The lines on the screen of the terminal being shown, without the
    /// blanks at their ends. For tests.
    pub fn screen(&self) -> Vec<String> {
        let Some(shell) = self.shells.get(self.active) else {
            return Vec::new();
        };
        let snapshot = shell.terminal.snapshot();
        snapshot.lines.iter().map(|line| line_text(line)).collect()
    }

    /// What was sent to the terminal being shown since this was last
    /// asked, when it has no shell behind it. For tests.
    pub fn take_written(&self) -> Vec<u8> {
        let shell = self.shells.get(self.active);
        shell.map_or(Vec::new(), |shell| shell.terminal.take_written())
    }

    /// How many columns and rows the terminal being shown has.
    pub fn screen_size(&self) -> Option<(u16, u16)> {
        Some(self.shells.get(self.active)?.terminal.size())
    }

    /// What is selected in the terminal being shown.
    pub fn selected_text(&self) -> Option<String> {
        let shell = self.shells.get(self.active)?;
        let (start, (row, column)) = ordered(shell.selection?);
        // The selection ends between two cells; the model wants the last
        // cell that is in it.
        let last = match column.checked_sub(1) {
            Some(column) => (row, column),
            None if row > start.0 => (row - 1, usize::MAX),
            None => return Some(String::new()),
        };
        if start == (row, column) {
            return Some(String::new());
        }
        Some(shell.terminal.text_between(start, last))
    }

    // ---- Opening and closing ----

    /// Opens one more terminal, shows it and gives it the keyboard.
    pub fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_renaming(true, cx);
        // The ones of last time come first, as they were.
        self.start_waiting(window, cx);
        let folder = self.default_folder();
        match self.start(folder.clone(), cx) {
            Ok((id, terminal, woken)) => {
                let number = self.next_number();
                let program = self.program_name();
                self.push(id, number, None, folder, terminal, program, Some(woken), cx);
                self.show(self.shells.len() - 1, window, cx);
                cx.emit(TerminalEvent::Changed);
            }
            Err(error) => self.explain(&error, window, cx),
        }
    }

    /// Opens a terminal with no shell behind it that shows `output` as if
    /// a program had written it. For tests of how the screen is drawn.
    pub fn show_output(&mut self, output: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        self.end_renaming(true, cx);
        let mut terminal = Terminal::detached(FIRST_SIZE.0, FIRST_SIZE.1, SCROLLBACK);
        terminal.feed(output);
        let (id, number) = (self.next_id(), self.next_number());
        self.push(id, number, None, None, terminal, "output".into(), None, cx);
        self.show(self.shells.len() - 1, window, cx);
        cx.emit(TerminalEvent::Changed);
    }

    /// The folder a new terminal starts in, if it is there.
    fn default_folder(&self) -> Option<PathBuf> {
        self.folder.clone().filter(|folder| folder.is_dir())
    }

    /// What is run in a new terminal, for its tab.
    fn program_name(&self) -> String {
        match &self.program {
            Some((program, _)) => program.clone(),
            // The user's own shell, which is what the model starts.
            None => std::env::var("SHELL")
                .ok()
                .filter(|shell| !shell.is_empty())
                .unwrap_or_else(|| "shell".to_string()),
        }
    }

    fn next_id(&mut self) -> ShellId {
        self.next_id += 1;
        ShellId(self.next_id - 1)
    }

    /// The number for the tab of one more terminal.
    fn next_number(&self) -> usize {
        let highest = self.shells.iter().map(|shell| shell.number).max();
        highest.unwrap_or(0) + 1
    }

    /// Starts a shell in `folder`, and hears from it.
    fn start(
        &mut self,
        folder: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> io::Result<(ShellId, Terminal, Task<()>)> {
        let (woke, woken) = async_channel::bounded(1);
        let options = Options {
            cwd: folder,
            shell: self.program.clone(),
            cols: FIRST_SIZE.0,
            rows: FIRST_SIZE.1,
            scrollback: SCROLLBACK,
        };
        // The shell's thread only says that there is news; what the news
        // is, is looked at on the main thread.
        let terminal = Terminal::spawn(options, move || {
            woke.try_send(()).ok();
        })?;
        let id = self.next_id();
        let woken = cx.spawn(async move |this, cx| {
            while woken.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.woken(id, cx)).is_err() {
                    break;
                }
            }
        });
        Ok((id, terminal, woken))
    }

    /// Adds a terminal after the others, without showing it.
    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        id: ShellId,
        number: usize,
        custom: Option<String>,
        folder: Option<PathBuf>,
        terminal: Terminal,
        program: String,
        woken: Option<Task<()>>,
        cx: &mut Context<Self>,
    ) {
        self.shells.push(Shell {
            id,
            number,
            program: file_name(&program),
            custom,
            folder,
            terminal,
            focus: cx.focus_handle(),
            place: Rc::default(),
            selection: None,
            scroll_rest: 0.,
            _woken: woken,
        });
    }

    // ---- Remembering ----

    /// The terminals as they are to be remembered for the next time,
    /// each with the folder its shell is in now where the system says,
    /// and else the one it was started in.
    pub fn session(&self) -> Session {
        if let Some(session) = &self.at_quit {
            return session.clone();
        }
        // Those not started yet are still there to be remembered.
        if let (true, Some(waiting)) = (self.shells.is_empty(), &self.waiting) {
            return waiting.clone();
        }
        Session {
            terminals: self
                .shells
                .iter()
                .map(|shell| TerminalEntry {
                    number: shell.number,
                    name: shell.custom.clone(),
                    folder: shell.terminal.folder().or_else(|| shell.folder.clone()),
                })
                .collect(),
            active: self.active,
            shown: self.open,
            height: None,
            ..Session::default()
        }
    }

    /// Brings back the terminals of last time: a shell is started for
    /// each, in the folder it was in, with its name and number. If the
    /// panel was hidden then, they wait until it is shown. Does nothing
    /// when there are terminals already. The keyboard stays where it is.
    pub fn restore(&mut self, session: Session, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shells.is_empty() || session.terminals.is_empty() {
            return;
        }
        self.open = session.shown;
        self.waiting = Some(session);
        if self.open {
            self.start_waiting(window, cx);
        }
        cx.notify();
    }

    /// How many terminals of last time are waiting for the panel to be
    /// shown.
    pub fn waiting(&self) -> usize {
        let waiting = self.waiting.as_ref();
        waiting.map_or(0, |session| session.terminals.len())
    }

    /// Starts the terminals of last time, if they are still waiting.
    fn start_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.waiting.take() else {
            return;
        };
        let default = self.default_folder();
        let program = self.program_name();
        let (mut active, mut failed) = (0, None);
        for (index, entry) in session.terminals.into_iter().enumerate() {
            // One whose folder is gone starts where a new one would.
            let folder = entry.folder.or_else(|| default.clone());
            match self.start(folder.clone(), cx) {
                Ok((id, terminal, woken)) => {
                    // A number can be had once.
                    let taken = self.shells.iter().any(|shell| shell.number == entry.number);
                    let number = match (entry.number, taken) {
                        (0, _) | (_, true) => self.next_number(),
                        (number, false) => number,
                    };
                    let woken = Some(woken);
                    let name = entry.name;
                    self.push(
                        id,
                        number,
                        name,
                        folder,
                        terminal,
                        program.clone(),
                        woken,
                        cx,
                    );
                    if index == session.active {
                        active = self.shells.len() - 1;
                    }
                }
                Err(error) => failed = failed.or(Some(error)),
            }
        }
        self.active = active;
        if let Some(error) = failed {
            self.explain(&error, window, cx);
        }
    }

    /// Ends every terminal and forgets the ones that were waiting: what
    /// is open is being left for something else.
    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        self.end_renaming(false, cx);
        self.menu = None;
        self.waiting = None;
        self.selecting = false;
        self.active = 0;
        self.open = false;
        if !self.shells.is_empty() {
            self.shells.clear();
            cx.emit(TerminalEvent::Left(None));
        }
        cx.notify();
    }

    fn explain(&mut self, error: &io::Error, window: &mut Window, cx: &mut Context<Self>) {
        alert("Couldn't open a terminal", &error.to_string(), window, cx);
    }

    /// Shows the terminal at `index` and gives it the keyboard.
    pub fn show(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.end_renaming(true, cx);
        let Some(shell) = self.shells.get(index) else {
            return;
        };
        if self.active != index || !self.open {
            cx.emit(TerminalEvent::Changed);
        }
        self.active = index;
        self.open = true;
        self.selecting = false;
        window.focus(&shell.focus, cx);
        cx.notify();
    }

    /// Shows the panel if it is hidden and hides it if it is shown; opens
    /// a first terminal if there is none.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_renaming(true, cx);
        self.menu = None;
        // The terminals of last time are the first ones, if there were any.
        self.start_waiting(window, cx);
        if self.shells.is_empty() {
            self.new_terminal(window, cx);
        } else if self.open {
            self.open = false;
            cx.emit(TerminalEvent::Left(None));
            cx.emit(TerminalEvent::Changed);
            cx.notify();
        } else {
            self.show(self.active, window, cx);
        }
    }

    /// Closes the terminal at `index`, which ends its shell and whatever
    /// runs in it.
    pub fn close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.shells.len() {
            return;
        }
        let had_keyboard = self.has_keyboard(window);
        self.end_renaming(true, cx);
        self.menu = None;
        self.shells.remove(index);
        if index < self.active || self.active == self.shells.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.selecting = false;
        cx.emit(TerminalEvent::Changed);
        match self.shells.get(self.active) {
            Some(shell) if had_keyboard && self.open => window.focus(&shell.focus, cx),
            Some(_) => {}
            None => cx.emit(TerminalEvent::Left(None)),
        }
        cx.notify();
    }

    /// Whether the keys typed go to one of the terminals.
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.name_focus.is_focused(window)
            || self
                .shells
                .iter()
                .any(|shell| shell.focus.is_focused(window))
    }

    fn index_of(&self, id: ShellId) -> Option<usize> {
        self.shells.iter().position(|shell| shell.id == id)
    }

    /// The shell `id` wrote something, or ended.
    fn woken(&mut self, id: ShellId, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.shells[index].terminal.exited().is_some() {
            // A shell that has ended has nothing more to show, as when
            // `exit` is typed. No window at hand here, so the keyboard
            // is given away by whoever hears of it.
            let ended = self.shells.remove(index);
            if index < self.active || self.active == self.shells.len() {
                self.active = self.active.saturating_sub(1);
            }
            // Its name and its menu go with it. The keyboard may have
            // been in the field its name was being typed in.
            let mut had_keyboard = ended.focus.clone();
            if self
                .renaming
                .as_ref()
                .is_some_and(|(id, _)| *id == ended.id)
            {
                self.renaming = None;
                had_keyboard = self.name_focus.clone();
            }
            if self.menu.is_some_and(|(id, _)| id == ended.id) {
                self.menu = None;
            }
            cx.emit(TerminalEvent::Left(Some(had_keyboard)));
            cx.emit(TerminalEvent::Changed);
        }
        cx.notify();
    }

    // ---- Names ----

    /// Shows a field in the tab of the terminal at `index` to type a name
    /// for it, and gives it the keyboard.
    pub fn rename(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.end_renaming(true, cx);
        self.menu = None;
        let Some(shell) = self.shells.get(index) else {
            return;
        };
        // The name it was given, to change; nothing to type a first one,
        // as there is no way to select what is there and type over it.
        let field = TextField::new(shell.custom.as_deref().unwrap_or(""));
        self.renaming = Some((shell.id, field));
        window.focus(&self.name_focus, cx);
        cx.notify();
    }

    /// The name as typed so far, while one is being typed.
    pub fn name_being_typed(&self) -> Option<&str> {
        self.renaming.as_ref().map(|(_, field)| field.text())
    }

    /// Ends the typing of a name. The terminal gets the name if `keep`,
    /// or its own name back if nothing but blanks was typed. Says whether
    /// a name was being typed.
    fn end_renaming(&mut self, keep: bool, cx: &mut Context<Self>) -> bool {
        let Some((id, field)) = self.renaming.take() else {
            return false;
        };
        let shell = self.shells.iter_mut().find(|shell| shell.id == id);
        if let (true, Some(shell)) = (keep, shell) {
            let name = field.text().trim();
            let custom = (!name.is_empty()).then(|| name.to_string());
            if shell.custom != custom {
                shell.custom = custom;
                cx.emit(TerminalEvent::Changed);
            }
        }
        cx.notify();
        true
    }

    /// Ends the typing of a name from the keyboard, which goes back to
    /// the terminal being shown.
    fn end_renaming_by_key(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.end_renaming(keep, cx);
        if let (true, Some(shell)) = (self.open, self.shells.get(self.active)) {
            window.focus(&shell.focus, cx);
        }
    }

    fn name_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, field)) = &mut self.renaming else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        match keystroke.key.as_str() {
            "enter" => self.end_renaming_by_key(true, window, cx),
            "escape" => self.end_renaming_by_key(false, window, cx),
            "backspace" => field.backspace(),
            "delete" => field.delete(),
            "left" => field.move_left(),
            "right" => field.move_right(),
            "home" => field.move_to_start(),
            "end" => field.move_to_end(),
            // Tab types a character on some systems; a name has no use for it.
            "tab" => {}
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => type_in_name(field, typed),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn paste_name(&mut self, cx: &mut Context<Self>) {
        let Some((_, field)) = &mut self.renaming else {
            return;
        };
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            type_in_name(field, text.lines().next().unwrap_or(""));
            cx.notify();
        }
    }

    // ---- The menu of a tab ----

    /// Whether the menu of a tab is open.
    pub fn menu_is_open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn run_tab_command(
        &mut self,
        command: TabCommand,
        id: ShellId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        match command {
            TabCommand::Rename => self.rename(index, window, cx),
            TabCommand::Close => self.close(index, window, cx),
        }
    }

    // ---- Keys ----

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        // Keys with Cmd held are the app's, not the shell's.
        if keystroke.modifiers.platform {
            return;
        }
        let Some(shell) = self.shells.get_mut(self.active) else {
            return;
        };
        let mods = Mods {
            ctrl: keystroke.modifiers.control,
            alt: keystroke.modifiers.alt,
            shift: keystroke.modifiers.shift,
            cmd: false,
        };
        let bytes = shell
            .terminal
            .key_bytes(&keystroke.key, keystroke.key_char.as_deref(), mods);
        if let Some(bytes) = bytes {
            // What is typed is seen: back to the newest lines.
            shell.terminal.scroll_to_bottom();
            shell.selection = None;
            shell.terminal.write(&bytes);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text().filter(|text| !text.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = self.shells.get_mut(self.active) else {
            return;
        };
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            shell.terminal.scroll_to_bottom();
            shell.selection = None;
            shell.terminal.paste(&text);
            cx.notify();
        }
    }

    // ---- Mouse ----

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(shell) = self.shells.get_mut(self.active) else {
            return;
        };
        let moved = f32::from(event.delta.pixel_delta(px(line_height())).y) / line_height();
        let wanted = shell.scroll_rest + moved;
        let lines = wanted.trunc();
        shell.scroll_rest = wanted - lines;
        if lines != 0. {
            shell.terminal.scroll(lines as i32);
            shell.selection = None;
            cx.notify();
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shells.get_mut(self.active) else {
            return;
        };
        window.focus(&shell.focus, cx);
        let cell = shell.cell_at(event.position);
        shell.selection = Some((cell, cell));
        self.selecting = true;
        cx.notify();
    }

    fn select_to(&mut self, position: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shells.get_mut(self.active) else {
            return;
        };
        let head = shell.cell_at(position);
        if let Some((_, end)) = &mut shell.selection {
            *end = head;
            cx.notify();
        }
    }

    fn stop_selecting(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        // A click that selected nothing leaves nothing selected.
        if let Some(shell) = self.shells.get_mut(self.active)
            && shell.selection.is_some_and(|(start, end)| start == end)
        {
            shell.selection = None;
        }
        cx.notify();
    }

    // ---- Drawing ----

    /// The field a name is typed in, in place of the name on its tab.
    /// Outside the screen, so nothing typed here goes to the shell.
    fn render_name_field(&self, shell: &Shell, field: &TextField, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let (before, after) = field.around_caret();
        // With nothing typed, what the tab says by itself, which is what
        // it will say again.
        let rest = if field.text().is_empty() {
            div().text_color(theme.text_muted).child(shell.own_name())
        } else {
            div().child(after.to_string())
        };
        let field = div()
            .id(("terminal-name", shell.id.0))
            .track_focus(&self.name_focus)
            // The shortcuts that change the text of a file do nothing
            // here, as in the sidebar's field.
            .key_context("NameInput")
            .on_key_down(cx.listener(Self::name_key_down))
            // A click anywhere else keeps the name.
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.end_renaming(true, cx);
            }))
            // A click in the field is not one on the tab.
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_action(|_: &Copy, _, _| {})
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_name(cx)))
            .on_action(cx.listener(|this, _: &CloseFile, window, cx| {
                this.end_renaming_by_key(false, window, cx)
            }));
        div().child(
            ignoring_file_actions(field)
                .w(px(140.))
                .h(px(20.))
                .px_1()
                .flex()
                .items_center()
                .overflow_hidden()
                .cursor_text()
                .bg(theme.background)
                .text_color(theme.text)
                .border_1()
                .border_color(theme.accent)
                .rounded_sm()
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(before.to_string()),
                )
                .child(div().flex_none().w(px(1.)).h(px(14.)).bg(theme.text))
                .child(rest.flex_none().whitespace_nowrap()),
        )
    }

    /// The menu of the tab that was right-clicked.
    fn render_menu(
        &self,
        id: ShellId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let items = TabCommand::ALL
            .into_iter()
            .enumerate()
            .map(|(index, command)| {
                div()
                    .id(("terminal-menu-item", index))
                    .px_3()
                    .py_1()
                    .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.menu = None;
                        cx.notify();
                        this.run_tab_command(command, id, window, cx);
                    }))
                    .child(command.label())
            });
        let list = div()
            .min_w(px(160.))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .shadow_md()
            .occlude()
            .children(items);
        // Opens at the mouse, moved as needed to fit inside the window,
        // over what covers the rest of the window while it is open.
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let tabs = self.shells.iter().enumerate().map(|(index, shell)| {
            let shown = index == self.active;
            let id = shell.id;
            let name = match &self.renaming {
                Some((renamed, field)) if *renamed == id => {
                    self.render_name_field(shell, field, cx)
                }
                _ => div()
                    .max_w(px(160.))
                    .truncate()
                    .child(SharedString::from(shell.name())),
            };
            let group = SharedString::from(format!("terminal-tab-{}", id.0));
            let close = div()
                .id(("close-terminal", id.0))
                .w(px(16.))
                .h(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .hover(|style| style.bg(theme.hover))
                .when(!shown, |close| {
                    close
                        .invisible()
                        .group_hover(group.clone(), |style| style.visible())
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if let Some(index) = this.index_of(id) {
                        this.close(index, window, cx);
                    }
                }))
                .child("×");
            div()
                .id(("terminal-tab", id.0))
                .group(group.clone())
                .h_full()
                .pl_3()
                .pr_1()
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .border_b_2()
                .map(|tab| {
                    if shown {
                        tab.border_color(theme.accent).text_color(theme.text)
                    } else {
                        tab.border_color(theme.sidebar).text_color(theme.text_muted)
                    }
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    let Some(index) = this.index_of(id) else {
                        return;
                    };
                    if this
                        .renaming
                        .as_ref()
                        .is_some_and(|(renamed, _)| *renamed == id)
                    {
                        // Its name is being typed already.
                    } else if event.click_count() >= 2 {
                        this.rename(index, window, cx);
                    } else {
                        this.show(index, window, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.end_renaming(true, cx);
                        this.menu = Some((id, event.position));
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(name)
                .child(close)
        });
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .w(px(22.))
                .h(px(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .text_size(px(15.))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                .child(label)
        };
        div()
            .h(px(PANEL_HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .bg(theme.sidebar)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .child(
                div()
                    .id("terminal-tabs")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(button("new-terminal", "+").on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.new_terminal(window, cx),
                    )))
                    .child(button("close-terminal", "×").on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.close(this.active, window, cx),
                    ))),
            )
    }

    fn render_screen(&self, shell: &Shell, cx: &mut Context<Self>) -> Stateful<Div> {
        let panel = cx.entity();
        ignoring_file_actions(
            div()
                .id(("terminal", shell.id.0))
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .cursor_text()
                .track_focus(&shell.focus)
                .key_context("Terminal")
                .on_key_down(cx.listener(Self::key_down))
                .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(cx)))
                .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
                .on_action(cx.listener(|this, _: &CloseFile, window, cx| {
                    this.close(this.active, window, cx)
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.scroll(event, cx))),
        )
        .child(Screen {
            panel: panel.clone(),
            shell: shell.id,
        })
        .children(
            self.selecting
                .then(|| follow(panel, Self::select_to, Self::stop_selecting)),
        )
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .border_t_1()
            .border_color(theme.border)
            .child(self.render_header(cx))
            .children(
                self.menu
                    .map(|(id, position)| self.render_menu(id, position, cx)),
            );
        match self.shells.get(self.active) {
            Some(shell) => panel.child(self.render_screen(shell, cx)),
            None => panel,
        }
    }
}

impl Shell {
    /// What its tab says: the name the user gave it, or else its own.
    fn name(&self) -> String {
        self.custom.clone().unwrap_or_else(|| self.own_name())
    }

    /// The name it has by itself: its number and the program that is
    /// running, as the program names itself or else as it was started.
    fn own_name(&self) -> String {
        let title = self.terminal.title().filter(|title| !title.is_empty());
        format!(
            "{}: {}",
            self.number,
            title.as_deref().unwrap_or(&self.program)
        )
    }

    /// The cell of the screen under `position` in the window, or the
    /// nearest one.
    fn cell_at(&self, position: Point<Pixels>) -> Cell2 {
        let place = self.place.get();
        let (columns, rows) = self.terminal.size();
        if place.cell_width <= px(0.) {
            return (0, 0);
        }
        let across = f32::from(position.x - place.origin.x) / f32::from(place.cell_width);
        let down = f32::from(position.y - place.origin.y) / line_height();
        (
            (down.max(0.) as usize).min(rows.saturating_sub(1) as usize),
            // The nearer edge, as in text: the selection ends between cells.
            (across.round().max(0.) as usize).min(columns as usize),
        )
    }
}

/// Keeps what means something to the text of a file, not to a shell or to
/// a name, from being done to the file behind the panel.
fn ignoring_file_actions(element: Stateful<Div>) -> Stateful<Div> {
    element
        .on_action(|_: &Undo, _, _| {})
        .on_action(|_: &Redo, _, _| {})
        .on_action(|_: &Cut, _, _| {})
        .on_action(|_: &SelectAll, _, _| {})
        .on_action(|_: &Find, _, _| {})
        .on_action(|_: &Replace, _, _| {})
        .on_action(|_: &FindNext, _, _| {})
        .on_action(|_: &FindPrevious, _, _| {})
        .on_action(|_: &GoToDefinition, _, _| {})
        .on_action(|_: &GoToImplementations, _, _| {})
        .on_action(|_: &GoToReferences, _, _| {})
}

/// Types `text` in the field of a name, as far as a name may be long.
fn type_in_name(field: &mut TextField, text: &str) {
    let room = LONGEST_NAME.saturating_sub(field.text().chars().count());
    let text: String = text
        .chars()
        .filter(|character| !character.is_control())
        .take(room)
        .collect();
    field.insert(&text);
}

/// The two ends of a selection, the earlier one first.
fn ordered((start, end): (Cell2, Cell2)) -> (Cell2, Cell2) {
    if start <= end {
        (start, end)
    } else {
        (end, start)
    }
}

/// The last part of the path `program`, without `.exe`.
fn file_name(program: &str) -> String {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    name.strip_suffix(".exe").unwrap_or(name).to_string()
}

/// The text of one line of a screen, with blanks where nothing is.
fn line_text(line: &[terminal::Run]) -> String {
    let mut text = String::new();
    let mut column = 0;
    for run in line {
        for _ in column..run.col {
            text.push(' ');
        }
        text.push_str(&run.text);
        column = run.col + run.cells;
        let _ = run.wide;
    }
    text.trim_end().to_string()
}

/// `text` cut into its characters, each with the marks that are drawn on
/// it (accents and the like, which take no room of their own).
fn wide_pieces(text: &str) -> Vec<&str> {
    let is_mark = |character: char| matches!(character, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{3099}' | '\u{309a}');
    let mut starts: Vec<usize> = text
        .char_indices()
        .filter(|(_, character)| !is_mark(*character))
        .map(|(index, _)| index)
        .collect();
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    starts.push(text.len());
    starts
        .windows(2)
        .map(|pair| &text[pair[0]..pair[1]])
        .filter(|piece| !piece.is_empty())
        .collect()
}

/// A colour as the red, green and blue a program is told.
fn bytes_of(color: Hsla) -> (u8, u8, u8) {
    let color = color.to_rgb();
    let byte = |part: f32| (part.clamp(0., 1.) * 255.).round() as u8;
    (byte(color.r), byte(color.g), byte(color.b))
}

/// The colour a program asked for.
fn color_of(color: Color, default: Hsla) -> Hsla {
    match color {
        Color::Default => default,
        Color::Indexed(index) if index < 16 => theme().ansi[index as usize],
        Color::Indexed(index) => {
            let (red, green, blue) = terminal::indexed_rgb(index);
            rgb(u32::from_be_bytes([0, red, green, blue])).into()
        }
        Color::Rgb(red, green, blue) => rgb(u32::from_be_bytes([0, red, green, blue])).into(),
    }
}

/// The screen of one terminal. An element of its own because how many
/// columns and rows fit is only known once it has been laid out, and the
/// shell is told then.
struct Screen {
    panel: Entity<TerminalPanel>,
    shell: ShellId,
}

/// What is painted of a screen.
#[derive(Default)]
struct Painted {
    /// Behind the text: backgrounds, then what is selected.
    fills: Vec<(Bounds<Pixels>, Hsla)>,
    text: Vec<(Point<Pixels>, ShapedLine)>,
    /// The caret: filled while the terminal has the keyboard, an outline
    /// when not.
    caret: Option<(Bounds<Pixels>, bool)>,
}

impl Screen {
    fn lay_out(
        &self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Painted> {
        let theme = theme();
        let plain = font(CODE_FONT);
        let cell_width = window
            .text_system()
            .shape_line(
                "0".into(),
                px(font_size()),
                &[TextRun {
                    len: 1,
                    font: plain.clone(),
                    color: theme.text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
            .width;
        if cell_width <= px(0.) {
            return None;
        }
        let origin = bounds.origin + point(px(PADDING), px(0.));
        let columns = (f32::from(bounds.size.width - px(2. * PADDING)) / f32::from(cell_width))
            .floor()
            .clamp(2., 1000.) as u16;
        let rows = (f32::from(bounds.size.height) / line_height())
            .floor()
            .clamp(1., 1000.) as u16;

        let id = self.shell;
        let (snapshot, selection, focused): (Snapshot, _, _) =
            self.panel.update(cx, |panel, _| {
                let shell = panel.shells.iter_mut().find(|shell| shell.id == id)?;
                // The shell is told how much room there is; programs in it
                // lay themselves out again.
                shell.terminal.resize(columns, rows);
                // Programs ask what the colours are, to choose ones that
                // show on them.
                shell
                    .terminal
                    .set_theme_colors(bytes_of(theme.text), bytes_of(theme.background));
                shell.place.set(Place { origin, cell_width });
                Some((
                    shell.terminal.snapshot(),
                    shell.selection.map(ordered),
                    shell.focus.is_focused(window),
                ))
            })?;

        let cell = |row: usize, column: usize, cells: usize| {
            Bounds::new(
                origin + point(cell_width * column as f32, px(line_height()) * row as f32),
                size(cell_width * cells as f32, px(line_height())),
            )
        };
        let mut painted = Painted::default();
        for (row, line) in snapshot.lines.iter().enumerate() {
            for run in line {
                let style = run.style;
                // Black on dark and white on light are drawn so that they
                // can be read, unless the program chose what is behind.
                let mut foreground = match style.fg {
                    Color::Indexed(index)
                        if index < 16 && style.bg == Color::Default && !style.inverse =>
                    {
                        theme.ansi_text(index)
                    }
                    color => color_of(color, theme.text),
                };
                let mut background = match style.bg {
                    Color::Default => None,
                    color => Some(color_of(color, theme.background)),
                };
                if style.inverse {
                    let behind = background.unwrap_or(theme.background);
                    background = Some(foreground);
                    foreground = behind;
                }
                if style.dim {
                    foreground = foreground.opacity(0.6);
                }
                if let Some(background) = background {
                    painted
                        .fills
                        .push((cell(row, run.col as usize, run.cells as usize), background));
                }
                if style.hidden || run.text.trim().is_empty() {
                    continue;
                }
                let mut font = plain.clone();
                if style.bold {
                    font.weight = FontWeight::BOLD;
                }
                if style.italic {
                    font = font.italic();
                }
                // Characters two cells wide are placed one by one: the
                // font may not make them exactly two cells.
                let pieces: Vec<(usize, &str)> = if run.wide {
                    wide_pieces(&run.text)
                        .into_iter()
                        .enumerate()
                        .map(|(index, piece)| (run.col as usize + 2 * index, piece))
                        .collect()
                } else {
                    vec![(run.col as usize, run.text.as_str())]
                };
                for (column, piece) in pieces {
                    let shaped = window.text_system().shape_line(
                        SharedString::from(piece.to_string()),
                        px(font_size()),
                        &[TextRun {
                            len: piece.len(),
                            font: font.clone(),
                            color: foreground,
                            background_color: None,
                            underline: style.underline.then_some(UnderlineStyle {
                                thickness: px(1.),
                                color: Some(foreground),
                                wavy: false,
                            }),
                            strikethrough: style.strikethrough.then_some(
                                gpui::StrikethroughStyle {
                                    thickness: px(1.),
                                    color: Some(foreground),
                                },
                            ),
                        }],
                        None,
                    );
                    painted.text.push((cell(row, column, 0).origin, shaped));
                }
            }
        }
        if let Some(((first_row, first_column), (last_row, last_column))) = selection {
            let width = snapshot.cols as usize;
            for row in first_row..=last_row.min(snapshot.lines.len().saturating_sub(1)) {
                let from = if row == first_row { first_column } else { 0 };
                let to = if row == last_row { last_column } else { width };
                if to > from {
                    painted
                        .fills
                        .push((cell(row, from, to - from), theme.selection));
                }
            }
        }
        painted.caret = snapshot.cursor.as_ref().map(|cursor| {
            let whole = cell(cursor.row as usize, cursor.col as usize, 1);
            let bounds = match cursor.shape {
                CursorShape::Block => whole,
                CursorShape::Bar => Bounds::new(whole.origin, size(px(2.), whole.size.height)),
                CursorShape::Underline => Bounds::new(
                    whole.origin + point(px(0.), whole.size.height - px(2.)),
                    size(whole.size.width, px(2.)),
                ),
            };
            (bounds, focused)
        });
        Some(painted)
    }
}

impl Element for Screen {
    type RequestLayoutState = ();
    type PrepaintState = Option<Painted>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Painted> {
        self.lay_out(bounds, window, cx)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        painted: &mut Option<Painted>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(painted) = painted else {
            return;
        };
        let theme = theme();
        for (bounds, color) in &painted.fills {
            window.paint_quad(fill(*bounds, *color));
        }
        for (origin, line) in &painted.text {
            line.paint(
                *origin,
                px(line_height()),
                TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        }
        match painted.caret {
            Some((bounds, true)) => window.paint_quad(fill(bounds, theme.text.opacity(0.6))),
            Some((bounds, false)) => {
                window.paint_quad(outline(bounds, theme.text_muted, gpui::BorderStyle::Solid))
            }
            None => {}
        }
    }
}
