//! An SVG file: text that is edited as any other, and a preview beside it
//! that draws the picture, made again as the text is typed.

use std::fs;

use norma::ui::layout::{RowButton, row_button_x};

use crate::harness::{EDITOR_RIGHT, TEXT_LEFT, Ui, line_y};

/// 600 by 300, in bright colours that show on either theme, with words in
/// several scripts.
const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="300" viewBox="0 0 600 300">
  <rect x="0" y="0" width="600" height="300" rx="24" fill="#2a7ae2"/>
  <circle cx="150" cy="150" r="100" fill="#f5c542"/>
  <path d="M330 60 L560 150 L330 240 Z" fill="#e8505b"/>
  <text x="40" y="285" font-size="28" fill="#ffffff">Norma ж 😀</text>
</svg>
"##;

fn preview(ui: &mut Ui) -> Option<Vec<String>> {
    ui.editor(|editor, _, _| editor.preview_lines())
}

fn has_picture(lines: &[String]) -> bool {
    lines.iter().any(|line| line.starts_with("[picture "))
}

pub fn preview_of_an_svg() {
    let mut ui = Ui::new("svg");
    let root = ui.temp.join("svg");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("logo.svg"), PICTURE).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("logo.svg");

    // It opens as text, which can be edited.
    ui.wait_until("the SVG's text", |ui| {
        ui.lines()
            .first()
            .is_some_and(|line| line.starts_with("<svg"))
    });

    // The button at the end of the row of tabs opens the preview to the right.
    ui.click(row_button_x(EDITOR_RIGHT, RowButton::Preview), 28. + 15.);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 2);
    assert_eq!(
        ui.editor(|editor, _, _| editor.pane_tab_titles(1)),
        ["Preview logo.svg"]
    );
    assert_eq!(ui.active_pane(), 0);
    ui.wait_until("the picture drawn", |ui| {
        preview(ui).is_some_and(|lines| has_picture(&lines))
    });
    let lines = preview(&mut ui).unwrap();
    // Its own size, made at twice that.
    assert_eq!(lines, ["[picture 600×300, made of 1200×600]"]);
    // Drawn no wider than the pane, its sides in proportion: not 300 tall
    // with a band above and below.
    let bounds = ui
        .editor(|editor, _, _| editor.preview_item_bounds(0))
        .expect("the picture is in view");
    assert!(f32::from(bounds.size.width) < 600., "{bounds:?}");
    assert!(f32::from(bounds.size.height) < 300., "{bounds:?}");
    ui.screenshot("preview");

    // Typed into so that it is no longer an SVG: the picture stays, with
    // why under it.
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.key("home");
    ui.type_text("<");
    ui.wait_until("the problem said", |ui| {
        preview(ui).is_some_and(|lines| lines.iter().any(|line| line.starts_with("!The SVG")))
    });
    let lines = preview(&mut ui).unwrap();
    assert!(has_picture(&lines), "{lines:#?}");
    ui.screenshot("broken");

    // Put right, and made smaller: drawn again as typed.
    ui.key("backspace");
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.key("end");
    for _ in 0.."viewBox=\"0 0 600 300\">".len() {
        ui.key("left");
    }
    // Past the blank and the quote: `height="300"` becomes `height="30"`.
    ui.key("left");
    ui.key("left");
    ui.key("backspace");
    ui.wait_until("the smaller picture", |ui| {
        preview(ui).is_some_and(|lines| lines == ["[picture 600×30, made of 1200×60]"])
    });
    ui.screenshot("typed");

    // Closing the file closes its preview, and the pane it was alone in.
    ui.action(norma::app::actions::CloseFile);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 1);
    assert!(
        fs::read_to_string(root.join("logo.svg"))
            .unwrap()
            .contains("height=\"30\" viewBox")
    );
}
