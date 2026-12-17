//! Folding: the parts of a file that can be folded away under their first
//! line, and which of them are.
//!
//! What can be folded is told by how the lines are indented, in any
//! language: a line folds what follows it for as long as that is indented
//! further than the line is. For a function written
//!
//! ```text
//! fn area(&self) -> f64 {
//!     self.width * self.height
//! }
//! ```
//!
//! that is its body, and the closing brace stays in view under the first
//! line. Empty lines inside are folded along; those after are not. Where
//! the opening brace is on a line of its own under the heading, it is
//! folded away with the body.

use std::ops::Range;

use crate::buffer::{Buffer, LineEdit, TAB_WIDTH};

/// How far `line` is indented, in columns; `None` for a line with nothing
/// but spaces on it, which says nothing of where it belongs.
fn indent_of(line: &str) -> Option<usize> {
    let mut columns = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += TAB_WIDTH - columns % TAB_WIDTH,
            _ => return Some(columns),
        }
    }
    None
}

/// The first line after `line` with anything on it.
fn next_with_text(buffer: &Buffer, line: usize) -> Option<usize> {
    (line + 1..buffer.line_count()).find(|next| indent_of(buffer.line(*next)).is_some())
}

/// The line under `line` that opens its body, where the brace is written
/// on a line of its own, as far in as the heading:
///
/// ```text
/// void Draw()
/// {
/// ```
///
/// Not under a line that ends what it says, or opens something itself.
fn brace_under(buffer: &Buffer, line: usize) -> Option<usize> {
    let heading = buffer.line(line);
    let indent = indent_of(heading)?;
    if heading.trim_end().ends_with([';', ',', '{', '}']) {
        return None;
    }
    let next = next_with_text(buffer, line)?;
    let brace = buffer.line(next);
    (brace.trim() == "{" && indent_of(brace) == Some(indent)).then_some(next)
}

/// The heading that the brace alone on line `line` opens the body of, if
/// that is what the line is. The body is folded under the heading then,
/// brace and all, and not under the brace.
fn heading_of(buffer: &Buffer, line: usize) -> Option<usize> {
    if buffer.line(line).trim() != "{" {
        return None;
    }
    let above = (0..line)
        .rev()
        .find(|above| indent_of(buffer.line(*above)).is_some())?;
    (brace_under(buffer, above) == Some(line)).then_some(above)
}

/// Whether something can be folded away under line `line`: the next line
/// with anything on it is indented further, or is the brace that opens a
/// body which is.
pub fn can_fold(buffer: &Buffer, line: usize) -> bool {
    if heading_of(buffer, line).is_some() {
        return false;
    }
    let from = brace_under(buffer, line).unwrap_or(line);
    let Some(indent) = indent_of(buffer.line(from)) else {
        return false;
    };
    next_with_text(buffer, from)
        .and_then(|next| indent_of(buffer.line(next)))
        .is_some_and(|next| next > indent)
}

/// The last line that is folded away under line `line`, if any is: the
/// last one before a line indented no further than `line` itself, empty
/// lines at the end left out.
pub fn region_end(buffer: &Buffer, line: usize) -> Option<usize> {
    if heading_of(buffer, line).is_some() {
        return None;
    }
    let from = brace_under(buffer, line).unwrap_or(line);
    let indent = indent_of(buffer.line(from))?;
    let mut end = None;
    for next in from + 1..buffer.line_count() {
        match indent_of(buffer.line(next)) {
            Some(inner) if inner > indent => end = Some(next),
            Some(_) => break,
            None => {}
        }
    }
    end
}

/// The line under which line `line` can be folded away: the nearest one
/// above it that is indented less, with nothing between them that ends its
/// part. `None` for a line that is inside nothing.
pub fn enclosing(buffer: &Buffer, line: usize) -> Option<usize> {
    // The brace that opens a body is folded with it.
    if let Some(heading) = heading_of(buffer, line) {
        return Some(heading);
    }
    // An empty line belongs with what is around it.
    let mut inner = (line..buffer.line_count()).find_map(|at| indent_of(buffer.line(at)));
    for above in (0..line).rev() {
        let Some(indent) = indent_of(buffer.line(above)) else {
            continue;
        };
        match inner {
            Some(inner) if indent >= inner => {}
            Some(_) => match region_end(buffer, above) {
                Some(end) if end >= line => return Some(above),
                // Its heading, the next line up, is what folds.
                None if heading_of(buffer, above).is_some() => {}
                _ => return None,
            },
            // Nothing below: whatever is above it and holds it.
            None => inner = Some(indent + 1),
        }
        if indent == 0 && heading_of(buffer, above).is_none() {
            break;
        }
    }
    None
}

/// Every line of `buffer` that something can be folded away under.
pub fn all(buffer: &Buffer) -> Vec<usize> {
    (0..buffer.line_count())
        .filter(|line| can_fold(buffer, *line))
        .collect()
}

/// The lines of a file that are folded: each is the first line of its
/// part, which stays in view.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Folds {
    /// In order.
    lines: Vec<usize>,
}

impl Folds {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The folded lines, in order.
    pub fn lines(&self) -> &[usize] {
        &self.lines
    }

    /// Whether what follows line `line` is folded away under it.
    pub fn is_folded(&self, line: usize) -> bool {
        self.lines.binary_search(&line).is_ok()
    }

    /// Folds what follows line `line` away under it. Returns whether that
    /// is a change.
    pub fn fold(&mut self, line: usize) -> bool {
        match self.lines.binary_search(&line) {
            Ok(_) => false,
            Err(at) => {
                self.lines.insert(at, line);
                true
            }
        }
    }

    /// Shows again what is folded away under line `line`. Returns whether
    /// that is a change.
    pub fn unfold(&mut self, line: usize) -> bool {
        match self.lines.binary_search(&line) {
            Ok(at) => {
                self.lines.remove(at);
                true
            }
            Err(_) => false,
        }
    }

    /// Folds every line of `lines`, which are in order, and no other.
    pub fn set(&mut self, lines: Vec<usize>) {
        self.lines = lines;
    }

    /// Shows everything again. Returns whether that is a change.
    pub fn clear(&mut self) -> bool {
        let changed = !self.lines.is_empty();
        self.lines.clear();
        changed
    }

    /// Shows line `line` again, if it is folded away: every fold it is
    /// under is undone. Returns whether any was.
    pub fn reveal(&mut self, buffer: &Buffer, line: usize) -> bool {
        let before = self.lines.len();
        self.lines.retain(|start| {
            *start >= line || region_end(buffer, *start).is_none_or(|end| end < line)
        });
        self.lines.len() != before
    }

    /// Follows a change to the text: the folds under it move with their
    /// lines, and one whose first line is gone goes too.
    pub fn follow(&mut self, edit: &LineEdit) {
        let (first, last) = (edit.first, edit.first + edit.removed);
        self.lines.retain_mut(|line| {
            if *line > last || (*line == last && edit.keeps_last) {
                // It moved with the lines that came or went above it.
                *line = *line + edit.added - edit.removed;
                true
            } else {
                *line <= first
            }
        });
        // A line moved down onto one that stayed is one fold.
        self.lines.dedup();
    }

    /// The lines that are folded away, as ranges in order that neither
    /// touch nor overlap. A fold whose line has nothing under it any more
    /// is dropped.
    pub fn hidden(&mut self, buffer: &Buffer) -> Vec<Range<usize>> {
        let mut hidden: Vec<Range<usize>> = Vec::new();
        self.lines.retain(|line| {
            if *line >= buffer.line_count() {
                return false;
            }
            let Some(end) = region_end(buffer, *line) else {
                return false;
            };
            match hidden.last_mut() {
                // Itself folded away, under a line further up.
                Some(last) if *line < last.end => last.end = last.end.max(end + 1),
                _ => hidden.push(line + 1..end + 1),
            }
            true
        });
        hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Position;

    const CODE: &str = "\
use std::fmt;

impl Shape {
    fn area(&self) -> f64 {
        let w = self.width;

        w * self.height
    }

    fn name(&self) -> &str {
        \"shape\"
    }
}

fn main() {}
";

    #[test]
    fn a_line_folds_what_is_indented_further_under_it() {
        let buffer = Buffer::new(CODE);
        let ends: Vec<Option<usize>> = (0..buffer.line_count())
            .map(|line| region_end(&buffer, line))
            .collect();
        let mut expected = vec![None; buffer.line_count()];
        // The `impl`, up to the line before its closing brace; the empty
        // line inside is folded along.
        expected[2] = Some(11);
        expected[3] = Some(6);
        expected[9] = Some(10);
        assert_eq!(ends, expected);
        let foldable: Vec<usize> = (0..buffer.line_count())
            .filter(|line| can_fold(&buffer, *line))
            .collect();
        assert_eq!(foldable, [2, 3, 9]);
        assert_eq!(all(&buffer), [2, 3, 9]);
    }

    #[test]
    fn tabs_and_spaces_indent_alike() {
        let buffer =
            Buffer::new("def f():\n\treturn 1\n\nclass A:\n  x = 1\n\t# deeper\n  y = 2\n");
        assert_eq!(region_end(&buffer, 0), Some(1));
        assert_eq!(region_end(&buffer, 3), Some(6));
        assert_eq!(region_end(&buffer, 4), Some(5));
        assert_eq!(all(&buffer), [0, 3, 4]);
        // Nothing to fold in a file of one line, or under its last.
        let one = Buffer::new("alone");
        assert!(!can_fold(&one, 0));
        assert_eq!(region_end(&buffer, 6), None);
    }

    /// Braces on lines of their own, as C# is mostly written.
    const BRACES: &str = "\
namespace Shapes
{
    public class Circle
    {
        public double Area()
        {
            return 3.14;
        }

        Log();
        {
            scoped();
        }
    }
}
";

    #[test]
    fn a_brace_on_its_own_line_is_folded_with_the_body() {
        let buffer = Buffer::new(BRACES);
        // The headings fold, not the braces under them; what is left in
        // view is the heading and the closing brace.
        assert_eq!(all(&buffer), [0, 2, 4, 10]);
        assert_eq!(region_end(&buffer, 0), Some(13));
        assert_eq!(region_end(&buffer, 2), Some(12));
        assert_eq!(region_end(&buffer, 4), Some(6));
        for brace in [1, 3, 5] {
            assert!(!can_fold(&buffer, brace));
            assert_eq!(region_end(&buffer, brace), None);
        }
        // A brace under a line that is no heading folds by itself.
        assert_eq!(region_end(&buffer, 9), None);
        assert_eq!(region_end(&buffer, 10), Some(11));

        let mut folds = Folds::default();
        folds.fold(4);
        assert_eq!(folds.hidden(&buffer), vec![5..7]);
        // What a line is inside is its heading, for the brace too.
        let inside: Vec<Option<usize>> = (0..buffer.line_count())
            .map(|line| enclosing(&buffer, line))
            .collect();
        let expected = [
            None,
            Some(0),
            Some(0),
            Some(2),
            Some(2),
            Some(4),
            Some(4),
            Some(2),
            Some(2),
            Some(2),
            Some(2),
            Some(10),
            Some(2),
            Some(0),
            None,
            None,
        ];
        assert_eq!(inside, expected);
    }

    #[test]
    fn a_line_knows_what_it_is_inside() {
        let buffer = Buffer::new(CODE);
        let inside: Vec<Option<usize>> = (0..buffer.line_count())
            .map(|line| enclosing(&buffer, line))
            .collect();
        let expected = [
            None,
            None,
            None,
            Some(2),
            Some(3),
            Some(3),
            Some(3),
            Some(2),
            Some(2),
            Some(2),
            Some(9),
            Some(2),
            None,
            None,
            None,
            None,
        ];
        assert_eq!(inside, expected);
    }

    #[test]
    fn folds_inside_and_beside_each_other_hide_their_lines_once() {
        let buffer = Buffer::new(CODE);
        let mut folds = Folds::default();
        assert!(folds.fold(9));
        assert!(folds.fold(3));
        assert!(!folds.fold(3));
        assert_eq!(folds.lines(), [3, 9]);
        assert_eq!(folds.hidden(&buffer), [4..7, 10..11]);
        // The one around them hides them too.
        folds.fold(2);
        assert_eq!(folds.hidden(&buffer), vec![3..12]);
        assert!(folds.is_folded(3) && folds.is_folded(2) && !folds.is_folded(4));
        // Showing a line undoes what it is under, and nothing else.
        assert!(folds.reveal(&buffer, 10));
        assert_eq!(folds.lines(), [3]);
        assert!(!folds.reveal(&buffer, 3));
        assert!(folds.reveal(&buffer, 4));
        assert!(folds.is_empty());
        // A line with nothing under it is not folded.
        folds.set(vec![0, 3, 14]);
        assert_eq!(folds.hidden(&buffer), vec![4..7]);
        assert_eq!(folds.lines(), [3]);
        assert!(folds.unfold(3) && !folds.unfold(3));
    }

    #[test]
    fn folds_follow_the_lines_they_are_on() {
        let mut buffer = Buffer::new(CODE);
        let mut folds = Folds::default();
        folds.set(vec![3, 9]);
        let mut seen = buffer.revision();
        let mut follow = |buffer: &Buffer, folds: &mut Folds| {
            for edit in buffer.line_edits_since(seen).unwrap() {
                folds.follow(edit);
            }
            seen = buffer.revision();
        };

        // Lines typed above move them down; typing inside a line does not.
        buffer.replace(Position::new(0, 0), Position::new(0, 0), "// one\n// two\n");
        buffer.replace(Position::new(0, 2), Position::new(0, 2), "!");
        follow(&buffer, &mut folds);
        assert_eq!(folds.lines(), [5, 11]);
        // A line break typed right before a folded line moves it down, one
        // typed at its end leaves it.
        buffer.replace(Position::new(5, 0), Position::new(5, 0), "\n");
        follow(&buffer, &mut folds);
        assert_eq!(folds.lines(), [6, 12]);
        let end = buffer.line_end(6);
        buffer.replace(end, end, "\n");
        follow(&buffer, &mut folds);
        assert_eq!(folds.lines(), [6, 13]);
        assert_eq!(buffer.line(13), "    fn name(&self) -> &str {");
        // Taking that back, and the lines above, brings them back up.
        buffer.undo();
        buffer.replace(Position::new(0, 0), Position::new(2, 0), "");
        follow(&buffer, &mut folds);
        assert_eq!(folds.lines(), [4, 10]);
        // A fold whose line is deleted goes.
        buffer.replace(Position::new(3, 0), Position::new(5, 4), "");
        follow(&buffer, &mut folds);
        assert_eq!(folds.lines(), [8]);
        assert_eq!(buffer.line(8), "    fn name(&self) -> &str {");
        // One whose line is joined to the end of the line above goes up
        // with it; one whose line is cut in two stays with the first half.
        let above = buffer.line_end(7);
        buffer.replace(above, Position::new(8, 0), "");
        follow(&buffer, &mut folds);
        assert_eq!(folds.lines(), [7]);
        assert_eq!(buffer.line(7), "    fn name(&self) -> &str {");
        buffer.replace(Position::new(7, 11), Position::new(7, 11), "\n");
        follow(&buffer, &mut folds);
        assert_eq!(folds.lines(), [7]);
        // And one in the middle of what is replaced goes.
        buffer.replace(Position::new(6, 0), Position::new(8, 2), "x");
        follow(&buffer, &mut folds);
        assert!(folds.is_empty());
    }

    #[test]
    fn edits_too_long_ago_are_not_known() {
        let mut buffer = Buffer::new("a\nb\n");
        let start = buffer.revision();
        for _ in 0..1000 {
            buffer.replace(Position::new(0, 0), Position::new(0, 0), "\n");
        }
        assert!(buffer.line_edits_since(start).is_none());
        let late = buffer.revision();
        buffer.replace(Position::new(0, 0), Position::new(0, 0), "\n");
        assert_eq!(buffer.line_edits_since(late).unwrap().count(), 1);
        assert_eq!(
            buffer.line_edits_since(buffer.revision()).unwrap().count(),
            0
        );
    }
}
