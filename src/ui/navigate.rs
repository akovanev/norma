//! What the Go menu does that takes more than the editor: choosing a file
//! or a line in the palette, and looking through the open folders for a
//! name (Go to Definition, Implementations, References).

use std::path::PathBuf;

use gpui::{Context, Window, prelude::*};

use super::{palette::PaletteEvent, workspace::Workspace};
use crate::model::{
    file_list,
    symbols::{self, MAX_PLACES, Place, Query},
};

impl Workspace {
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
            // The keys go back to the text.
            PaletteEvent::Dismissed => editor.focus_pane_at(editor.active_pane(), window, cx),
        });
        cx.notify();
    }
}
