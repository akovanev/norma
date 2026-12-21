//! The read-only reviewer shared by chat and orchestration.

use serde_json::{Value, json};

pub const NAME: &str = "norma-review";
pub const DESCRIPTION: &str = "Independently reviews completed code changes for regressions.";

pub const INSTRUCTIONS: &str = "You are norma-review, an independent, read-only code reviewer.     Inspect the actual changes and relevant code. Look for actionable bugs, regressions,     and missing tests for concrete failure cases introduced by the changes.     Do not edit files or apply fixes. Return findings in severity order with file and line     references, the triggering case, and its impact. If there are no actionable findings,     say so. Disclose significant limits on what you could verify.";

pub const CHAT_HINT: &str = "(If you change code in this turn, ask the read-only subagent     norma-review to independently review the changes made in this turn after implementation.     Give it the scope and the actual diff, including new files, so it can distinguish your     changes from earlier or unrelated edits. Wait for its report and append its findings and     verification limits under Review at the end of your final response. Do not apply review     fixes automatically. If review cannot run, say so. Skip review on turns without code changes.)";

/// The header of the table a run's review is written in.
pub const TABLE_HEADER: &str =
    "| # | Severity | Location | Finding | Impact |\n|---|---|---|---|---|";

/// What a run's reviewer is told about how to write its report, after
/// `INSTRUCTIONS`.
pub const TABLE_INSTRUCTIONS: &str = "Answer with exactly one Markdown table under this header:\n\n\
| # | Severity | Location | Finding | Impact |\n\
|---|---|---|---|---|\n\n\
Write one row per actionable finding, in severity order. Severity is one of: critical, high, \
medium, low. Location is `path:line`. Finding includes the triggering case. Impact says what \
goes wrong. Put notes on what you could not verify under the table as plain text. With no \
findings, write a single row: `| — | none | — | No actionable findings. | — |`.";

/// A table of one row that only says `text`, in place of findings.
pub fn status_table(text: &str) -> String {
    let text = text
        .replace('|', "\\|")
        .replace("\r\n", " ")
        .replace(['\n', '\r'], " ");
    format!("{TABLE_HEADER}\n| — | — | — | {text} | — |")
}

/// How many findings the last table of `report` that has a Severity
/// column lists: its rows whose severity is not `none`, `—`, `-` or
/// empty. None when there is no such table.
pub fn findings(report: &str) -> Option<usize> {
    let mut found = None;
    let mut block: Vec<&str> = Vec::new();
    for line in report.lines().chain(std::iter::once("")) {
        if line.trim_start().starts_with('|') {
            block.push(line);
        } else {
            if let Some(count) = count_in(&block) {
                found = Some(count);
            }
            block.clear();
        }
    }
    found
}

/// The findings of one table (a run of lines that start with `|`), if its
/// header has a Severity cell and a separator row follows.
fn count_in(block: &[&str]) -> Option<usize> {
    let [header, separator, body @ ..] = block else {
        return None;
    };
    let at = cells(header).iter().position(|cell| {
        cell.trim_matches(['*', '`', ' '])
            .eq_ignore_ascii_case("severity")
    })?;
    let separator = cells(separator);
    if separator.is_empty()
        || !separator
            .iter()
            .all(|cell| !cell.is_empty() && cell.chars().all(|c| c == '-' || c == ':' || c == ' '))
    {
        return None;
    }
    Some(
        body.iter()
            .filter(|row| {
                let cells = cells(row);
                let severity = cells.get(at).map_or(String::new(), |cell| {
                    cell.trim_matches(['*', '`', ' ']).to_lowercase()
                });
                !matches!(severity.as_str(), "" | "none" | "—" | "-")
            })
            .count(),
    )
}

/// The cells of a table row, trimmed, with `\|` left inside a cell.
fn cells(row: &str) -> Vec<String> {
    let row = row.trim();
    let mut cells = vec![String::new()];
    let mut chars = row.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                cells.last_mut().unwrap().push_str("\\|");
            }
            '|' => cells.push(String::new()),
            c => cells.last_mut().unwrap().push(c),
        }
    }
    // The bars at the ends make an empty cell on each side.
    if row.starts_with('|') {
        cells.remove(0);
    }
    if row.ends_with('|') && !row.ends_with("\\|") {
        cells.pop();
    }
    cells.iter().map(|cell| cell.trim().to_string()).collect()
}

pub(crate) fn claude_agents(existing: Option<&str>) -> String {
    let mut agents = existing
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    // Explicit review keeps the selected model, but always enforces the
    // read-only definition, even when other agents were supplied.
    let model = agents
        .get(NAME)
        .and_then(|agent| agent["model"].as_str())
        .unwrap_or("inherit");
    agents.insert(
        NAME.into(),
        json!({
            "description": DESCRIPTION,
            "prompt": INSTRUCTIONS,
            "model": model,
            "tools": ["Read", "Grep", "Glob"],
        }),
    );
    Value::Object(agents).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_review_preserves_the_model_and_only_allows_read_tools() {
        for (existing, model) in [
            (None, "inherit"),
            (
                Some(r#"{"norma-review":{"model":"sonnet","tools":["Edit"]}}"#),
                "sonnet",
            ),
        ] {
            let agents: Value = serde_json::from_str(&claude_agents(existing)).unwrap();
            assert_eq!(agents[NAME]["model"], model);
            assert_eq!(agents[NAME]["tools"], json!(["Read", "Grep", "Glob"]));
        }
    }

    const REPORT: &str = "Reviewed the patch.\n\n\
| # | Severity | Location | Finding | Impact |\n\
|---|---|---|---|---|\n\
| 1 | high | src/Ж.rs:12 | A \\| B panics on 😀 input. | Crash. |\n\
| 2 | Low | src/a.rs:3 | Typo in message. | None. |\n\n\
Could not verify Windows. Ж😀";

    #[test]
    fn findings_counts_the_rows_of_the_table() {
        assert_eq!(findings(REPORT), Some(2));
        let none = format!("{TABLE_HEADER}\n| — | none | — | No actionable findings. | — |");
        assert_eq!(findings(&none), Some(0));
        assert_eq!(findings(&status_table("Nothing changed.")), Some(0));
        assert_eq!(findings("No table here, only Ж words."), None);
        assert_eq!(findings("| a | b |\n|---|---|\n| 1 | 2 |"), None);
        assert_eq!(findings(""), None);
    }

    #[test]
    fn the_last_table_with_severity_counts() {
        let text = format!(
            "{REPORT}\n\n{}\n| 1 | critical | x:1 | y | z |",
            TABLE_HEADER
        );
        assert_eq!(findings(&text), Some(1));
    }

    #[test]
    fn a_status_table_escapes_bars_and_newlines() {
        let table = status_table("a | b\nc");
        assert!(table.ends_with("| — | — | — | a \\| b c | — |"), "{table}");
        assert!(table.starts_with(TABLE_HEADER));
    }

    #[test]
    fn every_start_of_a_report_is_read() {
        for (at, _) in REPORT.char_indices().chain([(REPORT.len(), ' ')]) {
            let _ = findings(&REPORT[..at]);
            let _ = status_table(&REPORT[..at]);
        }
        assert_eq!(findings(&REPORT[..REPORT.find("| 2").unwrap()]), Some(1));
    }
}
