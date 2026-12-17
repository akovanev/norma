//! What differs between two texts, line by line: the parts that changed
//! ([`Hunk`]), which lines of the newer text to mark for it ([`LineMarks`]),
//! and the two texts as one list of rows ([`Unified`]).
//!
//! Lines are counted as [`crate::buffer::Buffer`] counts them, so a line
//! number here is a line number there: a text that ends with a line break
//! has an empty line after it.
//!
//! Written here instead of taken from a crate: it is small, and it has to
//! count lines the buffer's way and give up in its own way on texts that
//! have little in common.

use std::{collections::HashMap, ops::Range};

/// A part that differs: the lines `old` of the older text were replaced by
/// the lines `new` of the newer one. One of the two may be empty, never
/// both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// How many steps the search for the shortest way from one text to the
/// other may take: lines taken out plus lines put in. What it remembers
/// grows with the square of this (4 MiB here). Past it, the texts are cut
/// at lines that are in both only once and the pieces are tried again.
const MOST_STEPS: usize = 1024;

/// How many times a text is cut in pieces before what is left is called
/// changed as a whole.
const MOST_CUTS: usize = 32;

/// The lines of `text`, each with the line break that ends it. As the
/// buffer has them: one more than there are line breaks.
pub fn lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    if text.is_empty() || text.ends_with('\n') {
        lines.push("");
    }
    lines
}

/// The parts that differ between the texts `old` and `new`, in order.
///
/// A line break is part of its line, so a line that only ends differently
/// is a changed line, as git has it. The exception is a text that ends all
/// its lines with one kind of line break against a text with the other
/// kind throughout: that is how git itself hands out a file where it is
/// told to convert line breaks, and it shows no change then.
pub fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    hunks_between(Some(old), Some(new))
}

/// As [`hunks`], for texts either of which may not be there at all: a file
/// that is new, or gone. Such a text has no lines, and the last, empty line
/// of the other is left out, so that a new file of two lines is two lines
/// added.
pub fn hunks_between(old: Option<&str>, new: Option<&str>) -> Vec<Hunk> {
    let (old, new) = sides(old, new);
    hunks_of_lines(&old, &new)
}

/// The lines of the two texts as [`hunks_between`] compares them.
fn sides<'a>(old: Option<&'a str>, new: Option<&'a str>) -> (Vec<&'a str>, Vec<&'a str>) {
    let whole = old.is_none() || new.is_none();
    let of = |text: Option<&'a str>| match text {
        None => Vec::new(),
        Some(text) => {
            let mut lines = lines(text);
            if whole && lines.len() > 1 && lines.last() == Some(&"") {
                lines.pop();
            }
            lines
        }
    };
    (of(old), of(new))
}

/// How many lines each of the two texts has, as [`hunks_between`] counts
/// them.
pub fn line_counts(old: Option<&str>, new: Option<&str>) -> (usize, usize) {
    let (old, new) = sides(old, new);
    (old.len(), new.len())
}

/// The parts that differ between two lists of lines.
pub fn hunks_of_lines<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<Hunk> {
    // One text with `\n` throughout and the other with `\r\n`: compared
    // without their line breaks.
    let bare = converted(old, new) || converted(new, old);
    /// What of a line is compared.
    fn key(line: &str, bare: bool) -> &str {
        if bare {
            line.trim_end_matches(['\r', '\n'])
        } else {
            line
        }
    }
    // Most of a file is the same on both sides: what is before the first
    // change and after the last is not looked at twice.
    let most = old.len().min(new.len());
    let before = (0..most)
        .find(|index| key(old[*index], bare) != key(new[*index], bare))
        .unwrap_or(most);
    let after = (0..most - before)
        .find(|index| {
            key(old[old.len() - 1 - index], bare) != key(new[new.len() - 1 - index], bare)
        })
        .unwrap_or(most - before);
    let old = &old[before..old.len() - after];
    let new = &new[before..new.len() - after];
    if old.is_empty() && new.is_empty() {
        return Vec::new();
    }
    // A number for each different line, so that comparing two lines is
    // comparing two numbers.
    let mut numbers: HashMap<&'a str, u32> = HashMap::new();
    let mut number = |lines: &[&'a str]| -> Vec<u32> {
        lines
            .iter()
            .map(|line| {
                let next = numbers.len() as u32;
                *numbers.entry(key(line, bare)).or_insert(next)
            })
            .collect()
    };
    let old = number(old);
    let new = number(new);
    let mut found = Vec::new();
    compare(&old, &new, before, before, MOST_CUTS, &mut found);
    found
}

/// Whether `from` ends every line with `\n` alone and `to` every line with
/// `\r\n`.
fn converted(from: &[&str], to: &[&str]) -> bool {
    let ends = |lines: &[&str]| {
        let crlf = lines.iter().filter(|line| line.ends_with("\r\n")).count();
        let lf = lines.iter().filter(|line| line.ends_with('\n')).count() - crlf;
        (lf, crlf)
    };
    let (from_lf, from_crlf) = ends(from);
    let (to_lf, to_crlf) = ends(to);
    from_lf > 0 && from_crlf == 0 && to_crlf > 0 && to_lf == 0
}

/// Adds to `found` the parts that differ between `old` and `new`, which
/// are lines as numbers and start at line `old_at` and `new_at` of their
/// texts.
fn compare(
    old: &[u32],
    new: &[u32],
    old_at: usize,
    new_at: usize,
    cuts: usize,
    found: &mut Vec<Hunk>,
) {
    let most = old.len().min(new.len());
    let before = (0..most)
        .find(|index| old[*index] != new[*index])
        .unwrap_or(most);
    let after = (0..most - before)
        .find(|index| old[old.len() - 1 - index] != new[new.len() - 1 - index])
        .unwrap_or(most - before);
    let (old_at, new_at) = (old_at + before, new_at + before);
    let old = &old[before..old.len() - after];
    let new = &new[before..new.len() - after];
    let whole = Hunk {
        old: old_at..old_at + old.len(),
        new: new_at..new_at + new.len(),
    };
    if old.is_empty() && new.is_empty() {
        return;
    }
    if old.is_empty() || new.is_empty() {
        return push(found, whole);
    }
    if let Some(steps) = shortest(old, new) {
        for hunk in steps {
            push(
                found,
                Hunk {
                    old: old_at + hunk.old.start..old_at + hunk.old.end,
                    new: new_at + hunk.new.start..new_at + hunk.new.end,
                },
            );
        }
        return;
    }
    // Too far apart to search through. Lines that are in both texts once
    // are taken to be the same line, and what is between them compared.
    let anchors = if cuts > 0 {
        anchors(old, new)
    } else {
        Vec::new()
    };
    if anchors.is_empty() {
        return push(found, whole);
    }
    let (mut old_from, mut new_from) = (0, 0);
    let ends = anchors.iter().copied().chain([(old.len(), new.len())]);
    for (old_to, new_to) in ends {
        compare(
            &old[old_from..old_to],
            &new[new_from..new_to],
            old_at + old_from,
            new_at + new_from,
            cuts - 1,
            found,
        );
        (old_from, new_from) = (old_to + 1, new_to + 1);
        if old_to == old.len() {
            break;
        }
    }
}

/// Adds `hunk` to `found`, as part of the last one if it starts where that
/// ends.
fn push(found: &mut Vec<Hunk>, hunk: Hunk) {
    match found.last_mut() {
        Some(last) if last.old.end == hunk.old.start && last.new.end == hunk.new.start => {
            last.old.end = hunk.old.end;
            last.new.end = hunk.new.end;
        }
        _ => found.push(hunk),
    }
}

/// The fewest lines to take out of `old` and put in to make `new`, as the
/// parts that differ (Myers' algorithm). `None` when that is more than
/// [`MOST_STEPS`].
fn shortest(old: &[u32], new: &[u32]) -> Option<Vec<Hunk>> {
    let (old_len, new_len) = (old.len() as isize, new.len() as isize);
    let most = (old.len() + new.len()).min(MOST_STEPS) as isize;
    let middle = most + 1;
    // `reach[middle + k]` is how far into `old` the best way gets on the
    // diagonal `k`, which is where `old` is `k` lines ahead of `new`.
    let mut reach = vec![0isize; 2 * most as usize + 3];
    // `reach` as it was before each step, only the part that step reads.
    let mut before: Vec<Vec<u32>> = Vec::new();
    let mut steps = None;
    'search: for step in 0..=most {
        before.push(
            reach[(middle - step) as usize..=(middle + step) as usize]
                .iter()
                .map(|x| *x as u32)
                .collect(),
        );
        for k in (-step..=step).step_by(2) {
            let at = (middle + k) as usize;
            let down = k == -step || (k != step && reach[at - 1] < reach[at + 1]);
            let mut x = if down {
                reach[at + 1]
            } else {
                reach[at - 1] + 1
            };
            let mut y = x - k;
            while x < old_len && y < new_len && old[x as usize] == new[y as usize] {
                x += 1;
                y += 1;
            }
            reach[at] = x;
            if x >= old_len && y >= new_len {
                steps = Some(step);
                break 'search;
            }
        }
    }
    let steps = steps?;
    // Back from the end, a step at a time: each is one line taken out or
    // one put in, after which the lines are the same for a while.
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut x, mut y) = (old_len, new_len);
    for step in (1..=steps).rev() {
        let reach = &before[step as usize];
        let at = |k: isize| reach[(k + step) as usize] as isize;
        let k = x - y;
        let down = k == -step || (k != step && at(k - 1) < at(k + 1));
        let from_k = if down { k + 1 } else { k - 1 };
        let from_x = at(from_k);
        let from_y = from_x - from_k;
        let (old_line, new_line) = (from_x as usize, from_y as usize);
        let hunk = if down {
            Hunk {
                old: old_line..old_line,
                new: new_line..new_line + 1,
            }
        } else {
            Hunk {
                old: old_line..old_line + 1,
                new: new_line..new_line,
            }
        };
        // They come last first; one that ends where the one after it
        // starts is part of it.
        match hunks.last_mut() {
            Some(next) if next.old.start == hunk.old.end && next.new.start == hunk.new.end => {
                next.old.start = hunk.old.start;
                next.new.start = hunk.new.start;
            }
            _ => hunks.push(hunk),
        }
        (x, y) = (from_x, from_y);
    }
    hunks.reverse();
    Some(hunks)
}

/// Lines that are in `old` once and in `new` once, as their places in the
/// two: as many as can be had with both in rising order.
fn anchors(old: &[u32], new: &[u32]) -> Vec<(usize, usize)> {
    /// Where a line is, if it is there once.
    #[derive(Clone, Copy)]
    enum Seen {
        Once(usize),
        More,
    }
    let count = |lines: &[u32]| {
        let mut seen: HashMap<u32, Seen> = HashMap::new();
        for (index, line) in lines.iter().enumerate() {
            seen.entry(*line)
                .and_modify(|seen| *seen = Seen::More)
                .or_insert(Seen::Once(index));
        }
        seen
    };
    let in_new = count(new);
    let in_old = count(old);
    // In the order of `old`, the place in `new` of each line in both once.
    let pairs: Vec<(usize, usize)> = old
        .iter()
        .enumerate()
        .filter_map(|(index, line)| match (in_old.get(line), in_new.get(line)) {
            (Some(Seen::Once(_)), Some(Seen::Once(other))) => Some((index, *other)),
            _ => None,
        })
        .collect();
    // The longest run of them that rises in `new` too. `ends[n]` is the
    // pair that ends the best run of `n + 1` so far; `previous` is the one
    // before each pair in its run.
    let mut ends: Vec<usize> = Vec::new();
    let mut previous: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (index, (_, place)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|end| pairs[*end].1 < *place);
        previous.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        if length == ends.len() {
            ends.push(index);
        } else {
            ends[length] = index;
        }
    }
    let mut run = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied();
    while let Some(index) = at {
        run.push(pairs[index]);
        at = previous[index];
    }
    run.reverse();
    run
}

/// How a line of the newer text differs from the older one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineChange {
    /// It is new: nothing was there before.
    Added,
    /// It is there in place of other lines.
    Modified,
}

/// Which lines of the newer text to mark as changed, and where lines of
/// the older one are gone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineMarks {
    /// Runs of changed lines, in order, none touching the next.
    changed: Vec<(Range<usize>, LineChange)>,
    /// The lines before which lines were taken out, in order. One past the
    /// last line for lines taken out at the end.
    deleted: Vec<usize>,
}

impl LineMarks {
    /// The marks for the newer of two texts that differ by `hunks`.
    pub fn new(hunks: &[Hunk]) -> Self {
        let mut marks = Self::default();
        for hunk in hunks {
            if hunk.new.is_empty() {
                marks.deleted.push(hunk.new.start);
            } else if hunk.old.is_empty() {
                marks.changed.push((hunk.new.clone(), LineChange::Added));
            } else {
                marks.changed.push((hunk.new.clone(), LineChange::Modified));
            }
        }
        marks
    }

    /// The marks for `new`, against `old`.
    pub fn between(old: &str, new: &str) -> Self {
        Self::new(&hunks(old, new))
    }

    /// Whether nothing is marked: the texts are the same.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.deleted.is_empty()
    }

    /// How line `line` is changed, if it is.
    pub fn change_at(&self, line: usize) -> Option<LineChange> {
        let index = self.changed.partition_point(|(lines, _)| lines.end <= line);
        self.changed
            .get(index)
            .filter(|(lines, _)| lines.contains(&line))
            .map(|(_, change)| *change)
    }

    /// Whether any of the lines `lines` is changed.
    pub fn changed_in(&self, lines: Range<usize>) -> bool {
        let index = self
            .changed
            .partition_point(|(changed, _)| changed.end <= lines.start);
        self.changed
            .get(index)
            .is_some_and(|(changed, _)| changed.start < lines.end)
    }

    /// Whether lines were taken out right before line `line`.
    pub fn deleted_before(&self, line: usize) -> bool {
        self.deleted.binary_search(&line).is_ok()
    }

    /// Whether lines were taken out right before any of the lines `lines`.
    pub fn deleted_in(&self, lines: Range<usize>) -> bool {
        let index = self.deleted.partition_point(|line| *line < lines.start);
        self.deleted
            .get(index)
            .is_some_and(|line| *line < lines.end)
    }
}

/// What a row of a [`Unified`] list is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A line that is in both texts.
    Same,
    /// A line of the older text that is not in the newer one.
    Removed,
    /// A line of the newer text that was not in the older one.
    Added,
}

/// A row of a [`Unified`] list: a line of the older text, of the newer
/// one, or of both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    /// Which line of the older text it is, if it is one.
    pub old: Option<usize>,
    /// Which line of the newer text it is, if it is one.
    pub new: Option<usize>,
}

/// Two texts as one list of rows: every line of both, each part that
/// differs as the lines taken out followed by the lines put in. A row is
/// worked out when asked for, so a long text costs no more than a short
/// one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unified {
    hunks: Vec<Hunk>,
    /// The row each hunk starts at.
    starts: Vec<usize>,
    rows: usize,
    added: usize,
    removed: usize,
}

impl Unified {
    /// The rows for an older text of `old_lines` lines and a newer one
    /// that differs from it by `hunks`.
    pub fn new(hunks: Vec<Hunk>, old_lines: usize) -> Self {
        let mut added = 0;
        let mut removed = 0;
        let starts = hunks
            .iter()
            .map(|hunk| {
                let start = hunk.old.start + added;
                added += hunk.new.len();
                removed += hunk.old.len();
                start
            })
            .collect();
        Self {
            hunks,
            starts,
            rows: old_lines + added,
            added,
            removed,
        }
    }

    /// The rows for the texts `old` and `new`, either of which may not be
    /// there; see [`hunks_between`].
    pub fn between(old: Option<&str>, new: Option<&str>) -> Self {
        let (old_lines, _) = line_counts(old, new);
        Self::new(hunks_between(old, new), old_lines)
    }

    /// How many rows there are.
    pub fn row_count(&self) -> usize {
        self.rows
    }

    /// How many lines were put in, and how many taken out.
    pub fn changed(&self) -> (usize, usize) {
        (self.added, self.removed)
    }

    /// The row of the first line that differs, if any does.
    pub fn first_change(&self) -> Option<usize> {
        self.starts.first().copied()
    }

    /// What row `row` is.
    pub fn row(&self, row: usize) -> DiffRow {
        let same = |old, new| DiffRow {
            kind: RowKind::Same,
            old: Some(old),
            new: Some(new),
        };
        // The last hunk that starts at or before the row.
        let Some(index) = self
            .starts
            .partition_point(|start| *start <= row)
            .checked_sub(1)
        else {
            return same(row, row);
        };
        let hunk = &self.hunks[index];
        let within = row - self.starts[index];
        if within < hunk.old.len() {
            DiffRow {
                kind: RowKind::Removed,
                old: Some(hunk.old.start + within),
                new: None,
            }
        } else if within < hunk.old.len() + hunk.new.len() {
            DiffRow {
                kind: RowKind::Added,
                old: None,
                new: Some(hunk.new.start + within - hunk.old.len()),
            }
        } else {
            let after = within - hunk.old.len() - hunk.new.len();
            same(hunk.old.end + after, hunk.new.end + after)
        }
    }

    /// The row of line `line` of the older text.
    pub fn row_of_old(&self, line: usize) -> usize {
        // The lines put in before it are rows before it: those of the
        // hunks that end at or before it.
        let next = self.hunks.partition_point(|hunk| hunk.old.end <= line);
        let added = match self.hunks.get(next) {
            Some(hunk) => self.starts[next] - hunk.old.start,
            None => self.added,
        };
        line + added
    }

    /// The row of line `line` of the newer text.
    pub fn row_of_new(&self, line: usize) -> usize {
        let before = self.hunks.partition_point(|hunk| hunk.new.end <= line);
        match self.hunks.get(before) {
            Some(hunk) if hunk.new.contains(&line) => {
                self.starts[before] + hunk.old.len() + (line - hunk.new.start)
            }
            // Before this hunk, after the one before it.
            Some(hunk) => self.starts[before] - (hunk.new.start - line),
            None => self.rows - (self.new_lines() - line),
        }
    }

    /// How many lines the newer text has.
    fn new_lines(&self) -> usize {
        self.rows - self.removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old: Range<usize>, new: Range<usize>) -> Hunk {
        Hunk { old, new }
    }

    /// `old` with `hunks` done to it, taking what is put in from `new`.
    fn apply(old: &[&str], new: &[&str], hunks: &[Hunk]) -> Vec<String> {
        let mut made = Vec::new();
        let mut at = 0;
        for hunk in hunks {
            made.extend(old[at..hunk.old.start].iter().map(|line| line.to_string()));
            made.extend(new[hunk.new.clone()].iter().map(|line| line.to_string()));
            at = hunk.old.end;
        }
        made.extend(old[at..].iter().map(|line| line.to_string()));
        made
    }

    #[test]
    fn lines_are_counted_as_the_buffer_counts_them() {
        use crate::buffer::Buffer;
        for text in ["", "a", "a\n", "a\nb", "a\r\nb\n", "\n\n"] {
            let lines = lines(text);
            assert_eq!(lines.len(), Buffer::new(text).line_count(), "{text:?}");
            assert_eq!(lines.concat(), text);
        }
    }

    #[test]
    fn the_same_text_has_no_hunks() {
        assert_eq!(hunks("", ""), []);
        assert_eq!(hunks("a\nb\n", "a\nb\n"), []);
    }

    #[test]
    fn finds_lines_added_changed_and_removed() {
        let old = "one\ntwo\nthree\nfour\nfive\n";
        // A line put in.
        assert_eq!(
            hunks(old, "one\ntwo\nnew\nthree\nfour\nfive\n"),
            [hunk(2..2, 2..3)]
        );
        // A line changed.
        assert_eq!(
            hunks(old, "one\ntwo\nTHREE\nfour\nfive\n"),
            [hunk(2..3, 2..3)]
        );
        // Lines taken out.
        assert_eq!(hunks(old, "one\nfour\nfive\n"), [hunk(1..3, 1..1)]);
        // All three, apart.
        assert_eq!(
            hunks(old, "zero\none\nTWO\nthree\nfive\n"),
            [hunk(0..0, 0..1), hunk(1..2, 2..3), hunk(3..4, 4..4)]
        );
        // At the very end, where the last line is the empty one.
        assert_eq!(hunks(old, "one\ntwo\nthree\nfour\n"), [hunk(4..5, 4..4)]);
        assert_eq!(
            hunks(old, "one\ntwo\nthree\nfour\nfive\nsix\n"),
            [hunk(5..5, 5..6)]
        );
    }

    #[test]
    fn a_line_break_is_part_of_its_line() {
        // The last line got a line break: it is changed, and there is a
        // line after it now.
        assert_eq!(hunks("a\nb", "a\nb\n"), [hunk(1..2, 1..3)]);
        // One line ends differently.
        assert_eq!(hunks("a\nb\nc\n", "a\nb\r\nc\n"), [hunk(1..2, 1..2)]);
    }

    #[test]
    fn a_text_with_the_other_line_breaks_throughout_is_the_same() {
        assert_eq!(hunks("a\nb\nc\n", "a\r\nb\r\nc\r\n"), []);
        assert_eq!(hunks("a\r\nb\r\n", "a\nb\n"), []);
        // What changed besides still shows.
        assert_eq!(hunks("a\nb\nc\n", "a\r\nB\r\nc\r\n"), [hunk(1..2, 1..2)]);
        // A text with both kinds is not one that was converted.
        assert_eq!(hunks("a\nb\r\n", "a\r\nb\r\n"), [hunk(0..1, 0..1)]);
    }

    #[test]
    fn a_text_that_is_not_there_has_no_lines() {
        assert_eq!(hunks_between(None, Some("a\nb\n")), [hunk(0..0, 0..2)]);
        assert_eq!(hunks_between(Some("a\nb\n"), None), [hunk(0..2, 0..0)]);
        assert_eq!(hunks_between(None, Some("")), [hunk(0..0, 0..1)]);
        assert_eq!(hunks_between(None, None), []);
        assert_eq!(line_counts(None, Some("a\nb")), (0, 2));
        assert_eq!(line_counts(Some("a\n"), Some("a\n")), (2, 2));
    }

    #[test]
    fn hunks_always_make_the_new_text_from_the_old() {
        // A little generator, so that the same texts are made every time.
        let mut seed = 7u32;
        let mut next = move |below: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % below
        };
        for round in 0..300 {
            let length = next(40) as usize;
            // Few different lines, so that many are there more than once.
            let variety = 2 + next(6);
            let old: Vec<String> = (0..length)
                .map(|_| format!("line {}\n", next(variety)))
                .collect();
            let mut new = old.clone();
            for _ in 0..next(8) {
                let at = next(new.len() as u32 + 1) as usize;
                match next(3) {
                    0 => new.insert(at, format!("line {}\n", next(variety))),
                    1 if at < new.len() => {
                        new.remove(at);
                    }
                    _ if at < new.len() => new[at] = format!("other {}\n", next(variety)),
                    _ => {}
                }
            }
            let old: Vec<&str> = old.iter().map(String::as_str).collect();
            let new: Vec<&str> = new.iter().map(String::as_str).collect();
            let hunks = hunks_of_lines(&old, &new);
            assert_eq!(apply(&old, &new, &hunks), new, "round {round}");
            for pair in hunks.windows(2) {
                assert!(pair[0].old.end <= pair[1].old.start, "round {round}");
                assert!(pair[0].new.end <= pair[1].new.start, "round {round}");
                let touching =
                    pair[0].old.end == pair[1].old.start && pair[0].new.end == pair[1].new.start;
                assert!(!touching, "round {round}: {hunks:?}");
            }
            for hunk in &hunks {
                assert!(!hunk.old.is_empty() || !hunk.new.is_empty());
            }
        }
    }

    #[test]
    fn texts_far_apart_are_cut_at_the_lines_they_share() {
        // More changed lines than the search will go through, around a few
        // lines that stayed.
        let count = MOST_STEPS * 2;
        let mut old: Vec<String> = (0..count).map(|index| format!("old {index}\n")).collect();
        let mut new: Vec<String> = (0..count).map(|index| format!("new {index}\n")).collect();
        for kept in [10, count / 2, count - 10] {
            old[kept] = format!("kept {kept}\n");
            new[kept] = format!("kept {kept}\n");
        }
        let old: Vec<&str> = old.iter().map(String::as_str).collect();
        let new: Vec<&str> = new.iter().map(String::as_str).collect();
        let hunks = hunks_of_lines(&old, &new);
        assert_eq!(
            hunks,
            [
                hunk(0..10, 0..10),
                hunk(11..count / 2, 11..count / 2),
                hunk(count / 2 + 1..count - 10, count / 2 + 1..count - 10),
                hunk(count - 9..count, count - 9..count),
            ]
        );
        assert_eq!(apply(&old, &new, &hunks), new);

        // With nothing in common it is all one change.
        let old: Vec<String> = (0..count).map(|index| format!("old {index}\n")).collect();
        let new: Vec<String> = (0..count).map(|index| format!("new {index}\n")).collect();
        let old: Vec<&str> = old.iter().map(String::as_str).collect();
        let new: Vec<&str> = new.iter().map(String::as_str).collect();
        assert_eq!(hunks_of_lines(&old, &new), [hunk(0..count, 0..count)]);
    }

    #[test]
    fn a_long_text_with_a_small_change_is_quick() {
        let old: String = (0..200_000)
            .map(|index| format!("line {index}\n"))
            .collect();
        let new = old.replacen("line 100000\n", "changed\nand more\n", 1);
        assert_eq!(
            hunks(&old, &new),
            [hunk(100_000..100_001, 100_000..100_002)]
        );
    }

    #[test]
    fn marks_say_which_lines_changed_and_where_lines_are_gone() {
        let marks = LineMarks::between(
            "one\ntwo\nthree\nfour\nfive\nsix\n",
            "new\none\nTWO\nthree\nfive\nsix\n",
        );
        assert_eq!(marks.change_at(0), Some(LineChange::Added));
        assert_eq!(marks.change_at(1), None);
        assert_eq!(marks.change_at(2), Some(LineChange::Modified));
        assert_eq!(marks.change_at(3), None);
        assert_eq!(marks.change_at(4), None);
        assert_eq!(marks.change_at(99), None);
        // "four" was between "three" and "five".
        assert!(marks.deleted_before(4));
        assert!(!marks.deleted_before(3));
        assert!(!marks.deleted_before(5));

        assert!(marks.changed_in(0..1));
        assert!(marks.changed_in(1..3));
        assert!(!marks.changed_in(1..2));
        assert!(!marks.changed_in(3..9));
        assert!(!marks.changed_in(2..2));
        assert!(marks.deleted_in(3..5));
        assert!(marks.deleted_in(4..5));
        assert!(!marks.deleted_in(5..9));
        assert!(!marks.deleted_in(0..4));
        assert!(!marks.is_empty());

        assert!(LineMarks::between("a\n", "a\n").is_empty());
        // Lines gone from the end are gone before the line past the last.
        let marks = LineMarks::between("a\nb\nc", "a");
        assert_eq!(marks.change_at(0), Some(LineChange::Modified));
        let marks = LineMarks::between("a\nb\nc\n", "a\n");
        assert_eq!(marks.change_at(0), None);
        assert!(marks.deleted_before(1));
    }

    #[test]
    fn unified_rows_are_every_line_of_both_texts() {
        let old = "one\ntwo\nthree\nfour\n";
        let new = "one\nTWO\nthree\nmore\nfour\n";
        let unified = Unified::between(Some(old), Some(new));
        let rows: Vec<(RowKind, Option<usize>, Option<usize>)> = (0..unified.row_count())
            .map(|row| unified.row(row))
            .map(|row| (row.kind, row.old, row.new))
            .collect();
        use RowKind::*;
        assert_eq!(
            rows,
            [
                (Same, Some(0), Some(0)),
                (Removed, Some(1), None),
                (Added, None, Some(1)),
                (Same, Some(2), Some(2)),
                (Added, None, Some(3)),
                (Same, Some(3), Some(4)),
                (Same, Some(4), Some(5)),
            ]
        );
        assert_eq!(unified.changed(), (2, 1));
        assert_eq!(unified.first_change(), Some(1));
        // Every line is on the row that says so.
        for (index, row) in rows.iter().enumerate() {
            if let Some(old) = row.1 {
                assert_eq!(unified.row_of_old(old), index, "old {old}");
            }
            if let Some(new) = row.2 {
                assert_eq!(unified.row_of_new(new), index, "new {new}");
            }
        }

        let same = Unified::between(Some(old), Some(old));
        assert_eq!(same.row_count(), 5);
        assert_eq!(same.first_change(), None);
        assert_eq!(same.row(3).kind, Same);

        // A new file is all added, a deleted one all removed.
        let added = Unified::between(None, Some("a\nb\n"));
        assert_eq!(added.row_count(), 2);
        assert_eq!(added.row(1).kind, Added);
        assert_eq!(added.row(1).new, Some(1));
        let removed = Unified::between(Some("a\nb\n"), None);
        assert_eq!(removed.row_count(), 2);
        assert_eq!(removed.row(0).kind, Removed);
        assert_eq!(removed.changed(), (0, 2));
        assert_eq!(Unified::between(None, None).row_count(), 0);
    }

    #[test]
    fn rows_of_lines_hold_for_any_hunks() {
        let old = "a\nb\nc\nd\ne\nf\ng\n";
        for new in [
            "a\nb\nc\nd\ne\nf\ng\n",
            "x\ny\na\nc\nd\nE\nF\ng\nz\n",
            "g\n",
            "",
            "b\nc\nd\ne\nf\n",
        ] {
            let unified = Unified::between(Some(old), Some(new));
            let (added, removed) = unified.changed();
            assert_eq!(
                unified.row_count(),
                lines(old).len() + added,
                "rows for {new:?}"
            );
            assert_eq!(lines(old).len() + added - removed, lines(new).len());
            for index in 0..unified.row_count() {
                let row = unified.row(index);
                if let Some(old) = row.old {
                    assert_eq!(unified.row_of_old(old), index, "{new:?} old {old}");
                }
                if let Some(new_line) = row.new {
                    assert_eq!(
                        unified.row_of_new(new_line),
                        index,
                        "{new:?} new {new_line}"
                    );
                }
            }
        }
    }
}
