//! Which part of a document made from a text shows a line of that text,
//! and how far into it: for a preview that follows its text as the text
//! is scrolled and the caret moves.

/// The part of a document that shows line `line` of its text, and how far
/// down it the line is, from 0 at its top towards 1 at its bottom.
///
/// `starts` is the line each part starts at, in the order the parts are
/// drawn, which need not be the order of the text (an operation of a spec
/// is drawn under its tag, perhaps under several); `None` for a part made
/// of no line of its own. The part taken is the one that starts last at
/// or before the line, the first drawn of several that start there; it
/// runs to where the next one starts, or to the end of the text
/// (`line_count`). A line before every part is at the top of the one that
/// starts first. `None` when no part has a line.
pub fn part_at(starts: &[Option<usize>], line: usize, line_count: usize) -> Option<(usize, f32)> {
    let mut before: Option<(usize, usize)> = None;
    let mut first: Option<(usize, usize)> = None;
    for (index, start) in starts.iter().enumerate() {
        let Some(start) = *start else {
            continue;
        };
        if first.is_none_or(|(_, earliest)| start < earliest) {
            first = Some((index, start));
        }
        if start <= line && before.is_none_or(|(_, latest)| start > latest) {
            before = Some((index, start));
        }
    }
    let Some((index, start)) = before else {
        return first.map(|(index, _)| (index, 0.));
    };
    let next = starts
        .iter()
        .flatten()
        .copied()
        .filter(|other| *other > start)
        .min()
        .unwrap_or(line_count)
        .max(line + 1);
    let fraction = (line - start) as f32 / (next - start) as f32;
    Some((index, fraction.clamp(0., 1.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_in_the_part_that_starts_last_before_it() {
        let starts = [Some(0), Some(4), None, Some(10)];
        assert_eq!(part_at(&starts, 0, 20), Some((0, 0.)));
        assert_eq!(part_at(&starts, 2, 20), Some((0, 0.5)));
        assert_eq!(part_at(&starts, 4, 20), Some((1, 0.)));
        assert_eq!(part_at(&starts, 7, 20), Some((1, 0.5)));
        // The last runs to the end of the text.
        assert_eq!(part_at(&starts, 15, 20), Some((3, 0.5)));
        // A line past the end, as the caret of a text read since.
        assert_eq!(part_at(&starts, 30, 20).map(|(part, _)| part), Some(3));
    }

    #[test]
    fn parts_drawn_out_of_the_order_of_the_text() {
        // A spec: the head, a tag, its operations, another tag that has
        // the first operation too, the schemas.
        let starts = [Some(0), None, Some(20), Some(8), None, Some(20), Some(30)];
        assert_eq!(part_at(&starts, 9, 40), Some((3, 1. / 12.)));
        // Two parts start at the same line: the first drawn.
        assert_eq!(part_at(&starts, 25, 40), Some((2, 0.5)));
        assert_eq!(part_at(&starts, 35, 40), Some((6, 0.5)));
    }

    #[test]
    fn a_line_before_every_part_and_no_parts() {
        assert_eq!(part_at(&[Some(5), Some(3)], 1, 10), Some((1, 0.)));
        assert_eq!(part_at(&[None, None], 1, 10), None);
        assert_eq!(part_at(&[], 0, 0), None);
        assert_eq!(part_at(&[Some(0)], 0, 0), Some((0, 0.)));
    }
}
