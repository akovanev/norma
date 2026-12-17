//! A terminal: a shell, and the screen it draws on.
//!
//! The shell's output is read and taken in on a thread of its own, and what
//! is typed is handed to that thread, so nothing here waits on the shell.
//! The window asks for a `Snapshot` when it is told there is something new.
//!
//! The screen itself (escape sequences, colours, the alternate screen,
//! scrollback, re-wrapping on resize) and the shell's end of the wire on
//! each system are `alacritty_terminal`'s.

mod keys;
mod screen;

use std::{
    borrow::Cow,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Column, Point},
    sync::FairMutex,
    term::{Config, TermMode, viewport_to_point},
    tty,
    vte::ansi::{self, NamedColor},
};

pub use keys::Mods;
pub use screen::{Color, Cursor, CursorShape, Run, Snapshot, Style, indexed_rgb};

/// The fewest columns and rows a terminal can have.
const MIN_COLS: u16 = 2;
const MIN_ROWS: u16 = 1;

/// What ends a bracketed paste. Pasted text must not hold it, or the rest
/// of the text would be taken as typed.
const PASTE_END: &str = "\x1b[201~";

/// How to start a terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// The folder the shell starts in. `None` is the app's own.
    pub cwd: Option<PathBuf>,
    /// The program to run and its arguments. `None` is the user's shell.
    pub shell: Option<(String, Vec<String>)>,
    pub cols: u16,
    pub rows: u16,
    /// How many lines are kept above the screen.
    pub scrollback: usize,
}

/// A shell and its screen. Dropping it ends the shell.
pub struct Terminal {
    /// The screen. The thread that reads the shell's output writes on it.
    term: Arc<FairMutex<Term<Listener>>>,
    shared: Arc<Shared>,
    /// Reads what `feed` is given.
    parser: ansi::Processor,
    cols: u16,
    rows: u16,
    /// The shell's process, which also names its process group.
    #[cfg(unix)]
    pid: Option<u32>,
    /// Another hold on this end of the shell's wire, to ask which program
    /// has the terminal now.
    #[cfg(target_os = "macos")]
    wire: Option<std::fs::File>,
}

/// What the reading thread and the terminal both know.
struct Shared {
    /// Tells the window there is something new. `None` with no shell.
    wake: Option<Mutex<Box<dyn Fn() + Send>>>,
    /// The screen changed since the last snapshot was taken.
    dirty: AtomicBool,
    /// The title the program gave.
    title: Mutex<Option<String>>,
    /// The shell's exit code, heard before the last of its output.
    exit_code: Mutex<Option<i32>>,
    /// The shell's exit code, once all its output is on the screen.
    exited: Mutex<Option<i32>>,
    /// The way to the thread that writes to the shell.
    sender: OnceLock<EventLoopSender>,
    /// With no shell: what would have been written to it.
    written: Mutex<Vec<u8>>,
    /// The theme's text and background colours, for programs that ask.
    colors: Mutex<Option<ThemeColors>>,
}

/// The theme's text colour and background, as red, green and blue.
type ThemeColors = ((u8, u8, u8), (u8, u8, u8));

/// A lock that a panic elsewhere does not make unusable.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn new(wake: Option<Box<dyn Fn() + Send>>) -> Self {
        Self {
            wake: wake.map(Mutex::new),
            dirty: AtomicBool::new(false),
            title: Mutex::new(None),
            exit_code: Mutex::new(None),
            exited: Mutex::new(None),
            sender: OnceLock::new(),
            written: Mutex::new(Vec::new()),
            colors: Mutex::new(None),
        }
    }

    /// Tells the window, whatever it was told before.
    fn wake(&self) {
        if let Some(wake) = &self.wake {
            locked(wake)();
        }
    }

    /// Tells the window the screen changed, unless it was told already and
    /// has not looked since.
    fn screen_changed(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            self.wake();
        }
    }

    /// Sends bytes to the shell without waiting for it to read them.
    fn send(&self, bytes: Vec<u8>) {
        // The writing thread stalls on an empty message.
        if bytes.is_empty() {
            return;
        }
        match self.sender.get() {
            // Fails once the shell has ended, and then there is no one to
            // tell.
            Some(sender) => drop(sender.send(Msg::Input(Cow::Owned(bytes)))),
            None => locked(&self.written).extend_from_slice(&bytes),
        }
    }

    /// The theme's colour for one of the screen's own colours.
    fn theme_color(&self, index: usize) -> Option<ansi::Rgb> {
        let (fg, bg) = (*locked(&self.colors))?;
        let (r, g, b) = match index {
            index if index == NamedColor::Foreground as usize => fg,
            index if index == NamedColor::Background as usize => bg,
            index if index == NamedColor::Cursor as usize => fg,
            _ => return None,
        };
        Some(ansi::Rgb { r, g, b })
    }
}

/// Hears what the screen has to say. Called with the screen locked, so
/// nothing here may touch the screen.
#[derive(Clone)]
struct Listener(Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let shared = &self.0;
        match event {
            Event::Wakeup => shared.screen_changed(),
            Event::Title(title) => {
                *locked(&shared.title) = Some(title);
                shared.wake();
            }
            Event::ResetTitle => {
                *locked(&shared.title) = None;
                shared.wake();
            }
            // An answer to something the program asked of the terminal.
            Event::PtyWrite(text) => shared.send(text.into_bytes()),
            Event::ColorRequest(index, format) => {
                if let Some(color) = shared.theme_color(index) {
                    shared.send(format(color).into_bytes());
                }
            }
            Event::ChildExit(status) => *locked(&shared.exit_code) = Some(exit_code(status)),
            // The shell is gone and the last of its output is in.
            Event::Exit => {
                let code = locked(&shared.exit_code).unwrap_or(-1);
                *locked(&shared.exited) = Some(code);
                shared.wake();
            }
            _ => {}
        }
    }
}

/// The code a process ended with. One killed by a signal has none, and
/// gets what a shell would report: 128 and the signal's number.
fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&status);
    #[cfg(not(unix))]
    let signal: Option<i32> = None;
    status
        .code()
        .or(signal.map(|signal| 128 + signal))
        .unwrap_or(-1)
}

/// The size of a screen, as the screen wants to be told it.
#[derive(Clone, Copy)]
struct Size {
    cols: u16,
    rows: u16,
}

impl Size {
    /// The nearest size a screen can have.
    fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols: cols.max(MIN_COLS),
            rows: rows.max(MIN_ROWS),
        }
    }

    /// The size as the shell is told it. The size of a cell in pixels is
    /// not known here.
    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.rows,
            num_cols: self.cols,
            cell_width: 0,
            cell_height: 0,
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }

    fn screen_lines(&self) -> usize {
        self.rows as usize
    }

    fn columns(&self) -> usize {
        self.cols as usize
    }
}

/// The shell to run when none is named, or `None` to leave the choice to
/// `alacritty_terminal`: on macOS the user's shell (`$SHELL`, or the one
/// their account names) as a login shell, elsewhere on unix the same shell
/// plainly, on Windows `powershell`.
fn default_shell() -> Option<tty::Shell> {
    #[cfg(unix)]
    {
        let named = std::env::var_os("SHELL").map(PathBuf::from);
        // A `$SHELL` that is not there would start nothing at all.
        if named.is_some_and(|shell| !shell.exists()) {
            let fallback = ["/bin/zsh", "/bin/sh"]
                .into_iter()
                .find(|shell| std::path::Path::new(shell).exists())?;
            return Some(tty::Shell::new(fallback.to_owned(), vec!["-l".to_owned()]));
        }
    }
    None
}

impl Terminal {
    /// Starts the shell. Its output is read on a thread of its own, which
    /// calls `wake` when there is something new to draw, when the title
    /// changed and when the shell ended. For the screen, `wake` is not
    /// called again until a `snapshot` has been taken. It is called with
    /// the screen locked, so it must not call back into the terminal: it
    /// should only pass the news on.
    pub fn spawn(options: Options, wake: impl Fn() + Send + 'static) -> io::Result<Terminal> {
        let size = Size::new(options.cols, options.rows);
        let shared = Arc::new(Shared::new(Some(Box::new(wake))));
        let listener = Listener(shared.clone());
        let term = Arc::new(FairMutex::new(Term::new(
            term_config(options.scrollback),
            &size,
            listener.clone(),
        )));

        let pty = open_pty(&pty_options(&options), size)?;
        #[cfg(unix)]
        let pid = Some(pty.child().id());
        #[cfg(target_os = "macos")]
        let wire = pty.file().try_clone().ok();
        // `true`: what the shell wrote last is still read after it ended.
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let _ = shared.sender.set(event_loop.channel());
        // The thread is not joined: it ends by itself when the shell does
        // or when it is told to, and it is the one that waits for the
        // shell's process to be gone.
        drop(event_loop.spawn());

        Ok(Terminal {
            term,
            shared,
            parser: ansi::Processor::new(),
            cols: size.cols,
            rows: size.rows,
            #[cfg(unix)]
            pid,
            #[cfg(target_os = "macos")]
            wire,
        })
    }

    /// A terminal with no shell, for tests: what `feed` is given appears
    /// on the screen, and what would go to the shell is kept for
    /// `take_written`.
    pub fn detached(cols: u16, rows: u16, scrollback: usize) -> Terminal {
        let size = Size::new(cols, rows);
        let shared = Arc::new(Shared::new(None));
        let term = Term::new(term_config(scrollback), &size, Listener(shared.clone()));
        Terminal {
            term: Arc::new(FairMutex::new(term)),
            shared,
            parser: ansi::Processor::new(),
            cols: size.cols,
            rows: size.rows,
            #[cfg(unix)]
            pid: None,
            #[cfg(target_os = "macos")]
            wire: None,
        }
    }

    /// Takes `bytes` in as if the shell had written them.
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut term = self.term.lock();
        self.parser.advance(&mut *term, bytes);
    }

    /// Sends `bytes` to the shell, as typed keys are. Does not wait for
    /// the shell to read them.
    pub fn write(&self, bytes: &[u8]) {
        self.shared.send(bytes.to_vec());
    }

    /// Sends pasted text to the shell: marked as a paste if the program
    /// asked for that, and otherwise with each line ended as Enter ends it.
    pub fn paste(&self, text: &str) {
        let mut text = text.to_owned();
        // Taking one out can bring the halves of another together.
        while text.contains(PASTE_END) {
            text = text.replace(PASTE_END, "");
        }
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let bytes = if bracketed {
            format!("\x1b[200~{text}{PASTE_END}")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        self.shared.send(bytes.into_bytes());
    }

    /// Gives the screen and the shell a new size. Lines are wrapped again
    /// to the new width.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let size = Size::new(cols, rows);
        if (size.cols, size.rows) == (self.cols, self.rows) {
            return;
        }
        (self.cols, self.rows) = (size.cols, size.rows);
        self.term.lock().resize(size);
        if let Some(sender) = self.shared.sender.get() {
            let _ = sender.send(Msg::Resize(size.window()));
        }
    }

    /// The columns and rows of the screen.
    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    /// What to draw now.
    pub fn snapshot(&self) -> Snapshot {
        // Before looking, so that a change made while looking is told of.
        self.shared.dirty.store(false, Ordering::Release);
        screen::snapshot(&self.term.lock())
    }

    /// Moves the view into the lines above the screen: a positive number
    /// towards older lines. Does nothing on the alternate screen.
    pub fn scroll(&mut self, lines: i32) {
        let mut term = self.term.lock();
        if !term.mode().contains(TermMode::ALT_SCREEN) {
            term.scroll_display(Scroll::Delta(lines));
        }
    }

    /// Moves the view back to the newest lines.
    pub fn scroll_to_bottom(&mut self) {
        self.term.lock().scroll_display(Scroll::Bottom);
    }

    /// The title the program gave the terminal, if it gave one.
    pub fn title(&self) -> Option<String> {
        locked(&self.shared.title).clone()
    }

    /// The shell's exit code, once it has ended and all it wrote is on the
    /// screen. 128 and the signal's number if a signal killed it, and -1 if
    /// the system did not say.
    pub fn exited(&self) -> Option<i32> {
        *locked(&self.shared.exited)
    }

    /// The folder the shell is in now, where the system can say: on macOS
    /// the folder of the program that has the terminal, which is the shell
    /// at its prompt (the shell may have been started through another
    /// program, so the one that was started is not asked). `None` on other
    /// systems, with no shell, and once it has ended.
    pub fn folder(&self) -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            if self.exited().is_some() || locked(&self.shared.exit_code).is_some() {
                return None;
            }
            use std::os::fd::AsRawFd;
            // SAFETY: asks about a descriptor this terminal holds open.
            let front = self
                .wire
                .as_ref()
                .map(|wire| unsafe { libc::tcgetpgrp(wire.as_raw_fd()) })
                .filter(|group| *group > 0);
            let pid = front.or(self.pid.and_then(|pid| libc::pid_t::try_from(pid).ok()))?;
            folder_of(pid)
        }
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// The bytes a key press sends, or `None` if the key means nothing to
    /// a terminal. `key` is the key's name as GPUI spells it and
    /// `key_char` the text the key would type, if any.
    pub fn key_bytes(&self, key: &str, key_char: Option<&str>, mods: Mods) -> Option<Vec<u8>> {
        let context = keys::KeyContext {
            app_cursor: self.term.lock().mode().contains(TermMode::APP_CURSOR),
            mac: cfg!(target_os = "macos"),
        };
        keys::key_bytes(key, key_char, mods, context)
    }

    /// The text from one cell of the view to another, both included, for
    /// copying. Each is a row of the snapshot and a column. Blanks at the
    /// end of a row are left out, and a line that was wrapped over several
    /// rows comes back as one line.
    pub fn text_between(&self, start: (usize, usize), end: (usize, usize)) -> String {
        let term = self.term.lock();
        let last = (term.screen_lines() - 1, term.columns() - 1);
        let clamp = |(row, col): (usize, usize)| (row.min(last.0), col.min(last.1));
        let (start, end) = (clamp(start.min(end)), clamp(start.max(end)));
        let scrolled_back = term.grid().display_offset();
        let point = |(row, col)| viewport_to_point(scrolled_back, Point::new(row, Column(col)));
        term.bounds_to_string(point(start), point(end))
    }

    /// Tells the terminal the theme's text and background colours, which
    /// it passes on to programs that ask (to pick colours that can be read
    /// on them). Until it is told, such questions go unanswered.
    pub fn set_theme_colors(&self, foreground: (u8, u8, u8), background: (u8, u8, u8)) {
        *locked(&self.shared.colors) = Some((foreground, background));
    }

    /// For a terminal with no shell: what was written to it since this was
    /// last asked, typed and pasted bytes and the screen's own answers to
    /// the program alike.
    pub fn take_written(&self) -> Vec<u8> {
        std::mem::take(&mut locked(&self.shared.written))
    }
}

impl Drop for Terminal {
    /// Ends the shell and everything it started, and lets the reading
    /// thread end. Does not wait for either.
    fn drop(&mut self) {
        let Some(sender) = self.shared.sender.get() else {
            return;
        };
        // Once the shell has ended its number may belong to something else.
        #[cfg(unix)]
        if let Some(pid) = self.pid
            && locked(&self.shared.exit_code).is_none()
            && locked(&self.shared.exited).is_none()
        {
            // The shell leads a process group of its own, named after it.
            // SAFETY: sending a signal touches no memory of this process.
            unsafe {
                libc::kill(-(pid as libc::pid_t), libc::SIGHUP);
            }
        }
        // The thread then lets go of the shell's end of the wire, which on
        // Windows is what ends the shell.
        let _ = sender.send(Msg::Shutdown);
    }
}

/// The folder the process `pid` is in, if it is there to be asked.
#[cfg(target_os = "macos")]
fn folder_of(pid: libc::pid_t) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: the structure is plain numbers and bytes, for which all
    // zeroes is a value, and the system writes no more than its size.
    let info = unsafe {
        let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
        let filled = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&raw mut info).cast(),
            size,
        );
        if filled != size {
            return None;
        }
        info
    };
    // The path, ended by a zero byte.
    let path: Vec<u8> = info
        .pvi_cdir
        .vip_path
        .iter()
        .flatten()
        .map(|byte| *byte as u8)
        .take_while(|byte| *byte != 0)
        .collect();
    if path.is_empty() {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(&path)))
}

/// Starts the shell on a wire of its own.
fn open_pty(options: &tty::Options, size: Size) -> io::Result<tty::Pty> {
    // One at a time: macOS's `openpty` fails now and then when two threads
    // are in it at once, with an error number below zero that means
    // nothing. Should it still do so, trying again is all there is to do.
    static STARTING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = locked(&STARTING);
    let mut tries_left = 3;
    loop {
        match tty::new(options, size.window(), 0) {
            Err(error) if tries_left > 0 && error.raw_os_error().is_some_and(|code| code < 0) => {
                tries_left -= 1;
            }
            result => return result,
        }
    }
}

/// The screen's settings.
fn term_config(scrollback: usize) -> Config {
    Config {
        scrolling_history: scrollback,
        ..Config::default()
    }
}

/// How the shell is started.
fn pty_options(options: &Options) -> tty::Options {
    let shell = match &options.shell {
        Some((program, args)) => Some(tty::Shell::new(program.clone(), args.clone())),
        None => default_shell(),
    };
    let env = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    tty::Options {
        shell,
        working_directory: options.cwd.clone(),
        drain_on_exit: true,
        env,
        #[cfg(windows)]
        escape_args: true,
    }
}

#[cfg(test)]
mod tests;
