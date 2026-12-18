//! Zooming the text in and out: the keys, the menu's actions, Cmd/Ctrl
//! and the wheel, the percentage shown, and clicks on the zoomed text;
//! previews and the assistant's conversation zoomed with it; and the
//! assistant shown as the app starts.

use crate::harness::EDITOR_RIGHT;
use std::fs;

use gpui::{Modifiers, ScrollDelta, point, px};
use norma::{
    app::actions::{
        OpenPreviewToSide, ResetZoom, ShowChatHistory, ToggleAssistant, ZoomIn, ZoomOut,
    },
    model::agent::{Asks, Event, Tool},
    ui::{
        editor::{ZOOM_LABEL_MARGIN, ZOOM_NOTE_TIME},
        layout,
    },
};

use crate::harness::{EDITOR_LEFT, Ui, line_y};

/// The keys that zoom, where the main modifier is.
fn keys(key: &str) -> &'static str {
    let mac = cfg!(target_os = "macos");
    match (key, mac) {
        ("in", true) => "cmd-=",
        ("in", false) => "ctrl-=",
        ("plus", true) => "cmd-+",
        ("plus", false) => "ctrl-+",
        ("out", true) => "cmd--",
        ("out", false) => "ctrl--",
        ("reset", true) => "cmd-0",
        ("reset", false) => "ctrl-0",
        ("find", true) => "cmd-f",
        ("find", false) => "ctrl-f",
        ("k", true) => "cmd-k",
        ("k", false) => "ctrl-k",
        _ => unreachable!(),
    }
}

/// The main modifier, held with the wheel.
fn main_modifier() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers {
            platform: true,
            ..Default::default()
        }
    } else {
        Modifiers {
            control: true,
            ..Default::default()
        }
    }
}

pub fn zooming() {
    let mut ui = Ui::new("zooming");
    let root = ui.project();
    let file = root.join("zoom.py");
    let text = (0..80)
        .map(|line| match line % 4 {
            0 => format!("def f{line}():\n"),
            _ => format!("    x = {line}\n"),
        })
        .collect::<String>()
        // A line too long for the pane, to scroll sideways.
        + &format!("# {}\n", "w".repeat(300));
    fs::write(&file, &text).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("zoom.py");
    let zoom = |ui: &mut Ui| ui.editor(|editor, _, _| editor.zoom_percent());
    let note = |ui: &mut Ui| ui.editor(|editor, _, _| editor.shows_zoom());
    let lines_before = ui.lines();
    assert_eq!(zoom(&mut ui), 100);
    assert!(!note(&mut ui));

    // The keys, with the percentage shown for a moment, then only in the
    // corner.
    ui.key(keys("in"));
    assert_eq!(zoom(&mut ui), 110);
    assert!(note(&mut ui));
    ui.screenshot("110-note");
    ui.cx.advance_clock(ZOOM_NOTE_TIME * 2);
    ui.draw();
    assert!(!note(&mut ui));
    ui.screenshot("110");
    ui.key(keys("plus"));
    assert_eq!(zoom(&mut ui), 120);
    ui.key(keys("out"));
    ui.key(keys("out"));
    ui.key(keys("out"));
    assert_eq!(zoom(&mut ui), 90);
    ui.key(keys("reset"));
    assert_eq!(zoom(&mut ui), 100);
    // Nothing was typed into the file.
    assert_eq!(ui.lines(), lines_before);

    // The menu's actions, as far as the zoom goes and no further.
    for _ in 0..30 {
        ui.action(ZoomIn);
    }
    assert_eq!(zoom(&mut ui), 300);
    ui.action(ResetZoom);
    for _ in 0..30 {
        ui.action(ZoomOut);
    }
    assert_eq!(zoom(&mut ui), 50);
    ui.screenshot("50");
    ui.action(ResetZoom);

    // At 200% the rows are 40 tall and the characters 16 wide (as at 26):
    // a click lands on the line drawn there.
    for _ in 0..10 {
        ui.action(ZoomIn);
    }
    assert_eq!(zoom(&mut ui), 200);
    ui.cx.advance_clock(ZOOM_NOTE_TIME * 2);
    // Two digits of 16 in the gutter, and its padding.
    let text_left = EDITOR_LEFT + 2. * 16. + 28.;
    ui.click(text_left + 16. * 4. + 1., 28. + 30. + 40. * 3. + 20.);
    assert_eq!(ui.caret(), (3, 4));
    ui.screenshot("200");

    // Clicking the percentage in the corner sets the zoom back, and does
    // not move the caret.
    ui.click(
        EDITOR_RIGHT - ZOOM_LABEL_MARGIN - 12.,
        560. - ZOOM_LABEL_MARGIN - 8.,
    );
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(ui.caret(), (3, 4));
    ui.cx.advance_clock(ZOOM_NOTE_TIME * 2);
    ui.draw();
    ui.click(text_left - 16. + 1., line_y(2));
    assert_eq!(ui.caret(), (2, 0));

    // Cmd/Ctrl and the wheel zoom instead of scrolling, and the line at
    // the top stays there.
    ui.scroll(340., 300., 0., -200.);
    assert_eq!(ui.editor(|editor, _, _| editor.scrolled()).0, 200.);
    let wheel =
        |ui: &mut Ui, delta: ScrollDelta| ui.scroll_with(340., 300., delta, main_modifier());
    let pixels = |y: f32| ScrollDelta::Pixels(point(px(0.), px(y)));
    wheel(&mut ui, pixels(40.));
    assert_eq!(zoom(&mut ui), 110);
    // 13 at 110% is 14.3, with rows of 22: still line 10 at the top.
    assert_eq!(ui.editor(|editor, _, _| editor.scrolled()).0, 220.);
    ui.screenshot("wheel-110");
    wheel(&mut ui, pixels(-40.));
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(ui.editor(|editor, _, _| editor.scrolled()).0, 200.);
    // A trackpad's small movements add up to a step.
    wheel(&mut ui, pixels(25.));
    assert_eq!(zoom(&mut ui), 100);
    wheel(&mut ui, pixels(25.));
    assert_eq!(zoom(&mut ui), 110);
    // A notch of a wheel is a step, however many lines it says.
    wheel(&mut ui, ScrollDelta::Lines(point(0., -3.)));
    assert_eq!(zoom(&mut ui), 100);
    // Without the modifier the wheel scrolls as ever.
    ui.scroll(340., 300., 0., -40.);
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(ui.editor(|editor, _, _| editor.scrolled()).0, 240.);
    // Sideways the same characters stay at the edge.
    ui.scroll(340., 300., -32., 0.);
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    assert_eq!(zoom(&mut ui), 120);
    let (_, sideways) = ui.editor(|editor, _, _| editor.scrolled());
    assert!(sideways > 32., "{sideways}");
    ui.action(ResetZoom);

    // In the find bar the keys zoom and type nothing.
    ui.key(keys("find"));
    ui.type_text("x =");
    let found = ui.found();
    ui.key(keys("in"));
    assert_eq!(zoom(&mut ui), 110);
    assert_eq!(ui.found(), found);
    ui.key("escape");
    ui.key(keys("reset"));
    assert_eq!(zoom(&mut ui), 100);

    // Cmd/Ctrl+0 alone resets the zoom; after Cmd/Ctrl+K it still folds
    // everything.
    ui.key(keys("k"));
    ui.key(keys("reset"));
    assert!(!ui.editor(|editor, _, _| editor.folded_lines()).is_empty());
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(ui.lines(), lines_before);
}

/// A document with something of each kind the preview zooms.
const DOCUMENT: &str = "# Zoomed\n\nSome **bold** words and `code`, a paragraph long enough \
to wrap once the preview is zoomed in, and then some more words after that.\n\n\
```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n- one\n- two\n\n\
```mermaid\ngraph LR\n  A --> B --> C --> D --> E --> F --> G --> H\n```\n\nThe end.\n";

/// Where item `item` of the preview shown beside the file is drawn: its
/// top and its height.
fn preview_item(ui: &mut Ui, item: usize) -> (f32, f32) {
    let bounds = ui
        .editor(move |editor, _, _| editor.preview_item_bounds(item))
        .expect("the item is in view");
    (f32::from(bounds.top()), f32::from(bounds.size.height))
}

/// The first of the items `bounds` gives (top and height, when drawn)
/// that reaches below `top`, and how far up past it it starts, as a
/// part of its height.
fn first_below(top: f32, bounds: impl Fn(usize) -> Option<(f32, f32)>) -> (usize, f32) {
    (0..1000)
        .find_map(|index| {
            let (start, height) = bounds(index)?;
            (start + height > top).then(|| (index, (top - start) / height))
        })
        .expect("something is in view")
}

/// Whether `zoomed` is about `ratio` times `unzoomed`: what is zoomed is
/// text, which is shaped again and rounded, not drawn larger.
fn about(zoomed: f32, unzoomed: f32, ratio: f32) -> bool {
    let actual = zoomed / unzoomed;
    (actual - ratio).abs() < 0.12 * ratio
}

pub fn previews() {
    let mut ui = Ui::new("zooming-previews");
    let root = ui.project();
    // Long enough to scroll.
    let more: String = (0..40).map(|n| format!("Paragraph {n}.\n\n")).collect();
    fs::write(root.join("README.md"), format!("{DOCUMENT}\n{more}")).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.action(OpenPreviewToSide);
    ui.wait_until("a preview", |ui| {
        ui.editor(|editor, _, _| editor.preview_lines())
            .is_some_and(|lines| lines.iter().any(|line| line.contains("Paragraph 39.")))
    });
    let zoom = |ui: &mut Ui| ui.editor(|editor, _, _| editor.zoom_percent());
    let lines = ui.lines();
    let (heading_top, heading) = preview_item(&mut ui, 0);
    let (_, code) = preview_item(&mut ui, 2);
    ui.screenshot("100");

    // At 150% the heading and the block of code are half as tall again,
    // and the preview still starts at its top.
    for _ in 0..5 {
        ui.action(ZoomIn);
    }
    assert_eq!(zoom(&mut ui), 150);
    ui.cx.advance_clock(ZOOM_NOTE_TIME * 2);
    ui.draw();
    let (top, zoomed_heading) = preview_item(&mut ui, 0);
    let (_, zoomed_code) = preview_item(&mut ui, 2);
    assert!(
        about(zoomed_heading, heading, 1.5),
        "{heading} → {zoomed_heading}"
    );
    assert!(about(zoomed_code, code, 1.5), "{code} → {zoomed_code}");
    assert_eq!(top, heading_top);
    ui.screenshot("150");
    // The diagram, further down, is drawn larger too, no wider than the
    // pane; at 300% from the same pixels.
    ui.scroll(EDITOR_RIGHT - 120., 300., 0., -300.);
    ui.screenshot("150-diagram");
    for _ in 0..15 {
        ui.action(ZoomIn);
    }
    assert_eq!(zoom(&mut ui), 300);
    ui.scroll(EDITOR_RIGHT - 120., 300., 0., 5000.);
    for _ in 0..60 {
        let diagram = ui.editor(|editor, _, _| editor.preview_item_bounds(4));
        if diagram.is_some_and(|bounds| f32::from(bounds.top()) < 200.) {
            break;
        }
        ui.scroll(EDITOR_RIGHT - 120., 300., 0., -100.);
    }
    ui.screenshot("300-diagram");
    ui.scroll(EDITOR_RIGHT - 120., 300., 0., 5000.);
    ui.action(ResetZoom);
    ui.draw();
    assert_eq!(preview_item(&mut ui, 0).1, heading);
    assert_eq!(preview_item(&mut ui, 2).1, code);

    // Cmd/Ctrl and the wheel over the preview zoom it and do not scroll
    // it; without the modifier the wheel scrolls.
    let over = (EDITOR_RIGHT - 120., 300.);
    ui.scroll_with(
        over.0,
        over.1,
        ScrollDelta::Lines(point(0., 1.)),
        main_modifier(),
    );
    assert_eq!(zoom(&mut ui), 110);
    assert_eq!(preview_item(&mut ui, 0).0, heading_top);
    ui.scroll_with(
        over.0,
        over.1,
        ScrollDelta::Pixels(point(px(0.), px(-40.))),
        main_modifier(),
    );
    assert_eq!(zoom(&mut ui), 100);
    ui.scroll(over.0, over.1, 0., -30.);
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(preview_item(&mut ui, 0).0, heading_top - 30.);

    // Scrolled down, what is at the top stays there as it grows.
    ui.scroll(over.0, over.1, 0., -600.);
    let at_top = |ui: &mut Ui| {
        let items: Vec<_> = (0..60)
            .map(|item| {
                ui.editor(move |editor, _, _| editor.preview_item_bounds(item))
                    .map(|bounds| (f32::from(bounds.top()), f32::from(bounds.size.height)))
            })
            .collect();
        first_below(heading_top, |item| items.get(item).copied().flatten())
    };
    let (item, part) = at_top(&mut ui);
    assert!(item > 5, "{item}");
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    let (zoomed_item, zoomed_part) = at_top(&mut ui);
    assert_eq!(zoomed_item, item);
    assert!((zoomed_part - part).abs() < 0.2, "{part} → {zoomed_part}");
    ui.action(ResetZoom);
    ui.scroll(over.0, over.1, 0., 5000.);

    // With the keyboard in the preview the keys zoom too.
    ui.click(over.0, over.1);
    assert_eq!(ui.active_pane(), 1);
    ui.key(keys("in"));
    assert_eq!(zoom(&mut ui), 110);
    ui.key(keys("reset"));
    assert_eq!(zoom(&mut ui), 100);
    // Nothing reached the file.
    assert!(!ui.is_dirty(&root.join("README.md")));
    ui.click(EDITOR_LEFT + 60., line_y(0));
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(ui.lines(), lines);
}

/// What the stand-in for a model says, as Claude Code's answers come.
fn said(block: &str, text: &str) -> Event {
    Event::Said {
        block: block.to_string(),
        text: text.to_string(),
    }
}

/// The left, top and height of the part `index` of the conversation.
fn part(ui: &mut Ui, index: usize) -> (f32, f32, f32) {
    let bounds = ui
        .assistant(move |assistant, _, _| assistant.part_bounds(index))
        .expect("the part is in view");
    (
        f32::from(bounds.left()),
        f32::from(bounds.top()),
        f32::from(bounds.size.height),
    )
}

/// The top of the message field, under the conversation, in the UI test's
/// window: its bottom row of buttons, its rows of text and its room.
const MESSAGE_TOP: f32 = 560. - 12. - 1. - 32. - 40. - 8. - 30.;

pub fn assistant() {
    let mut ui = Ui::new("zooming-assistant");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.action(ToggleAssistant);
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                said("m1/0", "Saved **by itself**, a second after."),
                said(
                    "m2/0",
                    "## Saving\n\nA change is saved a second after the last one.\n\n\
                     ```rust\nfn save() {}\n```\n",
                ),
            ],
            cx,
        )
    });
    let zoom = |ui: &mut Ui| ui.editor(|editor, _, _| editor.zoom_percent());
    let selected = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.selected_said());
    let lines = ui.lines();
    // The start of the conversation in view.
    ui.scroll(440. - 200., 200., 0., 5000.);
    let (_, _, first) = part(&mut ui, 0);
    let (_, _, second) = part(&mut ui, 1);
    ui.screenshot("100");

    // At 150% what was said is half as tall again; the tabs and the
    // buttons around it are where they were.
    for _ in 0..5 {
        ui.action(ZoomIn);
    }
    assert_eq!(zoom(&mut ui), 150);
    ui.cx.advance_clock(ZOOM_NOTE_TIME * 2);
    ui.scroll(440. - 200., 200., 0., 5000.);
    let (left, top, zoomed_first) = part(&mut ui, 0);
    let (_, _, zoomed_second) = part(&mut ui, 1);
    assert!(about(zoomed_first, first, 1.5), "{first} → {zoomed_first}");
    assert!(
        about(zoomed_second, second, 1.5),
        "{second} → {zoomed_second}"
    );
    ui.screenshot("150");

    // A drag along the first answer, where it is drawn now, still selects
    // all of it, and that is what is copied.
    let line = top + 1.5 * (12. + 9.);
    ui.drag((left + 1.5 * 8., line), (440. - 8., line));
    assert_eq!(selected(&mut ui), "Saved by itself, a second after.");
    assert_eq!(
        ui.copy().as_deref(),
        Some("Saved by itself, a second after.")
    );
    ui.double_click(left + 1.5 * (14. + 20.), line);
    assert_eq!(selected(&mut ui), "Saved");
    ui.action(ResetZoom);

    // Cmd/Ctrl and the wheel over the conversation zoom.
    let over = (440. - 200., 150.);
    ui.scroll_with(
        over.0,
        over.1,
        ScrollDelta::Lines(point(0., 1.)),
        main_modifier(),
    );
    assert_eq!(zoom(&mut ui), 110);
    ui.scroll_with(
        over.0,
        over.1,
        ScrollDelta::Pixels(point(px(0.), px(-40.))),
        main_modifier(),
    );
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(part(&mut ui, 0).2, first);

    // With the keyboard in the message the keys zoom, and type nothing.
    ui.action(ToggleAssistant);
    ui.action(ToggleAssistant);
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
    ui.type_text("hi");
    ui.key(keys("in"));
    ui.key(keys("plus"));
    assert_eq!(zoom(&mut ui), 120);
    ui.key(keys("out"));
    assert_eq!(zoom(&mut ui), 110);
    assert_eq!(ui.assistant(|assistant, _, _| assistant.message()), "hi");
    ui.screenshot("message-110");
    ui.key(keys("reset"));
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(ui.assistant(|assistant, _, _| assistant.message()), "hi");

    // And in the list of chats.
    ui.action(ShowChatHistory);
    assert!(ui.assistant(|assistant, _, _| assistant.history_is_open()));
    ui.key(keys("in"));
    assert_eq!(zoom(&mut ui), 110);
    ui.key(keys("reset"));
    assert_eq!(zoom(&mut ui), 100);
    assert_eq!(ui.lines(), lines);

    // A message of one's own, a card that asks, and enough said after to
    // scroll: at 150%, the card's Allow is clicked where it is drawn now.
    ui.assistant(|assistant, window, cx| {
        assistant.hear(vec![Event::TurnEnded { failure: None }], cx);
        assistant.show(0, window, cx);
    });
    ui.key("enter");
    let edit = Tool {
        id: "t1".to_string(),
        name: "Edit".to_string(),
        summary: "src/ui/editor/saving.rs".to_string(),
        is_path: true,
        detail: "- const DELAY: u64 = 1;\n+ const DELAY: u64 = 2;".to_string(),
        is_diff: true,
    };
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                Event::ToolUsed(edit.clone()),
                Event::Asked {
                    request: "r1".to_string(),
                    tool: edit,
                    leave: Asks::Once,
                },
            ],
            cx,
        )
    });
    let transcript = ui.assistant(|assistant, _, _| assistant.transcript());
    let card = transcript.len() - 1;
    assert!(
        transcript.iter().any(|line| line == "me: hi"),
        "{transcript:?}"
    );
    assert!(transcript[card].ends_with("[Waiting]"), "{transcript:?}");
    for _ in 0..5 {
        ui.action(ZoomIn);
    }
    ui.cx.advance_clock(ZOOM_NOTE_TIME * 2);
    ui.draw();
    ui.screenshot("asking-150");
    // As `card_button` in the assistant's scenarios has it, at 150%: the
    // part's room, the card's line, the row's room, half the button.
    let (_, card_top, card_height) = part(&mut ui, card);
    let right = ui
        .assistant(move |assistant, _, _| assistant.part_bounds(card))
        .map(|bounds| f32::from(bounds.right()))
        .unwrap();
    let allow = (
        right - 1.5 * 14. - 1. - 1.5 * 8. - 1.5 * 26.,
        card_top + card_height - 1.5 * 14. - 1. - 1.5 * 8. - 1.5 * 12.,
    );
    ui.click(allow.0, allow.1);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.take_answers()),
        [("r1".to_string(), true)]
    );
    // The tabs and their buttons are not zoomed: + is where it was.
    ui.click(440. - 8. - 11., 28. + 15.);
    assert_eq!(ui.assistant(|assistant, _, _| assistant.count()), 2);
    ui.assistant(|assistant, window, cx| assistant.show(0, window, cx));
    ui.action(ResetZoom);

    // What is said goes on, and the end stays in view as it grows.
    let more = (3..40)
        .map(|n| said(&format!("m{n}/0"), &format!("Answer {n}, a line of it.")))
        .collect::<Vec<_>>();
    ui.assistant(|assistant, _, cx| assistant.hear(more, cx));
    let parts = ui.assistant(|assistant, _, _| assistant.transcript().len());
    ui.draw();
    let bottom = MESSAGE_TOP - 4.;
    let (_, last_top, last_height) = part(&mut ui, parts - 1);
    assert!(last_top + last_height <= bottom + 40., "{last_top}");
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    ui.draw();
    let (_, last_top, last_height) = part(&mut ui, parts - 1);
    assert!(last_top + last_height <= bottom + 60., "{last_top}");
    assert!(last_top > 100., "{last_top}");
    ui.action(ResetZoom);

    // Scrolled to the middle, what is at the top stays there as it grows.
    ui.scroll(440. - 200., 200., 0., 5000.);
    let (_, list_top, _) = part(&mut ui, 0);
    let list_top = list_top + 1.;
    ui.scroll(440. - 200., 200., 0., -500.);
    let at_top = |ui: &mut Ui| {
        let parts: Vec<_> = (0..parts)
            .map(|index| {
                ui.assistant(move |assistant, _, _| assistant.part_bounds(index))
                    .map(|bounds| (f32::from(bounds.top()), f32::from(bounds.size.height)))
            })
            .collect();
        first_below(list_top, |index| parts.get(index).copied().flatten())
    };
    let (index, share) = at_top(&mut ui);
    assert!(index > 3, "{index}");
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    let (zoomed_index, zoomed_share) = at_top(&mut ui);
    assert_eq!(zoomed_index, index);
    assert!(
        (zoomed_share - share).abs() < 0.2,
        "{share} → {zoomed_share}"
    );
    ui.screenshot("middle-150");
    ui.action(ResetZoom);
}

pub fn assistant_at_start() {
    let mut ui = Ui::as_started("zooming-assistant-at-start");
    // Shown as the app starts, and the button beside it says so; nothing
    // was started for it, nor asked.
    assert!(ui.assistant(|assistant, _, _| assistant.is_open()));
    assert!(ui.editor(|editor, _, _| editor.sides().assistant));
    assert!(!ui.assistant(|assistant, _, _| assistant.is_busy()));
    assert!(!ui.assistant(|assistant, _, _| assistant.models_are_settled()));
    assert!(
        ui.assistant(|assistant, _, _| assistant.transcript())
            .is_empty()
    );
    // What was opened lately is still drawn where the text would be.
    ui.screenshot("nothing-open");
    // The keyboard is not taken from the window.
    assert!(!ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));

    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    assert!(ui.assistant(|assistant, _, _| assistant.is_open()));
    ui.screenshot("a-file");
    // Its button, at the end of the row of tabs, hides it.
    ui.click(
        layout::row_button_x(EDITOR_RIGHT, layout::RowButton::Assistant),
        28. + 15.,
    );
    assert!(!ui.assistant(|assistant, _, _| assistant.is_open()));
    assert!(!ui.editor(|editor, _, _| editor.sides().assistant));
}
