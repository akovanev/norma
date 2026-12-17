//! A conversation with the assistant written out as Markdown and as a
//! PDF, from the menu of its tab.
//!
//! The system's panel that asks where can't be answered here, so the
//! files are written by the method behind it.

use std::{cell::RefCell, fs, path::PathBuf, rc::Rc};

use orion::app::actions::ToggleAssistant;
use orion::model::agent::{Event, Tool};
use orion::ui::assistant::export::Format;

use crate::harness::Ui;

/// The first tab of the assistant, under the in-window menu bar.
const FIRST_TAB: (f32, f32) = (30., 28. + 15.);

const ANSWER: &str = "## Збереження\n\nЗміни зберігаються **самі**, у `saving.rs`:\n\n```rust\nconst DELAY: u64 = 1;";

fn tab_menu(ui: &mut Ui) -> Option<Vec<(&'static str, bool)>> {
    ui.assistant(|assistant, _, _| assistant.tab_menu())
}

/// Writes the conversation being shown out to `path`, and says how it
/// went.
fn export(ui: &mut Ui, format: Format, path: PathBuf) -> Result<(), String> {
    let done = Rc::new(RefCell::new(None));
    let result = done.clone();
    ui.assistant(|assistant, _, cx| {
        let written = assistant.export_shown(format, path, cx);
        cx.spawn(async move |_, _| {
            *result.borrow_mut() = Some(written.await);
        })
        .detach();
    });
    for _ in 0..500 {
        ui.draw();
        if let Some(result) = done.borrow_mut().take() {
            return result;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the conversation was not written");
}

pub fn conversation() {
    let mut ui = Ui::new("exporting");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.action(ToggleAssistant);
    assert_eq!(tab_menu(&mut ui), None);

    // A right click on the tab opens its menu. Nothing was said yet, so
    // its items can't be chosen, and nothing is written.
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    let items = |able| {
        Some(vec![
            ("Export as Markdown…", able),
            ("Export as PDF…", able),
        ])
    };
    assert_eq!(tab_menu(&mut ui), items(false));
    ui.screenshot("nothing-said");
    ui.click_context_item(FIRST_TAB, 0, 0);
    assert_eq!(tab_menu(&mut ui), items(false));
    let nowhere = ui.temp.join("nothing.md");
    assert_eq!(
        export(&mut ui, Format::Markdown, nowhere.clone()),
        Err("Nothing was said in it.".to_string())
    );
    assert!(!nowhere.exists());
    // A click anywhere else puts the menu away.
    ui.click(600., 300.);
    assert_eq!(tab_menu(&mut ui), None);

    // A question, a note of the panel's own (nothing is installed here),
    // and an answer in two blocks with a tool between them.
    ui.type_text("how does saving work?");
    ui.assistant(|assistant, _, cx| {
        assistant.send(cx);
        let said = |block: &str, text: &str| Event::Said {
            block: block.to_string(),
            text: text.to_string(),
        };
        assistant.hear(
            vec![
                said("m1/0", "Спершу подивлюся."),
                Event::ToolUsed(Tool {
                    id: "t1".to_string(),
                    name: "Read".to_string(),
                    summary: "src/ui/editor/saving.rs".to_string(),
                    is_path: true,
                    detail: "{}".to_string(),
                    is_diff: false,
                }),
                Event::ToolAnswered {
                    id: "t1".to_string(),
                    text: "SECRET OF THE TOOL".to_string(),
                    failed: false,
                },
                said("m1/1", ANSWER),
            ],
            cx,
        )
    });
    let tabs = ui.assistant(|assistant, _, _| assistant.titles());
    assert_eq!(tabs, ["how does saving work?"]);

    // Now the items can be chosen, and the tab is where it was.
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    assert_eq!(tab_menu(&mut ui), items(true));
    ui.screenshot("menu");
    // Choosing one puts the menu away and asks where, which nothing
    // here can answer.
    ui.click_context_item(FIRST_TAB, 1, 0);
    assert_eq!(tab_menu(&mut ui), None);
    assert!(!ui.assistant(|assistant, _, _| assistant.menu_is_open()));

    // The question and the answer, one answer for the turn: not the
    // tool, nor the note. The code the answer stopped in is closed.
    let markdown = ui.temp.join("out.md");
    assert_eq!(export(&mut ui, Format::Markdown, markdown.clone()), Ok(()));
    assert_eq!(
        fs::read_to_string(&markdown).unwrap(),
        format!(
            "# how does saving work?\n\n---\n\n## You\n\nhow does saving work?\n\n---\n\n\
             ## Assistant\n\nСпершу подивлюся.\n\n{ANSWER}\n```\n"
        )
    );

    let pdf = ui.temp.join("out.pdf");
    assert_eq!(export(&mut ui, Format::Pdf, pdf.clone()), Ok(()));
    let written = fs::read(&pdf).unwrap();
    assert!(written.starts_with(b"%PDF-"));
    assert!(written.ends_with(b"%%EOF\n"));
    // The system's fonts, of which only the letters used are in it.
    assert!(
        written.len() > 1_000 && written.len() < 300_000,
        "{}",
        written.len()
    );

    // A file that is there is replaced only because it was asked for by
    // name; one that can't be written says why and leaves nothing.
    assert_eq!(export(&mut ui, Format::Markdown, pdf.clone()), Ok(()));
    assert!(fs::read_to_string(&pdf).unwrap().starts_with("# how does"));
    let missing = ui.temp.join("no-such-folder").join("out.md");
    assert!(export(&mut ui, Format::Markdown, missing.clone()).is_err());
    assert!(!missing.exists());
}
