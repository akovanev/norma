//! A command typed to the assistant (`/usage`, `/advisor opus`): whether
//! one is being typed at the start of a message, which of those the
//! provider takes it could be, best first, and the message with the one
//! chosen put in its place.
//!
//! A command of Claude Code's is sent as the message is, as it was typed:
//! the provider reads it. Codex runs no command it is sent (its own
//! terminal does them), so those offered for it ([`codex`]) are Norma's
//! own, carried out by the panel with nothing sent. Nothing here runs one.

use std::ops::Range;

use crate::{agent::Command, fuzzy};

/// The name being typed after a slash at the start of `text`, with where
/// the slash and the name are in it, while `caret` is in that name: the
/// text starts with `/`, and nothing but the name is between them.
pub fn typed(text: &str, caret: usize) -> Option<(&str, Range<usize>)> {
    let rest = text.strip_prefix('/')?;
    let end = 1 + rest.find(char::is_whitespace).unwrap_or(rest.len());
    (1..=end).contains(&caret).then(|| (&text[1..end], 0..end))
}

/// The commands offered to a conversation with Codex: each carried out
/// by Norma itself, with no turn and nothing spent. Only those Norma can
/// do honestly; anything else typed after a slash is sent as it is.
pub fn codex() -> Vec<Command> {
    [
        ("mcp", "Show Codex's MCP servers"),
        ("new", "Start a new conversation"),
        ("status", "Show the model, account and limits"),
    ]
    .into_iter()
    .map(|(name, note)| Command {
        name: name.to_string(),
        aliases: Vec::new(),
        note: note.to_string(),
        hint: String::new(),
    })
    .collect()
}

/// Which of `commands` `text` is, as a whole message: a slash and one of
/// its names, nothing else.
pub fn command_in<'a>(commands: &'a [Command], text: &str) -> Option<&'a Command> {
    let name = text.trim().strip_prefix('/')?;
    commands.iter().find(|command| names(command, name))
}

/// How well `name` is matched by `typed`: lower is better.
fn rank(typed: &str, name: &str) -> Option<(u8, i32)> {
    let (typed, name) = (typed.to_lowercase(), name.to_lowercase());
    if name == typed {
        return Some((0, 0));
    }
    if name.starts_with(&typed) {
        return Some((1, 0));
    }
    // After a plugin's name (`neon:auth`), or inside a name
    // (`code-review`).
    if name
        .split([':', '-', '_'])
        .skip(1)
        .any(|part| part.starts_with(&typed))
    {
        return Some((2, 0));
    }
    fuzzy::matches(&typed, &name, 0).map(|found| (3, -found.score))
}

/// The commands `typed` could be the start of, by name or by another of
/// theirs, best first: the one named so, those whose name starts so, then
/// those with a part that does, then those with its letters in order. All
/// of them, by name, for nothing typed.
pub fn matching<'a>(commands: &'a [Command], typed: &str) -> Vec<&'a Command> {
    let mut found: Vec<((u8, i32), &Command)> = commands
        .iter()
        .filter_map(|command| {
            let best = std::iter::once(&command.name)
                .chain(&command.aliases)
                .filter_map(|name| rank(typed, name))
                .min()?;
            Some((best, command))
        })
        .collect();
    found.sort_by(|(one, a), (other, b)| one.cmp(other).then_with(|| a.name.cmp(&b.name)));
    found.into_iter().map(|(_, command)| command).collect()
}

/// Whether `typed` is what `command` is called, by its name or another.
pub fn names(command: &Command, typed: &str) -> bool {
    std::iter::once(&command.name)
        .chain(&command.aliases)
        .any(|name| name.eq_ignore_ascii_case(typed))
}

/// `text`, with the command being typed (`at`, as [`typed`] says) made
/// `command`, and a space after it; and where the caret goes, after that
/// space. A name that is already one of the command's stays as it was
/// typed.
pub fn complete(text: &str, at: Range<usize>, command: &Command) -> (String, usize) {
    let typed = &text[at.start + 1..at.end];
    let name = if names(command, typed) {
        typed
    } else {
        &command.name
    };
    let rest = &text[at.end..];
    let space = if rest.starts_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    let completed = format!("{}/{name}{space}{rest}", &text[..at.start]);
    let caret = at.start + 1 + name.len() + 1;
    (completed, caret)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str, aliases: &[&str], hint: &str) -> Command {
        Command {
            name: name.to_string(),
            aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
            note: String::new(),
            hint: hint.to_string(),
        }
    }

    fn commands() -> Vec<Command> {
        vec![
            command("usage", &["cost", "stats"], ""),
            command("advisor", &[], "[fable|opus|sonnet|off]"),
            command(
                "compact",
                &[],
                "<optional custom summarization instructions>",
            ),
            command("code-review", &["review"], "[low|medium|high]"),
            command("context", &[], ""),
            command("neon:neon-auth", &["neon-auth"], ""),
        ]
    }

    fn names_of(found: Vec<&Command>) -> Vec<&str> {
        found.iter().map(|command| command.name.as_str()).collect()
    }

    #[test]
    fn a_command_is_typed_at_the_start_while_the_caret_is_in_its_name() {
        assert_eq!(typed("/", 1), Some(("", 0..1)));
        assert_eq!(typed("/co", 3), Some(("co", 0..3)));
        assert_eq!(typed("/co", 2), Some(("co", 0..3)));
        assert_eq!(typed("/advisor opus", 8), Some(("advisor", 0..8)));
        // Past the name, before the slash, or no slash at the start.
        assert_eq!(typed("/advisor opus", 9), None);
        assert_eq!(typed("/co", 0), None);
        assert_eq!(typed(" /co", 4), None);
        assert_eq!(typed("say /co", 7), None);
        assert_eq!(typed("", 0), None);
        assert_eq!(typed("/co\nmore", 3), Some(("co", 0..3)));
        // Letters of several bytes.
        assert_eq!(typed("/né x", 4), Some(("né", 0..4)));
    }

    #[test]
    fn the_command_named_so_comes_first_then_those_it_starts() {
        let all = commands();
        assert_eq!(
            names_of(matching(&all, "co")),
            ["code-review", "compact", "context", "usage",]
        );
        // An alias names its command, which is listed once.
        assert_eq!(names_of(matching(&all, "cost"))[0], "usage");
        assert_eq!(names_of(matching(&all, "COST"))[0], "usage");
        // A part of a name.
        assert_eq!(names_of(matching(&all, "auth")), ["neon:neon-auth"]);
        assert_eq!(names_of(matching(&all, "review")), ["code-review"]);
        // Letters in order.
        assert_eq!(names_of(matching(&all, "adv")), ["advisor"]);
        assert_eq!(names_of(matching(&all, "avsr")), ["advisor"]);
        assert!(matching(&all, "usr/bin").is_empty());
        // Nothing typed: all of them, by name.
        assert_eq!(
            names_of(matching(&all, "")),
            [
                "advisor",
                "code-review",
                "compact",
                "context",
                "neon:neon-auth",
                "usage",
            ]
        );
    }

    #[test]
    fn codexs_commands_are_named_whole() {
        let all = codex();
        assert_eq!(names_of(matching(&all, "")), ["mcp", "new", "status"]);
        assert_eq!(names_of(matching(&all, "st")), ["status"]);
        assert_eq!(
            command_in(&all, " /status ").map(|one| one.name.as_str()),
            Some("status")
        );
        assert_eq!(
            command_in(&all, "/STATUS").map(|one| one.name.as_str()),
            Some("status")
        );
        for text in ["/status now", "status", "/stat", "/", "", "/né"] {
            assert!(command_in(&all, text).is_none(), "{text:?}");
        }
        assert!(all.iter().all(|command| command.hint.is_empty()));
    }

    #[test]
    fn completing_puts_the_name_and_a_space_and_keeps_the_rest() {
        let all = commands();
        let advisor = &all[1];
        assert_eq!(complete("/adv", 0..4, advisor), ("/advisor ".into(), 9));
        assert_eq!(
            complete("/adv opus", 0..4, advisor),
            ("/advisor opus".into(), 9)
        );
        // An alias stays as typed.
        assert_eq!(complete("/cost", 0..5, &all[0]), ("/cost ".into(), 6));
        assert!(names(&all[0], "Cost"));
        assert!(!names(&all[0], "cos"));
    }
}
