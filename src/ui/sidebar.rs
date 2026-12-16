//! The left side of the window: the tree of open folders.

use gpui::{
    ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, div, prelude::*, px, uniform_list,
};

use super::{
    layout::{INDENT, ROW_HEIGHT, SIDEBAR_HEADER_HEIGHT, SIDEBAR_WIDTH},
    theme::theme,
    workspace::Workspace,
};
use crate::{
    app::actions::OpenFolder,
    model::{file_tree::Row, paths::workspace_name},
};

impl Workspace {
    pub(crate) fn click_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard now belongs to the tree, not to the text.
        window.blur(cx);
        let Some(row) = self.tree.rows().get(index) else {
            return;
        };
        let path = row.path.clone();
        self.selected = Some((row.root, path.clone()));
        if !row.is_dir {
            self.open_file(path, cx);
        } else if let Some(read) = self.tree.toggle(index) {
            self.load(read, cx);
        }
        cx.notify();
    }

    pub(crate) fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let sidebar = div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            // A right-click that no row has taken: the empty part.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_context_menu(None, event.position, cx)
                }),
            );

        if self.tree.roots().is_empty() {
            return sidebar.child(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_color(theme.text_muted)
                            .child("No folder opened."),
                    )
                    .child(
                        div()
                            .id("open-folder")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .bg(theme.accent)
                            .text_color(gpui::white())
                            .flex()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| style.opacity(0.9))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(OpenFolder), cx)
                            })
                            .child("Open Folder"),
                    ),
            );
        }

        let title = match &self.workspace_file {
            Some(file) => workspace_name(file).to_uppercase(),
            None => "FOLDERS".to_string(),
        };
        sidebar
            .child(
                div()
                    .h(px(SIDEBAR_HEADER_HEIGHT))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(div().truncate().child(title)),
            )
            .children(
                self.name_input
                    .as_ref()
                    .map(|input| self.render_name_input(input, cx)),
            )
            .child(
                // Only the rows that are scrolled into view are built.
                uniform_list(
                    "file-tree",
                    self.tree.rows().len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                        let rows = this.tree.rows();
                        let range = range.start.min(rows.len())..range.end.min(rows.len());
                        range
                            .map(|index| {
                                let row = &rows[index];
                                let unsaved = this.editor.read(cx).is_dirty(&row.path);
                                let selected =
                                    this.selected.as_ref().is_some_and(|(root, path)| {
                                        *root == row.root && *path == row.path
                                    });
                                render_row(index, row, selected, unsaved)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.click_row(index, window, cx)
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                            this.open_context_menu(Some(index), event.position, cx);
                                            // Not also the sidebar's menu.
                                            cx.stop_propagation();
                                        }),
                                    )
                            })
                            .collect()
                    }),
                )
                .flex_1(),
            )
    }
}

fn render_row(index: usize, row: &Row, selected: bool, unsaved: bool) -> Stateful<Div> {
    let theme = theme();
    let chevron = match (row.is_dir, row.expanded) {
        (true, true) => "▾",
        (true, false) => "▸",
        (false, _) => "",
    };
    div()
        .id(index)
        .h(px(ROW_HEIGHT))
        .w_full()
        .pl(px(8. + INDENT * row.depth as f32))
        .pr_2()
        .flex()
        .items_center()
        .gap_1()
        .when(selected, |this| this.bg(theme.selected))
        .when(!selected, |this| this.hover(|style| style.bg(theme.hover)))
        .when(row.unreadable, |this| this.text_color(theme.text_muted))
        // Root folders stand out from what is inside them.
        .when(row.depth == 0, |this| this.font_weight(FontWeight::BOLD))
        .child(
            div()
                .w(px(12.))
                .flex_none()
                .text_color(theme.text_muted)
                .child(chevron),
        )
        .child(
            div()
                .flex_1()
                .truncate()
                .child(SharedString::from(row.name.clone())),
        )
        // A dot marks a file with unsaved changes.
        .children(unsaved.then(|| div().flex_none().child("●")))
}
