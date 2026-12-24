//! Setup: one row at the bottom of the list of sessions, under Agents,
//! that opens a popup over the window with a list of sections at its left
//! (MCP Servers, Orchestration, Profile) and the sheet of the one shown at
//! its right. Another conversation shown leaves it open; Escape, a click
//! on the cover around it and the row put it away.

use norma::{
    app::actions::ToggleTerminal,
    model::agent::Event,
    ui::assistant::{
        AGENTS_BOTTOM_PADDING, SETUP_ENTRY_HEIGHT, SetupSection, setup_content,
        setup_section_center,
    },
};

use crate::{
    assistant::said,
    harness::{Ui, WINDOW_HEIGHT, WINDOW_WIDTH},
};

/// The window of [`Ui::new`] and [`Ui::as_started`].
pub(crate) const WINDOW: (f32, f32) = (WINDOW_WIDTH, WINDOW_HEIGHT);

/// The row of Setup in a window `height` tall: the last of the list of
/// sessions, over its padding.
pub(crate) fn row(height: f32) -> (f32, f32) {
    (
        60.,
        height - AGENTS_BOTTOM_PADDING - SETUP_ENTRY_HEIGHT / 2.,
    )
}

/// Where the sheet of the section shown is drawn: left, top, right and
/// bottom.
pub(crate) fn sheet(window: (f32, f32)) -> (f32, f32, f32, f32) {
    setup_content(window)
}

pub(crate) fn section(ui: &mut Ui) -> Option<SetupSection> {
    ui.assistant(|assistant, _, _| assistant.setup_section())
}

/// Opens Setup on `section` with clicks, the list of sessions shown: the
/// row, if it is not open, then the section in its list.
pub(crate) fn open(ui: &mut Ui, section_wanted: SetupSection, window: (f32, f32)) {
    if section(ui).is_none() {
        let (x, y) = row(window.1);
        ui.click(x, y);
    }
    if section(ui) != Some(section_wanted) {
        let (x, y) = setup_section_center(section_wanted, window);
        ui.click(x, y);
    }
    assert_eq!(section(ui), Some(section_wanted));
}

pub fn popup() {
    let mut ui = Ui::as_started("setup");
    assert_eq!(section(&mut ui), None);
    // One row says how many providers are set up: Claude Code and Ollama,
    // not known not to be in the test; Codex is not listed without a
    // stand-in.
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.setup_status()),
        "2 providers"
    );
    ui.screenshot("the-row");

    // The row opens it on the first section, the servers.
    let (x, y) = row(WINDOW.1);
    ui.click(x, y);
    assert_eq!(section(&mut ui), Some(SetupSection::Servers));
    assert!(ui.assistant(|assistant, _, _| assistant.servers_rows().is_some()));
    ui.screenshot("servers");

    // Each section is shown by a click in the list, one at a time.
    let (x, y) = setup_section_center(SetupSection::Orchestration, WINDOW);
    ui.click(x, y);
    assert_eq!(section(&mut ui), Some(SetupSection::Orchestration));
    assert!(ui.assistant(|assistant, _, _| assistant.orchestration_rows().is_some()));
    assert!(ui.assistant(|assistant, _, _| assistant.servers_rows().is_none()));
    ui.screenshot("orchestration");
    let (x, y) = setup_section_center(SetupSection::Profile, WINDOW);
    ui.click(x, y);
    assert_eq!(section(&mut ui), Some(SetupSection::Profile));
    assert!(ui.assistant(|assistant, _, _| assistant.profile_is_open()));
    assert!(ui.assistant(|assistant, _, _| assistant.orchestration_rows().is_none()));
    ui.screenshot("profile");

    // Another conversation shown leaves it as it is, and the keyboard in
    // it. (A new chat over one in which nothing was said is the same one,
    // so something is said first.)
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![said("s-1", "Hello."), Event::TurnEnded { failure: None }],
            cx,
        );
    });
    let before = ui.assistant(|assistant, _, _| assistant.titles().len());
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.draw();
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.titles().len()),
        before + 1
    );
    assert_eq!(section(&mut ui), Some(SetupSection::Profile));
    assert!(ui.assistant(|assistant, window, _| assistant.profile_focused(window)));

    // So does the terminal taking the keyboard: it is given back.
    ui.action(ToggleTerminal);
    ui.draw();
    assert_eq!(section(&mut ui), Some(SetupSection::Profile));
    assert!(ui.assistant(|assistant, window, _| assistant.profile_focused(window)));

    // Escape puts it away, and the keyboard is the message's.
    ui.key("escape");
    assert_eq!(section(&mut ui), None);
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));

    // The row opens it again on the section shown last; a click on the
    // cover around it puts it away.
    let (x, y) = row(WINDOW.1);
    ui.click(x, y);
    assert_eq!(section(&mut ui), Some(SetupSection::Profile));
    let (left, top, _, _) = sheet(WINDOW);
    ui.click(left / 4., top + 100.);
    assert_eq!(section(&mut ui), None);

    // A click on the row, under the cover, puts it away too.
    open(&mut ui, SetupSection::Servers, WINDOW);
    let (x, y) = row(WINDOW.1);
    ui.click(x, y);
    assert_eq!(section(&mut ui), None);
}
