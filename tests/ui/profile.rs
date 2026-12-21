//! The profile: PROFILE, the last row of the list of sessions, under
//! Agents, opens a sheet that says how each provider is on this machine.
//! `main.rs` asks the providers' own programs whether they are signed
//! in; the UI test never does, and says it here (`set_signed`).

use norma::{
    model::agent::{
        Provider,
        account::{Account, Signed},
        presence::Presence,
        usage::{Limit, Usage},
    },
    ui::assistant::{
        AGENTS_BOTTOM, AGENTS_BOTTOM_PADDING, AGENTS_HEADING_HEIGHT, ENTRY_LINE_HEIGHT,
        ORCHESTRATION_ENTRY_HEIGHT, PROFILE_ENTRY_HEIGHT, Standing,
    },
};

use crate::harness::Ui;

/// The row of the profile, in a window 560 tall: the last of the list of
/// sessions, over its padding.
const ENTRY: (f32, f32) = (
    60.,
    560. - AGENTS_BOTTOM_PADDING - PROFILE_ENTRY_HEIGHT / 2.,
);

fn is_open(ui: &mut Ui) -> bool {
    ui.assistant(|assistant, _, _| assistant.profile_is_open())
}

/// What each row says: Claude Code's, Codex's, Ollama's.
fn rows(ui: &mut Ui) -> Vec<(Standing, String)> {
    ui.assistant(|assistant, _, _| assistant.profile_rows())
        .into_iter()
        .map(|row| (row.standing, row.status))
        .collect()
}

/// The row opens the sheet and puts it away, and the sheet says how each
/// provider is: signed in and how, signed out, not installed.
pub fn profile_sheet() {
    let mut ui = Ui::as_started("profile");
    assert!(!is_open(&mut ui));
    ui.click(ENTRY.0, ENTRY.1);
    assert!(is_open(&mut ui));
    // Nothing was asked: nothing is known, and nothing is marked.
    assert_eq!(
        rows(&mut ui),
        [
            (Standing::Unknown, "Sign-in not known".to_string()),
            (Standing::Unknown, "Sign-in not known".to_string()),
            (Standing::Unknown, "Not known".to_string()),
        ]
    );
    ui.screenshot("unknown");

    ui.assistant(|assistant, _, cx| {
        assistant.set_signed(
            Provider::Claude,
            Signed::In(Account {
                how: Some("Claude account".to_string()),
                who: Some("zoë@example.com".to_string()),
                plan: Some("team".to_string()),
            }),
            cx,
        );
        assistant.set_signed(Provider::Codex, Signed::Out, cx);
        assistant.set_presence(Provider::Ollama, Presence::Missing, cx);
    });
    assert_eq!(
        rows(&mut ui),
        [
            (
                Standing::Good,
                "Signed in · zoë@example.com · Claude account · team".to_string()
            ),
            (Standing::Out, "Signed out".to_string()),
            (Standing::Missing, "Not running".to_string()),
        ]
    );
    ui.screenshot("known");

    // The limits each provider says, under its row; why there are none.
    let limit = |label: &str, used_percent, resets: &str| Limit {
        label: label.to_string(),
        used_percent,
        resets: Some(resets.to_string()),
        resets_at: None,
    };
    ui.assistant(|assistant, _, cx| {
        assistant.set_usage(
            Provider::Claude,
            Usage::Known(vec![
                limit("Current session", 5, "Dec 21 at 7:20pm (Europe/Copenhagen)"),
                limit(
                    "Current week (all models)",
                    80,
                    "Dec 25 at 4am (Europe/Copenhagen)",
                ),
                limit(
                    "Current week (Fable)",
                    95,
                    "Dec 25 at 4am (Europe/Copenhagen)",
                ),
            ]),
            cx,
        );
        assistant.set_usage(
            Provider::Codex,
            Usage::Unavailable("Not signed in.".to_string()),
            cx,
        );
    });
    let limits = ui.assistant(|assistant, _, _| assistant.profile_rows());
    assert_eq!(
        limits[0]
            .limits
            .iter()
            .map(|limit| limit.used_percent)
            .collect::<Vec<_>>(),
        [5, 80, 95]
    );
    assert_eq!(
        limits[1].limits_note.as_deref(),
        Some("Limits: Not signed in.")
    );
    assert!(limits[2].limits.is_empty() && limits[2].limits_note.is_none());
    ui.screenshot("limits");
    // Signed out is not missing: Codex is still a provider.
    assert!(ui.assistant(|assistant, _, _| assistant.signed_out(Provider::Codex)));
    assert!(!ui.assistant(|assistant, _, _| assistant.no_provider()));

    // Escape puts it away, and the row does too.
    ui.key("escape");
    assert!(!is_open(&mut ui));
    ui.click(ENTRY.0, ENTRY.1);
    assert!(is_open(&mut ui));
    ui.click(ENTRY.0, ENTRY.1);
    assert!(!is_open(&mut ui));

    // With no provider set up the row still opens it: it says so.
    ui.assistant(|assistant, _, cx| {
        for provider in [Provider::Claude, Provider::Codex] {
            assistant.set_presence(provider, Presence::Missing, cx);
        }
    });
    assert!(ui.assistant(|assistant, _, _| assistant.no_provider()));
    ui.click(ENTRY.0, ENTRY.1);
    assert!(is_open(&mut ui));
    assert_eq!(
        rows(&mut ui),
        [
            (Standing::Missing, "Not installed".to_string()),
            (Standing::Missing, "Not installed".to_string()),
            (Standing::Missing, "Not running".to_string()),
        ]
    );
    ui.screenshot("none");
}

/// The height of the window of the next scenario.
const HEIGHT: f32 = 800.;

/// The sheets and the welcome follow the size of the conversation's text,
/// the code font's: at a large one the main text is drawn larger, the
/// smaller texts keep their distance from it and the rows grow with it.
/// Look at the pictures for clipping (`NORMA_SCREENSHOTS`).
pub fn sheets_follow_the_font_size() {
    let mut ui = Ui::as_started_in("sheet-sizes", 1400., HEIGHT);
    ui.workspace(|workspace, _, cx| workspace.set_font_size(20, cx));
    ui.screenshot("welcome-20");

    // ORCHESTRATION is the row above PROFILE: Agents' heading and a line
    // are between.
    ui.click(
        60.,
        HEIGHT
            - AGENTS_BOTTOM
            - AGENTS_HEADING_HEIGHT
            - ENTRY_LINE_HEIGHT
            - ORCHESTRATION_ENTRY_HEIGHT / 2.,
    );
    assert!(ui.assistant(|assistant, _, _| assistant.orchestration_rows().is_some()));
    ui.screenshot("orchestration-20");

    ui.click(
        ENTRY.0,
        HEIGHT - AGENTS_BOTTOM_PADDING - PROFILE_ENTRY_HEIGHT / 2.,
    );
    assert!(is_open(&mut ui));
    ui.screenshot("profile-20");

    ui.workspace(|workspace, _, cx| workspace.set_font_size(13, cx));
    ui.screenshot("profile-13");
}
