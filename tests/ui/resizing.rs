//! Dragging the lines between the parts of the window.

use crate::harness::{EDITOR_LEFT, EDITOR_RIGHT, SIDEBAR_LEFT, SIDEBAR_RIGHT, Ui, shortcut};

pub fn dragging_the_lines() {
    let mut ui = Ui::new("resizing");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let width = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sidebar_width());
    assert_eq!(width(&mut ui), 260.);
    // Where the line between the text and a sidebar `width` wide is:
    // the sidebar ends where the rail begins.
    let line = |width: f32| SIDEBAR_RIGHT - width;
    assert_eq!(line(260.), SIDEBAR_LEFT);

    // The line between the text and the sidebar, left of the rail at
    // the right of the window, is taken hold of from either side and goes where the mouse
    // goes.
    ui.drag((line(260.) + 2., 300.), (line(360.) + 2., 300.));
    assert_eq!(width(&mut ui), 360.);
    ui.screenshot("wide-sidebar");
    ui.drag((line(360.) - 2., 300.), (line(260.) - 2., 310.));
    assert_eq!(width(&mut ui), 260.);

    // Neither side is dragged away altogether (the window is 900 wide,
    // the rail's 44 with it).
    ui.drag((line(260.) + 2., 300.), (SIDEBAR_RIGHT - 5., 300.));
    assert_eq!(width(&mut ui), 161.);
    ui.drag((line(161.) + 2., 300.), (10., 300.));
    // The text keeps 220.
    let widest = SIDEBAR_RIGHT - 220.;
    assert_eq!(width(&mut ui), widest);
    ui.screenshot("widest-sidebar");
    ui.drag((line(widest) + 2., 300.), (line(260.) + 2., 300.));
    assert_eq!(width(&mut ui), 260.);

    // The text was not clicked on or selected through all that.
    assert_eq!(ui.selected(), None);

    // Two panes are as wide as each other until the line between them
    // is dragged; then one takes from the other.
    ui.key(shortcut('\\'));
    let shares = |ui: &mut Ui| ui.editor(|editor, _, _| editor.pane_shares());
    assert_eq!(shares(&mut ui), [0.5, 0.5]);
    // How wide the editor is, and where the line between its two panes.
    let editor = EDITOR_RIGHT - EDITOR_LEFT;
    let half = EDITOR_LEFT + editor / 2.;
    ui.drag((half - 2., 300.), (half + 98., 300.));
    let dragged = shares(&mut ui);
    assert!(
        (dragged[0] - (editor / 2. + 100.) / editor).abs() < 0.001,
        "{dragged:?}"
    );
    ui.screenshot("wide-pane");
    // A pane keeps at least 120 of what there is.
    ui.drag((half + 102., 300.), (EDITOR_RIGHT - 5., 300.));
    let dragged = shares(&mut ui);
    assert!((dragged[1] - 120. / editor).abs() < 0.001, "{dragged:?}");

    // A third pane is as wide as the others are on average, and the
    // line before it moves only the two panes it lies between.
    ui.key(shortcut('\\'));
    let before = shares(&mut ui);
    assert_eq!(before.len(), 3);
    let line = EDITOR_LEFT + editor * (before[0] + before[1]);
    ui.drag((line + 2., 300.), (line + 42., 300.));
    let after = shares(&mut ui);
    assert!((after[0] - before[0]).abs() < 0.001, "{after:?}");
    assert!(
        (after[1] - before[1] - 40. / editor).abs() < 0.001,
        "{after:?}"
    );
    assert!(
        (after[2] - before[2] + 40. / editor).abs() < 0.001,
        "{after:?}"
    );
}
