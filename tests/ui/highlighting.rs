//! Colouring code by what it is.

use crate::harness::{CHAR, TEXT_LEFT, Ui, line_y};

pub fn languages() {
    let mut ui = Ui::new("highlighting");
    let code = ui.code();
    let project = ui.project();
    // Shell scripts, one by its extension and one by its `#!` line only.
    std::fs::write(
        code.join("run.sh"),
        "#!/bin/sh\nNAME=\"world\" # who\ncat <<EOF\nhello $NAME\nEOF\necho done\n",
    )
    .unwrap();
    std::fs::write(
        code.join("deploy"),
        "#!/usr/bin/env bash\nfor f in *.txt; do echo \"$f\"; done\n",
    )
    .unwrap();
    ui.open_folders(&[&code, &project]);

    // Each language is coloured; one screenshot of each to look at.
    ui.click_row("app.py");
    assert_eq!(ui.colors(0), "import:Control os:Variable");
    assert_eq!(ui.colors(5), "class:Keyword Greeter:Type Base:Type");
    // The inside of a string that started lines above.
    assert_eq!(ui.colors(8), "    Twice, if asked.:String");
    ui.screenshot("python");

    ui.click_row("app.js");
    assert_eq!(ui.colors(3), "   in a file. */:Comment");
    assert!(ui.colors(6).contains("/\\s+/g:Regex"));
    assert!(!ui.colors(7).contains("Regex"));
    ui.screenshot("javascript");

    ui.click_row("shapes.ts");
    assert_eq!(ui.colors(0), "export:Control interface:Keyword Shape:Type");
    ui.screenshot("typescript");

    ui.click_row("package.json");
    assert_eq!(ui.colors(3), "\"private\":Variable true:Keyword");
    ui.screenshot("json");

    ui.click_row("index.html");
    assert_eq!(ui.colors(4), "       of the app. -->:Comment");
    assert!(ui.colors(10).starts_with("const:Keyword greet:Variable"));
    ui.screenshot("html");

    ui.click_row("notes.md");
    assert_eq!(ui.colors(0), "# Notes:Heading");
    assert_eq!(ui.colors(11), "# not a heading:String");
    ui.screenshot("markdown");

    ui.click_row("lib.rs");
    // Block comments nest, and a raw string runs over lines.
    assert_eq!(ui.colors(4), "   an area */ and a name. */:Comment");
    assert_eq!(ui.colors(14), "that runs on\"#:String");
    assert_eq!(ui.colors(5), "#[derive(Debug, Clone)]:Attribute");
    let declared = ui.colors(6);
    assert!(declared.contains("Circle:Type") && declared.contains("'a:Keyword"));
    assert!(ui.colors(22).contains("'a':String"));
    ui.screenshot("rust");

    ui.click_row("Program.cs");
    assert_eq!(ui.colors(5), "       which is round. */:Comment");
    // A verbatim string runs over lines, with doubled quotes inside.
    assert_eq!(ui.colors(15), "that runs on\":String");
    let method = ui.colors(10);
    assert!(method.contains("double:Type") && method.contains("Area:Function"));
    ui.screenshot("csharp");

    ui.click_row("server.go");
    assert_eq!(ui.colors(9), "   which is round. */:Comment");
    // A raw string runs over lines.
    assert_eq!(ui.colors(16), "that runs on`:String");
    let method = ui.colors(18);
    assert!(method.contains("Circle:Type") && method.contains("Area:Function"));
    let served = ui.colors(22);
    assert!(served.contains("ResponseWriter:Type") && served.contains("Request:Type"));
    ui.screenshot("go");

    ui.click_row("run.sh");
    assert_eq!(ui.colors(1), "NAME:Variable \"world\":String # who:Comment");
    // A heredoc runs over lines, its variables expanded, up to its word.
    assert_eq!(ui.colors(3), "hello :String $NAME:Variable");
    assert_eq!(ui.colors(4), "EOF:String");
    assert_eq!(ui.colors(5), "echo:Function");
    ui.screenshot("shell");

    // A file with no extension goes by its `#!` line.
    ui.click_row("deploy");
    assert_eq!(ui.colors(0), "#!/usr/bin/env bash:Comment");
    assert_eq!(
        ui.colors(1),
        "for:Control f:Variable in:Control do:Control echo:Function \":String $f:Variable \":String done:Control"
    );

    // A file in no known language is left plain.
    ui.click_row("notes.txt");
    assert_eq!(ui.colors(0), "");

    // Typing changes the colours from there on down: opening a string
    // above turns the code under it into text, and undoing that turns it
    // back.
    ui.click_row("app.py");
    assert_eq!(
        ui.colors(1),
        "from:Control typing:Variable import:Control List:Type"
    );
    ui.click(TEXT_LEFT + 20. * CHAR, line_y(0));
    ui.type_text(" \"\"\"");
    assert_eq!(ui.colors(0), "import:Control os:Variable \"\"\":String");
    assert_eq!(ui.colors(1), "from typing import List:String");
    ui.screenshot("python-string-opened");
    ui.key(crate::harness::shortcut('z'));
    ui.key(crate::harness::shortcut('z'));
    assert_eq!(
        ui.colors(1),
        "from:Control typing:Variable import:Control List:Type"
    );

    // A selection and the caret still sit on the coloured text.
    ui.click_row("app.js");
    ui.drag(
        (TEXT_LEFT + 4. * CHAR, line_y(5)),
        (TEXT_LEFT + 14. * CHAR, line_y(6)),
    );
    ui.screenshot("javascript-selected");
}
