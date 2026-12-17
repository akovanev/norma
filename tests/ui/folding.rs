//! Folding parts of the text away under their first line.

use std::fs;

use orion::app::actions::{Fold, FoldAll, ToggleWordWrap, Unfold, UnfoldAll};

use crate::harness::{Ui, layout_sidebar_width, line_y, shortcut};

/// Twenty-four lines, the last one empty.
const CODE: &str = "\
use std::fmt;

struct Shape {
    width: f64,
    height: f64,
}

impl Shape {
    fn area(&self) -> f64 {
        let w = self.width; // the widest line of them all, which is folded away with the rest of this

        w * self.height
    }

    fn name(&self) -> &str {
        \"shape\"
    }
}

fn main() {
    let shape = Shape { width: 2.0, height: 3.0 };
    println!(\"{}\", shape.area());
}
";

/// Eleven lines, the last one empty, with the braces on lines of their
/// own.
const BRACES: &str = "\
namespace Shapes
{
    public class Circle
    {
        public double Area()
        {
            return 3.14;
        }
    }
}
";

/// Where the gutter of a file of ten to ninety-nine lines ends and its
/// text starts.
const TEXT_LEFT: f32 = layout_sidebar_width() + 44.;
/// The middle of the strip of marks that fold, at the end of the gutter.
const MARK: f32 = TEXT_LEFT - 8.;

pub fn folding() {
    let mut ui = Ui::new("folding");
    let root = ui.project();
    let path = root.join("src/shape.rs");
    fs::write(&path, CODE).unwrap();
    fs::write(root.join("src/Circle.cs"), BRACES).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("src");
    let folded = |ui: &mut Ui| ui.editor(|editor, _, _| editor.folded_lines());
    let rows = |ui: &mut Ui| ui.editor(|editor, _, _| editor.row_count());

    // Where the opening brace is on a line of its own, the mark is beside
    // the heading, and the brace is folded away with the body.
    ui.click_row("Circle.cs");
    ui.click(MARK, line_y(5));
    assert_eq!(folded(&mut ui), [] as [usize; 0]);
    ui.click(MARK, line_y(4));
    assert_eq!(folded(&mut ui), [4]);
    assert_eq!(rows(&mut ui), 9);
    ui.click(TEXT_LEFT + 1., line_y(5));
    assert_eq!(ui.caret(), (7, 0));
    ui.screenshot("braces");
    // From the brace, Fold folds the body it opens.
    ui.click(TEXT_LEFT + 1., line_y(3));
    assert_eq!(ui.caret().0, 3);
    ui.action(Fold);
    assert_eq!(folded(&mut ui), [2, 4]);
    assert_eq!(ui.caret(), (2, "    public class Circle".len()));
    assert_eq!(rows(&mut ui), 6);

    ui.click_row("shape.rs");
    ui.click(TEXT_LEFT + 1., line_y(0));
    assert_eq!(rows(&mut ui), 24);
    ui.screenshot("unfolded");

    // A click on the mark beside a line folds what is under it: the body
    // of `area`, up to its closing brace. The caret stays where it was.
    ui.click(MARK, line_y(8));
    assert_eq!(folded(&mut ui), [8]);
    assert_eq!(rows(&mut ui), 21);
    assert_eq!(ui.caret(), (0, 0));
    ui.screenshot("one-folded");
    // Beside a line with nothing under it, a click is a click in the
    // gutter like any other.
    ui.click(MARK, line_y(1));
    assert_eq!(folded(&mut ui), [8]);

    // The row under the folded line is the closing brace, and the arrows
    // go past what is folded away, not into it.
    ui.click(TEXT_LEFT + 1., line_y(9));
    assert_eq!(ui.caret(), (12, 0));
    ui.key("up");
    assert_eq!(ui.caret().0, 8);
    ui.key("down");
    assert_eq!(ui.caret(), (12, 0));
    ui.key("left");
    assert_eq!(ui.caret(), (8, "    fn area(&self) -> f64 {".len()));
    ui.key("right");
    assert_eq!(ui.caret(), (12, 0));
    // What is selected across a fold takes what is folded away along.
    ui.key("shift-up");
    assert_eq!(
        ui.selected().as_deref(),
        Some(
            "    fn area(&self) -> f64 {\n        let w = self.width; // the widest line of them all, which is folded away with the rest of this\n\n        w * self.height\n"
        )
    );

    // A fold stays with its line when lines come and go above it.
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.key("enter");
    assert_eq!(folded(&mut ui), [9]);
    assert_eq!(rows(&mut ui), 22);
    ui.key(shortcut('z'));
    assert_eq!(folded(&mut ui), [8]);
    assert_eq!(ui.lines().len(), 24);

    // Fold, from the menu or the keyboard, folds what the caret is in:
    // first the function, then the `impl` around it. The caret goes to
    // the line that is left.
    ui.click(TEXT_LEFT + 80., line_y(12));
    assert_eq!(ui.caret().0, 15);
    ui.action(Fold);
    assert_eq!(folded(&mut ui), [8, 14]);
    assert_eq!(ui.caret(), (14, "    fn name(&self) -> &str {".len()));
    ui.action(Fold);
    assert_eq!(folded(&mut ui), [7, 8, 14]);
    assert_eq!(ui.caret(), (7, "impl Shape {".len()));
    assert_eq!(rows(&mut ui), 15);
    // Unfold shows it again, with what was folded inside it still folded.
    ui.action(Unfold);
    assert_eq!(folded(&mut ui), [8, 14]);
    assert_eq!(rows(&mut ui), 20);

    ui.action(FoldAll);
    assert_eq!(folded(&mut ui), [2, 7, 8, 14, 19]);
    assert_eq!(rows(&mut ui), 11);
    assert_eq!(ui.caret().0, 7);
    ui.screenshot("all-folded");
    ui.action(UnfoldAll);
    assert_eq!(folded(&mut ui), [] as [usize; 0]);
    assert_eq!(rows(&mut ui), 24);

    // What is found in a part that is folded away is shown.
    ui.click(MARK, line_y(7));
    assert_eq!(folded(&mut ui), [7]);
    ui.editor(|editor, window, cx| {
        editor.open_find(window, cx);
        editor.set_find_query("w * self", window, cx);
        editor.find_next(window, cx);
    });
    assert_eq!(ui.selected().as_deref(), Some("w * self"));
    assert_eq!(folded(&mut ui), [] as [usize; 0]);
    ui.editor(|editor, window, cx| editor.close_find(window, cx));

    // So is what Undo brings back: the caret is never left in a line
    // that can't be seen.
    ui.click(TEXT_LEFT + 40., line_y(20));
    assert_eq!(ui.caret().0, 20);
    ui.type_text("x");
    ui.click(MARK, line_y(19));
    assert_eq!(folded(&mut ui), [19]);
    assert_eq!(ui.caret(), (19, "fn main() {".len()));
    ui.key(shortcut('z'));
    assert_eq!(ui.caret().0, 20);
    assert_eq!(folded(&mut ui), [] as [usize; 0]);
    assert_eq!(rows(&mut ui), 24);

    // Typing at the end of a folded line goes in there; a new line under
    // it is shown, the caret being on it.
    ui.click(MARK, line_y(19));
    ui.click(TEXT_LEFT + 300., line_y(19));
    assert_eq!(ui.caret(), (19, "fn main() {".len()));
    ui.type_text(" ");
    assert_eq!(folded(&mut ui), [19]);
    ui.key("enter");
    assert_eq!(ui.caret().0, 20);
    assert_eq!(folded(&mut ui), [] as [usize; 0]);
    ui.key(shortcut('z'));
    ui.key(shortcut('z'));
    assert_eq!(ui.lines().len(), 24);

    // Each pane folds the file its own way, wrapped or not.
    ui.click(MARK, line_y(2));
    assert_eq!(rows(&mut ui), 22);
    ui.key(shortcut('\\'));
    assert_eq!(ui.panes().len(), 2);
    assert_eq!(rows(&mut ui), 24);
    ui.editor(|editor, _, cx| editor.toggle_fold(8, cx));
    assert_eq!(rows(&mut ui), 21);
    ui.action(ToggleWordWrap);
    assert!(rows(&mut ui) > 21);
    let wrapped = rows(&mut ui);
    ui.editor(|editor, _, cx| editor.toggle_fold(8, cx));
    assert!(rows(&mut ui) > wrapped + 3);
    ui.screenshot("two-panes");
    ui.editor(|editor, window, cx| editor.focus_pane_at(0, window, cx));
    assert_eq!(folded(&mut ui), [2]);
    ui.action(ToggleWordWrap);
    assert_eq!(rows(&mut ui), 22);

    // Nothing of this changes the file.
    ui.wait_for_auto_save();
    assert_eq!(fs::read_to_string(&path).unwrap(), CODE);
}
