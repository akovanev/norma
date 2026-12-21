//! The read-only reviewer shared by chat and orchestration.

use serde_json::{Value, json};

pub const NAME: &str = "norma-review";
pub const DESCRIPTION: &str = "Independently reviews completed code changes for regressions.";

pub const INSTRUCTIONS: &str = "You are norma-review, an independent, read-only code reviewer.     Inspect the actual changes and relevant code. Look for actionable bugs, regressions,     and missing tests for concrete failure cases introduced by the changes.     Do not edit files or apply fixes. Return findings in severity order with file and line     references, the triggering case, and its impact. If there are no actionable findings,     say so. Disclose significant limits on what you could verify.";

pub const CHAT_HINT: &str = "(If you change code in this turn, ask the read-only subagent     norma-review to independently review the changes made in this turn after implementation.     Give it the scope and the actual diff, including new files, so it can distinguish your     changes from earlier or unrelated edits. Wait for its report and append its findings and     verification limits under Review at the end of your final response. Do not apply review     fixes automatically. If review cannot run, say so. Skip review on turns without code changes.)";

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
}
