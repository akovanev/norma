//! Tests of the terminal: the screen with no shell, and on unix real
//! processes, which are never the user's own shell.

use super::*;

/// A screen with no shell, 20 columns by 5 rows, keeping 100 lines.
fn screen() -> Terminal {
    Terminal::detached(20, 5, 100)
}

/// A screen that was written on.
fn fed(text: &str) -> Terminal {
    let mut terminal = screen();
    terminal.feed(text.as_bytes());
    terminal
}

/// The text of one row as it is seen, gaps between runs as blanks.
fn row_text(snapshot: &Snapshot, row: usize) -> String {
    let mut text = String::new();
    let mut col = 0;
    for run in &snapshot.lines[row] {
        for _ in col..run.col {
            text.push(' ');
        }
        text.push_str(&run.text);
        col = run.col + run.cells;
    }
    text
}

/// The text of every row, without the empty rows at the bottom.
fn rows(terminal: &Terminal) -> Vec<String> {
    let snapshot = terminal.snapshot();
    let mut rows: Vec<String> = (0..snapshot.lines.len())
        .map(|row| row_text(&snapshot, row))
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

fn cursor_at(terminal: &Terminal) -> (u16, u16) {
    let cursor = terminal.snapshot().cursor.expect("the cursor shows");
    (cursor.row, cursor.col)
}

const PLAIN: Style = Style {
    fg: Color::Default,
    bg: Color::Default,
    bold: false,
    dim: false,
    italic: false,
    underline: false,
    strikethrough: false,
    inverse: false,
    hidden: false,
};

#[test]
fn plain_text_appears_where_the_cursor_was() {
    let terminal = fed("hello\r\nworld");
    assert_eq!(rows(&terminal), ["hello", "world"]);
    assert_eq!(cursor_at(&terminal), (1, 5));

    let snapshot = terminal.snapshot();
    assert_eq!((snapshot.cols, snapshot.rows), (20, 5));
    assert_eq!(snapshot.lines.len(), 5);
    assert_eq!(
        snapshot.lines[0],
        [Run {
            col: 0,
            text: "hello".into(),
            cells: 5,
            wide: false,
            style: PLAIN,
        }]
    );
    // A row with nothing on it has no runs.
    assert!(snapshot.lines[2].is_empty());
    assert!(!snapshot.alternate_screen);
    assert!(!snapshot.mouse_reporting);
    assert_eq!(snapshot.cursor.unwrap().shape, CursorShape::Block);
}

#[test]
fn a_screen_is_never_smaller_than_two_by_one() {
    let mut terminal = Terminal::detached(0, 0, 0);
    assert_eq!(terminal.size(), (2, 1));
    terminal.feed(b"ab");
    assert_eq!(rows(&terminal), ["ab"]);
    terminal.resize(0, 0);
    assert_eq!(terminal.size(), (2, 1));
}

#[test]
fn cells_that_look_alike_are_one_run() {
    let terminal = fed("ab \x1b[1mcd\x1b[0m ef");
    let snapshot = terminal.snapshot();
    let runs: Vec<(u16, &str, u16, bool)> = snapshot.lines[0]
        .iter()
        .map(|run| (run.col, run.text.as_str(), run.cells, run.style.bold))
        .collect();
    assert_eq!(
        runs,
        [
            (0, "ab ", 3, false),
            (3, "cd", 2, true),
            (5, " ef", 3, false)
        ]
    );
}

#[test]
fn a_row_ends_at_its_last_cell_that_shows() {
    // Blanks after the text are left out.
    let terminal = fed("ab   ");
    assert_eq!(terminal.snapshot().lines[0].len(), 1);
    assert_eq!(terminal.snapshot().lines[0][0].text, "ab");

    // Blanks with a background are not.
    let terminal = fed("ab\x1b[41m  \x1b[0m  ");
    let snapshot = terminal.snapshot();
    assert_eq!(snapshot.lines[0].len(), 2);
    assert_eq!(snapshot.lines[0][1].text, "  ");
    assert_eq!(snapshot.lines[0][1].style.bg, Color::Indexed(1));

    // Erasing a line with a background colours all of it.
    let terminal = fed("\x1b[44m\x1b[2K");
    let snapshot = terminal.snapshot();
    assert_eq!(snapshot.lines[0].len(), 1);
    assert_eq!(snapshot.lines[0][0].cells, 20);
    assert_eq!(snapshot.lines[0][0].style.bg, Color::Indexed(4));
}

#[test]
fn the_sixteen_colours_are_entries_of_the_palette() {
    let terminal = fed("\x1b[31mr\x1b[92mg\x1b[44mb\x1b[103my\x1b[39;49md");
    let snapshot = terminal.snapshot();
    let colors: Vec<(Color, Color)> = snapshot.lines[0]
        .iter()
        .map(|run| (run.style.fg, run.style.bg))
        .collect();
    assert_eq!(
        colors,
        [
            (Color::Indexed(1), Color::Default),
            (Color::Indexed(10), Color::Default),
            (Color::Indexed(10), Color::Indexed(4)),
            (Color::Indexed(10), Color::Indexed(11)),
            (Color::Default, Color::Default),
        ]
    );
}

#[test]
fn the_256_colours_and_true_colour_are_kept() {
    let terminal = fed("\x1b[38;5;208ma\x1b[48;5;17mb\x1b[0m\x1b[38;2;10;20;30;48;2;1;2;3mc");
    let snapshot = terminal.snapshot();
    let colors: Vec<(Color, Color)> = snapshot.lines[0]
        .iter()
        .map(|run| (run.style.fg, run.style.bg))
        .collect();
    assert_eq!(
        colors,
        [
            (Color::Indexed(208), Color::Default),
            (Color::Indexed(208), Color::Indexed(17)),
            (Color::Rgb(10, 20, 30), Color::Rgb(1, 2, 3)),
        ]
    );
}

#[test]
fn the_ways_of_drawing_text_are_told_apart() {
    let style = |sequence: &str| {
        let terminal = fed(&format!("\x1b[{sequence}mx"));
        terminal.snapshot().lines[0][0].style
    };
    assert_eq!(
        style("1"),
        Style {
            bold: true,
            ..PLAIN
        }
    );
    assert_eq!(style("2"), Style { dim: true, ..PLAIN });
    assert_eq!(
        style("3"),
        Style {
            italic: true,
            ..PLAIN
        }
    );
    assert_eq!(
        style("4"),
        Style {
            underline: true,
            ..PLAIN
        }
    );
    assert_eq!(
        style("7"),
        Style {
            inverse: true,
            ..PLAIN
        }
    );
    assert_eq!(
        style("8"),
        Style {
            hidden: true,
            ..PLAIN
        }
    );
    assert_eq!(
        style("9"),
        Style {
            strikethrough: true,
            ..PLAIN
        }
    );
    assert_eq!(style("1;3;4;0"), PLAIN);
}

#[test]
fn the_cursor_goes_where_it_is_sent() {
    let mut terminal = fed("\x1b[3;7H");
    assert_eq!(cursor_at(&terminal), (2, 6));
    terminal.feed(b"\x1b[A\x1b[2D");
    assert_eq!(cursor_at(&terminal), (1, 4));
    terminal.feed(b"x\r");
    assert_eq!(cursor_at(&terminal), (1, 0));
    assert_eq!(rows(&terminal), ["", "    x"]);
    terminal.feed(b"\x1b[H");
    assert_eq!(cursor_at(&terminal), (0, 0));
}

#[test]
fn the_cursor_can_be_hidden_and_change_shape() {
    let mut terminal = fed("ab");
    terminal.feed(b"\x1b[?25l");
    assert_eq!(terminal.snapshot().cursor, None);
    terminal.feed(b"\x1b[?25h\x1b[6 q");
    assert_eq!(terminal.snapshot().cursor.unwrap().shape, CursorShape::Bar);
    terminal.feed(b"\x1b[4 q");
    assert_eq!(
        terminal.snapshot().cursor.unwrap().shape,
        CursorShape::Underline
    );
    terminal.feed(b"\x1b[2 q");
    assert_eq!(
        terminal.snapshot().cursor.unwrap().shape,
        CursorShape::Block
    );
}

#[test]
fn clearing_takes_text_away() {
    let mut terminal = fed("one\r\ntwo\r\nthree");
    // From the cursor to the end of the line.
    terminal.feed(b"\x1b[2;2H\x1b[K");
    assert_eq!(rows(&terminal), ["one", "t", "three"]);
    // From the cursor to the end of the screen.
    terminal.feed(b"\x1b[J");
    assert_eq!(rows(&terminal), ["one", "t"]);
    // Everything.
    terminal.feed(b"\x1b[2J");
    assert!(rows(&terminal).is_empty());
}

#[test]
fn the_alternate_screen_comes_and_goes() {
    let mut terminal = fed("shell$ vim");
    terminal.feed(b"\x1b[?1049h\x1b[Hediting");
    let snapshot = terminal.snapshot();
    assert!(snapshot.alternate_screen);
    assert_eq!(snapshot.history, 0);
    assert_eq!(rows(&terminal), ["editing"]);

    terminal.feed(b"\x1b[?1049l");
    assert!(!terminal.snapshot().alternate_screen);
    assert_eq!(rows(&terminal), ["shell$ vim"]);
    assert_eq!(cursor_at(&terminal), (0, 10));
}

/// A screen of five rows that ten numbered lines were written on.
fn ten_lines() -> Terminal {
    let text: Vec<String> = (0..10).map(|line| format!("line {line}")).collect();
    fed(&text.join("\r\n"))
}

#[test]
fn lines_that_leave_the_top_are_kept_and_can_be_scrolled_to() {
    let mut terminal = ten_lines();
    let snapshot = terminal.snapshot();
    assert_eq!((snapshot.history, snapshot.scrolled_back), (5, 0));
    assert_eq!(rows(&terminal)[0], "line 5");
    assert_eq!(cursor_at(&terminal), (4, 6));

    terminal.scroll(2);
    let snapshot = terminal.snapshot();
    assert_eq!(snapshot.scrolled_back, 2);
    assert_eq!(rows(&terminal)[0], "line 3");
    assert_eq!(rows(&terminal)[4], "line 7");
    // The cursor's row is now below the view.
    assert_eq!(snapshot.cursor, None);

    terminal.scroll(1);
    assert_eq!(cursor_at_row(&terminal), None);
    terminal.scroll(-1);
    assert_eq!(terminal.snapshot().scrolled_back, 2);

    // No further than there are lines.
    terminal.scroll(100);
    assert_eq!(terminal.snapshot().scrolled_back, 5);
    assert_eq!(rows(&terminal)[0], "line 0");
    terminal.scroll(-100);
    assert_eq!(terminal.snapshot().scrolled_back, 0);

    terminal.scroll(3);
    terminal.scroll_to_bottom();
    assert_eq!(terminal.snapshot().scrolled_back, 0);
    assert_eq!(rows(&terminal)[4], "line 9");
}

fn cursor_at_row(terminal: &Terminal) -> Option<u16> {
    terminal.snapshot().cursor.map(|cursor| cursor.row)
}

#[test]
fn the_cursor_shows_while_its_row_is_in_view() {
    let mut terminal = fed("a\r\nb");
    // Two rows written on five: scrolling back by nothing keeps it.
    assert_eq!(cursor_at_row(&terminal), Some(1));
    terminal.feed(b"\r\nc\r\nd\r\ne\r\nf\x1b[2;1H");
    terminal.scroll(1);
    assert_eq!(cursor_at(&terminal), (2, 0));
}

#[test]
fn the_view_stays_on_its_lines_while_more_are_written() {
    let mut terminal = ten_lines();
    terminal.scroll(2);
    terminal.feed(b"\r\nline 10");
    assert_eq!(terminal.snapshot().scrolled_back, 3);
    assert_eq!(rows(&terminal)[0], "line 3");
}

#[test]
fn no_more_lines_are_kept_than_asked_for() {
    let mut terminal = Terminal::detached(20, 5, 3);
    let text: Vec<String> = (0..20).map(|line| format!("line {line}")).collect();
    terminal.feed(text.join("\r\n").as_bytes());
    assert_eq!(terminal.snapshot().history, 3);
    terminal.scroll(100);
    assert_eq!(rows(&terminal)[0], "line 12");
}

#[test]
fn the_alternate_screen_does_not_scroll_back() {
    let mut terminal = ten_lines();
    terminal.feed(b"\x1b[?1049h");
    terminal.scroll(3);
    assert_eq!(terminal.snapshot().scrolled_back, 0);
    terminal.feed(b"\x1b[?1049l");
    terminal.scroll(3);
    assert_eq!(terminal.snapshot().scrolled_back, 3);
}

#[test]
fn a_new_width_wraps_the_lines_again() {
    let mut terminal = fed("abcdefghijklmnopqrstuvwxyz");
    assert_eq!(rows(&terminal), ["abcdefghijklmnopqrst", "uvwxyz"]);

    terminal.resize(10, 5);
    assert_eq!(terminal.size(), (10, 5));
    assert_eq!(terminal.snapshot().cols, 10);
    // The line now takes three rows. Its first went up into the history,
    // as the cursor's row stays where it was on the screen.
    assert_eq!(rows(&terminal), ["klmnopqrst", "uvwxyz"]);
    assert_eq!(terminal.snapshot().history, 1);
    terminal.scroll(1);
    assert_eq!(rows(&terminal), ["abcdefghij", "klmnopqrst", "uvwxyz"]);
    terminal.scroll_to_bottom();

    terminal.resize(30, 5);
    assert_eq!(rows(&terminal), ["abcdefghijklmnopqrstuvwxyz"]);
}

#[test]
fn fewer_rows_push_lines_into_the_history() {
    let mut terminal = fed("one\r\ntwo\r\nthree\r\nfour\r\nfive");
    terminal.resize(20, 2);
    let snapshot = terminal.snapshot();
    assert_eq!((snapshot.rows, snapshot.lines.len()), (2, 2));
    assert_eq!(rows(&terminal), ["four", "five"]);
    assert_eq!(snapshot.history, 3);

    terminal.resize(20, 5);
    assert_eq!(rows(&terminal), ["one", "two", "three", "four", "five"]);
}

#[test]
fn a_wide_character_takes_two_columns_in_a_run_of_its_kind() {
    let terminal = fed("a中文b");
    let snapshot = terminal.snapshot();
    let runs: Vec<(u16, &str, u16, bool)> = snapshot.lines[0]
        .iter()
        .map(|run| (run.col, run.text.as_str(), run.cells, run.wide))
        .collect();
    assert_eq!(
        runs,
        [(0, "a", 1, false), (1, "中文", 4, true), (5, "b", 1, false)]
    );
    assert_eq!(cursor_at(&terminal), (0, 6));
}

#[test]
fn a_wide_character_that_does_not_fit_goes_to_the_next_row() {
    let mut terminal = Terminal::detached(4, 3, 0);
    terminal.feed("abc中".as_bytes());
    assert_eq!(rows(&terminal), ["abc", "中"]);
}

#[test]
fn a_combining_mark_stays_with_its_character() {
    let terminal = fed("e\u{301}x");
    let snapshot = terminal.snapshot();
    assert_eq!(snapshot.lines[0].len(), 1);
    assert_eq!(snapshot.lines[0][0].text, "e\u{301}x");
    assert_eq!(snapshot.lines[0][0].cells, 2);
}

#[test]
fn a_tab_is_drawn_as_the_blanks_it_moved_over() {
    let terminal = fed("a\tb");
    assert_eq!(rows(&terminal), ["a       b"]);
    // Copied, it is a tab again.
    assert_eq!(terminal.text_between((0, 0), (0, 19)), "a\tb");
}

#[test]
fn the_title_is_what_the_program_set() {
    let mut terminal = screen();
    assert_eq!(terminal.title(), None);
    terminal.feed(b"\x1b]0;first\x07");
    assert_eq!(terminal.title().as_deref(), Some("first"));
    terminal.feed(b"\x1b]2;second\x1b\\");
    assert_eq!(terminal.title().as_deref(), Some("second"));
}

#[test]
fn the_mouse_is_reported_when_the_program_asks() {
    let mut terminal = screen();
    terminal.feed(b"\x1b[?1000h");
    assert!(terminal.snapshot().mouse_reporting);
    terminal.feed(b"\x1b[?1000l");
    assert!(!terminal.snapshot().mouse_reporting);
}

#[test]
fn typed_bytes_go_to_the_shell() {
    let terminal = screen();
    terminal.write(b"ls\r");
    terminal.write(b"");
    assert_eq!(terminal.take_written(), b"ls\r");
    assert!(terminal.take_written().is_empty());
}

#[test]
fn a_paste_is_marked_when_the_program_asked_for_that() {
    let mut terminal = screen();
    terminal.paste("one\ntwo\r\nthree");
    assert_eq!(terminal.take_written(), b"one\rtwo\rthree");

    terminal.feed(b"\x1b[?2004h");
    terminal.paste("one\ntwo");
    assert_eq!(terminal.take_written(), b"\x1b[200~one\ntwo\x1b[201~");

    terminal.feed(b"\x1b[?2004l");
    terminal.paste("x");
    assert_eq!(terminal.take_written(), b"x");
}

#[test]
fn pasted_text_cannot_end_the_paste_itself() {
    let mut terminal = fed("\x1b[?2004h");
    terminal.paste("safe\x1b[201~rm -rf");
    assert_eq!(terminal.take_written(), b"\x1b[200~saferm -rf\x1b[201~");
    // Not even put together from two halves.
    terminal.paste("a\x1b[20\x1b[201~1~b");
    assert_eq!(terminal.take_written(), b"\x1b[200~ab\x1b[201~");
    terminal.feed(b"\x1b[?2004l");
    terminal.paste("a\x1b[201~b");
    assert_eq!(terminal.take_written(), b"ab");
}

#[test]
fn what_the_program_asks_of_the_terminal_is_answered() {
    let mut terminal = fed("\x1b[3;5H");
    // Where is the cursor?
    terminal.feed(b"\x1b[6n");
    assert_eq!(terminal.take_written(), b"\x1b[3;5R");
    // Are you well?
    terminal.feed(b"\x1b[5n");
    assert_eq!(terminal.take_written(), b"\x1b[0n");
    // What are you?
    terminal.feed(b"\x1b[c");
    assert!(terminal.take_written().starts_with(b"\x1b[?"));
}

#[test]
fn the_themes_colours_are_told_once_they_are_known() {
    let mut terminal = screen();
    terminal.feed(b"\x1b]11;?\x07");
    assert!(terminal.take_written().is_empty());

    terminal.set_theme_colors((0xd4, 0xd4, 0xd4), (0x1e, 0x1e, 0x1e));
    terminal.feed(b"\x1b]11;?\x07");
    assert_eq!(terminal.take_written(), b"\x1b]11;rgb:1e1e/1e1e/1e1e\x07");
    terminal.feed(b"\x1b]10;?\x07");
    assert_eq!(terminal.take_written(), b"\x1b]10;rgb:d4d4/d4d4/d4d4\x07");
}

#[test]
fn the_arrows_change_with_application_cursor_mode() {
    let mut terminal = screen();
    let up = |terminal: &Terminal| terminal.key_bytes("up", None, Mods::default());
    assert_eq!(up(&terminal).as_deref(), Some(&b"\x1b[A"[..]));
    terminal.feed(b"\x1b[?1h");
    assert_eq!(up(&terminal).as_deref(), Some(&b"\x1bOA"[..]));
    terminal.feed(b"\x1b[?1l");
    assert_eq!(up(&terminal).as_deref(), Some(&b"\x1b[A"[..]));

    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(
        terminal.key_bytes("c", Some("c"), ctrl).as_deref(),
        Some(&b"\x03"[..])
    );
    assert_eq!(
        terminal
            .key_bytes("a", Some("a"), Mods::default())
            .as_deref(),
        Some(&b"a"[..])
    );
}

#[test]
fn text_is_copied_from_one_cell_to_another() {
    let terminal = fed("hello world\r\nsecond   \r\n\r\nlast");
    assert_eq!(terminal.text_between((0, 0), (0, 4)), "hello");
    assert_eq!(terminal.text_between((0, 6), (0, 10)), "world");
    // Blanks at the end of a row are left out, and rows end in a newline.
    assert_eq!(terminal.text_between((0, 6), (1, 19)), "world\nsecond");
    assert_eq!(
        terminal.text_between((0, 0), (3, 19)),
        "hello world\nsecond\n\nlast"
    );
    // Either end may come first.
    assert_eq!(terminal.text_between((0, 4), (0, 0)), "hello");
    // Cells past the edges are the nearest ones.
    assert_eq!(terminal.text_between((3, 0), (3, 99)), "last");
    // The empty row after it is one more line.
    assert_eq!(terminal.text_between((3, 0), (99, 99)), "last\n");
}

#[test]
fn blanks_at_the_end_of_a_row_are_not_copied_whatever_their_colour() {
    let terminal = fed("\x1b[32mab   \x1b[0m\r\nab\x1b[44m   \x1b[0m\r\nx");
    assert_eq!(terminal.text_between((0, 0), (2, 19)), "ab\nab\nx");
}

#[test]
fn a_terminal_can_be_handed_to_another_thread() {
    fn assert_send<T: Send>() {}
    assert_send::<Terminal>();
}

#[test]
fn a_wrapped_line_is_copied_as_one_line() {
    let terminal = fed("abcdefghijklmnopqrstuvwxyz\r\nnext");
    assert_eq!(
        terminal.text_between((0, 0), (2, 19)),
        "abcdefghijklmnopqrstuvwxyz\nnext"
    );
}

#[test]
fn text_is_copied_from_the_lines_in_view() {
    let mut terminal = ten_lines();
    terminal.scroll(5);
    assert_eq!(terminal.text_between((0, 0), (1, 19)), "line 0\nline 1");
    terminal.scroll_to_bottom();
    assert_eq!(terminal.text_between((0, 0), (0, 19)), "line 5");
}

#[test]
fn a_wide_character_is_copied_whole() {
    let terminal = fed("a中b");
    assert_eq!(terminal.text_between((0, 0), (0, 1)), "a中");
    assert_eq!(terminal.text_between((0, 2), (0, 3)), "中b");
}

#[test]
fn a_terminal_with_no_shell_has_not_exited() {
    let terminal = screen();
    assert_eq!(terminal.exited(), None);
}

/// Real processes. Each is a fixed program, never the user's shell.
#[cfg(unix)]
mod processes {
    use std::{
        sync::mpsc::{Receiver, channel},
        time::{Duration, Instant},
    };

    use super::*;

    /// How long anything is waited for before the test fails.
    const PATIENCE: Duration = Duration::from_secs(20);

    /// Starts `program` on a screen of 40 by 10, and gives the terminal
    /// and where its wakes arrive.
    fn start(program: &str, args: &[&str]) -> (Terminal, Receiver<()>) {
        let (wake, woken) = channel();
        let options = Options {
            cwd: None,
            shell: Some((
                program.to_owned(),
                args.iter().map(|arg| (*arg).to_owned()).collect(),
            )),
            cols: 40,
            rows: 10,
            scrollback: 100,
        };
        let terminal = Terminal::spawn(options, move || {
            let _ = wake.send(());
        })
        .expect("the program starts");
        (terminal, woken)
    }

    fn sh(script: &str) -> (Terminal, Receiver<()>) {
        start("/bin/sh", &["-c", script])
    }

    /// Waits until `done` says so, looking again at each wake.
    fn wait_until(woken: &Receiver<()>, what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            // A wake may have been used up by an earlier look, so this
            // does not wait for one for long.
            let _ = woken.recv_timeout(Duration::from_millis(20));
        }
    }

    /// Whether some row of the screen is exactly `text`.
    fn shows(terminal: &Terminal, text: &str) -> bool {
        rows(terminal).iter().any(|row| row == text)
    }

    /// Whether the process is gone, and not merely waiting to be buried.
    fn gone(pid: u32) -> bool {
        // SAFETY: signal 0 only asks whether the process is there.
        let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
        result == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }

    #[test]
    fn a_program_writes_on_the_screen_and_its_exit_code_is_known() {
        let (terminal, woken) = sh("printf hello; exit 3");
        // The first wake comes by itself, with no one looking.
        woken.recv_timeout(PATIENCE).expect("a wake");
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        assert_eq!(terminal.exited(), Some(3));
        // All it wrote is on the screen by the time it is known to be gone.
        assert_eq!(rows(&terminal), ["hello"]);
    }

    #[test]
    fn a_wake_follows_the_exit_even_with_no_one_looking() {
        let (terminal, woken) = sh("printf one; sleep 0.2; printf two; exit 0");
        // No snapshot is taken, so the screen's wakes are spent after the
        // first. The exit still gets through.
        let deadline = Instant::now() + PATIENCE;
        while terminal.exited().is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            woken.recv_timeout(left).expect("a wake for the exit");
        }
        assert_eq!(terminal.exited(), Some(0));
        assert_eq!(rows(&terminal), ["onetwo"]);
    }

    #[test]
    fn the_screen_wakes_once_until_it_is_looked_at() {
        let (terminal, woken) = start("/bin/cat", &[]);
        // Each line shows twice: as the terminal echoes what is typed,
        // and as `cat` writes it back. After that nothing more is owed.
        let twice = |terminal: &Terminal, text: &str| {
            rows(terminal).iter().filter(|row| *row == text).count() == 2
        };
        terminal.write(b"a\n");
        wait_until(&woken, "the echo", || twice(&terminal, "a"));
        while woken.try_recv().is_ok() {}

        // Several bursts of output with no look in between: one wake.
        for burst in ["b\n", "c\n", "d\n"] {
            terminal.write(burst.as_bytes());
            std::thread::sleep(Duration::from_millis(50));
        }
        woken.recv_timeout(PATIENCE).expect("a wake");
        std::thread::sleep(Duration::from_millis(100));
        assert!(woken.try_recv().is_err(), "a second wake before a look");

        // After a look the next change wakes again.
        wait_until(&woken, "the last burst", || twice(&terminal, "d"));
        while woken.try_recv().is_ok() {}
        terminal.write(b"e\n");
        woken.recv_timeout(PATIENCE).expect("a wake after a look");
    }

    #[test]
    fn a_signal_that_kills_the_program_is_in_its_exit_code() {
        let (terminal, woken) = sh("kill -TERM $$");
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        assert_eq!(terminal.exited(), Some(128 + libc::SIGTERM));
    }

    #[test]
    fn what_is_written_reaches_the_program_and_comes_back() {
        let (terminal, woken) = start("/bin/cat", &[]);
        terminal.write(b"ping\n");
        // Once as the terminal echoes what is typed, once from `cat`.
        wait_until(&woken, "the echo", || {
            rows(&terminal).iter().filter(|row| *row == "ping").count() == 2
        });
        assert_eq!(terminal.exited(), None);

        // Ctrl+D at the start of a line ends its input.
        terminal.write(b"\x04");
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        assert_eq!(terminal.exited(), Some(0));
    }

    #[test]
    fn the_program_is_told_what_kind_of_terminal_this_is() {
        let (terminal, woken) = sh("printf '%s %s' \"$TERM\" \"$COLORTERM\"");
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        assert_eq!(rows(&terminal), ["xterm-256color truecolor"]);
    }

    #[test]
    fn the_program_starts_in_the_folder_asked_for() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        let (wake, woken) = channel();
        let options = Options {
            cwd: Some(folder.clone()),
            shell: Some(("/bin/sh".into(), vec!["-c".into(), "pwd -P".into()])),
            cols: 200,
            rows: 5,
            scrollback: 0,
        };
        let terminal = Terminal::spawn(options, move || {
            let _ = wake.send(());
        })
        .unwrap();
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        assert_eq!(rows(&terminal), [folder.to_str().unwrap()]);
    }

    #[test]
    fn a_new_size_reaches_the_program() {
        let (mut terminal, woken) = sh("stty size; read line; stty size");
        wait_until(&woken, "the first size", || shows(&terminal, "10 40"));

        terminal.resize(100, 30);
        assert_eq!(terminal.size(), (100, 30));
        terminal.write(b"\n");
        wait_until(&woken, "the new size", || shows(&terminal, "30 100"));
    }

    #[test]
    fn the_terminals_answers_reach_the_program() {
        // Asks where the cursor is and reads the answer, which ends in `R`
        // and not in a newline, a byte at a time.
        let script = "stty raw -echo; printf 'ab\\033[6n'; \
                      answer=$(dd bs=1 count=6 2>/dev/null); stty sane; \
                      printf '\\r\\n'; printf '%s' \"$answer\" | od -c | head -1";
        let (terminal, woken) = sh(script);
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        let rows = rows(&terminal);
        // The answer is ESC [ 1 ; 3 R: row 1, column 3.
        assert!(
            rows.iter().any(|row| row.contains("[   1   ;   3   R")),
            "{rows:?}"
        );
    }

    #[test]
    fn a_program_that_cannot_be_started_is_an_error() {
        let options = Options {
            shell: Some(("/no/such/program".into(), Vec::new())),
            cols: 10,
            rows: 2,
            ..Options::default()
        };
        assert!(Terminal::spawn(options, || {}).is_err());
    }

    #[test]
    fn writing_never_waits_for_a_program_that_does_not_read() {
        let (terminal, _woken) = start("/bin/sleep", &["1000"]);
        let started = Instant::now();
        // Far more than the wire to the program holds.
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..64 {
            terminal.write(&chunk);
        }
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn dropping_the_terminal_ends_the_program() {
        let (terminal, woken) = start("/bin/sleep", &["1000"]);
        let pid = terminal.pid.expect("a process");
        assert!(!gone(pid));

        let started = Instant::now();
        drop(terminal);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "dropping waited for the program"
        );
        wait_until(&woken, "the program to be gone", || gone(pid));
    }

    #[test]
    fn dropping_the_terminal_ends_what_the_program_started() {
        // The shell starts a second process, says its number and waits.
        let (terminal, woken) = sh("sleep 1000 & echo \"child $!\"; wait");
        let mut child = None;
        wait_until(&woken, "the child's number", || {
            child = rows(&terminal)
                .iter()
                .find_map(|row| row.strip_prefix("child ")?.parse::<u32>().ok());
            child.is_some()
        });
        let (shell, child) = (terminal.pid.unwrap(), child.unwrap());
        assert!(!gone(child));

        drop(terminal);
        wait_until(&woken, "the shell to be gone", || gone(shell));
        wait_until(&woken, "the child to be gone", || gone(child));
    }

    /// The folder a shell is in is known, and follows it as it moves.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_folder_a_shell_is_in_is_known() {
        let temp = std::env::temp_dir().join(format!("norma-terminal-cwd-{}", std::process::id()));
        std::fs::create_dir_all(temp.join("inner")).unwrap();
        let temp = std::fs::canonicalize(temp).unwrap();
        let (wake, woken) = channel();
        let options = Options {
            cwd: Some(temp.clone()),
            shell: Some(("/bin/sh".into(), Vec::new())),
            cols: 40,
            rows: 10,
            scrollback: 100,
        };
        let terminal = Terminal::spawn(options, move || {
            let _ = wake.send(());
        })
        .expect("the shell starts");
        wait_until(&woken, "the folder it starts in", || {
            terminal.folder().as_deref() == Some(temp.as_path())
        });
        terminal.write(b"cd inner\n");
        wait_until(&woken, "the folder it went to", || {
            terminal.folder() == Some(temp.join("inner"))
        });
        // A program run from the shell has the terminal while it runs,
        // and is where the shell was.
        terminal.write(b"cd .. && sleep 1000\n");
        wait_until(&woken, "the folder of what it runs", || {
            terminal.folder().as_deref() == Some(temp.as_path())
        });
        // Once the shell has ended there is no one to ask.
        terminal.write(b"\x03exit\n");
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        assert_eq!(terminal.folder(), None);
        // Nor is there with no shell at all.
        assert_eq!(Terminal::detached(10, 2, 0).folder(), None);
        std::fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn dropping_a_terminal_whose_program_has_ended_is_quiet() {
        let (terminal, woken) = sh("exit 0");
        wait_until(&woken, "the exit", || terminal.exited().is_some());
        terminal.write(b"too late");
        drop(terminal);
    }
}
