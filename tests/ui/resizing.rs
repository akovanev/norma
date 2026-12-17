//! Dragging the lines between the parts of the window.

use crate::harness::{Ui, shortcut};

pub fn dragging_the_lines() {
    let mut ui = Ui::new("resizing");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let width = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sidebar_width());
    assert_eq!(width(&mut ui), 260.);

    // The line between the sidebar and the text is taken hold of from
    // either side and goes where the mouse goes.
    ui.drag((258., 300.), (358., 300.));
    assert_eq!(width(&mut ui), 360.);
    ui.screenshot("wide-sidebar");
    ui.drag((362., 300.), (262., 310.));
    assert_eq!(width(&mut ui), 260.);

    // Neither side is dragged away altogether (the window is 900 wide).
    ui.drag((258., 300.), (5., 300.));
    assert_eq!(width(&mut ui), 140.);
    ui.drag((138., 300.), (890., 300.));
    assert_eq!(width(&mut ui), 700.);
    ui.drag((698., 300.), (258., 300.));
    assert_eq!(width(&mut ui), 260.);

    // The text was not clicked on or selected through all that.
    assert_eq!(ui.selected(), None);

    // Two panes are as wide as each other until the line between them
    // is dragged; then one takes from the other.
    ui.key(shortcut('\\'));
    let shares = |ui: &mut Ui| ui.editor(|editor, _, _| editor.pane_shares());
    assert_eq!(shares(&mut ui), [0.5, 0.5]);
    ui.drag((578., 300.), (678., 300.));
    let dragged = shares(&mut ui);
    assert!((dragged[0] - 420. / 640.).abs() < 0.001, "{dragged:?}");
    ui.screenshot("wide-pane");
    // A pane keeps at least 120 of the 640 there are.
    ui.drag((682., 300.), (895., 300.));
    let dragged = shares(&mut ui);
    assert!((dragged[1] - 120. / 640.).abs() < 0.001, "{dragged:?}");

    // A third pane is as wide as the others are on average, and the
    // line before it moves only the two panes it lies between.
    ui.key(shortcut('\\'));
    let before = shares(&mut ui);
    assert_eq!(before.len(), 3);
    let line = 260. + 640. * (before[0] + before[1]);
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
