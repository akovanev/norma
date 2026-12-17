//! A conversation with the assistant written out to be kept or handed
//! on: as Markdown, and as a PDF. Only what was asked and what was
//! answered, a turn each; the tools used on the way are not in it.
//!
//! The answers are Markdown already and go into the `.md` as they were
//! written. For the PDF they are read by `markdown.rs` and laid out on
//! pages here (`chat_export/layout.rs`), in the system's own fonts, of
//! which only the letters used are put into the file
//! (`chat_export/fonts.rs`). Whatever the text, an answer, not a panic.

mod file;
mod fonts;
mod layout;
#[cfg(test)]
mod tests;

pub use fonts::Fonts;

/// What one side said in its turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    /// The user said it; or else the model.
    pub mine: bool,
    pub text: String,
}

impl Turn {
    /// What stands over the turn.
    fn label(&self) -> &'static str {
        if self.mine { "You" } else { "Assistant" }
    }
}

/// The name of a file for a conversation called `title`, ending in
/// `extension`: without what a file's name can't have, and not long.
/// With no dot but the last: the save panel of macOS is known to hand
/// back a name of several without its end, which would be another file
/// than the one that was asked about.
pub fn file_name(title: &str, extension: &str) -> String {
    let mut name = String::new();
    for ch in title.chars() {
        let ch = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '.' => ' ',
            ch if ch.is_control() => ' ',
            ch => ch,
        };
        // One space between words, none in front.
        if ch == ' ' && (name.is_empty() || name.ends_with(' ')) {
            continue;
        }
        if name.chars().count() >= 60 {
            break;
        }
        name.push(ch);
    }
    let name = name.trim_matches(' ');
    let name = if name.is_empty() {
        "Conversation"
    } else {
        name
    };
    format!("{name}.{extension}")
}

/// The conversation as Markdown: its title, then each turn under a line
/// across and a heading that says whose it is.
pub fn markdown(title: &str, turns: &[Turn]) -> String {
    let mut out = String::new();
    out.push_str("# ");
    // A title is one line.
    out.extend(
        title
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch }),
    );
    out.push('\n');
    for turn in turns {
        out.push_str("\n---\n\n## ");
        out.push_str(turn.label());
        out.push_str("\n\n");
        let text = turn.text.trim_matches('\n');
        out.push_str(text);
        out.push('\n');
        // An answer stopped inside a block of code would take the next
        // turn into the block.
        if let Some(fence) = open_fence(text) {
            out.push_str(&fence);
            out.push('\n');
        }
    }
    out
}

/// The fence that would close the block of code `text` ends inside.
fn open_fence(text: &str) -> Option<String> {
    let mut open: Option<(char, usize)> = None;
    for line in text.lines() {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let rest = &line[indent..];
        let Some(mark) = rest.chars().next().filter(|ch| matches!(ch, '`' | '~')) else {
            continue;
        };
        let count = rest.chars().take_while(|ch| *ch == mark).count();
        if indent > 3 || count < 3 {
            continue;
        }
        // The marks are one byte each.
        let after = &rest[count..];
        match open {
            None => {
                // A fence of backticks names no language with one in it.
                if mark != '`' || !after.contains('`') {
                    open = Some((mark, count));
                }
            }
            Some((with, least)) => {
                if mark == with && count >= least && after.trim().is_empty() {
                    open = None;
                }
            }
        }
    }
    open.map(|(mark, count)| mark.to_string().repeat(count))
}

/// The conversation as a PDF, in the system's fonts. Blocking: the
/// fonts are read from disk.
pub fn pdf(title: &str, turns: &[Turn]) -> Vec<u8> {
    pdf_with(title, turns, &Fonts::for_text(title, turns))
}

/// The conversation as a PDF in `fonts`.
pub fn pdf_with(title: &str, turns: &[Turn], fonts: &Fonts) -> Vec<u8> {
    layout::document(title, turns, fonts, true)
}
