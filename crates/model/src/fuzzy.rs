//! Whether what was typed matches a name loosely, as Go to File has it:
//! its letters in order, not necessarily side by side, capitals or not;
//! and how well, so the best can come first.

/// Names longer than this many characters are matched by their end only:
/// the file name is there.
const MAX_LEN: usize = 256;

/// How well a name matched, and which of its characters did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// Higher is better.
    pub score: i32,
    /// Where the characters that matched start, in bytes of the name, in
    /// order.
    pub indices: Vec<usize>,
}

/// How well `query` matches `name`, if it does. Spaces in `query` are
/// ignored. A match in the part of `name` from `name_start` on (the name
/// of the file, after its folders) counts for more, as do matches at the
/// start of a word and letters that follow each other.
pub fn matches(query: &str, name: &str, name_start: usize) -> Option<Match> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold)
        .collect();
    if query.is_empty() {
        return Some(Match {
            score: 0,
            indices: Vec::new(),
        });
    }
    // Only the end of a very long name.
    let skip = name.chars().count().saturating_sub(MAX_LEN);
    let chars: Vec<(usize, char)> = name.char_indices().skip(skip).collect();
    let folded: Vec<char> = chars.iter().map(|(_, c)| fold(*c)).collect();
    // Quickly out if the letters are not there in order at all.
    let mut next = 0;
    for c in &folded {
        if next < query.len() && *c == query[next] {
            next += 1;
        }
    }
    if next < query.len() {
        return None;
    }

    let n = query.len();
    let m = chars.len();
    let bonus: Vec<i32> = (0..m)
        .map(|j| {
            let (at, c) = chars[j];
            let before = j.checked_sub(1).map(|k| chars[k].1);
            let start = match before {
                None => 8,
                Some('/' | '\\') => 9,
                Some('_' | '-' | '.' | ' ') => 7,
                Some(b) if c.is_uppercase() && b.is_lowercase() => 6,
                Some(b) if c.is_alphanumeric() && !b.is_alphanumeric() => 5,
                _ => 0,
            };
            start + if at >= name_start { 6 } else { 0 }
        })
        .collect();

    const NONE: i32 = i32::MIN / 2;
    const MATCH: i32 = 16;
    const IN_A_ROW: i32 = 12;
    // `best[i][j]`: the best score with query[i] matched at name[j], and
    // where query[i - 1] was matched for it.
    let mut best = vec![NONE; n * m];
    let mut from = vec![usize::MAX; n * m];
    for i in 0..n {
        // The best of best[i - 1][k] - (j - k - 1), over k < j - 1, kept
        // as best[i - 1][k] + k so it can be carried along j.
        let mut carried = NONE;
        let mut carried_from = usize::MAX;
        for j in 0..m {
            if i > 0 && j >= 2 {
                let k = j - 2;
                let value = best[(i - 1) * m + k];
                if value > NONE && value + k as i32 > carried {
                    carried = value + k as i32;
                    carried_from = k;
                }
            }
            if folded[j] != query[i] {
                continue;
            }
            let here = MATCH + bonus[j];
            if i == 0 {
                // A little less for the first few characters skipped
                // before it.
                best[j] = here - (j as i32).min(3);
                continue;
            }
            let mut score = NONE;
            let mut came = usize::MAX;
            if carried > NONE {
                score = carried - (j as i32 - 1) + here;
                came = carried_from;
            }
            if j >= 1 {
                let previous = best[(i - 1) * m + j - 1];
                if previous > NONE && previous + here + IN_A_ROW >= score {
                    score = previous + here + IN_A_ROW;
                    came = j - 1;
                }
            }
            best[i * m + j] = score;
            from[i * m + j] = came;
        }
    }
    let last = (n - 1) * m;
    let (mut j, score) = (0..m)
        .map(|j| (j, best[last + j]))
        .max_by_key(|&(j, score)| (score, j))?;
    if score <= NONE {
        return None;
    }
    let mut indices = vec![0; n];
    for i in (0..n).rev() {
        indices[i] = chars[j].0;
        if i > 0 {
            j = from[i * m + j];
        }
    }
    Some(Match { score, indices })
}

/// A character as it is compared: in small letters.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(query: &str, name: &str) -> i32 {
        let start = name.rfind('/').map_or(0, |slash| slash + 1);
        matches(query, name, start).map_or(i32::MIN, |found| found.score)
    }

    #[test]
    fn letters_in_order_match_capitals_or_not() {
        assert!(matches("mnrs", "src/main.rs", 4).is_some());
        assert!(matches("MAIN", "src/main.rs", 4).is_some());
        assert!(matches("srm", "src/main.rs", 4).is_some());
        assert!(matches("nm", "src/main.rs", 4).is_none());
        assert!(matches("main.rsx", "src/main.rs", 4).is_none());
        assert_eq!(matches("", "x", 0).map(|found| found.score), Some(0));
        assert!(matches("m a i n", "main.rs", 0).is_some());
    }

    #[test]
    fn says_which_characters_matched() {
        let found = matches("edm", "src/editor/mod.rs", 11).unwrap();
        // The e and d of "editor", the m of "mod".
        assert_eq!(found.indices, [4, 5, 11]);
        // Bytes, past letters of several bytes.
        let found = matches("wö", "héllo wörld", 0).unwrap();
        assert_eq!(found.indices, [7, 8]);
        assert_eq!(&"héllo wörld"[8..10], "ö");
    }

    #[test]
    fn the_better_match_scores_higher() {
        // The file's own name beats a folder's.
        assert!(score("view", "src/ui/view.rs") > score("view", "view/src/mod.rs"));
        // Letters side by side beat letters apart.
        assert!(score("mod", "src/mod.rs") > score("mod", "src/m_o_d.rs"));
        // The start of a word beats the middle of one.
        assert!(score("tree", "src/file_tree.rs") > score("tree", "src/street.rs"));
        // Capitals in the middle of a name start words.
        assert!(score("fl", "src/FileList.rs") > score("fl", "src/fooled.rs"));
    }

    #[test]
    fn the_start_of_the_file_name_beats_the_start_of_its_folder() {
        assert!(score("s", "src/shapes.rs") > score("s", "src/main.rs"));
    }

    #[test]
    fn very_long_names_are_matched_by_their_end() {
        let name = format!("{}/main.rs", "x".repeat(1000));
        let found = matches("main", &name, 1001).unwrap();
        assert_eq!(found.indices[0], 1001);
        assert!(matches("y", &format!("y{name}"), 1002).is_none());
    }
}
