//! What a conversation started from a task is told of it: the task's
//! number, title, summary and description (cut to `MOST_DESCRIPTION`
//! bytes), written after the first message, so it is kept in what was
//! said. Never the words `tool` or `slow`, which the UI test's stand-ins
//! react to.

use super::Issue;

/// How much of a description is told, at most, in bytes.
pub const MOST_DESCRIPTION: usize = 4_000;
/// How much of a summary is told, at most, in bytes.
pub const MOST_SUMMARY: usize = 2_000;

/// The line the block starts with, whatever the task: what tells a
/// message that carried one.
pub const HEAD: &str = "This chat is about a task of the project's tracker:";

/// What is told of a task: its number, title, summary and description.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Brief {
    pub number: u32,
    pub title: String,
    pub summary: String,
    pub description: String,
}

impl Brief {
    pub fn of(issue: &Issue) -> Self {
        Self {
            number: issue.number,
            title: issue.title.clone(),
            summary: issue.summary.clone(),
            description: issue.description.clone(),
        }
    }

    /// `#12 title`, as a chip says it.
    pub fn label(&self) -> String {
        format!("#{} {}", self.number, self.title)
    }

    /// The block told: the head, `Task #12: title`, then the summary and
    /// the description under headings of their own where there is one,
    /// each cut where it is too long, saying so.
    pub fn block(&self) -> String {
        let mut out = format!("{HEAD}\nTask #{}: {}", self.number, self.title.trim());
        for (heading, text, most) in [
            ("Summary", &self.summary, MOST_SUMMARY),
            ("Description", &self.description, MOST_DESCRIPTION),
        ] {
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            out.push_str(&format!("\n\n{heading}:\n"));
            let kept = cut(text, most);
            out.push_str(kept);
            if kept.len() < text.len() {
                out.push_str("\n(cut here; the rest is in the task)");
            }
        }
        out
    }
}

/// `text` with the block of `brief` after it.
pub fn with_task(text: &str, brief: &Brief) -> String {
    if text.is_empty() {
        return brief.block();
    }
    format!("{text}\n\n{}", brief.block())
}

/// Whether `said` (what the user said, as kept) carried a task's block.
pub fn carries_task(said: &str) -> bool {
    said.starts_with(HEAD) || said.contains(&format!("\n\n{HEAD}\n"))
}

/// The start of `text`, at most `most` bytes, cut between two characters.
fn cut(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brief(summary: &str, description: &str) -> Brief {
        Brief {
            number: 12,
            title: "Fix save".to_string(),
            summary: summary.to_string(),
            description: description.to_string(),
        }
    }

    #[test]
    fn the_block_names_the_task_and_says_what_it_has() {
        assert_eq!(brief("", "").label(), "#12 Fix save");
        assert_eq!(
            with_task("Go on", &brief("Short.", "Long\ntext.")),
            format!(
                "Go on\n\n{HEAD}\nTask #12: Fix save\n\nSummary:\nShort.\n\nDescription:\nLong\ntext."
            )
        );
        // Nothing said of what is empty.
        assert_eq!(
            with_task("Go on", &brief("  ", "")),
            format!("Go on\n\n{HEAD}\nTask #12: Fix save")
        );
        assert_eq!(with_task("", &brief("", "")), brief("", "").block());
    }

    #[test]
    fn a_long_description_is_cut_between_two_characters() {
        // Letters of two bytes, so the cut falls inside one unless moved.
        let long = "é".repeat(MOST_DESCRIPTION);
        let block = brief("", &long).block();
        let told = block
            .split("Description:\n")
            .nth(1)
            .unwrap()
            .split('\n')
            .next()
            .unwrap();
        assert_eq!(told.len(), MOST_DESCRIPTION);
        assert!(block.ends_with("(cut here; the rest is in the task)"));
        let odd = format!("a{}", "é".repeat(MOST_DESCRIPTION));
        let block = brief("", &odd).block();
        assert!(block.contains(&format!(
            "a{}\n(cut",
            "é".repeat((MOST_DESCRIPTION - 1) / 2)
        )));
    }

    #[test]
    fn what_carried_a_block_is_told() {
        assert!(carries_task(&with_task("hello", &brief("s", "d"))));
        assert!(carries_task(&with_task("", &brief("", ""))));
        assert!(!carries_task("hello"));
        assert!(!carries_task(&format!("quoting {HEAD} inline")));
    }

    #[test]
    fn the_block_never_says_what_the_stand_ins_react_to() {
        let block = brief("", "").block().to_lowercase();
        assert!(!block.contains("tool") && !block.contains("slow"));
    }
}
