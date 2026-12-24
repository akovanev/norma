//! Dragging the lines between the parts of the window.

use crate::harness::{EDITOR_RIGHT, SIDEBAR_LEFT, Ui, WINDOW_WIDTH, shortcut};

pub fn dragging_the_lines() {
    let mut ui = Ui::new("resizing");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let width = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sidebar_width());
    assert_eq!(width(&mut ui), 260.);
    // Where the line between the text and a sidebar `width` wide is.
    let line = |width: f32| WINDOW_WIDTH - width;
    assert_eq!(line(260.), SIDEBAR_LEFT);

    // The line between the text and the sidebar, at the right of the
    // window, is taken hold of from either side and goes where the mouse
    // goes.
    ui.drag((line(260.) + 2., 300.), (line(360.) + 2., 300.));
    assert_eq!(width(&mut ui), 360.);
    ui.screenshot("wide-sidebar");
    ui.drag((line(360.) - 2., 300.), (line(260.) - 2., 310.));
    assert_eq!(width(&mut ui), 260.);

    // Neither side is dragged away altogether (the window is 900 wide).
    ui.drag((line(260.) + 2., 300.), (WINDOW_WIDTH - 5., 300.));
    // The least leaves room for the four buttons of the switch.
    assert_eq!(width(&mut ui), 161.);
    ui.drag((line(161.) + 2., 300.), (10., 300.));
    // The text keeps 220, which the buttons at the end of its row of
    // tabs fit in.
    assert_eq!(width(&mut ui), 680.);
    ui.screenshot("widest-sidebar");
    ui.drag((line(680.) + 2., 300.), (line(260.) + 2., 300.));
    assert_eq!(width(&mut ui), 260.);

    // The text was not clicked on or selected through all that.
    assert_eq!(ui.selected(), None);

    // Two panes are as wide as each other until the line between them
    // is dragged; then one takes from the other.
    ui.key(shortcut('\\'));
    let shares = |ui: &mut Ui| ui.editor(|editor, _, _| editor.pane_shares());
    assert_eq!(shares(&mut ui), [0.5, 0.5]);
    ui.drag((318., 300.), (418., 300.));
    let dragged = shares(&mut ui);
    assert!((dragged[0] - 420. / 640.).abs() < 0.001, "{dragged:?}");
    ui.screenshot("wide-pane");
    // A pane keeps at least 120 of the 640 there are.
    ui.drag((422., 300.), (EDITOR_RIGHT - 5., 300.));
    let dragged = shares(&mut ui);
    assert!((dragged[1] - 120. / 640.).abs() < 0.001, "{dragged:?}");

    // A third pane is as wide as the others are on average, and the
    // line before it moves only the two panes it lies between.
    ui.key(shortcut('\\'));
    let before = shares(&mut ui);
    assert_eq!(before.len(), 3);
    let line = 640. * (before[0] + before[1]);
    ui.drag((line + 2., 300.), (line + 42., 300.));
    let after = shares(&mut ui);
    assert!((after[0] - before[0]).abs() < 0.001, "{after:?}");
    assert!(
        (after[1] - before[1] - 40. / 640.).abs() < 0.001,
        "{after:?}"
    );
    assert!(
        (after[2] - before[2] + 40. / 640.).abs() < 0.001,
        "{after:?}"
    );
}
