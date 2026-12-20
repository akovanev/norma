//! Searching what was said: in the conversation shown (Find in Chat,
//! Cmd/Ctrl+F in the assistant) and in every one kept (Search All
//! Chats), in a panel at the top of the conversation, and going to a
//! place found, whose words are then selected.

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

fn settled(ui: &mut Ui) {
    ui.wait_until("the search answered", |ui| {
        ui.assistant(|assistant, _, _| assistant.search_settled())
    });
}

/// Clicks the row `row` of what was found, `clicks` times.
fn click_row(ui: &mut Ui, row: usize, clicks: usize) {
    ui.draw();
    let (x, y) = ui
        .assistant(|assistant, _, _| assistant.search_row_at(row))
        .expect("the list is drawn");
    if clicks == 2 {
        ui.double_click(x, y);
    } else {
        ui.click(x, y);
    }
}

fn selected_said(ui: &mut Ui) -> String {
    ui.assistant(|assistant, _, _| assistant.selected_said())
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
        events.push(said(
            "a/11",
            "Found it.\nThe **parser** lives in `src/parse.rs`, the Parser's home.",
        ));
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

    // Search All Chats from a conversation in which nothing was said: the
    // panel is over the welcome, the message under it.
    ui.action(SearchChats);
    ui.assistant(|assistant, _, cx| assistant.type_search("PARSER", cx));
    settled(&mut ui);
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "# New chat",
            "0: Where is the parser?",
            "12: The **parser** lives in `src/parse.rs`, the Parser's…",
            "12: …**parser** lives in `src/parse.rs`, the Parser's home.",
        ]
    );
    ui.screenshot("welcome");

    // A click on a place opens its conversation again, in the tab of the
    // one with nothing said; the panel stays, as it was, with the
    // keyboard, and what the user said is selected there.
    click_row(&mut ui, 1, 1);
    ui.wait_until("the kept one opened", |ui| {
        ui.assistant(|assistant, _, _| assistant.transcript())
            .first()
            .is_some_and(|first| first == "me: Where is the parser?")
    });
    ui.draw();
    assert_eq!(rows(&mut ui).unwrap().len(), 4);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.titles()),
        ["New chat"]
    );
    assert_eq!(selected_said(&mut ui), "parser");
    assert!(ui.assistant(|assistant, window, _| assistant.search_has_keyboard(window)));

    // A place in an answer: the conversation under the panel is scrolled
    // to it, and the words are selected as they are drawn (the marks of
    // Markdown left out): the second there is the second selected.
    click_row(&mut ui, 3, 1);
    ui.draw();
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.scrolled_to_part()),
        Some(12)
    );
    assert_eq!(selected_said(&mut ui), "Parser");
    assert!(
        ui.assistant(|assistant, _, _| assistant.parts_in_view())
            .contains(&12),
        "the conversation is drawn under the panel"
    );
    ui.screenshot("gone");
    // A double click goes there too, once: no other tab, the same words.
    click_row(&mut ui, 2, 2);
    ui.draw();
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.titles()),
        ["New chat"]
    );
    assert_eq!(selected_said(&mut ui), "parser");
    assert_eq!(rows(&mut ui).unwrap().len(), 4);
    assert!(ui.assistant(|assistant, window, _| assistant.search_has_keyboard(window)));

    // Copy in the field, with nothing selected there, takes the words
    // selected in the conversation.
    ui.clear_clipboard();
    ui.key(shortcut('c'));
    assert_eq!(ui.clipboard().as_deref(), Some("parser"));

    // The field selects as the find bar's does: a double click takes the
    // word, and what is typed then takes its place.
    ui.draw();
    let (x, y) = ui.assistant(|assistant, _, _| {
        (
            assistant.search_text_x(2).unwrap(),
            assistant.search_field_y().unwrap(),
        )
    });
    ui.double_click(x, y);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.search_field()),
        Some(("PARSER".to_string(), "PARSER".to_string()))
    );
    ui.screenshot("word");
    // Copy now takes what is selected in the field.
    ui.key(shortcut('c'));
    assert_eq!(ui.clipboard().as_deref(), Some("PARSER"));
    ui.key("l");
    ui.key("o");
    ui.key("o");
    ui.key("k");
    settled(&mut ui);
    assert_eq!(rows(&mut ui).unwrap(), ["# New chat", "1: Let me look."]);
    // Shift and the arrows select.
    ui.key("shift-left");
    ui.key("shift-left");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.search_field()),
        Some(("look".to_string(), "ok".to_string()))
    );
    // Many places: the list is cut to about 40% of the panel and scrolls
    // inside, the conversation still drawn under it.
    ui.key(shortcut('a'));
    ui.assistant(|assistant, _, cx| assistant.type_search("words", cx));
    settled(&mut ui);
    assert!(rows(&mut ui).unwrap().len() > 40);
    ui.draw();
    ui.screenshot("many");
    // The window is 560 tall: the list ends well above the middle.
    let (_, row_y) = ui
        .assistant(|assistant, _, _| assistant.search_row_at(9))
        .unwrap();
    assert!(row_y > 280., "the list scrolls inside: {row_y}");
    assert!(
        !ui.assistant(|assistant, _, _| assistant.parts_in_view())
            .is_empty()
    );
    ui.key(shortcut('a'));
    ui.assistant(|assistant, _, cx| assistant.type_search("look", cx));
    settled(&mut ui);

    // Escape puts it away, and the keys go back to the message.
    ui.key("escape");
    assert_eq!(rows(&mut ui), None);
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));

    // Cmd/Ctrl+F in the message is Find in Chat: the one shown.
    ui.key(shortcut('f'));
    ui.assistant(|assistant, _, cx| assistant.type_search("looK", cx));
    assert_eq!(rows(&mut ui).unwrap(), ["# New chat", "1: Let me look."]);
    ui.screenshot("this");
    // Another conversation, about something else: This chat searches the
    // one shown, which has none of it, and All chats finds it in the
    // other, open now.
    ui.key("escape");
    ui.assistant(|assistant, window, cx| {
        assistant.new_chat(window, cx);
        assistant.user_said("Unrelated words");
        assistant.hear(
            vec![
                said("b/0", "Nothing about it."),
                Event::TurnEnded { failure: None },
            ],
            cx,
        );
    });
    ui.key(shortcut('f'));
    ui.assistant(|assistant, _, cx| assistant.type_search("look", cx));
    assert_eq!(rows(&mut ui).unwrap(), Vec::<String>::new());
    ui.assistant(|assistant, _, cx| assistant.set_search_all(true, cx));
    settled(&mut ui);
    assert_eq!(rows(&mut ui).unwrap(), ["# New chat", "1: Let me look."]);
    // Enter goes to the place chosen, in the other tab.
    ui.key("enter");
    ui.draw();
    assert_eq!(selected_said(&mut ui), "look");
    assert_eq!(rows(&mut ui).unwrap().len(), 2);
    ui.key("escape");
    assert_eq!(rows(&mut ui), None);

    // The Chat menu, after Go, with the keys of each item.
    ui.click(241., 14.);
    ui.screenshot("menu");
    ui.key("escape");
}
