//! What a terminal shows, in the shape the window draws it: rows of runs
//! of cells that look alike.

use alacritty_terminal::{
    Term,
    event::EventListener,
    grid::{Dimensions, Row},
    index::{Column, Line},
    term::{
        TermMode,
        cell::{Cell, Flags},
    },
    vte::ansi::{self, NamedColor},
};

/// What to draw of a terminal at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub cols: u16,
    pub rows: u16,
    /// One per visible row, top to bottom: runs of cells that share a
    /// style, up to the row's last cell that shows anything.
    pub lines: Vec<Vec<Run>>,
    /// `None` when the program hid it or it is scrolled out of view.
    pub cursor: Option<Cursor>,
    /// How many lines the view is above the bottom.
    pub scrolled_back: usize,
    /// How many lines there are above the screen.
    pub history: usize,
    /// A full-screen program (an editor, a pager) has the screen.
    pub alternate_screen: bool,
    /// The program asked to be told of the mouse.
    pub mouse_reporting: bool,
}

/// Cells next to each other in a row that share a style and a width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The column of the first cell.
    pub col: u16,
    /// The characters, in order. A character with combining marks is
    /// followed by them.
    pub text: String,
    /// How many columns the run covers.
    pub cells: u16,
    /// Every character here is two columns wide. Otherwise each is one.
    pub wide: bool,
    pub style: Style,
}

/// How a cell is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// Foreground and background change places.
    pub inverse: bool,
    /// The text is there but not shown.
    pub hidden: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fg: Color::Default,
            bg: Color::Default,
            bold: false,
            dim: false,
            italic: false,
            underline: false,
            strikethrough: false,
            inverse: false,
            hidden: false,
        }
    }
}

/// A colour a program asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// The theme's text colour as a foreground, its background as a
    /// background.
    Default,
    /// An entry of the xterm palette. The first sixteen are the theme's;
    /// the rest are fixed (`indexed_rgb`).
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// Where the cursor is on the visible rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub row: u16,
    pub col: u16,
    pub shape: CursorShape,
}

/// What the cursor looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
}

/// The colour of an entry of the xterm 256-colour palette. The first
/// sixteen belong to the theme; what is given for them here is xterm's own.
pub fn indexed_rgb(index: u8) -> (u8, u8, u8) {
    const ANSI: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (205, 0, 0),
        (0, 205, 0),
        (205, 205, 0),
        (0, 0, 238),
        (205, 0, 205),
        (0, 205, 205),
        (229, 229, 229),
        (127, 127, 127),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (92, 92, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    match index {
        0..16 => ANSI[index as usize],
        // A cube of six levels of each of red, green and blue.
        16..232 => {
            let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
            let cube = index - 16;
            (level(cube / 36), level(cube / 6 % 6), level(cube % 6))
        }
        // Greys, from nearly black to nearly white.
        232..=255 => {
            let grey = 8 + 10 * (index - 232);
            (grey, grey, grey)
        }
    }
}

/// What `term` shows now.
pub(super) fn snapshot<L: EventListener>(term: &Term<L>) -> Snapshot {
    let grid = term.grid();
    let cols = grid.columns();
    let rows = grid.screen_lines();
    let scrolled_back = grid.display_offset();
    let mode = *term.mode();
    let lines = (0..rows)
        .map(|row| row_runs(&grid[Line(row as i32 - scrolled_back as i32)], cols))
        .collect();
    Snapshot {
        cols: cols as u16,
        rows: rows as u16,
        lines,
        cursor: cursor(term, scrolled_back, rows),
        scrolled_back,
        history: grid.history_size(),
        alternate_screen: mode.contains(TermMode::ALT_SCREEN),
        mouse_reporting: mode.intersects(TermMode::MOUSE_MODE),
    }
}

/// Where the cursor is drawn, if it is.
fn cursor<L: EventListener>(term: &Term<L>, scrolled_back: usize, rows: usize) -> Option<Cursor> {
    let cursor = term.renderable_content().cursor;
    let shape = match cursor.shape {
        ansi::CursorShape::Block | ansi::CursorShape::HollowBlock => CursorShape::Block,
        ansi::CursorShape::Beam => CursorShape::Bar,
        ansi::CursorShape::Underline => CursorShape::Underline,
        ansi::CursorShape::Hidden => return None,
    };
    let row = usize::try_from(cursor.point.line.0).ok()? + scrolled_back;
    (row < rows).then_some(Cursor {
        row: row as u16,
        col: cursor.point.column.0 as u16,
        shape,
    })
}

/// The runs of one row, up to its last cell that shows anything.
fn row_runs(row: &Row<Cell>, cols: usize) -> Vec<Run> {
    let cols = cols.min(row.len());
    let end = (0..cols)
        .rev()
        .find(|&col| !is_blank(&row[Column(col)]))
        .map_or(0, |col| col + 1);
    let mut runs: Vec<Run> = Vec::new();
    for col in 0..end {
        let cell = &row[Column(col)];
        // The second half of a wide character: the character itself is in
        // the cell before.
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        let style = style_of(cell);
        let follows = runs.last().is_some_and(|run| {
            run.style == style && run.wide == wide && (run.col + run.cells) as usize == col
        });
        if !follows {
            runs.push(Run {
                col: col as u16,
                text: String::new(),
                cells: 0,
                wide,
                style,
            });
        }
        let run = runs.last_mut().expect("a run was just pushed");
        push_cell_text(&mut run.text, cell);
        run.cells += if wide { 2 } else { 1 };
    }
    runs
}

/// Adds the character of `cell`, and the marks that sit on it.
fn push_cell_text(text: &mut String, cell: &Cell) {
    // A tab is kept in the cell it started in, for copying. On screen it
    // is the blanks it moved over.
    text.push(if cell.c == '\t' { ' ' } else { cell.c });
    text.extend(cell.zerowidth().into_iter().flatten());
}

/// Whether nothing of `cell` would be seen.
fn is_blank(cell: &Cell) -> bool {
    const SEEN_ON_A_BLANK: Flags = Flags::INVERSE
        .union(Flags::ALL_UNDERLINES)
        .union(Flags::STRIKEOUT)
        .union(Flags::WIDE_CHAR)
        .union(Flags::WIDE_CHAR_SPACER);
    matches!(cell.c, ' ' | '\t')
        && cell.bg == ansi::Color::Named(NamedColor::Background)
        && !cell.flags.intersects(SEEN_ON_A_BLANK)
        && cell.zerowidth().is_none_or(<[char]>::is_empty)
}

/// How `cell` is drawn.
fn style_of(cell: &Cell) -> Style {
    let flags = cell.flags;
    Style {
        fg: color_of(cell.fg),
        bg: color_of(cell.bg),
        bold: flags.contains(Flags::BOLD),
        dim: flags.contains(Flags::DIM),
        italic: flags.contains(Flags::ITALIC),
        underline: flags.intersects(Flags::ALL_UNDERLINES),
        strikethrough: flags.contains(Flags::STRIKEOUT),
        inverse: flags.contains(Flags::INVERSE),
        hidden: flags.contains(Flags::HIDDEN),
    }
}

/// The colour of a cell in this module's terms.
fn color_of(color: ansi::Color) -> Color {
    match color {
        ansi::Color::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        ansi::Color::Indexed(index) => Color::Indexed(index),
        // The sixteen colours with names are the first of the palette.
        ansi::Color::Named(name) => match name as usize {
            index @ 0..16 => Color::Indexed(index as u8),
            _ => Color::Default,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_past_the_theme_is_a_cube_and_a_ramp_of_greys() {
        assert_eq!(indexed_rgb(16), (0, 0, 0));
        assert_eq!(indexed_rgb(21), (0, 0, 255));
        assert_eq!(indexed_rgb(46), (0, 255, 0));
        assert_eq!(indexed_rgb(196), (255, 0, 0));
        assert_eq!(indexed_rgb(208), (255, 135, 0));
        assert_eq!(indexed_rgb(231), (255, 255, 255));
        assert_eq!(indexed_rgb(232), (8, 8, 8));
        assert_eq!(indexed_rgb(244), (128, 128, 128));
        assert_eq!(indexed_rgb(255), (238, 238, 238));
    }

    #[test]
    fn the_first_sixteen_have_xterms_colours_to_fall_back_on() {
        assert_eq!(indexed_rgb(0), (0, 0, 0));
        assert_eq!(indexed_rgb(1), (205, 0, 0));
        assert_eq!(indexed_rgb(15), (255, 255, 255));
    }
}
