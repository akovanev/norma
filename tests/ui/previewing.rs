//! Files shown as what they stand for: a picture in its tab, and Markdown
//! or an API's spec as a document beside its text.

use crate::harness::EDITOR_RIGHT;
use std::{fs, io::Cursor};

use norma::app::actions::OpenPreviewToSide;
use norma::model::settings::ThemeChoice;

use crate::harness::{TEXT_LEFT, Ui, line_y};

/// Where the wheel is turned over the preview, in the pane to the right.
const PREVIEW_X: f32 = EDITOR_RIGHT - 120.;

/// A PNG of `width` by `height`: a gradient, with a red band across.
fn png(width: u32, height: u32) -> Vec<u8> {
    let pixels = image::RgbImage::from_fn(width, height, |x, y| {
        if y > height / 3 && y < height / 2 {
            image::Rgb([220, 50, 50])
        } else {
            image::Rgb([(x * 255 / width) as u8, (y * 255 / height) as u8, 180])
        }
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(pixels)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

/// Cmd+K V on macOS, Ctrl+K V elsewhere: two keys, one after the other.
fn open_preview_keys(ui: &mut Ui) {
    ui.key(if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    });
    ui.key("v");
}

fn preview(ui: &mut Ui) -> Option<Vec<String>> {
    ui.editor(|editor, _, _| editor.preview_lines())
}

/// Waits until the preview of the file shown says something with `words`
/// in it.
fn wait_for_preview(ui: &mut Ui, words: &str) {
    let what = format!("a preview with “{words}”");
    ui.wait_until(&what, |ui| {
        preview(ui).is_some_and(|lines| lines.iter().any(|line| line.contains(words)))
    });
}

fn pane_titles(ui: &mut Ui, pane: usize) -> Vec<String> {
    ui.editor(move |editor, _, _| editor.pane_tab_titles(pane))
}

const README: &str = "# Previewed 😀\n\nSome **bold** words, `code` and a [link](docs/other.md).\n\n\
## A list\n\n- one\n- two\n  - nested\n1. first\n2. second\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n\
| Name | Kind |\n|---|---|\n| a | b |\n\n> A quote.\n\n---\n\nThe end.\n";

const WIDE: &str = "# Wide\n\n```rust\nfn main() { println!(\"a very long line of code that goes on and on past the edge of the pane, and further\"); }\n```\n\n\
| Name | Description |\n|---|---|\n| a | one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty |\n| b | AVeryLongCellWordThatCannotBeBrokenAnywhere_and_goes_on_and_on_past_the_edge |\n\n\
AVeryLongWordThatCannotBeBrokenAnywhereAndSoItRunsPastTheEdgeOfThePaneAndFurtherStill_and_still_more_and_more\n\nThe end.\n";

const API: &str = r#"openapi: 3.0.3
info:
  title: Petstore
  version: 1.0.0
  description: A sample API with **pets**.
servers:
  - url: https://petstore.example.com/v1
    description: Production
tags:
  - name: pets
    description: Everything about pets
paths:
  /pets:
    get:
      tags: [pets]
      summary: List pets
      parameters:
        - name: limit
          in: query
          description: How many at most
          schema:
            type: integer
            format: int32
      responses:
        "200":
          description: A page of pets
          content:
            application/json:
              schema:
                type: array
                items:
                  $ref: '#/components/schemas/Pet'
        default:
          description: Something went wrong
    post:
      tags: [pets]
      summary: Add a pet
      requestBody:
        required: true
        content:
          application/json:
            schema:
              $ref: '#/components/schemas/Pet'
      responses:
        "201":
          description: Made
  /pets/{petId}:
    delete:
      tags: [pets]
      summary: Remove a pet
      parameters:
        - name: petId
          in: path
          required: true
          schema:
            type: string
      responses:
        "204":
          description: Gone
        "404":
          description: No such pet
components:
  schemas:
    Pet:
      type: object
      required: [id, name]
      properties:
        id:
          type: integer
          format: int64
        name:
          type: string
          description: What it is called
        tag:
          type: string
"#;

const API_JSON: &str = r#"{
  "swagger": "2.0",
  "info": {"title": "Old Store", "version": "2"},
  "host": "api.example.com",
  "basePath": "/v2",
  "paths": {
    "/orders": {
      "put": {"summary": "Update an order", "responses": {"200": {"description": "ok"}}},
      "patch": {"summary": "Patch an order", "responses": {"500": {"description": "broken"}}}
    }
  }
}
"#;

const DIAGRAMS: &str = "# Diagrams\n\n```mermaid\nflowchart LR\n    A[Write ж] --> B{Good?}\n    B -->|Yes| C[Ship 😀]\n    B -->|No| A\n```\n\n\
- In a list:\n\n  ```mermaid\n  sequenceDiagram\n      Alice->>Bob: Hello\n      Bob-->>Alice: Hi\n  ```\n\n\
```mermaid\nthis is not a diagram\n```\n\nThe end.\n";

fn folder(ui: &Ui) -> std::path::PathBuf {
    let root = ui.temp.join("previews");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join("picture.png"), png(320, 200)).unwrap();
    // Larger than the copy that is kept of it.
    fs::write(root.join("wide.png"), png(2600, 120)).unwrap();
    fs::write(root.join("README.md"), README).unwrap();
    fs::write(root.join("diagrams.md"), DIAGRAMS).unwrap();
    fs::write(root.join("wide.md"), WIDE).unwrap();
    fs::write(root.join("docs/other.md"), "# Other\n").unwrap();
    fs::write(root.join("api.yaml"), API).unwrap();
    fs::write(root.join("api.json"), API_JSON).unwrap();
    fs::write(root.join("package.json"), "{\"name\": \"x\"}\n").unwrap();
    root
}

fn picture(ui: &mut Ui, name: &str) -> String {
    let name = name.to_string();
    ui.wait_until("the picture to be read", |ui| {
        ui.file()
            .is_some_and(|file| file.starts_with(&format!("{name}: picture")))
    });
    ui.file().unwrap()
}

pub fn pictures() {
    let mut ui = Ui::new("pictures");
    let root = folder(&ui);
    ui.open_folders(&[&root]);

    ui.click_row("picture.png");
    let shown = picture(&mut ui, "picture.png");
    assert!(
        shown.starts_with("picture.png: picture PNG · 320 × 200 · "),
        "{shown}"
    );
    assert_eq!(ui.tab_titles(), ["picture.png"]);
    ui.screenshot("picture");

    // Nothing typed reaches it, and there is nothing to save.
    ui.type_text("abc");
    ui.key("enter");
    assert_eq!(ui.file(), Some(shown.clone()));
    assert!(!ui.is_dirty(&root.join("picture.png")));
    // A picture has no preview.
    open_preview_keys(&mut ui);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 1);

    // Its size is the picture's, whatever the copy that is drawn.
    ui.click_row("wide.png");
    let wide = picture(&mut ui, "wide.png");
    assert!(wide.contains("2600 × 120"), "{wide}");
    ui.screenshot("wide-picture");

    // Opened again, it is the same tab; changed on disk, it is read again.
    ui.click_row("picture.png");
    assert_eq!(ui.tab_titles(), ["picture.png", "wide.png"]);
    fs::write(root.join("picture.png"), png(64, 48)).unwrap();
    ui.disk_changed(&[root.join("picture.png")]);
    ui.wait_until("the picture to be read again", |ui| {
        ui.file().is_some_and(|file| file.contains("64 × 48"))
    });

    // A file named as a picture that is none is read as text, and can be
    // edited and read again like any other.
    fs::write(root.join("notes.png"), "not a picture\n").unwrap();
    ui.disk_changed(&[root.join("notes.png")]);
    ui.click_row("notes.png");
    ui.wait_until("the text to be read", |ui| {
        ui.file().as_deref() == Some("notes.png: not a picture|")
    });
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("x");
    assert_eq!(ui.file().as_deref(), Some("notes.png: xnot a picture|"));
    ui.wait_for_auto_save();
    assert_eq!(
        fs::read_to_string(root.join("notes.png")).unwrap(),
        "xnot a picture\n"
    );
    fs::write(root.join("notes.png"), "changed\n").unwrap();
    ui.disk_changed(&[root.join("notes.png")]);
    ui.wait_until("the text to be read again", |ui| {
        ui.file().as_deref() == Some("notes.png: changed|")
    });
    ui.action(norma::app::actions::CloseFile);
    ui.click_tab(0);

    // Closing it closes it.
    ui.action(norma::app::actions::CloseFile);
    assert_eq!(ui.tab_titles(), ["wide.png"]);
}

pub fn markdown() {
    let mut ui = Ui::new("markdown-preview");
    let root = folder(&ui);
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.click(TEXT_LEFT + 1., line_y(0));
    assert_eq!(ui.lines()[0], "# Previewed 😀");

    // The preview opens in a new pane to the right; the keyboard stays in
    // the file, and the V is not typed into it.
    open_preview_keys(&mut ui);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 2);
    assert_eq!(pane_titles(&mut ui, 1), ["Preview README.md"]);
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(ui.lines()[0], "# Previewed 😀");
    assert!(!ui.is_dirty(&root.join("README.md")));
    wait_for_preview(&mut ui, "The end.");
    let lines = preview(&mut ui).unwrap();
    assert_eq!(lines[0], "# Previewed 😀");
    assert!(lines.contains(&"Some bold words, code and a link.".to_string()));
    assert!(
        lines.contains(&"Name | Kind\na | b".to_string()),
        "{lines:#?}"
    );
    ui.screenshot("markdown");

    // What is typed shows in the preview, without saving.
    ui.key(if cfg!(target_os = "macos") {
        "cmd-down"
    } else {
        "ctrl-end"
    });
    ui.key("enter");
    ui.type_text("Typed just now");
    wait_for_preview(&mut ui, "Typed just now");
    assert_eq!(preview(&mut ui).unwrap()[0], "# Previewed 😀");

    // A link to a file opens it beside the text, not the preview.
    ui.editor(|editor, window, cx| editor.follow_link_in_preview("docs/other.md#part", window, cx));
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(ui.tab_titles(), ["README.md", "other.md"]);
    assert_eq!(pane_titles(&mut ui, 1), ["Preview README.md"]);
    ui.click_tab(0);
    ui.click(TEXT_LEFT + 1., line_y(0));

    // Asked for again, the same preview is shown, not a second.
    ui.action(OpenPreviewToSide);
    assert_eq!(pane_titles(&mut ui, 1), ["Preview README.md"]);

    // In light colours too.
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Light, cx));
    ui.screenshot("markdown-light");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));

    // Closing the file closes its preview too, and the pane it was alone
    // in.
    ui.action(norma::app::actions::CloseFile);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 1);
    assert_eq!(ui.tab_titles(), ["other.md"]);
    assert!(
        fs::read_to_string(root.join("README.md"))
            .unwrap()
            .ends_with("Typed just now")
    );
}

/// The button left of the split button: always there, greyed out and
/// doing nothing where the file can't be previewed.
pub fn button() {
    use norma::ui::layout::{RowButton, row_button_x};
    let mut ui = Ui::new("preview-button");
    let root = folder(&ui);
    ui.open_folders(&[&root]);
    let y = 28. + 15.;

    // A JSON file that is not a spec: the click does nothing.
    ui.click_row("package.json");
    ui.click(row_button_x(EDITOR_RIGHT, RowButton::Preview), y);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 1);
    ui.screenshot("disabled");

    // Markdown: the click opens the preview to the right.
    ui.click_row("README.md");
    ui.click(row_button_x(EDITOR_RIGHT, RowButton::Preview), y);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 2);
    assert_eq!(pane_titles(&mut ui, 1), ["Preview README.md"]);
    wait_for_preview(&mut ui, "The end.");
    ui.screenshot("enabled");
}

pub fn diagrams() {
    let mut ui = Ui::new("diagrams");
    let root = folder(&ui);
    ui.open_folders(&[&root]);
    ui.click_row("diagrams.md");
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.action(OpenPreviewToSide);
    wait_for_preview(&mut ui, "The end.");
    let lines = preview(&mut ui).unwrap();
    let drawn = |lines: &[String]| {
        lines
            .iter()
            .map(|line| line.matches("[diagram ").count())
            .sum::<usize>()
    };
    // The flowchart and the sequence in the list are drawn; what is not
    // a diagram says so, over its text.
    assert_eq!(drawn(&lines), 2, "{lines:#?}");
    assert!(
        lines.iter().any(|line| line.starts_with("[diagram: ")),
        "{lines:#?}"
    );
    assert!(!lines.iter().any(|line| line.contains("flowchart LR")));
    ui.screenshot("dark");

    // In the colours of the light theme too: drawn again (in its font,
    // so not quite as large).
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Light, cx));
    ui.wait_until("diagrams drawn in light colours", |ui| {
        ui.editor(|editor, _, _| editor.preview_is_dark()) == Some(false)
    });
    assert_eq!(drawn(&preview(&mut ui).unwrap()), 2);
    ui.screenshot("light");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));

    // A diagram typed in is drawn as it is typed.
    ui.key(if cfg!(target_os = "macos") {
        "cmd-down"
    } else {
        "ctrl-end"
    });
    ui.key("enter");
    ui.type_text("```mermaid");
    ui.key("enter");
    ui.type_text("graph TD; X-->Y");
    ui.key("enter");
    ui.type_text("```");
    ui.wait_until("three diagrams", |ui| {
        preview(ui).is_some_and(|lines| drawn(&lines) == 3)
    });
    ui.screenshot("typed");
}

pub fn specs() {
    let mut ui = Ui::new("spec-preview");
    let root = folder(&ui);
    ui.open_folders(&[&root]);
    ui.click_row("api.yaml");
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.action(OpenPreviewToSide);
    assert_eq!(pane_titles(&mut ui, 1), ["Preview api.yaml"]);
    wait_for_preview(&mut ui, "Petstore");
    let lines = preview(&mut ui).unwrap();
    assert_eq!(
        lines,
        [
            "Petstore 1.0.0 (OpenAPI 3.0.3)",
            "## pets",
            "GET /pets — List pets",
            "POST /pets — Add a pet",
            "DELETE /pets/{petId} — Remove a pet",
            "## Schemas",
            "Pet {id: integer (int64), name: string, tag: string}",
        ]
    );
    ui.screenshot("openapi-yaml");

    // Half typed, it can't be read: what was shown stays, and says so.
    ui.key(if cfg!(target_os = "macos") {
        "cmd-up"
    } else {
        "ctrl-home"
    });
    ui.type_text("[");
    ui.wait_until("the preview to say the text can't be read", |ui| {
        preview(ui).is_some_and(|lines| lines.last().is_some_and(|line| line.starts_with('!')))
    });
    assert_eq!(
        preview(&mut ui).unwrap()[0],
        "Petstore 1.0.0 (OpenAPI 3.0.3)"
    );
    ui.screenshot("openapi-half-typed");
    ui.key("backspace");
    ui.wait_until("the preview to read the text again", |ui| {
        preview(ui).is_some_and(|lines| !lines.last().unwrap().starts_with('!'))
    });

    // A second file's preview goes to the pane on the right, beside the
    // first.
    ui.click_row("api.json");
    ui.action(OpenPreviewToSide);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 2);
    assert_eq!(
        pane_titles(&mut ui, 1),
        ["Preview api.yaml", "Preview api.json"]
    );
    wait_for_preview(&mut ui, "Old Store");
    assert_eq!(
        preview(&mut ui).unwrap(),
        [
            "Old Store 2 (Swagger 2.0)",
            "## default",
            "PUT /orders — Update an order",
            "PATCH /orders — Patch an order",
        ]
    );
    ui.screenshot("swagger-json");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Light, cx));
    ui.screenshot("swagger-json-light");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));

    // The preview of JSON that is no spec says what it is not.
    ui.click_row("package.json");
    ui.action(OpenPreviewToSide);
    wait_for_preview(&mut ui, "not an OpenAPI");
    assert_eq!(pane_titles(&mut ui, 1).len(), 3);
}

/// Code, a table and a word too wide for the pane move sideways, by a
/// sideways movement only; the wheel still scrolls the document.
pub fn wide_blocks() {
    let mut ui = Ui::new("wide-blocks");
    let root = folder(&ui);
    ui.open_folders(&[&root]);
    ui.click_row("wide.md");
    open_preview_keys(&mut ui);
    wait_for_preview(&mut ui, "The end.");
    ui.draw();
    ui.screenshot("wide-before");
    // Item 1 is the code, 2 the table. A sideways movement over each
    // moves it; the same movement up and down moves the document instead.
    let x = PREVIEW_X;
    for item in 1..=2 {
        let bounds = ui
            .editor(move |editor, _, _| editor.preview_item_bounds(item))
            .unwrap();
        let y = f32::from(bounds.top()) + f32::from(bounds.size.height) / 2.;
        ui.mouse_move_free(x, y);
        let before = ui.pixels();
        ui.scroll(x, y, -60., 0.);
        let after = ui.pixels();
        if let (Some(before), Some(after)) = (before, after) {
            assert_ne!(before, after, "item {item} did not move sideways");
        }
        ui.screenshot(&format!("wide-{item}"));
    }
    ui.screenshot("wide-after");
}

/// The tab of a preview dragged back onto the pane of its file: the pane
/// it leaves goes, and the one left has the whole width.
pub fn preview_dragged_back() {
    let mut ui = Ui::new("preview-dragged-back");
    let root = folder(&ui);
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.click(TEXT_LEFT + 1., line_y(0));
    open_preview_keys(&mut ui);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 2);
    wait_for_preview(&mut ui, "The end.");
    // The file's pane made narrower than the preview's.
    let line = (EDITOR_RIGHT) / 2.;
    ui.drag((line - 2., 300.), (line - 150., 300.));
    assert!(ui.editor(|editor, _, _| editor.pane_shares())[0] < 0.4);

    let (left, _, y) = ui.pane_tab(1, 0);
    let (_, right, _) = ui.pane_tab(0, 0);
    ui.mouse_down(left + 10., y, false);
    ui.mouse_move(left + 30., y);
    ui.mouse_move(right - 10., y);
    ui.mouse_up(right - 10., y);
    ui.screenshot("dragged-back");
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 1);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_shares()), [1.]);
    // Drawn across the whole editor, not at the share it had.
    let row = ui
        .editor(|editor, _, _| editor.pane_tab_row_bounds(0))
        .unwrap();
    assert!(
        f32::from(row.right()) > EDITOR_RIGHT / 2.,
        "the row of tabs ends at {:?}",
        row.right()
    );

    // The file's tab shown again.
    assert_eq!(pane_titles(&mut ui, 0), ["README.md", "Preview README.md"]);
    let (left, _, y) = ui.pane_tab(0, 0);
    ui.click(left + 20., y);
    ui.screenshot("text-again");
    assert_eq!(ui.lines()[0], "# Previewed 😀");
}
