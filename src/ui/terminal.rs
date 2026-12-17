//! The panel under the text: one or more terminals, each a shell of its
//! own, with a row of tabs to go between them, add one and close one.
//!
//! The shell and the screen it writes on are in the model
//! (`model::terminal`); this draws the screen and passes on the keys.

use std::{cell::Cell, io, path::PathBuf, rc::Rc};

use gpui::{
    App, Bounds, ClickEvent, ClipboardItem, Context, Div, Element, ElementId, Entity, EventEmitter,
    FocusHandle, FontWeight, GlobalElementId, Hsla, InspectorElementId, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, Pixels, Point, ScrollEvent, ShapedLine, SharedString, Stateful,
    Style, Task, TextAlign, TextRun, UnderlineStyle, Window, div, fill, font, outline, point,
    prelude::*, px, relative, rgb, size,
};

use super::{
    alert,
    editor::display::{CODE_FONT, FONT_SIZE, LINE_HEIGHT},
    layout::PANEL_HEADER_HEIGHT,
    resize::follow,
    theme::theme,
};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, Paste, Redo, Replace, SelectAll, Undo,
    },
    model::terminal::{self, Color, CursorShape, Mods, Options, Snapshot, Terminal},
};

/// Room kept free to the left and right of the screen.
const PADDING: f32 = 8.;
/// How many lines that have scrolled off the top are kept.
const SCROLLBACK: usize = 5_000;
/// The size a terminal starts at, until it has been drawn and takes the
/// size of the panel.
const FIRST_SIZE: (u16, u16) = (80, 24);

/// What the panel tells whoever is listening.
pub enum TerminalEvent {
    /// The last terminal was closed, or the panel was hidden: the keyboard
    /// is free for something else. With the keyboard focus of a terminal
    /// that ended by itself, which may be the one that had the keyboard.
    Left(Option<FocusHandle>),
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
}

impl EventEmitter<TerminalEvent> for TerminalPanel {}

impl TerminalPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // The shells go with the app, however it is quit.
        cx.on_app_quit(|this, _| {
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
        let id = ShellId(self.next_id);
        let (woke, woken) = async_channel::bounded(1);
        let options = Options {
            cwd: self.folder.clone().filter(|folder| folder.is_dir()),
            shell: self.program.clone(),
            cols: FIRST_SIZE.0,
            rows: FIRST_SIZE.1,
            scrollback: SCROLLBACK,
        };
        // The shell's thread only says that there is news; what the news
        // is, is looked at on the main thread.
        let started = Terminal::spawn(options, move || {
            woke.try_send(()).ok();
        });
        let terminal = match started {
            Ok(terminal) => terminal,
            Err(error) => return self.explain(&error, window, cx),
        };
        let woken = cx.spawn(async move |this, cx| {
            while woken.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.woken(id, cx)).is_err() {
                    break;
                }
            }
        });
        let program = match &self.program {
            Some((program, _)) => program.clone(),
            // The user's own shell, which is what the model starts.
            None => std::env::var("SHELL")
                .ok()
                .filter(|shell| !shell.is_empty())
                .unwrap_or_else(|| "shell".to_string()),
        };
        self.add(terminal, program, Some(woken), window, cx);
    }

    /// Opens a terminal with no shell behind it that shows `output` as if
    /// a program had written it. For tests of how the screen is drawn.
    pub fn show_output(&mut self, output: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let mut terminal = Terminal::detached(FIRST_SIZE.0, FIRST_SIZE.1, SCROLLBACK);
        terminal.feed(output);
        self.add(terminal, "output".to_string(), None, window, cx);
    }

    fn add(
        &mut self,
        terminal: Terminal,
        program: String,
        woken: Option<Task<()>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = ShellId(self.next_id);
        self.next_id += 1;
        let number = self
            .shells
            .iter()
            .map(|shell| shell.number)
            .max()
            .unwrap_or(0)
            + 1;
        self.shells.push(Shell {
            id,
            number,
            program: file_name(&program),
            terminal,
            focus: cx.focus_handle(),
            place: Rc::default(),
            selection: None,
            scroll_rest: 0.,
            _woken: woken,
        });
        self.show(self.shells.len() - 1, window, cx);
    }

    fn explain(&mut self, error: &io::Error, window: &mut Window, cx: &mut Context<Self>) {
        alert("Couldn't open a terminal", &error.to_string(), window, cx);
    }

    /// Shows the terminal at `index` and gives it the keyboard.
    pub fn show(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shells.get(index) else {
            return;
        };
        self.active = index;
        self.open = true;
        self.selecting = false;
        window.focus(&shell.focus, cx);
        cx.notify();
    }

    /// Shows the panel if it is hidden and hides it if it is shown; opens
    /// a first terminal if there is none.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shells.is_empty() {
            self.new_terminal(window, cx);
        } else if self.open {
            self.open = false;
            cx.emit(TerminalEvent::Left(None));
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
        self.shells.remove(index);
        if index < self.active || self.active == self.shells.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.selecting = false;
        match self.shells.get(self.active) {
            Some(shell) if had_keyboard && self.open => window.focus(&shell.focus, cx),
            Some(_) => {}
            None => cx.emit(TerminalEvent::Left(None)),
        }
        cx.notify();
    }

    /// Whether the keys typed go to one of the terminals.
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.shells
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
            cx.emit(TerminalEvent::Left(Some(ended.focus)));
        }
        cx.notify();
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
        let moved = f32::from(event.delta.pixel_delta(px(LINE_HEIGHT)).y) / LINE_HEIGHT;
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

    fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let tabs = self.shells.iter().enumerate().map(|(index, shell)| {
            let shown = index == self.active;
            let id = shell.id;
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
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if let Some(index) = this.index_of(id) {
                        this.show(index, window, cx);
                    }
                }))
                .child(
                    div()
                        .max_w(px(160.))
                        .truncate()
                        .child(SharedString::from(shell.name())),
                )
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
        // These mean something to the text of a file, not to a shell, and
        // would otherwise be done to the file behind the panel.
        let ignored = |screen: Stateful<Div>| {
            screen
                .on_action(|_: &Undo, _, _| {})
                .on_action(|_: &Redo, _, _| {})
                .on_action(|_: &Cut, _, _| {})
                .on_action(|_: &SelectAll, _, _| {})
                .on_action(|_: &Find, _, _| {})
                .on_action(|_: &Replace, _, _| {})
                .on_action(|_: &FindNext, _, _| {})
                .on_action(|_: &FindPrevious, _, _| {})
        };
        ignored(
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
            .child(self.render_header(cx));
        match self.shells.get(self.active) {
            Some(shell) => panel.child(self.render_screen(shell, cx)),
            None => panel,
        }
    }
}

impl Shell {
    /// What its tab says: its number and the program that is running, as
    /// the program names itself or else as it was started.
    fn name(&self) -> String {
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
        let down = f32::from(position.y - place.origin.y) / LINE_HEIGHT;
        (
            (down.max(0.) as usize).min(rows.saturating_sub(1) as usize),
            // The nearer edge, as in text: the selection ends between cells.
            (across.round().max(0.) as usize).min(columns as usize),
        )
    }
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
                px(FONT_SIZE),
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
        let rows = (f32::from(bounds.size.height) / LINE_HEIGHT)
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
                origin + point(cell_width * column as f32, px(LINE_HEIGHT) * row as f32),
                size(cell_width * cells as f32, px(LINE_HEIGHT)),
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
                        px(FONT_SIZE),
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
            line.paint(*origin, px(LINE_HEIGHT), TextAlign::Left, None, window, cx)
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
