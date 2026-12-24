//! What the Go menu does that takes more than the editor: choosing a file
//! or a line in the palette, and looking through the open folders for a
//! name (Go to Definition, Implementations, References). And going where
//! a link in an answer of the assistant leads, which is the same.

use std::path::PathBuf;

use gpui::{Context, Window, prelude::*};

use super::{palette::PaletteEvent, sidebar::SidebarView, workspace::Workspace};
use crate::model::{
    buffer::{Position, Selection},
    code_link::{self, Target},
    file_list,
    symbols::{self, MAX_PLACES, Place, Query},
};

/// A file larger than this is not read to find where a line of it starts.
const MAX_READ: u64 = 8 * 1024 * 1024;

/// What the path of a link was found to be.
enum Found {
    /// A file, and what to select in it (the caret alone, at a line, or
    /// whole lines of a range), if a line was written.
    File(PathBuf, Option<Selection>),
    Folder(PathBuf),
}

impl Workspace {
    /// Add to Chat: the lines of the file shown that the editor gives
    /// (the selection's, or the part under the caret or the right click)
    /// attached to the assistant's message, which takes the keyboard.
    pub fn add_to_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // With no provider set up there is no chat to give them to.
        if self.no_assistant() {
            return;
        }
        let Some(lines) = self
            .editor
            .update(cx, |editor, cx| editor.take_chat_lines(cx))
        else {
            return;
        };
        self.assistant.update(cx, |assistant, cx| {
            let attachment =
                assistant.attachment_of(lines.path, false, Some(lines.lines), lines.name);
            assistant.attach_file(attachment, window, cx);
        });
    }

    /// Create Task from Chat: the conversation shown has its model draft
    /// a task of what is selected of it, or of all that was said.
    pub fn create_task_from_chat(&mut self, cx: &mut Context<Self>) {
        // With no provider set up there is no model to draft it.
        if self.no_assistant() {
            return;
        }
        self.assistant
            .update(cx, |assistant, cx| assistant.draft_from_shown(cx));
    }

    /// Find in Chat (`all` false) and Search All Chats: the sheet that
    /// searches what was said, over the assistant.
    pub fn search_chats(&mut self, all: bool, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, cx| assistant.open_search(all, cx));
    }

    /// Shows the palette, to choose a file of the open folders by name.
    pub fn go_to_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let roots = self.folders(cx);
        let (recent, lines) = {
            let editor = self.editor.read(cx);
            (editor.open_paths(), editor.line_count())
        };
        self.palette.update(cx, |palette, cx| {
            palette.show_files(roots, recent, lines, window, cx)
        });
    }

    /// Shows the palette, to choose a line of the file being shown.
    pub fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let roots = self.folders(cx);
        let editor = self.editor.read(cx);
        let Some(lines) = editor.line_count() else {
            return;
        };
        let recent = editor.open_paths();
        self.palette.update(cx, |palette, cx| {
            palette.show_line(roots, recent, lines, window, cx)
        });
    }

    /// Looks through the open folders for where the name at the caret is
    /// declared, implemented or used, as `query` asks, on a background
    /// thread. One declaration or implementation is gone to at once;
    /// otherwise the places are shown in the palette to choose from.
    pub fn go_to_symbol(&mut self, query: Query, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let Some(request) = editor.symbol_request(query) else {
            return;
        };
        let open = editor.unsaved_texts();
        let roots = self.folders(cx);
        self.symbol_search += 1;
        let search = self.symbol_search;
        let name = request.name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let places = cx
                .background_spawn(async move {
                    let files: Vec<PathBuf> = file_list::list(&roots)
                        .into_iter()
                        .map(|file| file.path)
                        .collect();
                    symbols::search(&request, &files, &open)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                // Another was asked for since.
                if this.symbol_search == search {
                    this.found_places(query, &name, places, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Goes where a link in an answer leads, found on a background thread:
    /// a file of the open folders (at its line, if it says one, or with the
    /// lines of a range selected whole), or where
    /// a name is declared in them, as Go to Definition does. What is not
    /// found is said in the palette. Only the newest question is answered:
    /// it shares its count with the name search.
    pub fn follow_code_link(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.editor.read(cx).unsaved_texts();
        let roots = self.folders(cx);
        self.symbol_search += 1;
        let search = self.symbol_search;
        match target {
            Target::File {
                path,
                line,
                column,
                end,
            } => {
                let written = path.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let found = cx
                        .background_spawn(async move {
                            let Some(file) = code_link::find_file(&path, &roots) else {
                                return code_link::find_folder(&path, &roots).map(Found::Folder);
                            };
                            // Where the line's text starts, or the column,
                            // or where the lines of a range end, is read
                            // from the text; in a file too large to read,
                            // the caret goes to the start of the line, and
                            // a range to the start of the line after it
                            // (the editor keeps it inside the text).
                            let selection = line.map(|line| {
                                let text = open
                                    .iter()
                                    .find(|(open, _)| *open == file)
                                    .map(|(_, text)| text.clone())
                                    .or_else(|| {
                                        let size = std::fs::metadata(&file).ok()?.len();
                                        (size <= MAX_READ).then_some(())?;
                                        std::fs::read_to_string(&file).ok()
                                    });
                                match (text, end) {
                                    (Some(text), Some(end)) => {
                                        code_link::lines_in(&text, line, end)
                                    }
                                    (Some(text), None) => Selection::caret(code_link::position_in(
                                        &text, line, column,
                                    )),
                                    (None, Some(end)) => Selection {
                                        anchor: Position::new(line.saturating_sub(1), 0),
                                        head: Position::new(end, 0),
                                    },
                                    (None, None) => {
                                        Selection::caret(Position::new(line.saturating_sub(1), 0))
                                    }
                                }
                            });
                            Some(Found::File(file, selection))
                        })
                        .await;
                    this.update_in(cx, |this, window, cx| {
                        if this.symbol_search != search {
                            return;
                        }
                        match found {
                            Some(Found::File(file, Some(selection))) => {
                                this.editor.update(cx, |editor, cx| {
                                    editor.go_to_range(file, selection, window, cx)
                                })
                            }
                            Some(Found::File(file, None)) => {
                                this.editor.update(cx, |editor, cx| {
                                    editor.open(file, cx);
                                    editor.focus_pane_at(editor.active_pane(), window, cx);
                                })
                            }
                            // A folder is shown where the folders are.
                            Some(Found::Folder(folder)) => {
                                this.show_in_sidebar(SidebarView::Explorer, cx);
                                this.sidebar
                                    .update(cx, |sidebar, cx| sidebar.reveal_folder(&folder, cx));
                            }
                            // `response.json` was not a file: maybe a member.
                            None if let Some(name) = code_link::as_name(&written) => {
                                this.follow_code_link(name, window, cx)
                            }
                            None => {
                                let title =
                                    format!("No file or folder ‘{written}’ in the open folders");
                                this.palette.update(cx, |palette, cx| {
                                    palette.show_places(title, Vec::new(), window, cx)
                                });
                            }
                        }
                    })
                    .ok();
                })
                .detach();
            }
            Target::Name { name, owner, near } => {
                let shown = name.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let places = cx
                        .background_spawn(async move {
                            let files: Vec<PathBuf> = file_list::list(&roots)
                                .into_iter()
                                .map(|file| file.path)
                                .collect();
                            let near = near.and_then(|near| code_link::find_file(&near, &roots));
                            code_link::find_name(
                                &name,
                                owner.as_deref(),
                                near.as_deref(),
                                &files,
                                &open,
                            )
                        })
                        .await;
                    this.update_in(cx, |this, window, cx| {
                        if this.symbol_search == search {
                            this.found_places(Query::Definitions, &shown, places, window, cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    fn found_places(
        &mut self,
        query: Query,
        name: &str,
        places: Vec<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if query != Query::References
            && let [place] = places.as_slice()
        {
            let (path, position) = (place.path.clone(), place.position());
            self.editor
                .update(cx, |editor, cx| editor.go_to(path, position, window, cx));
            return;
        }
        let count = match places.len() {
            MAX_PLACES => format!("{MAX_PLACES}+"),
            count => count.to_string(),
        };
        let plural = places.len() != 1;
        let title = match (query, places.is_empty()) {
            (Query::Definitions, true) => format!("No definition found for ‘{name}’"),
            (Query::Implementations, true) => format!("No implementations found for ‘{name}’"),
            (Query::References, true) => format!("No references found for ‘{name}’"),
            (Query::Definitions, false) => format!("{count} definitions of ‘{name}’"),
            (Query::Implementations, false) => format!("{count} implementations of ‘{name}’"),
            (Query::References, false) => format!(
                "{count} reference{} to ‘{name}’",
                if plural { "s" } else { "" }
            ),
        };
        self.palette.update(cx, |palette, cx| {
            palette.show_places(title, places, window, cx)
        });
    }

    /// Does what was chosen in the palette.
    pub(super) fn palette_chose(
        &mut self,
        event: &PaletteEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *event == PaletteEvent::Dismissed {
            // The keys go back to the text.
            self.focus_text(window, cx);
            cx.notify();
            return;
        }
        self.editor.update(cx, |editor, cx| match event {
            PaletteEvent::Open(path) => {
                editor.open(path.clone(), cx);
                editor.focus_pane_at(editor.active_pane(), window, cx);
            }
            PaletteEvent::GoToLine { line, column } => {
                editor.go_to_line(*line, *column, window, cx)
            }
            PaletteEvent::GoTo(place) => {
                editor.go_to(place.path.clone(), place.position(), window, cx)
            }
            PaletteEvent::Dismissed => {}
        });
        cx.notify();
    }
}
