//! A preview follows its text: as the caret goes to another line, or the
//! text is scrolled, the part of the document for that line is brought to
//! the top of the preview; scrolled by hand, it stays where it was put.

use crate::harness::EDITOR_RIGHT;
use std::fs;

use gpui::ClipboardItem;
use norma::app::actions::OpenPreviewToSide;

use crate::harness::{TEXT_LEFT, Ui};

/// Where the wheel is turned over the preview, in the pane to the right.
const PREVIEW_X: f32 = EDITOR_RIGHT - 120.;

/// A document of 50 parts, each a heading and a paragraph; part 30 has a
/// block of code 21 lines long too.
fn document() -> String {
    let mut text = String::new();
    for part in 0..50 {
        text.push_str(&format!("## Part {part}\n\nText of part {part}.\n\n"));
        if part == 30 {
            text.push_str("```rust\n");
            for line in 0..19 {
                text.push_str(&format!("let line_{line} = {line};\n"));
            }
            text.push_str("```\n\n");
        }
    }
    text
}

/// A spec of 30 paths, each with an operation, and 10 schemas.
fn spec() -> String {
    let mut text = "openapi: 3.0.3\ninfo:\n  title: Many\n  version: '1'\npaths:\n".to_string();
    for path in 0..30 {
        text.push_str(&format!(
            "  /items/{path}:\n    get:\n      summary: Item {path}\n      responses:\n        \"200\":\n          description: The item\n        \"404\":\n          description: No such item\n"
        ));
    }
    text.push_str("components:\n  schemas:\n");
    for schema in 0..10 {
        text.push_str(&format!(
            "    Thing{schema}:\n      type: object\n      properties:\n        id:\n          type: integer\n        name:\n          type: string\n"
        ));
    }
    text
}

/// The line of `text` that is `wanted`, counted from 0.
fn line_of(text: &str, wanted: &str) -> usize {
    text.lines()
        .position(|line| line == wanted)
        .unwrap_or_else(|| panic!("no line {wanted:?}"))
}

/// The item of the preview beside the file at the top of its view, and
/// how far up past the top it starts, as a part of its height.
fn top_item(ui: &mut Ui, list_top: f32) -> (usize, f32) {
    ui.draw();
    (0..1000)
        .find_map(|item| {
            let bounds = ui.editor(move |editor, _, _| editor.preview_item_bounds(item))?;
            let (top, height) = (f32::from(bounds.top()), f32::from(bounds.size.height));
            (top + height > list_top + 0.5).then(|| (item, (list_top - top) / height))
        })
        .expect("something is in view")
}

/// Puts the caret on line `line` (from 0) of the file shown, and lets the
/// preview follow: a frame to find the item, one to go into it.
fn caret_to(ui: &mut Ui, line: usize) {
    ui.editor(move |editor, window, cx| editor.go_to_line(line + 1, None, window, cx));
    ui.draw();
    ui.draw();
}

/// The line at the top of the text of the file shown.
fn text_top(ui: &mut Ui) -> usize {
    ui.draw();
    ui.editor(|editor, _, _| {
        let (panes, _) = editor.layout();
        panes[0].tabs[panes[0].active].top
    })
}

fn wait_for_preview(ui: &mut Ui, words: &str) {
    let what = format!("a preview with “{words}”");
    ui.wait_until(&what, |ui| {
        ui.editor(|editor, _, _| editor.preview_lines())
            .is_some_and(|lines| lines.iter().any(|line| line.contains(words)))
    });
    ui.draw();
    ui.draw();
}

pub fn markdown() {
    let mut ui = Ui::new("preview-scroll-markdown");
    let root = ui.project();
    let text = document();
    fs::write(root.join("long.md"), &text).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("long.md");
    ui.action(OpenPreviewToSide);
    wait_for_preview(&mut ui, "Text of part 49.");
    // Items: a heading and a paragraph for each part, the code after
    // part 30's.
    let item_of_part = |part: usize| if part <= 30 { 2 * part } else { 2 * part + 1 };
    let list_top = {
        let bounds = ui
            .editor(|editor, _, _| editor.preview_item_bounds(0))
            .expect("the first item is in view");
        // The first item has room above it.
        f32::from(bounds.top())
    };
    assert_eq!(top_item(&mut ui, list_top).0, 0);

    // The caret on a heading far down: it is at the top of the preview.
    caret_to(&mut ui, line_of(&text, "## Part 20"));
    let (item, into) = top_item(&mut ui, list_top);
    assert_eq!(item, item_of_part(20));
    assert!(into.abs() < 0.05, "{into}");
    ui.screenshot("part-20");

    // Into a block of code: as far into it as the line is into its lines.
    let first_code = line_of(&text, "```rust");
    caret_to(&mut ui, first_code + 10);
    let (item, into) = top_item(&mut ui, list_top);
    assert_eq!(item, item_of_part(30) + 2);
    // Ten lines into the 22 from the fence to the next part.
    assert!((into - 10. / 22.).abs() < 0.1, "{into}");
    ui.screenshot("into-code");

    // Scrolled by hand, the preview stays, as the caret moves along its
    // line.
    ui.scroll(PREVIEW_X, 300., 0., -600.);
    let by_hand = top_item(&mut ui, list_top);
    assert!(by_hand.0 > item_of_part(30) + 2, "{by_hand:?}");
    ui.key("right");
    ui.key("right");
    assert_eq!(top_item(&mut ui, list_top), by_hand);
    // To another line, it follows again.
    caret_to(&mut ui, line_of(&text, "## Part 5"));
    assert_eq!(top_item(&mut ui, list_top).0, item_of_part(5));

    // The text scrolled, with the caret where it is: the line at the
    // top of the text is followed.
    ui.scroll(TEXT_LEFT + 60., 300., 0., -1200.);
    ui.draw();
    let top = text_top(&mut ui);
    assert!(top > 50, "{top}");
    let part = text
        .lines()
        .take(top + 1)
        .filter(|line| line.starts_with("## Part"))
        .count()
        - 1;
    let (item, _) = top_item(&mut ui, list_top);
    assert!(
        item == item_of_part(part) || item == item_of_part(part) + 1,
        "line {top}, part {part}: item {item}"
    );
    ui.screenshot("text-scrolled");

    // Typed into, the preview is made again and still follows.
    caret_to(&mut ui, line_of(&text, "## Part 2"));
    ui.type_text("Typed above");
    ui.key("enter");
    wait_for_preview(&mut ui, "Typed above");
    let now = ui.lines().join("\n");
    caret_to(&mut ui, line_of(&now, "## Part 40"));
    // One more item than before it: the paragraph typed.
    assert_eq!(top_item(&mut ui, list_top).0, item_of_part(40) + 1);

    // Many lines put in above the caret at once, which moves it down: the
    // preview goes to the caret's part once it is made of the new text,
    // not by the items of the text before.
    let pasted: String = (0..30)
        .map(|n| format!("Pasted {n}.\nOn two lines.\n\n"))
        .collect();
    ui.editor(|editor, window, cx| editor.go_to_line(1, None, window, cx));
    ui.draw();
    ui.editor(move |editor, window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(pasted));
        editor.paste(window, cx);
    });
    ui.draw();
    wait_for_preview(&mut ui, "Pasted 29.\nOn two lines.");
    let caret = ui.caret().0;
    let now = ui.lines();
    assert_eq!(now[caret], "## Part 0");
    assert_eq!(top_item(&mut ui, list_top).0, 30);

    // The last line: the end of the document is at the bottom of the
    // preview, with nothing under it.
    let last = ui.lines().len() - 1;
    caret_to(&mut ui, last);
    let count = ui.editor(|editor, _, _| editor.preview_lines().unwrap().len());
    let bottom = ui
        .editor(move |editor, _, _| editor.preview_item_bounds(count - 1))
        .expect("the last item is in view");
    let bottom = f32::from(bottom.bottom());
    assert!(bottom > 500. && bottom <= 560.5, "{bottom}");
    ui.screenshot("end");
}

pub fn spec_follows() {
    let mut ui = Ui::new("preview-scroll-spec");
    let root = ui.project();
    let text = spec();
    fs::write(root.join("api.yaml"), &text).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("api.yaml");
    ui.action(OpenPreviewToSide);
    wait_for_preview(&mut ui, "Thing9");
    let list_top = {
        let bounds = ui
            .editor(|editor, _, _| editor.preview_item_bounds(0))
            .expect("the first item is in view");
        f32::from(bounds.top())
    };
    // Items: the head, the tag "default", the 30 operations, the heading
    // of the schemas, the schemas.
    let operation = |path: usize| 2 + path;
    let schema = |schema: usize| 2 + 30 + 1 + schema;

    // The caret on an operation's method.
    let paths_20 = line_of(&text, "  /items/20:");
    caret_to(&mut ui, paths_20 + 1);
    let (item, into) = top_item(&mut ui, list_top);
    assert_eq!(item, operation(20));
    assert!(into.abs() < 0.05, "{into}");
    ui.screenshot("operation-20");

    // On a schema.
    caret_to(&mut ui, line_of(&text, "    Thing4:") + 2);
    assert_eq!(top_item(&mut ui, list_top).0, schema(4));

    // The text scrolled back to the top.
    caret_to(&mut ui, line_of(&text, "  /items/3:") + 1);
    assert_eq!(top_item(&mut ui, list_top).0, operation(3));
    ui.scroll(TEXT_LEFT + 60., 300., 0., 100_000.);
    assert_eq!(text_top(&mut ui), 0);
    assert_eq!(top_item(&mut ui, list_top).0, 0);
}
