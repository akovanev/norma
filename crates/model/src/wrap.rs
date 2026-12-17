//! Long lines wrapped onto several rows: which row of the window a place in
//! the text is on, and back.
//!
//! Where a line breaks depends on how wide its characters are drawn, so
//! that is worked out by the UI; this keeps what comes out of it.

use std::ops::Range;

/// Which rows each line of a file takes when long lines are wrapped. One
/// number a line, so it is cheap to hold for a large file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RowMap {
    /// `first[n]` is the first row of line `n`; one more entry at the end
    /// holds the number of rows.
    first: Vec<u32>,
}

impl RowMap {
    /// Makes the map from the number of rows each line takes, in order. A
    /// line takes one row at least.
    pub fn new(rows_of_lines: impl Iterator<Item = usize>) -> Self {
        let mut first = Vec::with_capacity(rows_of_lines.size_hint().0 + 1);
        let mut row = 0u32;
        first.push(row);
        for rows in rows_of_lines {
            row = row.saturating_add(rows.max(1) as u32);
            first.push(row);
        }
        Self { first }
    }

    /// Makes the map from the number of rows each line takes, in order,
    /// where a line that is folded away takes none.
    pub fn with_hidden(rows_of_lines: impl Iterator<Item = usize>) -> Self {
        let mut first = Vec::with_capacity(rows_of_lines.size_hint().0 + 1);
        let mut row = 0u32;
        first.push(row);
        for rows in rows_of_lines {
            row = row.saturating_add(rows as u32);
            first.push(row);
        }
        Self { first }
    }

    /// How many lines the map is for.
    pub fn line_count(&self) -> usize {
        self.first.len() - 1
    }

    /// How many rows all the lines take.
    pub fn row_count(&self) -> usize {
        *self.first.last().unwrap() as usize
    }

    /// The first row of line `line`. A line past the end is given the row
    /// after the last, and one that is folded away the row of the next line
    /// that is not.
    pub fn first_row(&self, line: usize) -> usize {
        self.first[line.min(self.line_count())] as usize
    }

    /// How many rows line `line` takes.
    pub fn rows_of(&self, line: usize) -> usize {
        self.first_row(line + 1) - self.first_row(line)
    }

    /// The line that row `row` is part of, and which of its rows it is,
    /// from 0. A row past the end is given the last row of the last line
    /// that is not folded away.
    pub fn line_at(&self, row: usize) -> (usize, usize) {
        let lines = self.line_count();
        if lines == 0 {
            return (0, 0);
        }
        let row = row.min(self.row_count().saturating_sub(1)) as u32;
        // The last line that starts at or before the row. Lines folded
        // away just before it start at the same row, and come first.
        let line = (self.first[..lines].partition_point(|first| *first <= row)).saturating_sub(1);
        (line, (row - self.first[line]) as usize)
    }
}

/// Which row of a line the byte `offset` is on, when the line breaks before
/// each of `breaks`, which are in order. A place right at a break is on the
/// row that starts there.
pub fn row_of(breaks: &[usize], offset: usize) -> usize {
    breaks.partition_point(|at| *at <= offset)
}

/// The bytes of a line of `len` bytes that are on its row `row`.
pub fn row_range(breaks: &[usize], row: usize, len: usize) -> Range<usize> {
    let start = if row == 0 { 0 } else { breaks[row - 1] };
    let end = breaks.get(row).copied().unwrap_or(len);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_lines_convert_both_ways() {
        // Three lines, of 1, 3 and 2 rows.
        let map = RowMap::new([1, 3, 2].into_iter());
        assert_eq!(map.line_count(), 3);
        assert_eq!(map.row_count(), 6);
        assert_eq!(
            (0..4).map(|line| map.first_row(line)).collect::<Vec<_>>(),
            [0, 1, 4, 6]
        );
        assert_eq!(map.rows_of(1), 3);
        let places: Vec<(usize, usize)> = (0..6).map(|row| map.line_at(row)).collect();
        assert_eq!(places, [(0, 0), (1, 0), (1, 1), (1, 2), (2, 0), (2, 1)]);
        // Past the end.
        assert_eq!(map.line_at(99), (2, 1));
        assert_eq!(map.first_row(99), 6);
    }

    #[test]
    fn a_line_takes_a_row_even_if_empty() {
        let map = RowMap::new([0, 0].into_iter());
        assert_eq!(map.row_count(), 2);
        assert_eq!(map.line_at(1), (1, 0));
        let nothing = RowMap::new(std::iter::empty());
        assert_eq!(nothing.row_count(), 0);
        assert_eq!(nothing.line_at(0), (0, 0));
    }

    #[test]
    fn lines_folded_away_take_no_rows() {
        // Six lines: the second and third are folded away under the
        // first, the fourth takes two rows, the last is under the fifth.
        let map = RowMap::with_hidden([1, 0, 0, 2, 1, 0].into_iter());
        assert_eq!(map.line_count(), 6);
        assert_eq!(map.row_count(), 4);
        let places: Vec<(usize, usize)> = (0..4).map(|row| map.line_at(row)).collect();
        assert_eq!(places, [(0, 0), (3, 0), (3, 1), (4, 0)]);
        // A line folded away is given the row of the next one in view.
        let rows: Vec<usize> = (0..6).map(|line| map.first_row(line)).collect();
        assert_eq!(rows, [0, 1, 1, 1, 3, 4]);
        assert_eq!(map.rows_of(1), 0);
        assert_eq!(map.rows_of(3), 2);
        assert_eq!(map.line_at(99), (4, 0));
    }

    #[test]
    fn places_in_a_line_are_on_its_rows() {
        // A line of 12 bytes that breaks before bytes 5 and 9.
        let breaks = [5, 9];
        let rows: Vec<usize> = [0, 4, 5, 8, 9, 12]
            .iter()
            .map(|offset| row_of(&breaks, *offset))
            .collect();
        assert_eq!(rows, [0, 0, 1, 1, 2, 2]);
        assert_eq!(row_range(&breaks, 0, 12), 0..5);
        assert_eq!(row_range(&breaks, 1, 12), 5..9);
        assert_eq!(row_range(&breaks, 2, 12), 9..12);
        // A line that does not break is one row.
        assert_eq!(row_of(&[], 7), 0);
        assert_eq!(row_range(&[], 0, 12), 0..12);
    }
}
