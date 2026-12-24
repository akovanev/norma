//! The right side of the window: the files that are open, in one pane or in
//! several side by side. Each pane has a row of tabs and, under it, the
//! file of one of them, for reading and editing, or a note saying why it
//! can't be shown.
//!
//! A file is open once however many tabs show it: [`OpenFile`] is the text
//! and what is known about saving it, and a tab is what one pane sees of
//! it, with its own caret and scroll position.
//!
//! - `panes` splits the editor and moves between panes.
//! - `tabs` draws the row of tabs.
//! - `rows` is the rows the text is drawn in, wrapped or not.
//! - `display` is how a line is drawn and measured.
//! - `commands` is what the keyboard, mouse and menus do to the text.
//! - `changes` marks the lines that differ from what git has staged.
//! - `views` is what a tab that shows no file is: `diff_view` shows what
//!   changed in a file, `preview` shows Markdown or an API's spec as a
//!   document.
//! - `image_view` reads and draws a picture file.
//! - `find` is the bar for finding and replacing text in the file.
//! - `folding` folds parts of the text away under their first line.
//! - `navigation` goes to a line or a place, and back and forward.
//! - `input` receives typed text from the system, including text composed
//!   with dead keys or an input method.
//! - `saving` writes changes to disk, by itself a moment after each one,
//!   and closes files without losing any.
//! - `zoom` shows the text zoomed in and out, and by how much.
//! - `restore` is what is remembered of the panes and their tabs between
//!   runs, and bringing them back.

mod changes;
mod chat;
pub use chat::ChatLines;
mod commands;
mod diff_view;
pub(crate) mod display;
mod find;
mod folding;
mod image_view;
mod input;
mod issue_links;
pub use issue_links::IssueGit;
pub mod issue_view;
mod navigation;
mod panes;
mod preview;
mod restore;
mod rows;
mod saving;
mod tabs;
mod views;
mod zoom;

use std::{
    cell::Cell,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui::{
    AnyElement, Context, DispatchPhase, Div, ElementInputHandler, FocusHandle, HighlightStyle,
    HitboxBehavior, ListHorizontalSizingBehavior, MouseButton, Pixels, ScrollEvent, ScrollHandle,
    ShapedLine, SharedString, Size, Stateful, StyledText, Task, UniformListScrollHandle, Window,
    canvas, div, prelude::*, px, uniform_list,
};

use self::changes::Changes;
use self::diff_view::DiffView;
pub use self::diff_view::{
    DIFF_HEADER_HEIGHT, DIFF_OPEN_RIGHT, DIFF_OPEN_WIDTH, DiffSource, GivenTexts,
};
pub use self::image_view::Picture;
use self::panes::PaneResize;
use self::preview::Preview;
pub use self::restore::LayoutMark;
pub(crate) use self::saving::writes_settled;
pub use self::saving::{AUTO_SAVE_DELAY, SaveProblem};
pub use self::zoom::{ZOOM_LABEL_MARGIN, ZOOM_NOTE_TIME};
use self::{
    display::{
        CODE_FONT, Gutter, NOTES_HEIGHT, RowMark, char_width, display_colors, display_offset,
        display_text, font_size, gutter_width, line_height, shape,
    },
    find::Find,
    rows::{RIGHT_MARGIN, Rows, TextArea, piece, row_top},
    saving::Write,
    zoom::ZoomState,
};
use super::{
    assistant::selection::{Selection as Marked, Spots},
    resize::{Edge, follow},
    theme::theme,
    zoom::ZoomedList,
};
use crate::model::{
    buffer::{self, Buffer, Loaded, MAX_FILE_SIZE, ReadOnly, Selection},
    file_ops::{self, Stamp},
    find as find_model, fold,
    history::History,
    syntax::{Highlighter, Language, TokenKind},
    watch::DiskChange,
    wrap,
};
pub use crate::ui::sides::Sides;

/// Names an open file for as long as it is open. Its place among the tabs
/// shifts when another is closed and its path changes when it is renamed,
/// so work that finishes later (reading, saving) finds it by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId(u64);

/// Names a pane for as long as it is there: its place in the row shifts
/// when a pane before it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneId(u64);

/// A file that is open in the editor. It is open once however many tabs
/// show it, so they all show the same text and it is saved once.
pub struct OpenFile {
    id: FileId,
    pub path: PathBuf,
    pub content: Content,
    /// What is known of the text for colouring it.
    highlighter: Highlighter,
    /// What the file looked like on disk when it was read or last saved.
    stamp: Option<Stamp>,
    /// Why the changes are not being saved by themselves, if they are not.
    pub problem: Option<SaveProblem>,
    /// The file is being written to disk right now.
    writing: bool,
    /// A write that was asked for while another was going on, to start when
    /// that one is done.
    next_write: Option<Write>,
    /// Waits a moment after the last change, then saves.
    auto_save: Option<Task<()>>,
    /// The file is to be read again once the write going on is done.
    read_again: bool,
    /// How the text differs from what git has staged.
    changes: Changes,
}

pub enum Content {
    /// Still being read from disk.
    Loading,
    Text(Buffer),
    /// A picture, which is shown and never edited.
    Image(Picture),
    /// Not text, so there is nothing to show.
    Binary,
    /// Too large to load; holds the size in bytes.
    TooLarge(u64),
    /// Could not be read; holds the reason.
    Failed(String),
}

impl OpenFile {
    fn new(id: FileId, path: PathBuf) -> Self {
        Self {
            id,
            path,
            content: Content::Loading,
            highlighter: Highlighter::default(),
            stamp: None,
            problem: None,
            writing: false,
            next_write: None,
            auto_save: None,
            read_again: false,
            changes: Changes::default(),
        }
    }

    pub fn id(&self) -> FileId {
        self.id
    }

    pub fn buffer(&self) -> Option<&Buffer> {
        match &self.content {
            Content::Text(buffer) => Some(buffer),
            _ => None,
        }
    }

    fn buffer_mut(&mut self) -> Option<&mut Buffer> {
        match &mut self.content {
            Content::Text(buffer) => Some(buffer),
            _ => None,
        }
    }

    /// Whether the file has changes that are not saved.
    pub fn is_dirty(&self) -> bool {
        self.buffer().is_some_and(Buffer::is_dirty)
    }
}

/// A tab: an open file as one pane shows it. Two panes showing the same
/// file each have their own place in it.
struct Tab {
    /// The file it shows. For a tab that shows what changed in a file
    /// instead, the name of that comparison, which is no open file's: see
    /// `diff_view`.
    file: FileId,
    /// The selected text; just the caret when nothing is selected.
    selection: Selection,
    /// Where the text is scrolled to. New for every tab, so each one starts
    /// at the top left.
    scroll: UniformListScrollHandle,
    /// The rows the text is drawn in.
    rows: Rows,
    /// Where the caret is to go, and what is to be selected with it, once
    /// the file has been read.
    pending: Option<Selection>,
    /// The caret is to be brought into view, to the middle, when next
    /// drawn: it was put there from elsewhere.
    center: bool,
    /// Where a preview is scrolled to, and the heights of its parts; made
    /// when the tab is first drawn. Measured again when the zoom changes.
    list: Option<ZoomedList>,
    /// The line to scroll to the top of the view when next drawn: it was
    /// at the top when the tab was last open (`restore`).
    top: Option<usize>,
    /// The lines to fold once the file has been read: they were folded
    /// when the tab was last open (`restore`).
    refold: Option<Vec<usize>>,
    /// Of a tab of a file: its caret's line and the line at the top of
    /// its view when its preview last followed it (`follow_previews`); no
    /// line at the top yet when the caret was followed in the frame
    /// before.
    followed: Option<(usize, Option<usize>)>,
    /// Of a tab of a preview: the line of its file to scroll to when next
    /// drawn, and how many frames it has waited for the item of that line
    /// to be measured (`preview::Follow`).
    follow: Option<preview::Follow>,
    /// Of a tab of a preview: what is selected of it with the mouse, by
    /// item, piece of text and byte (`preview`), never by pixels.
    marked: Option<Marked>,
    /// Of a tab of a preview: where its texts were painted in the frame
    /// being shown, so that a place under the mouse is a byte of one.
    spots: Spots,
    /// Of a tab of a task: its summary or description being edited, if
    /// one is (`issue_view`). Dropped with the tab.
    issue_edit: Option<issue_view::IssueEdit>,
    /// Of a tab of a task: whether its description is shown, not folded
    /// away under its heading. Not remembered: a tab starts with it
    /// folded.
    issue_open: bool,
    /// Of a tab of a task: the subtasks whose summary and description are
    /// shown under their rows, by id. Not remembered.
    subtasks_open: std::collections::HashSet<String>,
    /// Of a tab of a task: the entry of its discussion whose Delete asks
    /// "Delete?" on its row, by id. Not remembered.
    entry_asking: Option<String>,
    /// Of a tab of a task: whether its branch's row asks whether to make
    /// the branch and switch to it (`issue_links`). Not remembered.
    branch_asking: bool,
}

impl Tab {
    fn new(file: FileId) -> Self {
        Self {
            file,
            selection: Selection::default(),
            scroll: UniformListScrollHandle::new(),
            rows: Rows::default(),
            pending: None,
            center: false,
            list: None,
            top: None,
            refold: None,
            followed: None,
            follow: None,
            marked: None,
            spots: Spots::default(),
            issue_edit: None,
            issue_open: false,
            subtasks_open: Default::default(),
            entry_asking: None,
            branch_asking: false,
        }
    }

    /// The line at the top of the view as it was last drawn: rows of the
    /// height they were drawn at, the line on the top one; or the one to
    /// be put there.
    fn top_line(&self) -> usize {
        self.top.unwrap_or_else(|| {
            let Some(height) = self.rows.drawn_height() else {
                return 0;
            };
            let scrolled = -self.scroll.0.borrow().base_handle.offset().y;
            let row = (scrolled / px(height)).max(0.) as usize;
            self.rows.line_at(row).0
        })
    }
}

/// One of the panes that lie side by side, each with its own row of tabs
/// and the text of one of them under it.
struct Pane {
    id: PaneId,
    /// In the order they are drawn.
    tabs: Vec<Tab>,
    /// Index in `tabs` of the one being shown. Means nothing while the
    /// pane has no tabs.
    active: usize,
    /// Where the row of tabs is scrolled to.
    tabs_scroll: ScrollHandle,
    /// Keyboard focus of the text.
    focus: FocusHandle,
    /// Its share of the editor's width, against the other panes' shares.
    weight: f32,
}

impl Pane {
    /// The tab being shown, if there is one.
    fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// Where the tab of the file `id` is, if the pane has one.
    fn tab_of(&self, id: FileId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.file == id)
    }
}

/// The column or the place across the row that moving up and down keeps
/// to, over lines too short to reach it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Goal {
    Column(usize),
    X(Pixels),
}

pub struct Editor {
    /// The open files, in the order they were opened.
    files: Vec<OpenFile>,
    /// What is being shown of how files changed, each in a tab or several.
    /// Not open files: nothing here is ever saved.
    diffs: Vec<DiffView>,
    /// The previews of open files, and the issues shown, each in a tab or
    /// several.
    previews: Vec<Preview>,
    /// Where the buttons of the heads of issues were painted.
    issue_spots: issue_view::IssueSpots,
    /// The name of each epic, by id, as the sidebar last said: what the
    /// head of an issue says it is in.
    issue_epics: std::collections::HashMap<String, String>,
    /// What the sidebar last said of git and of `gh`, for the rows of the
    /// tasks' branches (`issue_links`).
    issue_git: IssueGit,
    /// The last link of a task opened in the browser, for the test.
    opened_link: Option<String>,
    /// The panes, from left to right. There is always one, even with
    /// nothing open.
    panes: Vec<Pane>,
    /// Index in `panes` of the one that commands go to: the one last
    /// clicked in or opened.
    active_pane: usize,
    next_id: u64,
    /// Lines too long for the pane carry on on the next row.
    word_wrap: bool,
    /// Tabs that don't fit in the row carry on on a second row.
    wrap_tabs: bool,
    /// Which of the parts of the window around the text are shown, for
    /// the buttons at the ends of the rows of tabs that hide and show
    /// them.
    sides: Sides,
    /// Counts the times something was asked to be shown here (a file, a
    /// place in one, a comparison), so that the workspace
    /// shows the editor when it is hidden. Not what is brought back
    /// with a workspace.
    asked: u64,
    /// The tab whose menu is open, and where it was right-clicked.
    tab_menu: Option<tabs::TabMenu>,
    /// The menu of the text, opened by a right click on it (`chat.rs`).
    text_menu: Option<chat::TextMenu>,
    /// The assistant has a provider to give lines to: the menu of the
    /// text (Add to Chat) opens only then.
    chat_available: bool,
    /// A selection is being dragged out with the mouse.
    selecting: bool,
    /// What the double or triple click that started the drag selected,
    /// which the drag then extends by words or by lines.
    selecting_whole: Option<commands::Whole>,
    /// A selection is being dragged out in the preview shown in this
    /// pane.
    selecting_preview: Option<PaneId>,
    /// The pane with the keyboard went away: give it to the one that is
    /// active now, when next drawn.
    refocus: bool,
    /// The find bar, and what was found.
    find: Find,
    /// Text being composed with a dead key or an input method: a byte range
    /// of the line the caret is on.
    composing: Option<Range<usize>>,
    /// What moving up and down keeps to.
    goal: Option<Goal>,
    /// The user chose to quit without saving what could not be saved.
    quitting_unsaved: bool,
    /// How wide the editor was when last drawn, all panes together.
    width: Rc<Cell<Pixels>>,
    /// The line between two panes is being dragged.
    resizing: Option<PaneResize>,
    /// The open files git is to be asked about: what it has staged of
    /// them.
    bases_wanted: Vec<FileId>,
    /// The comparisons whose texts are to be read again.
    diffs_wanted: Vec<FileId>,
    /// Git is being asked right now. One question at a time.
    asking_git: bool,
    /// Files and folders that something other than the editor is about to
    /// write or move (a discard, a rename): no write of a file under them
    /// starts until they are let go (`release_writes`). One entry per hold.
    held: Vec<PathBuf>,
    /// The places the caret was in before it went elsewhere, for going
    /// back and forward.
    history: History,
    /// What is shown of zooming the text in and out.
    zoom: ZoomState,
    /// Counts the renames of open files, so that what is remembered of
    /// the tabs is remembered again under the new names (`layout_mark`).
    renames: u64,
}

/// The tab being shown in the pane at `pane`, and the file it shows. Takes
/// the fields it needs, not the editor, so that the rest of the editor can
/// be changed alongside.
fn shown_in<'a>(
    panes: &'a mut [Pane],
    pane: usize,
    files: &'a mut [OpenFile],
) -> Option<(&'a mut Tab, &'a mut OpenFile)> {
    let pane = panes.get_mut(pane)?;
    let tab = pane.tabs.get_mut(pane.active)?;
    let id = tab.file;
    let file = files.iter_mut().find(|file| file.id == id)?;
    Some((tab, file))
}

impl Editor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // However the app is quit (the Dock, logging out), what was typed
        // in the last moment is still written.
        cx.on_app_quit(|this, cx| {
            if !this.quitting_unsaved {
                this.save_before_quit(cx);
            }
            async {}
        })
        .detach();
        let mut editor = Self {
            files: Vec::new(),
            diffs: Vec::new(),
            previews: Vec::new(),
            issue_spots: Default::default(),
            issue_epics: Default::default(),
            issue_git: IssueGit::default(),
            opened_link: None,
            panes: Vec::new(),
            active_pane: 0,
            next_id: 0,
            word_wrap: false,
            wrap_tabs: false,
            sides: Sides {
                sessions: true,
                editor: true,
                terminal: false,
                sidebar: true,
            },
            asked: 0,
            tab_menu: None,
            text_menu: None,
            chat_available: true,
            selecting: false,
            selecting_whole: None,
            selecting_preview: None,
            refocus: false,
            find: Find::new(cx.focus_handle(), cx.focus_handle()),
            composing: None,
            goal: None,
            quitting_unsaved: false,
            width: Rc::default(),
            resizing: None,
            bases_wanted: Vec::new(),
            diffs_wanted: Vec::new(),
            held: Vec::new(),
            asking_git: false,
            history: History::default(),
            zoom: ZoomState::default(),
            renames: 0,
        };
        let pane = editor.new_pane(cx);
        editor.panes.push(pane);
        editor
    }

    /// The tab being shown in the active pane, and its file.
    fn shown(&self) -> Option<(&Tab, &OpenFile)> {
        self.shown_at(self.active_pane)
    }

    /// The tab being shown in the pane at `pane`, and its file.
    fn shown_at(&self, pane: usize) -> Option<(&Tab, &OpenFile)> {
        let tab = self.panes.get(pane)?.tab()?;
        Some((tab, self.file_by_id(tab.file)?))
    }

    /// The file being shown in the active pane, if any.
    pub fn file(&self) -> Option<&OpenFile> {
        self.shown().map(|(_, file)| file)
    }

    /// Whether any pane still has a tab open.
    pub fn has_tabs(&self) -> bool {
        self.panes.iter().any(|pane| !pane.tabs.is_empty())
    }

    /// The files open in the active pane, in the order of their tabs.
    pub fn files(&self) -> Vec<&OpenFile> {
        self.pane_files(self.active_pane)
    }

    /// The files open in the pane at `pane`, counting from the left, in the
    /// order of their tabs.
    pub fn pane_files(&self, pane: usize) -> Vec<&OpenFile> {
        let Some(pane) = self.panes.get(pane) else {
            return Vec::new();
        };
        pane.tabs
            .iter()
            .filter_map(|tab| self.file_by_id(tab.file))
            .collect()
    }

    /// What is selected in the file being shown; just the caret when
    /// nothing is.
    pub fn selection(&self) -> Option<Selection> {
        self.shown().map(|(tab, _)| tab.selection)
    }

    /// The selected text exactly as it is in the file, if any is selected.
    pub fn selected_text(&self) -> Option<String> {
        let (tab, file) = self.shown()?;
        if tab.selection.is_empty() {
            return None;
        }
        Some(
            file.buffer()?
                .text_between(tab.selection.start(), tab.selection.end()),
        )
    }

    fn index_of(&self, id: FileId) -> Option<usize> {
        self.files.iter().position(|file| file.id == id)
    }

    fn file_by_id(&self, id: FileId) -> Option<&OpenFile> {
        self.files.iter().find(|file| file.id == id)
    }

    fn file_by_id_mut(&mut self, id: FileId) -> Option<&mut OpenFile> {
        self.files.iter_mut().find(|file| file.id == id)
    }

    /// Whether the file at `path` has changes that are not saved.
    pub fn is_dirty(&self, path: &Path) -> bool {
        self.files
            .iter()
            .any(|file| file.path == path && file.is_dirty())
    }

    /// Every file with changes that are not saved, in alphabetical order.
    pub fn unsaved_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self
            .files
            .iter()
            .filter(|file| file.is_dirty())
            .map(|file| file.path.clone())
            .collect();
        paths.sort();
        paths
    }

    /// How many times something was asked to be shown: a change means
    /// the editor is wanted in view.
    pub fn asked(&self) -> u64 {
        self.asked
    }

    /// Shows the file at `path` in the active pane: in the tab it already
    /// has there, or else in a new one. A file that is not open yet is read
    /// on a background thread. Where the caret was in the file shown
    /// before can be gone back to.
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.file().is_none_or(|file| file.path != path) {
            self.leave_place();
        }
        self.open_here(path, cx);
    }

    /// Shows the file at `path` in the active pane, as `open` does, without
    /// remembering where the caret was.
    fn open_here(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.asked += 1;
        let pane = self.active_pane;
        let known = self
            .files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.id);
        if let Some(id) = known {
            let index = match self.panes[pane].tab_of(id) {
                Some(index) => index,
                None => self.add_tab(pane, id),
            };
            self.show(pane, index, cx);
            // It may have been changed by something else since it was read.
            self.reload_if_changed(id, cx);
            return;
        }
        let id = FileId(self.next_id);
        self.next_id += 1;
        self.files.push(OpenFile::new(id, path));
        let index = self.add_tab(pane, id);
        self.show(pane, index, cx);
        self.load(id, cx);
    }

    /// Gives the pane at `pane` a tab for the file `id`, next to the one
    /// being shown. Returns where it is.
    fn add_tab(&mut self, pane: usize, id: FileId) -> usize {
        let pane = &mut self.panes[pane];
        let index = (pane.active + 1).min(pane.tabs.len());
        pane.tabs.insert(index, Tab::new(id));
        index
    }

    /// Shows the tab of the file `id` in the pane `pane` and gives its text
    /// the keyboard.
    pub fn activate(
        &mut self,
        pane: PaneId,
        id: FileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.pane_index(pane) else {
            return;
        };
        let Some(index) = self.panes[pane].tab_of(id) else {
            return;
        };
        if pane != self.active_pane || index != self.panes[pane].active {
            self.leave_place();
        }
        self.show(pane, index, cx);
        self.reload_if_changed(id, cx);
        window.focus(&self.panes[pane].focus, cx);
    }

    /// Shows the tab at `index` of the pane at `pane`, which becomes the
    /// active one.
    fn show(&mut self, pane: usize, index: usize, cx: &mut Context<Self>) {
        if pane != self.active_pane || index != self.panes[pane].active {
            self.active_pane = pane;
            self.panes[pane].active = index;
            self.forget_gesture();
        }
        self.panes[pane].tabs_scroll.scroll_to_item(index);
        cx.notify();
    }

    /// Drops what only means something for the text that had the keyboard:
    /// a drag, text being composed, the column being kept to.
    fn forget_gesture(&mut self) {
        self.selecting = false;
        self.selecting_preview = None;
        self.composing = None;
        self.goal = None;
    }

    /// Brings the selections of every tab of the file `id` back inside its
    /// text, which may have got shorter under them.
    fn clamp_selections(&mut self, id: FileId) {
        let Some(buffer) = self
            .files
            .iter()
            .find(|file| file.id == id)
            .and_then(OpenFile::buffer)
        else {
            return;
        };
        for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
            if tab.file == id {
                tab.selection = Selection {
                    anchor: buffer.clamp(tab.selection.anchor),
                    head: buffer.clamp(tab.selection.head),
                };
            }
        }
    }

    /// Reads the file `id` from disk on a background thread and shows what
    /// was read. Never replaces changes that are not saved.
    fn load(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(path) = self.file_by_id(id).map(|file| file.path.clone()) else {
            return;
        };
        // A picture is shown, not read as text.
        if image_view::is_picture(&path) {
            return self.load_picture(id, cx);
        }
        self.load_text(id, path, cx);
    }

    /// Reads the file `id`, which is at `path`, as text, as `load` does.
    fn load_text(&mut self, id: FileId, path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn({
                    let path = path.clone();
                    async move { (buffer::load(&path), file_ops::stamp(&path).ok()) }
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(file) = this.file_by_id_mut(id) else {
                    // Closed meanwhile.
                    return;
                };
                if file.path != path {
                    // Renamed meanwhile.
                    return this.load(id, cx);
                }
                if file.is_dirty() || file.writing {
                    return;
                }
                let (loaded, stamp) = read;
                file.stamp = stamp;
                file.problem = None;
                let old = std::mem::replace(
                    &mut file.content,
                    match loaded {
                        Ok(Loaded::Text(buffer)) => Content::Text(buffer),
                        Ok(Loaded::Binary) => Content::Binary,
                        Ok(Loaded::TooLarge(size)) => Content::TooLarge(size),
                        Err(error) => Content::Failed(error.to_string()),
                    },
                );
                // It was a picture before it was renamed.
                image_view::forget_picture(old, cx);
                file.highlighter = Highlighter::default();
                file.changes.reloaded();
                // The text may be shorter than what was shown before, and
                // its rows are not the rows of the old text.
                this.clamp_selections(id);
                let buffer = this
                    .files
                    .iter()
                    .find(|file| file.id == id)
                    .and_then(OpenFile::buffer);
                for tab in this.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
                    if tab.file == id {
                        tab.rows.forget();
                        // The caret was sent here before the text was read.
                        if let Some(buffer) = buffer
                            && let Some(selection) = tab.pending.take()
                        {
                            tab.selection = Selection {
                                anchor: buffer.clamp(selection.anchor),
                                head: buffer.clamp(selection.head),
                            };
                        }
                        // What was folded when the tab was last open.
                        if let Some(buffer) = buffer
                            && let Some(lines) = tab.refold.take()
                        {
                            tab.rows.fold_only(restore::foldable(buffer, lines));
                        }
                    }
                }
                // What was found in the old text is not where it was.
                this.forget_matches();
                if this.file().is_some_and(|shown| shown.id == id) {
                    this.composing = None;
                    this.goal = None;
                }
                // What git has of it, to mark the lines that differ.
                this.want_base(id, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the file `id` again if it is not as it was when it was read or
    /// last saved, so that a tab left open does not go on showing old text.
    fn reload_if_changed(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(file) = self.file_by_id(id) else {
            return;
        };
        if file.is_dirty() || file.writing || matches!(file.content, Content::Loading) {
            return;
        }
        let path = file.path.clone();
        cx.spawn(async move |this, cx| {
            let now = cx
                .background_spawn(async move { file_ops::stamp(&path).ok() })
                .await;
            this.update(cx, |this, cx| {
                // A file that is gone keeps showing what it held: that may
                // be the last copy of it.
                let changed = now.is_some()
                    && this
                        .file_by_id(id)
                        .is_some_and(|file| file.stamp != now && !file.writing);
                if changed {
                    this.load(id, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Reads again every open file that something else has changed on disk
    /// and that has no changes of its own. Called when the window comes
    /// back to the front, which is when another program may have been at
    /// them.
    pub fn reload_changed(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<FileId> = self.files.iter().map(|file| file.id).collect();
        for id in ids {
            self.reload_if_changed(id, cx);
        }
    }

    /// Takes in changes that something else made on disk: the open files
    /// in the folders they were made in are looked at, and read again if
    /// they are not as they were and have no changes of their own. What
    /// the editor itself saved is as it was read, so it is left alone.
    pub fn disk_changed(&mut self, change: &DiskChange, cx: &mut Context<Self>) {
        if change.anything {
            return self.reload_changed(cx);
        }
        let folders = change.folders();
        let ids: Vec<FileId> = self
            .files
            .iter()
            .filter(|file| {
                file.path
                    .parent()
                    .is_some_and(|folder| folders.binary_search(&folder).is_ok())
            })
            .map(|file| file.id)
            .collect();
        for id in ids {
            self.reload_if_changed(id, cx);
        }
    }

    /// Closes the file `id` in every pane, along with any changes in it
    /// that are not saved: see `close` for the careful way.
    fn remove(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let file = self.files.remove(index);
        image_view::forget_picture(file.content, cx);
        self.close_previews_of(id, cx);
        // From the right, so that a pane that goes does not shift the ones
        // still to be looked at.
        for pane in (0..self.panes.len()).rev() {
            self.take_tab(pane, id);
        }
        cx.notify();
    }

    /// Takes the tab of the file `id` out of the pane at `pane_index`, if
    /// it has one. A pane left with no tabs goes too, unless it is the only
    /// one.
    fn take_tab(&mut self, pane_index: usize, id: FileId) -> Option<Tab> {
        let pane = &mut self.panes[pane_index];
        let index = pane.tab_of(id)?;
        let tab = pane.tabs.remove(index);
        if index < pane.active {
            pane.active -= 1;
        } else if index == pane.active {
            // The tab after it, or else the last one, is shown instead.
            pane.active = index.min(pane.tabs.len().saturating_sub(1));
            if pane_index == self.active_pane {
                self.forget_gesture();
            }
        }
        if self.panes[pane_index].tabs.is_empty() && self.panes.len() > 1 {
            self.panes.remove(pane_index);
            if pane_index < self.active_pane {
                self.active_pane -= 1;
            } else if pane_index == self.active_pane {
                // The pane to its left takes over.
                self.active_pane = pane_index.saturating_sub(1);
                self.forget_gesture();
                self.refocus = true;
            }
        }
        Some(tab)
    }

    /// Follows a file or folder that was renamed from `old` to `new`.
    pub fn renamed(&mut self, old: &Path, new: &Path, cx: &mut Context<Self>) {
        let mut moved = Vec::new();
        for file in &mut self.files {
            if let Ok(rest) = file.path.strip_prefix(old) {
                file.path = if rest.as_os_str().is_empty() {
                    new.to_path_buf()
                } else {
                    new.join(rest)
                };
                moved.push(file.id);
            }
        }
        if !moved.is_empty() {
            self.renames += 1;
        }
        // Git knows a file by its name: under the new one it has another
        // text, or none.
        for id in moved {
            self.want_base(id, cx);
        }
        self.diffs_renamed(old, new, cx);
        self.history.renamed(old, new);
        cx.notify();
    }

    /// Closes a file that was deleted, or every file in a folder that was,
    /// with whatever unsaved changes there were in them.
    pub fn deleted(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.history.deleted(path);
        let gone: Vec<FileId> = self
            .files
            .iter()
            .filter(|file| file.path.starts_with(path))
            .map(|file| file.id)
            .collect();
        for id in gone {
            self.remove(id, cx);
        }
        self.diffs_deleted(path, cx);
    }

    // ---- Drawing ----

    /// The text of the file that the pane at `index` shows, which is `file`.
    fn render_text(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let pane = &self.panes[index];
        let id = pane.id;
        let active = index == self.active_pane;
        let editor = cx.entity();

        // The font is set here, not on the list: the list measures its widest
        // row before applying its own text style, and would get the width wrong.
        let area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .font_family(CODE_FONT)
            .text_size(px(font_size()))
            .cursor_text()
            .track_focus(&pane.focus)
            .key_context("Editor");
        self.handle_commands(id, area, cx)
            .child(TextArea {
                editor: editor.clone(),
                pane: id,
            })
            .child(
                canvas(
                    // Only for the wheel: it hides nothing under it.
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, cx| {
                        // Cmd/Ctrl and the wheel zoom, and do not also
                        // scroll: taken before the list has it.
                        let zooming = editor.clone();
                        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && event.modifiers.secondary(cx)
                                && hitbox.should_handle_scroll(window)
                            {
                                cx.stop_propagation();
                                zooming.update(cx, |editor, cx| editor.zoom_by_wheel(event, cx));
                            }
                        });
                        // Typed text comes from the system through this,
                        // to whichever pane has the keyboard.
                        let focus = editor
                            .read(cx)
                            .pane_index(id)
                            .map(|index| editor.read(cx).panes[index].focus.clone());
                        if let Some(focus) = focus {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, editor.clone()),
                                cx,
                            );
                        }
                        // Follows the mouse anywhere in the window while a
                        // selection is being dragged: the pointer may well
                        // leave the text.
                        if active {
                            commands::follow_mouse(editor, window);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    /// The list of rows of the file the pane `pane` shows, for a pane that
    /// is `width` wide. Called once the pane has been laid out, since how
    /// the lines wrap goes by its width.
    fn render_rows(
        &mut self,
        pane: PaneId,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let width = size.width;
        let word_wrap = self.word_wrap;
        let index = self.pane_index(pane)?;
        // The lines that differ from what git has are marked in the gutter.
        if let Some(id) = self.shown_at(index).map(|(_, file)| file.id) {
            self.mark_changes(id, cx);
        }
        let (tab, file) = shown_in(&mut self.panes, index, &mut self.files)?;
        let buffer = file.buffer()?;
        let gutter_width = gutter_width(buffer.line_count());

        let scroll = tab.scroll.0.borrow().base_handle.clone();
        let mut offset = scroll.offset();
        // The offset is of the rows as they were last drawn, which may have
        // been at another size (a zoom, Settings).
        let drawn_at = tab.rows.redrawn_at(line_height());
        let resized = drawn_at.filter(|before| *before != line_height());
        let top_line = tab
            .rows
            .line_at((-offset.y / px(drawn_at.unwrap_or(line_height()))) as usize)
            .0;
        let wrap_width = word_wrap.then(|| width - gutter_width - px(RIGHT_MARGIN));
        let rewrapped = tab.rows.set_width(wrap_width);
        let refolded = tab.rows.refolded();
        if let Some(before) = resized {
            // Sideways, the same characters stay at the left edge.
            offset.x *= line_height() / before;
        }
        tab.rows.refresh(buffer, cx);
        // The caret is never in a line that is folded away: whatever put
        // it there (another pane, undo, Select All) unfolds the line.
        tab.rows
            .reveal(buffer, buffer.clamp(tab.selection.head).line, cx);
        if rewrapped || refolded || resized.is_some() {
            // The line that was at the top stays there, whichever row it is
            // on now; wrapped text does not scroll sideways.
            offset.y = -row_top(tab.rows.first_row(top_line));
            if rewrapped && tab.rows.wraps() {
                offset.x = px(0.);
            }
            scroll.set_offset(offset);
        }
        // The line that was at the top when the tab was last open is at
        // the top again.
        if let Some(top) = tab.top.take() {
            let line = top.min(buffer.line_count() - 1);
            offset.y = -row_top(tab.rows.first_row(line));
            scroll.set_offset(offset);
        }
        // The caret was put here from elsewhere: out of view, it is
        // brought to the middle, where the lines around it show too.
        if tab.center && tab.pending.is_none() && size.height > px(0.) {
            tab.center = false;
            let (row, x) = tab.rows.place_of(buffer, tab.selection.head, window, cx);
            let top = row_top(row);
            if top < -offset.y || top + px(line_height()) > -offset.y + size.height {
                offset.y = (size.height / 2. - top).min(px(0.));
            }
            let text_width = width - gutter_width;
            let margin = px(char_width() * 2.);
            if !tab.rows.wraps() && (x < -offset.x || x + margin > -offset.x + text_width) {
                offset.x = (text_width / 2. - x).min(px(0.));
            }
            scroll.set_offset(offset);
        }

        // Only the rows that are scrolled into view are built.
        let list = uniform_list(
            ("file-lines", pane.0),
            tab.rows.count(buffer),
            cx.processor(move |this, range: Range<usize>, window, cx| {
                this.render_lines(pane, range, window, cx)
            }),
        )
        .track_scroll(&tab.scroll)
        .with_decoration(Gutter {
            width: gutter_width,
            editor: cx.entity(),
            pane,
        })
        .size_full();
        let list = if tab.rows.wraps() {
            list
        } else {
            // Make every row as wide as the widest line, and scroll sideways.
            list.with_width_from_item(Some(tab.rows.widest_row(buffer)))
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        };
        Some(list.into_any_element())
    }

    /// What to draw in the gutter beside each of the rows `rows` of the
    /// pane `pane`, as many of them as there are.
    fn row_marks(&self, pane: PaneId, rows: Range<usize>) -> Vec<RowMark> {
        let shown = self
            .pane_index(pane)
            .and_then(|index| self.shown_at(index))
            .and_then(|(tab, file)| Some((tab, file.marks(), file.buffer()?)));
        let Some((tab, marks, buffer)) = shown else {
            return Vec::new();
        };
        let count = tab.rows.count(buffer);
        let lines = buffer.line_count();
        rows.take_while(|row| *row < count)
            .map(|row| {
                let (line, row_in_line) = tab.rows.line_at(row);
                let first = row_in_line == 0;
                let last = row + 1 >= count || tab.rows.line_at(row + 1).0 != line;
                let folded = tab.rows.is_folded(line);
                // A line with others folded away under it stands for them
                // too: what is changed there shows on it.
                let hidden = folded
                    .then(|| fold::region_end(buffer, line))
                    .flatten()
                    .map_or(line + 1..line + 1, |end| line + 1..end + 1);
                RowMark {
                    // A row that carries a line on has no number.
                    number: first.then_some(line + 1),
                    folded: match first {
                        false => None,
                        true if folded => Some(true),
                        true => fold::can_fold(buffer, line).then_some(false),
                    },
                    changed: marks.change_at(line).is_some() || marks.changed_in(hidden.clone()),
                    deleted_above: first && marks.deleted_before(line),
                    // Lines gone from the end of the file, or from among
                    // the lines folded away.
                    deleted_below: last
                        && (marks.deleted_in(hidden)
                            || (line + 1 == lines && marks.deleted_before(lines))),
                }
            })
            .collect()
    }

    /// The coloured pieces of line `line` of the file being shown, as their
    /// text and kind. For tests.
    pub fn line_tokens(&mut self, line: usize) -> Vec<(String, TokenKind)> {
        let Some((_, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return Vec::new();
        };
        let Content::Text(buffer) = &mut file.content else {
            return Vec::new();
        };
        file.highlighter
            .set_language(Language::of_file(&file.path, buffer.line(0)));
        if let Some(changed) = buffer.take_changed_from() {
            file.highlighter.invalidate_from(changed);
        }
        let mut tokens = Vec::new();
        file.highlighter.tokens(buffer, line, &mut tokens);
        let text = buffer.line(line);
        tokens
            .into_iter()
            .map(|token| (text[token.range].to_string(), token.kind))
            .collect()
    }

    /// The rows `range` of the file the pane `pane` shows.
    fn render_lines(
        &mut self,
        pane: PaneId,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let theme = theme();
        let Some(index) = self.pane_index(pane) else {
            return Vec::new();
        };
        let focused = self.panes[index].focus.is_focused(window);
        let searched = self.find.searched_file();
        let Some((tab, file)) = shown_in(&mut self.panes, index, &mut self.files) else {
            return Vec::new();
        };
        // What was found is marked wherever that file is shown.
        let matches: &[find_model::Match] = if searched == Some(file.id) {
            &self.find.matches
        } else {
            &[]
        };
        let Content::Text(buffer) = &mut file.content else {
            return Vec::new();
        };
        // The colours go by the name the file has now (or, with no
        // extension, by its `#!` line), and are worked out again from the
        // first line changed since they were last drawn.
        let highlighter = &mut file.highlighter;
        highlighter.set_language(Language::of_file(&file.path, buffer.line(0)));
        if let Some(line) = buffer.take_changed_from() {
            highlighter.invalidate_from(line);
        }
        let buffer = &*buffer;
        let rows = &tab.rows;
        let mut tokens = Vec::new();
        let gutter_width = gutter_width(buffer.line_count());
        // Another pane may have made the text shorter since this one's
        // selection was set.
        let selection = Selection {
            anchor: buffer.clamp(tab.selection.anchor),
            head: buffer.clamp(tab.selection.head),
        };
        let count = rows.count(buffer);
        let range = range.start.min(count)..range.end.min(count);
        let measuring = !rows.wraps() && range.len() == 1;

        // What is worked out once for a line, however many rows it takes.
        struct Line {
            index: usize,
            display: SharedString,
            colors: Vec<(Range<usize>, HighlightStyle)>,
            breaks: Vec<usize>,
        }
        let mut current: Option<Line> = None;
        let mut drawn = Vec::with_capacity(range.len());

        for row in range {
            let (index, row_in_line) = rows.line_at(row);
            if index >= buffer.line_count() {
                break;
            }
            let line = buffer.line(index);
            if current
                .as_ref()
                .is_none_or(|current| current.index != index)
            {
                let display = display_text(line);
                // The list asks for the widest line by itself, to measure
                // it, wherever it is in the file. Colours don't change its
                // width, so it is not worth reading all the lines above it
                // for, each time the text changes.
                if measuring && !highlighter.has_reached(index) {
                    tokens.clear();
                } else {
                    highlighter.tokens(buffer, index, &mut tokens);
                }
                let mut breaks = Vec::new();
                rows.breaks(&display, &mut breaks, cx);
                current = Some(Line {
                    index,
                    colors: display_colors(line, &tokens),
                    display,
                    breaks,
                });
            }
            let Some(parts) = &current else { break };
            let row_in_line = row_in_line.min(parts.breaks.len());
            let last_row = row_in_line == parts.breaks.len();
            // The part of the line, as it is drawn, that is on this row.
            let span = wrap::row_range(&parts.breaks, row_in_line, parts.display.len());
            let text = piece(&parts.display, &span);
            let colors: Vec<(Range<usize>, HighlightStyle)> = parts
                .colors
                .iter()
                .filter(|(range, _)| range.start < span.end && range.end > span.start)
                .map(|(range, style)| {
                    let start = range.start.max(span.start) - span.start;
                    let end = range.end.min(span.end) - span.start;
                    (start..end, *style)
                })
                .collect();

            let line_matches = find_model::on_line(matches, index);
            let selected = selection
                .in_line(index, line.len())
                .map(|(range, continues)| {
                    let range = display_offset(line, range.start)..display_offset(line, range.end);
                    (range, continues)
                });
            let head = (focused && selection.head.line == index)
                .then(|| display_offset(line, selection.head.offset))
                .filter(|head| wrap::row_of(&parts.breaks, *head) == row_in_line);
            let needs_layout = selected.is_some() || head.is_some() || !line_matches.is_empty();
            let shaped = needs_layout.then(|| shape(text.clone(), window));
            // How far along the row a place in the line is drawn; a place
            // on another row is at the nearer end of this one.
            let x_of = |shaped: &ShapedLine, at: usize| {
                shaped.x_for_index(at.clamp(span.start, span.end) - span.start)
            };

            // Every place the words being searched for are; the selected
            // one is drawn as the selection, over this.
            let found: Vec<Div> = line_matches
                .iter()
                .filter_map(|found| {
                    let shaped = shaped.as_ref()?;
                    let start = display_offset(line, found.range.start);
                    let end = display_offset(line, found.range.end);
                    if end <= span.start || start >= span.end {
                        return None;
                    }
                    let left = x_of(shaped, start);
                    Some(
                        div()
                            .absolute()
                            .top_0()
                            .left(gutter_width + left)
                            .w(x_of(shaped, end) - left)
                            .h_full()
                            .bg(theme.found),
                    )
                })
                .collect();
            let highlight =
                selected
                    .zip(shaped.as_ref())
                    .and_then(|((range, continues), shaped)| {
                        let start = range.start.max(span.start);
                        let end = range.end.min(span.end);
                        // Shows that the line break is selected too.
                        let line_break = continues && last_row;
                        if start > end || (start == end && !line_break) {
                            return None;
                        }
                        let left = x_of(shaped, start);
                        let mut width = x_of(shaped, end) - left;
                        if line_break {
                            width += px(char_width());
                        }
                        Some(
                            div()
                                .absolute()
                                .top_0()
                                .left(gutter_width + left)
                                .w(width)
                                .h_full()
                                .bg(theme.selection),
                        )
                    });
            // Says that there is more under this line, folded away.
            let more = (last_row && rows.is_folded(index)).then(|| {
                div()
                    .flex_none()
                    .ml_1()
                    .px_1()
                    .rounded_sm()
                    .bg(theme.hover)
                    .text_color(theme.text_muted)
                    .child("⋯")
            });
            let caret = head.zip(shaped.as_ref()).map(|(head, shaped)| {
                div()
                    .absolute()
                    .top_0()
                    .left(gutter_width + x_of(shaped, head))
                    .w(px(2.))
                    .h_full()
                    .bg(theme.text)
            });
            drawn.push(
                div()
                    .relative()
                    .h(px(line_height()))
                    // Room for the line number, which the gutter draws.
                    .pl(gutter_width)
                    .pr(px(RIGHT_MARGIN))
                    .flex()
                    .items_center()
                    .children(found)
                    .children(highlight)
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(StyledText::new(text).with_highlights(colors)),
                    )
                    .children(more)
                    .children(caret),
            );
        }
        drawn
    }

    /// The pane at `index`: its tabs, and under them the file being shown.
    fn render_pane(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let id = self.panes[index].id;
        let active = index == self.active_pane;
        // As wide as its share of the row. The weights are scaled to add
        // up to the number of panes: grow factors that add up to less than
        // one leave the rest of the row empty, as the weights of the panes
        // left do once a pane that was resized goes.
        let all: f32 = self.panes.iter().map(|pane| pane.weight).sum();
        let grow = self.panes[index].weight * self.panes.len() as f32 / all;
        let area = div()
            .id(("pane", id.0))
            .relative()
            .flex_grow(grow)
            .flex_shrink(1.)
            .flex_basis(px(0.))
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(index > 0, |area| {
                area.border_l_1().border_color(theme.border)
            })
            // A click anywhere in a pane makes it the one commands go to.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.focus_pane(id, window, cx)),
            );
        // The bar is drawn beside the text, not inside it, so that keys
        // typed in the bar are not also keys for the text.
        let has_text = self
            .shown_at(index)
            .is_some_and(|(_, file)| file.buffer().is_some());
        let find_bar = (active && self.find.open && has_text).then(|| self.render_find(window, cx));
        // A tab that shows a view (what changed in a file, a preview),
        // not a file.
        if let Some(view) = self.render_view(index, cx) {
            return area.child(self.render_tab_row(index, cx)).child(view);
        }
        let Some((_, file)) = self.shown_at(index) else {
            // Nothing is open in it: the row is there all the same, for
            // the buttons at its ends.
            return area.child(self.render_tab_row(index, cx));
        };

        let body = match &file.content {
            Content::Loading => div().flex_1(),
            Content::Text(_) => self.render_text(index, cx),
            Content::Image(_) => self.render_picture(index).unwrap_or_else(|| div().flex_1()),
            Content::Binary => render_note("This file is binary, so it can't be shown.".into()),
            Content::TooLarge(size) => render_note(format!(
                "This file is too large to show ({}; the limit is {}).",
                megabytes(*size),
                megabytes(MAX_FILE_SIZE),
            )),
            Content::Failed(reason) => render_note(format!("Couldn't open this file: {reason}")),
        };

        // Anything to say about the file goes in a strip under the text,
        // which is there only when there is something to say.
        let read_only = file.buffer().and_then(|buffer| match buffer.read_only()? {
            ReadOnly::NotUtf8 => Some("Read-only: this file is not UTF-8 text"),
            ReadOnly::LongLine => Some("Read-only: a line is too long to show in full"),
        });
        let not_saved = file.problem.as_ref().map(|problem| match problem {
            SaveProblem::ChangedOnDisk => {
                "Not saved: the file was changed on disk. Save to replace it.".to_string()
            }
            SaveProblem::Failed(reason) => format!("Not saved: {reason}"),
        });
        let notes = (read_only.is_some() || not_saved.is_some()).then(|| {
            div()
                .h(px(NOTES_HEIGHT))
                .flex_none()
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.))
                .children(
                    read_only
                        .map(|note| div().flex_none().text_color(theme.text_muted).child(note)),
                )
                .children(
                    not_saved.map(|note| div().truncate().text_color(theme.warning).child(note)),
                )
        });
        area.child(self.render_tab_row(index, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body)
                    .children(find_bar),
            )
            .children(notes)
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.refocus) {
            window.focus(&self.panes[self.active_pane].focus, cx);
        }
        if self.find.open && self.file().is_some_and(|file| file.buffer().is_some()) {
            self.refresh_matches();
        } else {
            // Nothing is marked in the text while the bar is hidden.
            self.forget_matches();
        }
        self.follow_previews();
        let count = self.panes.len();
        let panes: Vec<Stateful<Div>> = (0..count)
            .map(|index| {
                let pane = self.render_pane(index, window, cx);
                // The lines between panes are dragged to resize them.
                let pane = match index.checked_sub(1) {
                    Some(left) => pane.child(self.render_pane_grip(left, Edge::Left, cx)),
                    None => pane,
                };
                if index + 1 < count {
                    pane.child(self.render_pane_grip(index, Edge::Right, cx))
                } else {
                    pane
                }
            })
            .collect();
        let width = self.width.clone();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .children(panes)
            .child(
                canvas(
                    move |bounds, _, _| width.set(bounds.size.width),
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            )
            .children(self.render_zoom(cx))
            .children(self.resizing.is_some().then(|| {
                follow(
                    cx.entity(),
                    Self::resize_panes_to,
                    Self::stop_resizing_panes,
                )
            }))
    }
}

fn render_note(text: String) -> Div {
    div()
        .flex_1()
        .p_4()
        .flex()
        .justify_center()
        .text_color(theme().text_muted)
        .child(text)
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
}
