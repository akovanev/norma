//! The folder of the project a conversation works in: a chip under the
//! message, whose menu lists the project's folders, the one it works in
//! ticked.
//!
//! Until something is sent, a conversation works in the default folder:
//! the folder of the project the file shown in the editor is in, else the
//! project's first by name; in No project, the scratch folder (and no
//! chip). Once its provider is started, or a folder is chosen, it keeps
//! its own (`Chat::folder`, kept with it). Its provider is started there
//! (`Options::folder`) and may reach the project's other folders
//! (`Options::also`), never another project's.
//!
//! Choosing another folder for a conversation whose provider works in a
//! folder (Claude Code, Codex, the orchestrator) ends that provider, as a
//! folder taken out of the project does, and the next message starts it
//! in the new one; Claude Code and Codex keep a conversation for the
//! folder it began in, so it is not gone on with (`resume` is dropped)
//! and what was said goes with the next message
//! (`Chat::carries_earlier`). A note says so. Ollama is only told.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Instant,
};

use gpui::{
    Anchor, AnyElement, Bounds, ClickEvent, Context, Pixels, Point, SharedString, Window, anchored,
    canvas, deferred, div, prelude::*, px,
};

use super::{AssistantPanel, Chat, MENU_ROW_HEIGHT, Menu, MenuKind};
use crate::ui::{
    icons::{self, icon},
    theme::theme,
};

/// How tall the chip is.
const CHIP_HEIGHT: f32 = 20.;

/// How much higher the box of the message is, once something was said,
/// for the chip under it: the chip and the gap over it.
pub const FOLDER_ROW_HEIGHT: f32 = CHIP_HEIGHT + 6.;

/// Where the chip and the rows of its menu were painted last.
#[derive(Default)]
pub(super) struct FolderSpots {
    chip: Rc<RefCell<Option<Bounds<Pixels>>>>,
    rows: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
}

/// A folder as the chip and the menu say it: its last component.
pub(super) fn name_of(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

impl Chat {
    /// Its provider, which works in the folder it was started in, ends:
    /// the next message starts it anew. A turn under way stops, saying
    /// `why`.
    pub(super) fn end_for_folder(&mut self, now: Instant, why: &str) {
        self.session = None;
        self._woken = None;
        self.started_in = None;
        self.resuming = false;
        self.agents.clear();
        self.settle(None);
        self.finish_tools();
        if self.busy {
            self.end(now);
            self.stopping = false;
            self.note(why, true);
            self.turn_changed();
        }
    }
}

impl AssistantPanel {
    /// The folders a conversation may work in: the project's, or with
    /// none, the panel's own (No project's scratch folder).
    pub(super) fn project_folders(&self) -> Vec<PathBuf> {
        if self.folders.is_empty() {
            self.folder.iter().cloned().collect()
        } else {
            self.folders.clone()
        }
    }

    /// The folder of the project the file shown in the editor is in (the
    /// deepest, if one is inside another).
    fn editor_folder(&self) -> Option<&PathBuf> {
        let shown = self.shown_file.as_ref()?;
        self.folders
            .iter()
            .filter(|folder| shown.starts_with(folder))
            .max_by_key(|folder| folder.components().count())
    }

    /// Where a conversation that chose none works.
    fn default_folder(&self) -> Option<PathBuf> {
        if self.folders.is_empty() {
            return self.folder.clone();
        }
        self.editor_folder().or(self.folders.first()).cloned()
    }

    /// The folder `chat` works in: its own while it is the project's,
    /// else the default; an agent's tab, its conversation's.
    pub(super) fn folder_of(&self, chat: &Chat) -> Option<PathBuf> {
        if let Some(of) = &chat.agent_of
            && let Some(at) = self.index_of(of.parent)
        {
            return self.folder_of(&self.chats[at]);
        }
        if self.folders.is_empty() {
            return self.folder.clone();
        }
        match &chat.folder {
            Some(folder) if self.folders.contains(folder) => Some(folder.clone()),
            _ => self.default_folder(),
        }
    }

    /// The workspace says which file the editor shows (at every change
    /// of it, so nothing is drawn again unless the default folder moved).
    pub fn set_shown_file(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        if self.shown_file.as_deref() == path {
            return;
        }
        let before = self.editor_folder().cloned();
        self.shown_file = path.map(Path::to_path_buf);
        if self.editor_folder() != before.as_ref() {
            cx.notify();
        }
    }

    /// The project's folders changed (`set_place`): each conversation goes
    /// on in its own while that is still the project's; one whose folder
    /// was taken out works in the default one, and its provider, if it
    /// works in a folder, ends. The others are told what the project's
    /// other folders are now.
    pub(super) fn follow_folders(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let folders = self.folders.clone();
        for index in 0..self.chats.len() {
            if self.chats[index].agent_of.is_some() {
                continue;
            }
            let gone = match &self.chats[index].folder {
                Some(folder) if !folders.is_empty() && !folders.contains(folder) => {
                    Some(folder.clone())
                }
                _ => None,
            };
            if gone.is_some() {
                self.chats[index].folder = None;
            }
            let works_in = self.folder_of(&self.chats[index]);
            let chat = &mut self.chats[index];
            if chat.session.is_some() {
                if chat.provider.needs_folder() {
                    if chat.started_in != works_in {
                        chat.end_for_folder(
                            now,
                            "Stopped: the folder it worked in is no longer open.",
                        );
                    } else if let Some(session) = &chat.session {
                        session.set_also(&folders);
                    }
                } else if let Some(session) = &chat.session {
                    // One that does not is only told where the user is.
                    session.set_folder(works_in.as_deref());
                    session.set_also(&folders);
                    chat.started_in = works_in.clone();
                }
            }
            if let Some(gone) = gone
                && chat.is_begun()
            {
                // Its provider keeps the conversation for the folder it
                // began in.
                chat.resume = None;
                let now_in = works_in.as_deref().map_or("no folder".to_string(), name_of);
                chat.note(
                    &format!(
                        "{} is no longer in the project: this chat works in {now_in} now.",
                        name_of(&gone)
                    ),
                    false,
                );
            }
        }
        self.keep_ticking(cx);
    }

    /// Sets the folder of `chat`, being opened again, from `kept`: one
    /// kept with none but a conversation to go on with began in the
    /// project's first folder. A folder no longer the project's is let
    /// go, and so is the conversation; what to say of that.
    pub(super) fn kept_folder(&self, chat: &mut Chat, kept: Option<PathBuf>) -> Option<String> {
        if self.folders.is_empty() {
            chat.folder = kept;
            return None;
        }
        match kept {
            Some(folder) if self.folders.contains(&folder) => {
                chat.folder = Some(folder);
                None
            }
            Some(folder) => {
                chat.folder = None;
                chat.resume = None;
                let now_in = self
                    .default_folder()
                    .as_deref()
                    .map_or("no folder".to_string(), name_of);
                Some(format!(
                    "{} is no longer in the project: this chat works in {now_in} now.",
                    name_of(&folder)
                ))
            }
            None => {
                if chat.resume.is_some() {
                    chat.folder = self.folders.first().cloned();
                }
                None
            }
        }
    }

    /// The conversation shown keeps the folder it works in now, in a
    /// project: what was just written from it on stays right.
    pub(super) fn pin_folder(&mut self) {
        if self.folders.is_empty() {
            return;
        }
        let index = self.active;
        if let Some(chat) = self.chats.get(index)
            && chat.agent_of.is_none()
            && chat.folder.is_none()
        {
            self.chats[index].folder = self.folder_of(chat);
        }
    }

    /// Whether the chip is drawn under the message of `chat`: in a
    /// project with a folder, for a conversation of its own.
    fn chip_shown(&self, chat: &Chat) -> bool {
        chat.agent_of.is_none() && !self.folders.is_empty()
    }

    /// The folder the conversation shown works in. For tests.
    pub fn chat_folder(&self) -> Option<PathBuf> {
        self.shown().and_then(|chat| self.folder_of(chat))
    }

    /// What the chip under the message says, if it is drawn. For tests.
    pub fn folder_chip(&self) -> Option<String> {
        let chat = self.shown()?;
        self.chip_shown(chat)
            .then(|| self.folder_of(chat).as_deref().map(name_of))
            .flatten()
    }

    /// The middle of the chip as it was painted last. For tests.
    pub fn folder_chip_center(&self) -> Option<Point<Pixels>> {
        self.folder_spots
            .chip
            .borrow()
            .map(|bounds| bounds.center())
    }

    /// The rows of the menu of folders, if it is open: each folder's
    /// name, and whether it is ticked. For tests.
    pub fn folder_menu(&self) -> Option<Vec<(String, bool)>> {
        let menu = self
            .menu
            .as_ref()
            .filter(|menu| menu.kind == MenuKind::Folder)?;
        let chat = &self.chats[self.index_of(menu.chat)?];
        let current = self.folder_of(chat);
        Some(
            self.folders
                .iter()
                .map(|folder| (name_of(folder), current.as_ref() == Some(folder)))
                .collect(),
        )
    }

    /// The middle of the row `index` of the menu of folders, as it was
    /// painted last. For tests.
    pub fn folder_row_center(&self, index: usize) -> Option<Point<Pixels>> {
        self.folder_spots
            .rows
            .borrow()
            .get(index)
            .copied()
            .flatten()
            .map(|bounds| bounds.center())
    }

    /// Opens the menu of folders for the conversation shown, at
    /// `position`.
    pub fn open_folder_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(chat) = self.shown().filter(|chat| self.chip_shown(chat)) else {
            return;
        };
        self.menu = Some(Menu {
            chat: chat.id,
            position,
            kind: MenuKind::Folder,
            more: false,
        });
        cx.notify();
    }

    /// The conversation shown works in `folder` of the project from now
    /// on. Not while it or an agent of it is at work, nor while a plan or
    /// what a run changed waits.
    pub fn choose_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        window.focus(&self.focus, cx);
        cx.notify();
        let index = self.active;
        let Some(chat) = self.chats.get(index) else {
            return;
        };
        if chat.agent_of.is_some() || !self.folders.contains(&folder) {
            return;
        }
        if self.folder_of(chat).as_ref() == Some(&folder) {
            // Chosen as it is, so it stays there.
            self.chats[index].folder = Some(folder);
            return;
        }
        if chat.active() {
            self.chats[index].refused =
                Some("Wait for it to finish, or stop it, before changing its folder.".into());
            return;
        }
        if chat.plan.is_some() || chat.changes.is_some() {
            self.chats[index].refused = Some(
                "Run or discard the plan, and apply or discard what it changed, before \
                 changing its folder."
                    .into(),
            );
            return;
        }
        let now = cx.background_executor().now();
        let name = name_of(&folder);
        let folders = self.folders.clone();
        let chat = &mut self.chats[index];
        chat.refused = None;
        chat.folder = Some(folder.clone());
        // What is attached is named from the folder it works in.
        for file in &mut chat.files {
            file.label = super::attach::label_of(&file.path, Some(&folder));
        }
        let begun = chat.is_begun();
        let mut anew = false;
        if chat.session.is_some() {
            if chat.provider.needs_folder() {
                chat.end_for_folder(now, "Stopped: its folder changed.");
                anew = true;
            } else if let Some(session) = &chat.session {
                session.set_folder(Some(&folder));
                session.set_also(&folders);
                chat.started_in = Some(folder.clone());
            }
        }
        // Its provider keeps the conversation for the folder it began in.
        anew |= chat.resume.take().is_some();
        if begun {
            let said = if anew {
                format!(
                    "Works in {name} now: {} starts anew there with the next message, and what \
                     was said goes with it.",
                    chat.provider.name()
                )
            } else {
                format!("Works in {name} now.")
            };
            chat.note(&said, false);
        }
        self.save(index, cx);
    }

    /// The row of chips under the message of `chat`, if it has one: the
    /// folder's and the task's (`task_link.rs`), one row tall either way.
    pub(super) fn render_chips(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<AnyElement> {
        let folder = self.render_folder_chip(chat, cx);
        let task = self.render_task_chip(chat, cx);
        if folder.is_none() && task.is_none() {
            return None;
        }
        Some(
            div()
                .h(px(CHIP_HEIGHT))
                .px_1()
                .flex()
                .items_center()
                .gap_1()
                .children(folder)
                .children(task)
                .into_any_element(),
        )
    }

    /// The chip under the message of `chat`, if it is drawn: the name of
    /// its folder, a click on which opens the menu of the project's.
    fn render_folder_chip(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.chip_shown(chat) {
            return None;
        }
        let theme = theme();
        let name = self
            .folder_of(chat)
            .as_deref()
            .map_or("no folder".to_string(), name_of);
        let spot = self.folder_spots.chip.clone();
        Some(
            div()
                .id("assistant-folder")
                .relative()
                .h(px(CHIP_HEIGHT))
                .min_w_0()
                .max_w(px(240.))
                .px_1p5()
                .flex()
                .items_center()
                .gap_1()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(11.))
                .text_color(theme.text_muted)
                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    this.open_folder_menu(event.position(), cx);
                }))
                .child(
                    icon(
                        icons::icon_path(crate::model::file_icon::FileIcon::Folder),
                        theme.text_muted,
                    )
                    .size(px(12.)),
                )
                .child(div().min_w_0().truncate().child(SharedString::from(name)))
                .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(10.)))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            *spot.borrow_mut() = Some(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .into_any_element(),
        )
    }

    /// The menu of the project's folders, opening upwards from where it
    /// was asked for.
    pub(super) fn render_folder_menu(
        &self,
        menu: &Menu,
        most: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let current = self
            .index_of(menu.chat)
            .and_then(|at| self.folder_of(&self.chats[at]));
        let spots = self.folder_spots.rows.clone();
        *spots.borrow_mut() = vec![None; self.folders.len()];
        let rows = self.folders.iter().enumerate().map(|(index, folder)| {
            let ticked = current.as_ref() == Some(folder);
            let chosen = folder.clone();
            let spot = spots.clone();
            div()
                .id(("folder-row", index))
                .relative()
                .h(px(MENU_ROW_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.choose_folder(chosen.clone(), window, cx);
                }))
                .child(
                    div()
                        .w(px(10.))
                        .flex_none()
                        .child(if ticked { "✓" } else { "" }),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(name_of(folder))),
                )
                .child(
                    canvas(
                        move |bounds, _, _| {
                            if let Some(at) = spot.borrow_mut().get_mut(index) {
                                *at = Some(bounds);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .into_any_element()
        });
        let list = div()
            .id("folder-menu")
            .min_w(px(160.))
            .max_w(px(320.))
            .max_h(px(most))
            .overflow_y_scroll()
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .children(rows);
        deferred(
            anchored()
                .anchor(Anchor::BottomLeft)
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }
}
