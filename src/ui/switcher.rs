//! The switcher of projects, at the head of the list of sessions; the
//! folders of the project open under it; New project…; and the question
//! asked before leaving conversations at work.
//!
//! **The head says the project open (or No project) with a chevron**; a
//! click opens a menu under it (`deferred`, in `menu_open`, so the
//! workspace's cover closes it): the projects, the newest opened first,
//! No project, the one open ticked, then New project… and Open folder….
//! The project open is chosen again for nothing. **Under the head, while
//! a project is open, its folders are chips** (the name, the path in full
//! as a tooltip, × to detach it: taken out of the project and of the
//! tree, nothing on disk touched) and a + that adds a folder as Add
//! Folder… does. All of it reads the project from the workspace as it is
//! drawn; nothing keeps a copy.
//!
//! **New project…** is a small form over the window (a cover of its own),
//! in the key context `NewProjectForm` with raw keys: a name, the folders
//! to attach (Add folder… asks the system's picker, a thin wrapper around
//! [`Workspace::add_new_project_folders`]; none is allowed), Create and
//! Cancel. The name is the first folder's (`Projects::name_for`) until
//! one is typed; a blank or taken name is refused as `Projects::add`
//! says. Created, the project is opened through `switch_project`.
//!
//! **Leaving while a conversation is at work asks first**
//! ([`Workspace::confirm_leave`]): a row where the click was, "Switch
//! project? Chats are working and will be stopped. Keep working ·
//! Switch", as closing a working chat asks (`assistant/closing.rs`). What
//! was to be opened waits in it ([`Leave`]) and is opened by Switch.
//!
//! Where everything was painted is noted (`project_spot`) for
//! `tests/ui/switching.rs`.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui::{
    Anchor, AnyElement, Bounds, ClickEvent, Context, FocusHandle, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window, anchored, canvas, deferred,
    div, prelude::*, px,
};

use super::{
    assistant::card_button,
    icons::{self, icon},
    layout::{LIST_SWITCH_HEIGHT, MENU_BAR_HEIGHT, PANEL_HEADER_HEIGHT, PROJECT_CHIPS_HEIGHT},
    settings::sessions_text,
    sides::Hint,
    theme::theme,
    workspace::{Picker, Workspace},
};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, OpenFolder, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::{
        paths::display_name,
        projects::{self, ProjectId},
        text_field::TextField,
    },
};

/// How tall a row of the menu of projects is, and how wide the menu.
const MENU_ROW_HEIGHT: f32 = 26.;
const MENU_WIDTH: f32 = 240.;
/// How wide the form of a new project is.
const FORM_WIDTH: f32 = 420.;

/// What is to be opened once what is open may be left.
pub(crate) enum Leave {
    /// A project known to be there, or No project.
    Project(Option<ProjectId>),
    /// The project of these folders, found or made; with `keep_tabs`, the
    /// editor's tabs stay (folders added to No project).
    Folders(Vec<PathBuf>, bool),
    /// The project of a workspace file, which lists these folders.
    WorkspaceFile(PathBuf, Vec<PathBuf>),
}

/// The question that waits.
struct Leaving {
    to: Leave,
    working: usize,
    at: Point<Pixels>,
}

/// A new project being made.
struct NewProject {
    name: TextField,
    /// Whether the name is still the one suggested (or blank): adding the
    /// first folder then names it after that folder.
    suggested: bool,
    folders: Vec<PathBuf>,
    error: Option<String>,
}

/// The switcher's state, the workspace's.
pub(crate) struct Switcher {
    menu: bool,
    form: Option<NewProject>,
    leaving: Option<Leaving>,
    /// Where the last click on the switcher, a card or a menu was: the
    /// question is asked there.
    at: Option<Point<Pixels>>,
    focus: FocusHandle,
    spots: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
}

impl Switcher {
    pub(crate) fn new(focus: FocusHandle) -> Self {
        Self {
            menu: false,
            form: None,
            leaving: None,
            at: None,
            focus,
            spots: Rc::default(),
        }
    }

    /// Whether the menu of projects is open: the workspace's cover is
    /// drawn for it.
    pub(crate) fn menu_is_open(&self) -> bool {
        self.menu
    }

    pub(crate) fn close_menu(&mut self) {
        self.menu = false;
    }

    /// Forgets where things were painted, before a frame paints them.
    pub(crate) fn clear_spots(&self) {
        self.spots.borrow_mut().clear();
    }

    /// Notes where an element is painted, under `name`.
    pub(crate) fn spot<S: Into<String>>(&self, name: S) -> impl IntoElement + use<S> {
        let spots = self.spots.clone();
        let name: String = name.into();
        canvas(
            move |bounds, _, _| {
                spots.borrow_mut().insert(name, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// The names of `folders`, for a card or a row.
fn folder_names(folders: &[PathBuf]) -> String {
    if folders.is_empty() {
        return "No folders".to_string();
    }
    folders
        .iter()
        .map(|folder| display_name(folder))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Workspace {
    // ---- Leaving ----

    /// Opens what `to` names now, or, while a conversation is at work,
    /// asks first, in place, and opens it once Switch is clicked. Whether
    /// it was opened now.
    pub(crate) fn confirm_leave(
        &mut self,
        to: Leave,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let working = self.assistant.read(cx).working_chats();
        if working == 0 {
            self.leave_to(to, window, cx);
            return true;
        }
        self.switcher.menu = false;
        let at = self.switcher.at.take().unwrap_or_else(|| {
            let bar = if self.in_window_menu {
                MENU_BAR_HEIGHT
            } else {
                0.
            };
            Point::new(px(56.), px(bar + PANEL_HEADER_HEIGHT))
        });
        self.switcher.leaving = Some(Leaving { to, working, at });
        cx.notify();
        false
    }

    /// Opens what `to` names, asking nothing.
    fn leave_to(&mut self, to: Leave, window: &mut Window, cx: &mut Context<Self>) {
        match to {
            Leave::Project(target) => {
                if let Some(id) = &target
                    && self.projects.list.get(id).is_none()
                {
                    return;
                }
                self.enter_place(target, false, window, cx);
            }
            Leave::Folders(folders, keep_tabs) => {
                if let Some(id) = self
                    .projects
                    .list
                    .for_folders(&folders, projects::now_millis())
                {
                    self.enter_place(Some(id), keep_tabs, window, cx);
                }
            }
            Leave::WorkspaceFile(file, folders) => {
                let id =
                    self.projects
                        .list
                        .for_workspace_file(&file, &folders, projects::now_millis());
                self.enter_place(Some(id), false, window, cx);
            }
        }
    }

    /// The question asked before leaving conversations at work, as it is
    /// drawn, while it is.
    pub fn leave_question(&self) -> Option<String> {
        let leaving = self.switcher.leaving.as_ref()?;
        Some(if leaving.working == 1 {
            "Switch project? A chat is working and will be stopped.".to_string()
        } else {
            "Switch project? Chats are working and will be stopped.".to_string()
        })
    }

    /// Keep working, on the question: nothing is left.
    pub fn keep_working(&mut self, cx: &mut Context<Self>) {
        if self.switcher.leaving.take().is_some() {
            cx.notify();
        }
    }

    /// Switch, on the question: what waited is opened, and the
    /// conversations at work end with what is left.
    pub fn confirm_switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(leaving) = self.switcher.leaving.take() {
            self.leave_to(leaving.to, window, cx);
            cx.notify();
        }
    }

    // ---- The head and its menu ----

    /// The name the head shows: the project open, or No project.
    pub fn switcher_title(&self) -> String {
        self.project
            .as_ref()
            .and_then(|id| self.projects.list.get(id))
            .map_or_else(|| "No project".to_string(), |project| project.name.clone())
    }

    /// The folders of the project open, as its chips show them.
    fn project_folders(&self) -> Option<Vec<PathBuf>> {
        let id = self.project.as_ref()?;
        Some(
            self.projects
                .list
                .get(id)
                .map(|project| project.folders.clone())
                .unwrap_or_default(),
        )
    }

    /// The names on the chips of the project open; `None` in No project.
    pub fn project_chips(&self) -> Option<Vec<String>> {
        Some(
            self.project_folders()?
                .iter()
                .map(|folder| display_name(folder))
                .collect(),
        )
    }

    /// How tall the head of the left panel is: the switcher, the chips
    /// while a project is open, and the switch `Chats | Tasks` under them.
    /// For tests that click the sessions or the tasks.
    pub fn sessions_head_height(&self) -> f32 {
        PANEL_HEADER_HEIGHT
            + if self.project.is_some() {
                PROJECT_CHIPS_HEIGHT
            } else {
                0.
            }
            + LIST_SWITCH_HEIGHT
    }

    pub fn project_menu_is_open(&self) -> bool {
        self.switcher.menu
    }

    /// Opens the menu of projects, or puts it away.
    pub fn toggle_project_menu(&mut self, cx: &mut Context<Self>) {
        self.switcher.menu = !self.switcher.menu;
        cx.notify();
    }

    /// The rows of the menu as drawn, the ticked one with `✓ ` before it.
    pub fn project_menu_items(&self) -> Vec<String> {
        let tick = |on: bool, name: &str| {
            if on {
                format!("✓ {name}")
            } else {
                name.to_string()
            }
        };
        let mut rows: Vec<String> = self
            .projects
            .list
            .all()
            .iter()
            .map(|project| tick(self.project.as_ref() == Some(&project.id), &project.name))
            .collect();
        rows.push(tick(self.project.is_none(), "No project"));
        rows.push("New project…".to_string());
        rows.push("Open folder…".to_string());
        rows
    }

    /// The project chosen from the menu or a card: opened, unless it is
    /// the one open.
    fn choose_project(
        &mut self,
        target: Option<ProjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switcher.menu = false;
        cx.notify();
        if target == self.project && self.entered {
            return;
        }
        self.switch_project(target, window, cx);
    }

    /// The middle of what was painted as `name` in the last frame:
    /// `switcher`, `menu-project-N`, `menu-none`, `menu-new`, `menu-open`,
    /// `chip-N`, `chip-remove-N`, `chip-add`, `card-N`, `start-new`,
    /// `leave-keep`, `leave-switch`, `form-name`, `form-add-folder`,
    /// `form-remove-N`, `form-create`, `form-cancel`; and the segments of
    /// the switch under the head, `list-chats` and `list-tasks`
    /// (`tasks_pane.rs`).
    pub fn project_spot(&self, name: &str) -> Option<(f32, f32)> {
        let bounds = *self.switcher.spots.borrow().get(name)?;
        let center = bounds.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }

    /// Notes where a click was, for the question it may lead to.
    fn clicked_at(&mut self, event: &ClickEvent) {
        self.switcher.at = Some(event.position());
    }

    /// The head of the sessions: the switcher, and the project's folders
    /// under it.
    pub(crate) fn render_switcher(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let head = div()
            .id("project-switcher")
            .relative()
            .h(px(PANEL_HEADER_HEIGHT))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .text_size(sessions_text(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(self.switcher_title())),
            )
            .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(12.)))
            .child(self.switcher.spot("switcher"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_project_menu(cx)));
        let chips = self.project_folders().map(|folders| {
            let chips = folders.into_iter().enumerate().map(|(index, folder)| {
                let full = SharedString::from(folder.to_string_lossy().into_owned());
                let removed = folder.clone();
                div()
                    .id(("project-chip", index))
                    .relative()
                    .flex_none()
                    .h(px(20.))
                    .pl_2()
                    .pr_0p5()
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(11.))
                    .text_color(theme.text)
                    .tooltip(move |_, cx| cx.new(|_| Hint(full.clone())).into())
                    .child(self.switcher.spot(format!("chip-{index}")))
                    .child(SharedString::from(display_name(&folder)))
                    .child(
                        div()
                            .id(("project-chip-remove", index))
                            .relative()
                            .w(px(16.))
                            .h(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.hover))
                            .child(self.switcher.spot(format!("chip-remove-{index}")))
                            .child(icon(icons::CROSS, theme.text_muted).size(px(10.)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.detach_folder(&removed, window, cx);
                            })),
                    )
            });
            let add = div()
                .id("project-chip-add")
                .relative()
                .flex_none()
                .w(px(20.))
                .h(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .tooltip(|_, cx| {
                    cx.new(|_| Hint("Add a folder to the project".into()))
                        .into()
                })
                .child(self.switcher.spot("chip-add"))
                .child(icon(icons::PLUS, theme.text_muted).size(px(12.)))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.prompt_to_add_folders(window, cx);
                }));
            div()
                .h(px(PROJECT_CHIPS_HEIGHT))
                .flex_none()
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .border_b_1()
                .border_color(theme.border)
                // One row, never wrapping, so what is under it stays put:
                // the chips that don't fit are cut, the + stays.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .gap_1()
                        .children(chips),
                )
                .child(add)
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(head)
            .children(chips)
            .into_any_element()
    }

    /// The menu of projects, under the head, while it is open.
    pub(crate) fn render_project_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.switcher.menu || !self.sessions_open {
            return None;
        }
        let theme = theme();
        let bar = if self.in_window_menu {
            MENU_BAR_HEIGHT
        } else {
            0.
        };
        let row = |id: SharedString, label: String, ticked: bool| {
            div()
                .id(id.clone())
                .relative()
                .h(px(MENU_ROW_HEIGHT))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded_sm()
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .children(ticked.then(|| icon(icons::CHECK, theme.accent).size(px(12.)))),
                )
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(self.switcher.spot(id.to_string()))
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, project) in self.projects.list.all().iter().enumerate() {
            let id = project.id.clone();
            let ticked = self.project.as_ref() == Some(&id);
            rows.push(
                row(
                    format!("menu-project-{index}").into(),
                    project.name.clone(),
                    ticked,
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.clicked_at(event);
                    this.choose_project(Some(id.clone()), window, cx);
                }))
                .into_any_element(),
            );
        }
        rows.push(
            row(
                "menu-none".into(),
                "No project".to_string(),
                self.project.is_none(),
            )
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.clicked_at(event);
                this.choose_project(None, window, cx);
            }))
            .into_any_element(),
        );
        rows.push(div().my_1().h(px(1.)).bg(theme.border).into_any_element());
        rows.push(
            row("menu-new".into(), "New project…".to_string(), false)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.switcher.menu = false;
                    this.open_new_project(window, cx);
                }))
                .into_any_element(),
        );
        rows.push(
            row("menu-open".into(), "Open folder…".to_string(), false)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.switcher.menu = false;
                    cx.notify();
                    window.dispatch_action(Box::new(OpenFolder), cx);
                }))
                .into_any_element(),
        );
        let list = div()
            .id("project-menu")
            .w(px(MENU_WIDTH))
            .p_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .text_size(px(13.))
            .text_color(theme.text)
            .occlude()
            .children(rows);
        Some(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .position(Point::new(px(8.), px(bar + PANEL_HEADER_HEIGHT)))
                    .snap_to_window_with_margin(px(4.))
                    .child(list),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// The question asked before leaving conversations at work, where the
    /// click was, while it waits.
    pub(crate) fn render_leaving(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let question = self.leave_question()?;
        let leaving = self.switcher.leaving.as_ref()?;
        let theme = theme();
        // Keep working is where the click was.
        let position = Point::new(leaving.at.x - px(52.), leaving.at.y + px(12.));
        let row = div()
            .id("leave-question")
            .p_1()
            .flex()
            .items_center()
            .gap_2()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(12.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .child(
                card_button("leave-keep", "Keep working", false)
                    .child(self.switcher.spot("leave-keep"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.keep_working(cx))),
            )
            .child(div().max_w(px(300.)).child(question))
            .child(
                card_button("leave-switch", "Switch", false)
                    .border_color(theme.error)
                    .text_color(theme.error)
                    .child(self.switcher.spot("leave-switch"))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.confirm_switch(window, cx)
                    })),
            );
        Some(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .position(position)
                    .snap_to_window_with_margin(px(4.))
                    .child(row),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    // ---- The folders of the project ----

    /// Takes `folder` out of the project open and out of the tree; nothing
    /// on disk is touched, and what is kept for the project stays.
    pub fn detach_folder(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.project.clone() else {
            return;
        };
        // First the project, which would otherwise keep its last folder
        // (`folders_are_the_projects`).
        if self.projects.list.detach(&id, folder) {
            self.save_projects(cx);
        }
        let root = self.sidebar.read(cx).tree().root_of(folder);
        if let Some(root) = root {
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.remove_folder(root, cx));
        }
        window.set_window_title(&self.title(cx));
        cx.notify();
    }

    // ---- New project ----

    /// Opens the form of a new project, with the keyboard in it.
    pub fn open_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher.menu = false;
        self.switcher.form = Some(NewProject {
            name: TextField::new(""),
            suggested: true,
            folders: Vec::new(),
            error: None,
        });
        window.focus(&self.switcher.focus, cx);
        cx.notify();
    }

    /// Puts the form away, keeping nothing of it.
    pub fn close_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.form.take().is_some() {
            self.focus_text(window, cx);
            cx.notify();
        }
    }

    /// The form, while it is open: its name, its folders and what was
    /// refused.
    pub fn new_project_form(&self) -> Option<(String, Vec<PathBuf>, Option<String>)> {
        let form = self.switcher.form.as_ref()?;
        Some((
            form.name.text().to_string(),
            form.folders.clone(),
            form.error.clone(),
        ))
    }

    /// Asks the system's picker for folders to attach to the new project.
    /// The thin wrapper the UI test can't answer.
    fn ask_new_project_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_for_paths(
            Picker::ProjectFolders,
            window,
            cx,
            |this, folders, _, cx| this.add_new_project_folders(folders, cx),
        );
    }

    /// Adds `folders` to the new project's, each once; the first names it
    /// while its name is the one suggested.
    pub fn add_new_project_folders(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(form) = &mut self.switcher.form else {
            return;
        };
        for folder in folders {
            if !form.folders.contains(&folder) {
                form.folders.push(folder);
            }
        }
        if form.suggested
            && let Some(first) = form.folders.first()
        {
            form.name = TextField::new(&self.projects.list.name_for(first));
            form.name.move_to_end();
        }
        form.error = None;
        cx.notify();
    }

    fn remove_new_project_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.switcher.form
            && index < form.folders.len()
        {
            form.folders.remove(index);
            cx.notify();
        }
    }

    /// Types `text` into the name, up to its first line break.
    pub fn type_new_project_name(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.switcher.form {
            let line = text.lines().next().unwrap_or("");
            form.name.insert(line);
            form.suggested = false;
            form.error = None;
            cx.notify();
        }
    }

    /// Create, on the form: the project is made with its folders and
    /// opened. A name refused, or projects not read yet, keeps the form
    /// and says why.
    pub fn create_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.form.is_none() {
            return;
        }
        if !self.projects_are_known() {
            if let Some(form) = &mut self.switcher.form {
                form.error = Some("The projects are still being read.".to_string());
            }
            cx.notify();
            return;
        }
        let Some(form) = &self.switcher.form else {
            return;
        };
        let (name, folders) = (form.name.text().to_string(), form.folders.clone());
        match self
            .projects
            .list
            .add(&name, &folders, None, projects::now_millis())
        {
            Err(why) => {
                if let Some(form) = &mut self.switcher.form {
                    form.error = Some(why);
                }
                cx.notify();
            }
            Ok(id) => {
                self.save_projects(cx);
                self.switcher.form = None;
                self.focus_text(window, cx);
                self.switch_project(Some(id), window, cx);
                cx.notify();
            }
        }
    }

    fn new_project_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.switcher.form else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let field = &mut form.name;
        match keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                self.close_new_project(window, cx);
                return;
            }
            "enter" => {
                cx.stop_propagation();
                self.create_project(window, cx);
                return;
            }
            "left" => field.move_left(),
            "right" => field.move_right(),
            "home" => field.move_to_start(),
            "end" => field.move_to_end(),
            "backspace" => {
                field.backspace();
                form.suggested = false;
            }
            "delete" => {
                field.delete();
                form.suggested = false;
            }
            "tab" | "up" | "down" => {}
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => {
                    field.insert(typed);
                    form.suggested = false;
                }
                _ => return,
            },
        }
        form.error = None;
        cx.stop_propagation();
        cx.notify();
    }

    /// The form of a new project, over a cover of its own, while it is
    /// open.
    pub(crate) fn render_new_project(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let form = self.switcher.form.as_ref()?;
        let theme = theme();
        let focus = self.switcher.focus.clone();
        // Nothing under the cover can be clicked: the keyboard stays.
        if !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
        let (before, after) = form.name.around_caret();
        let field = div()
            .id("new-project-name")
            .relative()
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(theme.accent)
            .bg(theme.background)
            .child(self.switcher.spot("form-name"))
            .when(form.name.text().is_empty(), |field| {
                field.child(
                    div()
                        .absolute()
                        .left(px(9.))
                        .text_color(theme.text_muted)
                        .child("Project name"),
                )
            })
            .child(SharedString::from(before.to_string()))
            .child(div().w(px(1.)).h(px(16.)).bg(theme.text))
            .child(SharedString::from(after.to_string()));
        let folders = form.folders.iter().enumerate().map(|(index, folder)| {
            div()
                .id(("new-project-folder", index))
                .h(px(24.))
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::BOLD)
                        .child(SharedString::from(display_name(folder))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.text_muted)
                        .child(SharedString::from(folder.to_string_lossy().into_owned())),
                )
                .child(
                    div()
                        .id(("new-project-folder-remove", index))
                        .relative()
                        .w(px(18.))
                        .h(px(18.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .child(self.switcher.spot(format!("form-remove-{index}")))
                        .child(icon(icons::CROSS, theme.text_muted).size(px(10.)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_new_project_folder(index, cx)
                        })),
                )
        });
        let none = form.folders.is_empty().then(|| {
            div()
                .h(px(24.))
                .flex()
                .items_center()
                .text_color(theme.text_muted)
                .child("No folders yet: a project may have none.")
        });
        let error = form.error.clone().map(|error| {
            div()
                .text_size(px(12.))
                .text_color(theme.error)
                .child(error)
        });
        let label = |text: &'static str| {
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_muted)
                .child(text)
        };
        let body = div()
            .id("new-project")
            .w(px(FORM_WIDTH))
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .text_size(px(13.))
            .text_color(theme.text)
            .shadow_lg()
            .occlude()
            .track_focus(&focus)
            .key_context("NewProjectForm")
            .on_key_down(
                cx.listener(|this, event, window, cx| this.new_project_key_down(event, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Paste, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    this.type_new_project_name(&text, cx);
                }
            }))
            // What would act on the file or the message does nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &Cut, _, _| {})
            .on_action(|_: &Copy, _, _| {})
            .on_action(|_: &SelectAll, _, _| {})
            .on_action(|_: &SendMessage, _, _| {})
            .on_action(|_: &StopAgent, _, _| {})
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            // A press in it goes no further, to the cover under it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("New project"),
            )
            .child(label("NAME"))
            .child(field)
            .child(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("FOLDERS"))
                    .child(
                        card_button("form-add-folder", "Add folder…", false)
                            .child(self.switcher.spot("form-add-folder"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.ask_new_project_folders(window, cx)
                            })),
                    ),
            )
            .children(folders)
            .children(none)
            .children(error)
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        card_button("form-cancel", "Cancel", false)
                            .child(self.switcher.spot("form-cancel"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.close_new_project(window, cx)
                            })),
                    )
                    .child(
                        card_button("form-create", "Create", true)
                            .child(self.switcher.spot("form-create"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.create_project(window, cx)
                            })),
                    ),
            );
        let close = || {
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                this.close_new_project(window, cx);
            })
        };
        Some(
            deferred(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .bg(theme.cover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(MouseButton::Left, close())
                    .on_mouse_down(MouseButton::Right, close())
                    .child(body),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    // ---- The start screen ----

    /// The cards of the start screen: each project, the newest opened
    /// first, as name and the names of its folders. For tests.
    pub fn start_cards(&self) -> Vec<(String, String)> {
        self.projects
            .list
            .all()
            .iter()
            .map(|project| (project.name.clone(), folder_names(&project.folders)))
            .collect()
    }

    /// A card of the start screen for each project: a click opens it.
    pub(crate) fn render_project_cards(
        &mut self,
        card_height: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = theme();
        self.projects
            .list
            .all()
            .iter()
            .enumerate()
            .map(|(index, project)| {
                let id = project.id.clone();
                let current = self.project.as_ref() == Some(&id);
                div()
                    .id(("project-card", index))
                    .relative()
                    .h(px(card_height))
                    .flex_none()
                    .px_3()
                    .mb_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(if current { theme.accent } else { theme.border })
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .child(self.switcher.spot(format!("card-{index}")))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(SharedString::from(project.name.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme.text_muted)
                            .child(SharedString::from(folder_names(&project.folders))),
                    )
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.clicked_at(event);
                        this.choose_project(Some(id.clone()), window, cx);
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// Notes where the start screen's New Project… link is.
    pub(crate) fn start_spot(&self, name: &'static str) -> impl IntoElement + use<> {
        self.switcher.spot(name)
    }
}
