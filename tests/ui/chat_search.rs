//! Searching what was said: in the conversation shown (Find in Chat,
//! Cmd/Ctrl+F in the assistant) and in every one kept (Search All
//! Chats), and going to a place found.

use norma::app::actions::SearchChats;
use norma::model::agent::Event;

use crate::harness::{Ui, shortcut};

fn said(block: &str, text: &str) -> Event {
    Event::Said {
        block: block.to_string(),
        text: text.to_string(),
    }
}

fn rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.search_rows())
}

pub fn searching_chats() {
    let mut ui = Ui::new("chat-search");
    let root = ui.project();
    let kept = ui.temp.join("chats");
    ui.workspace(|workspace, _, cx| workspace.use_chats(Some(kept.clone()), cx));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // A conversation, kept and closed: it is under History. (Heard, not
    // sent, so it has no title of its own.)
    ui.assistant(|assistant, _, cx| {
        assistant.user_said("Where is the parser?");
        // Long enough to scroll: the place is in the middle.
        let filler = |at: usize| said(&format!("a/{at}"), &"Some words.\n\n".repeat(4));
        let mut events = vec![said("a/0", "Let me look.")];
        events.extend((1..=10).map(filler));
        events.push(said("a/11", "Found it.\nThe parser lives in src/parse.rs."));
        events.extend((12..=22).map(filler));
        events.push(Event::TurnEnded { failure: None });
        assistant.hear(events, cx);
    });
    ui.assistant(|assistant, window, cx| {
        assistant.new_chat(window, cx);
        assistant.close(0, cx);
    });
    ui.wait_until("the first kept", |_| {
        std::fs::read_dir(&kept).is_ok_and(|mut folders| folders.next().is_some())
    });
    // Another, open, about something else.
    ui.assistant(|assistant, _, cx| {
        assistant.user_said("Unrelated words");
        assistant.hear(
            vec![
                said("b/0", "Nothing about it."),
                Event::TurnEnded { failure: None },
            ],
            cx,
        );
    });

    // Search All Chats finds what was said in the kept one, the user's
    // and the model's, by line, with the conversation over them.
    ui.action(SearchChats);
    ui.assistant(|assistant, _, cx| assistant.type_search("PARSER", cx));
    ui.wait_until("the kept one searched", |ui| {
        ui.assistant(|assistant, _, _| assistant.search_settled())
    });
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "# New chat",
            "0: Where is the parser?",
            "12: The parser lives in src/parse.rs.",
        ]
    );
    ui.screenshot("all");

    // This chat: the one shown, which has none of it.
    ui.assistant(|assistant, _, cx| assistant.set_search_all(false, cx));
    assert_eq!(rows(&mut ui).unwrap(), Vec::<String>::new());
    ui.assistant(|assistant, _, cx| assistant.set_search_all(true, cx));
    ui.wait_until("all searched again", |ui| {
        ui.assistant(|assistant, _, _| assistant.search_settled())
            && rows(ui).is_some_and(|rows| rows.len() == 3)
    });

    // Down chooses the second place; Enter opens its conversation again,
    // scrolled to the part it is in, and puts the sheet away.
    ui.key("down");
    ui.key("enter");
    assert_eq!(rows(&mut ui), None);
    ui.wait_until("the kept one opened", |ui| {
        ui.assistant(|assistant, _, _| assistant.transcript())
            .first()
            .is_some_and(|first| first == "me: Where is the parser?")
    });
    ui.draw();
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.scrolled_to_part()),
        Some(12)
    );

    // Cmd/Ctrl+F in the message is Find in Chat: the one shown.
    ui.assistant(|assistant, window, cx| assistant.focus_message(window, cx));
    ui.key(shortcut('f'));
    ui.assistant(|assistant, _, cx| assistant.type_search("looK", cx));
    assert_eq!(rows(&mut ui).unwrap(), ["# New chat", "1: Let me look."]);
    ui.screenshot("this");
    // Escape puts it away.
    ui.key("escape");
    assert_eq!(rows(&mut ui), None);

    // The Chat menu, after Go, with the keys of each item.
    ui.click(241., 14.);
    ui.screenshot("menu");
    ui.key("escape");
}
