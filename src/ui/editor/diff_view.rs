//! What changed in a file, shown in a tab: the text git has and the text
//! there is now as one list of rows, the lines taken out in red and the
//! lines put in in green.
//!
//! Such a tab shows no open file. It has a name of its own, of the same
//! kind as a file's ([`FileId`]), that no [`OpenFile`](super::OpenFile)
//! has: so everything that saves, closes, reads again or renames open
//! files never finds it, and nothing typed goes anywhere. Only reading.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    path::{Path, PathBuf},
};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Entity, HighlightStyle, Hsla,
    ListHorizontalSizingBehavior, Pixels, Point, ScrollStrategy, SharedString, StyledText,
    UniformListDecoration, Window, div, prelude::*, px, uniform_list,
};

use super::{
    Editor, FileId, PaneId,
    display::{
        CODE_FONT, NOTES_HEIGHT, char_width, display_colors, display_text, font_size, line_height,
    },
    rows::RIGHT_MARGIN,
};
use crate::{
    model::{
        buffer::{Buffer, TAB_WIDTH},
        diff::{self, DiffRow, RowKind, Unified},
        git::{self, Change, FileText, Kept},
        paths::display_name,
        syntax::{Highlighter, Language},
    },
    ui::theme::theme,
};

/// Height of the strip above the rows that says what is compared.
pub const DIFF_HEADER_HEIGHT: f32 = NOTES_HEIGHT + 4.;
/// How wide the button in that strip that opens the file is, and how far
/// from the right edge of the pane it ends. For tests that click it.
pub const DIFF_OPEN_WIDTH: f32 = 76.;
pub const DIFF_OPEN_RIGHT: f32 = 8.;

/// Which changes of a file to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSource {
    /// The top folder of the repository, as git has it.
    pub root: PathBuf,
    /// The file, in full, as the editor names it.
    pub path: PathBuf,
    /// Where the file is inside the repository.
    pub inside: PathBuf,
    /// Where it was there before it was renamed, for one that was.
    pub renamed_from: Option<PathBuf>,
    /// What is staged against the last commit; else the file as it is
    /// against what is staged.
    pub staged: bool,
    /// How git says it is changed.
    pub change: Change,
    /// The two texts to compare, given, in place of what git has: what a
    /// run of the orchestrator made of the file.
    pub given: Option<GivenTexts>,
}

/// Two texts to compare that are not git's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GivenTexts {
    /// The older and the newer; `None` where the file is not there.
    pub before: Option<String>,
    pub after: Option<String>,
    /// What the tab says it compares, after the file's name.
    pub title: String,
    /// What the two are, in words.
    pub sides: String,
    /// One of them is not text: there is nothing to show.
    pub binary: bool,
}

impl DiffSource {
    /// What the tab is called.
    fn title(&self) -> String {
        if let Some(given) = &self.given {
            return format!("{} ↔ {}", display_name(&self.path), given.title);
        }
        let side = if self.staged { "Staged" } else { "Changes" };
        format!("{} ↔ {side}", display_name(&self.path))
    }

    /// What the two texts are, in words.
    fn sides(&self) -> String {
        if let Some(given) = &self.given {
            return given.sides.clone();
        }
        match (self.staged, self.change) {
            (true, _) => "Last commit ↔ Staged",
            (false, Change::Conflicted) => "Last commit ↔ Working file",
            (false, _) => "Staged ↔ Working file",
        }
        .to_string()
    }
}

/// A comparison that is open in a tab, or in several.
pub(super) struct DiffView {
    id: FileId,
    source: DiffSource,
    state: DiffState,
    /// Stands for the two texts being shown, to tell when they are read
    /// again and are the same: then what is shown is left as it is.
    texts: Option<u64>,
}

/// What is to be read for a comparison, taken to a background thread.
pub(super) struct DiffQuestion {
    id: FileId,
    source: DiffSource,
    /// The text of the file as it is being edited, when that is not on
    /// disk yet.
    unsaved: Option<String>,
    /// What stands for the texts that are shown, if any are.
    shown: Option<u64>,
}

impl DiffQuestion {
    /// Reads and compares. Blocking.
    pub(super) fn answer(self) -> (FileId, Read) {
        (self.id, read(&self.source, self.unsaved, self.shown))
    }
}

enum DiffState {
    /// Git is being asked.
    Loading,
    Shown(Box<Compared>),
    /// Why there is nothing to show.
    Note(String),
}

/// Two texts, compared.
pub(super) struct Compared {
    /// The older text and the newer one, as lines. One that is not there
    /// is empty and never looked at.
    old: Buffer,
    new: Buffer,
    /// What is known of each for colouring it.
    old_colors: Highlighter,
    new_colors: Highlighter,
    /// How many lines of each are shown.
    old_lines: usize,
    new_lines: usize,
    rows: Unified,
}

/// What reading the two texts came to.
pub(super) enum Read {
    /// With what stands for the two texts.
    Compared(Box<Compared>, u64),
    /// The texts are the ones that are shown.
    Same,
    Note(String),
    /// Neither text is there: the file is gone and git never had it.
    Gone,
}

/// A row as the gutter shows it.
pub(super) struct DiffMark {
    kind: RowKind,
    old: Option<usize>,
    new: Option<usize>,
}

impl Editor {
    fn diff_by_id(&self, id: FileId) -> Option<&DiffView> {
        self.diffs.iter().find(|diff| diff.id == id)
    }

    /// The comparison shown in the pane at `pane`, if what it shows is
    /// one.
    fn diff_at(&self, pane: usize) -> Option<&DiffView> {
        self.diff_by_id(self.panes.get(pane)?.tab()?.file)
    }

    /// Whether the tab `id` shows a comparison, not a file.
    pub(super) fn is_diff(&self, id: FileId) -> bool {
        self.diff_by_id(id).is_some()
    }

    /// What the tab of the comparison `id` is called.
    pub(super) fn diff_title(&self, id: FileId) -> Option<String> {
        self.diff_by_id(id).map(|diff| diff.source.title())
    }

    /// Shows the changes `source` names in the active pane: in the tab
    /// they have there, or in a new one. The same changes are open once,
    /// however often they are asked for.
    pub fn open_diff(&mut self, source: DiffSource, cx: &mut Context<Self>) {
        self.asked += 1;
        let pane = self.active_pane;
        let known = self.diffs.iter().position(|diff| {
            diff.source.path == source.path
                && diff.source.staged == source.staged
                && diff.source.given.is_some() == source.given.is_some()
        });
        let id = match known {
            Some(index) => {
                // Git may say something else of the file by now.
                self.diffs[index].source = source;
                self.diffs[index].id
            }
            None => {
                let id = FileId(self.next_id);
                self.next_id += 1;
                self.diffs.push(DiffView {
                    id,
                    source,
                    state: DiffState::Loading,
                    texts: None,
                });
                id
            }
        };
        let index = match self.panes[pane].tab_of(id) {
            Some(index) => index,
            None => self.add_tab(pane, id),
        };
        self.show(pane, index, cx);
        self.read_diff(id, cx);
    }

    /// Takes in that what git says may have changed: every comparison is
    /// read again. `source_of` gives what git says now of a file, staged
    /// or not, if it still lists it there.
    pub fn refresh_diffs(
        &mut self,
        source_of: impl Fn(&Path, bool) -> Option<DiffSource>,
        cx: &mut Context<Self>,
    ) {
        for diff in &mut self.diffs {
            // Texts that were given are not git's to change.
            if diff.source.given.is_some() {
                continue;
            }
            match source_of(&diff.source.path, diff.source.staged) {
                Some(source) => diff.source = source,
                // No longer listed: nothing is changed there now, whatever
                // it was that was.
                None => {
                    diff.source.change = Change::Modified;
                    diff.source.renamed_from = None;
                }
            }
        }
        let ids: Vec<FileId> = self.diffs.iter().map(|diff| diff.id).collect();
        for id in ids {
            self.read_diff(id, cx);
        }
    }

    /// Reads the two texts of the comparison `id` again, after what git is
    /// being asked already, and shows what came of comparing them.
    fn read_diff(&mut self, id: FileId, cx: &mut Context<Self>) {
        if !self.diffs_wanted.contains(&id) {
            self.diffs_wanted.push(id);
        }
        self.ask_git(cx);
    }

    /// What is to be read for the comparison `id`, as things are now.
    pub(super) fn diff_question(&self, id: FileId) -> Option<DiffQuestion> {
        let diff = self.diff_by_id(id)?;
        let source = diff.source.clone();
        // What is typed and not saved yet is part of what changed.
        let unsaved = (!source.staged)
            .then(|| {
                let file = self.files.iter().find(|file| file.path == source.path)?;
                let buffer = file.buffer().filter(|buffer| buffer.is_dirty())?;
                Some(buffer.to_file_contents())
            })
            .flatten();
        Some(DiffQuestion {
            id,
            source,
            unsaved,
            shown: match diff.state {
                DiffState::Shown(_) => diff.texts,
                _ => None,
            },
        })
    }

    /// Takes in what reading the comparison `id` came to.
    pub(super) fn show_diff(&mut self, id: FileId, read: Read, cx: &mut Context<Self>) {
        let Some(diff) = self.diffs.iter_mut().find(|diff| diff.id == id) else {
            // Closed meanwhile.
            return;
        };
        let first = matches!(diff.state, DiffState::Loading);
        match read {
            // As it is shown already.
            Read::Same => {}
            Read::Gone => self.remove_diff(id, cx),
            Read::Note(note) => {
                diff.state = DiffState::Note(note);
                diff.texts = None;
            }
            Read::Compared(compared, texts) => {
                // Starts at the first thing that changed.
                let change = compared.rows.first_change().filter(|_| first);
                diff.state = DiffState::Shown(compared);
                diff.texts = Some(texts);
                if let Some(row) = change {
                    let tabs = self.panes.iter().flat_map(|pane| &pane.tabs);
                    for tab in tabs.filter(|tab| tab.file == id) {
                        tab.scroll
                            .scroll_to_item(row.saturating_sub(3), ScrollStrategy::Top);
                    }
                }
            }
        }
    }

    /// Follows a file or folder that was renamed from `old` to `new`:
    /// the comparisons of what was under it are of the files where they
    /// are now. What git says of them there comes with its next answer
    /// (`refresh_diffs`).
    pub(super) fn diffs_renamed(&mut self, old: &Path, new: &Path, cx: &mut Context<Self>) {
        let mut moved = Vec::new();
        let mut gone = Vec::new();
        for diff in &mut self.diffs {
            let Ok(rest) = diff.source.path.strip_prefix(old) else {
                continue;
            };
            let path = if rest.as_os_str().is_empty() {
                new.to_path_buf()
            } else {
                new.join(rest)
            };
            match path.strip_prefix(&diff.source.root) {
                Ok(inside) => {
                    diff.source.inside = inside.to_path_buf();
                    diff.source.path = path;
                    moved.push(diff.id);
                }
                // Out of the repository: nothing to compare with there.
                Err(_) => gone.push(diff.id),
            }
        }
        for id in gone {
            self.remove_diff(id, cx);
        }
        for id in moved {
            self.read_diff(id, cx);
        }
    }

    /// Closes the comparisons of a file that was deleted, or of every
    /// file in a folder that was, with the file as it was on disk. What
    /// is staged of it is still there to be compared.
    pub(super) fn diffs_deleted(&mut self, path: &Path, cx: &mut Context<Self>) {
        let gone: Vec<FileId> = self
            .diffs
            .iter()
            .filter(|diff| !diff.source.staged && diff.source.path.starts_with(path))
            .map(|diff| diff.id)
            .collect();
        for id in gone {
            self.remove_diff(id, cx);
        }
    }

    /// Closes the comparison `id` in every pane.
    pub(super) fn remove_diff(&mut self, id: FileId, cx: &mut Context<Self>) {
        self.diffs.retain(|diff| diff.id != id);
        for pane in (0..self.panes.len()).rev() {
            self.take_tab(pane, id);
        }
        cx.notify();
    }

    /// Closes the tab of the comparison `id` in the pane at `pane`, and
    /// the comparison itself with its last tab.
    pub(super) fn close_diff_tab(&mut self, pane: usize, id: FileId, cx: &mut Context<Self>) {
        self.take_tab(pane, id);
        if !self.panes.iter().any(|pane| pane.tab_of(id).is_some()) {
            self.diffs.retain(|diff| diff.id != id);
        }
        cx.notify();
    }

    /// Closes every comparison.
    pub(super) fn close_diffs(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<FileId> = self.diffs.iter().map(|diff| diff.id).collect();
        for id in ids {
            self.remove_diff(id, cx);
        }
    }

    /// Shows the file itself that the comparison in the pane `pane` is
    /// of, in that pane.
    pub fn open_diffed_file(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.pane_index(pane) else {
            return;
        };
        let Some(path) = self.diff_at(index).map(|diff| diff.source.path.clone()) else {
            return;
        };
        self.focus_pane_at(index, window, cx);
        self.open(path, cx);
    }

    /// What the tabs of the active pane are called, in order: a file by
    /// its name, a view by its title. For tests.
    pub fn tab_titles(&self) -> Vec<String> {
        self.pane_tab_titles(self.active_pane)
    }

    /// The rows of the comparison shown in the active pane, each with `-`
    /// before a line taken out, `+` before one put in and a space before
    /// one that stayed; or what it says instead of rows, after a `!`.
    /// `None` when the pane shows something else. For tests.
    pub fn diff_rows(&self) -> Option<Vec<String>> {
        let diff = self.diff_at(self.active_pane)?;
        Some(match &diff.state {
            DiffState::Loading => vec!["!loading".to_string()],
            DiffState::Note(note) => vec![format!("!{note}")],
            DiffState::Shown(compared) => (0..compared.rows.row_count())
                .map(|row| {
                    let row = compared.rows.row(row);
                    let (sign, text) = compared.text_of(row);
                    format!("{sign}{text}")
                })
                .collect(),
        })
    }

    /// The pane at `index`, which shows a comparison: what is compared,
    /// and under that the rows.
    pub(super) fn render_diff(&self, index: usize, cx: &mut Context<Self>) -> Option<Div> {
        let theme = theme();
        let pane = &self.panes[index];
        let pane_id = pane.id;
        let tab = pane.tab()?;
        let diff = self.diff_by_id(tab.file)?;
        let source = &diff.source;

        let counts = match &diff.state {
            DiffState::Shown(compared) => Some(compared.rows.changed()),
            _ => None,
        };
        let count = |text: String, color: Hsla| div().flex_none().text_color(color).child(text);
        // A file that is gone can't be shown.
        let open = (source.change != Change::Deleted).then(|| {
            div()
                .id(("diff-open", pane_id.0))
                .w(px(DIFF_OPEN_WIDTH))
                .h(px(DIFF_HEADER_HEIGHT - 8.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .border_1()
                .border_color(theme.border)
                .text_color(theme.text)
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_diffed_file(pane_id, window, cx)
                }))
                .child("Open File")
        });
        // What is compared gives way to the button when the pane is narrow.
        let compared = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(
                div()
                    .flex_none()
                    .text_color(theme.text)
                    .child(SharedString::from(
                        source.inside.to_string_lossy().replace('\\', "/"),
                    )),
            )
            .child(div().flex_none().child(source.sides()))
            .children(counts.map(|(added, removed)| {
                if added == 0 && removed == 0 {
                    count("No changes".to_string(), theme.text_muted)
                } else {
                    div()
                        .flex_none()
                        .flex()
                        .gap_2()
                        .child(count(format!("+{added}"), theme.line_changed))
                        .child(count(format!("−{removed}"), theme.lines_deleted))
                }
            }));
        let header = div()
            .h(px(DIFF_HEADER_HEIGHT))
            .flex_none()
            .pl_3()
            .pr(px(DIFF_OPEN_RIGHT))
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(11.))
            .text_color(theme.text_muted)
            .child(compared)
            .children(open);

        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            // The keyboard is here while the pane is the active one, though
            // no key does anything to what is shown.
            .track_focus(&pane.focus)
            .key_context("Diff");
        let body = match &diff.state {
            DiffState::Loading => body,
            DiffState::Note(note) => body.child(
                div()
                    .p_4()
                    .flex()
                    .justify_center()
                    .text_color(theme.text_muted)
                    .child(SharedString::from(note.clone())),
            ),
            DiffState::Shown(compared) => {
                let gutter = diff_gutter_width(compared.old_lines.max(compared.new_lines));
                // Only the rows that are scrolled into view are built.
                let list = uniform_list(
                    ("diff-lines", pane_id.0),
                    compared.rows.row_count(),
                    cx.processor(move |this, range: Range<usize>, _, _| {
                        this.render_diff_rows(pane_id, range)
                    }),
                )
                .track_scroll(&tab.scroll)
                .with_decoration(DiffGutter {
                    width: gutter,
                    editor: cx.entity(),
                    pane: pane_id,
                })
                // Every row as wide as the widest line; scrolls sideways.
                .with_width_from_item(compared.widest_row())
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .size_full();
                // As with a file: the font is set on the parent of the list.
                body.font_family(CODE_FONT)
                    .text_size(px(font_size()))
                    .child(list)
            }
        };
        Some(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(header)
                .child(body),
        )
    }

    /// The rows `range` of the comparison the pane `pane` shows.
    fn render_diff_rows(&mut self, pane: PaneId, range: Range<usize>) -> Vec<Div> {
        let theme = theme();
        let Some(id) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
            .map(|tab| tab.file)
        else {
            return Vec::new();
        };
        let Some(diff) = self.diffs.iter_mut().find(|diff| diff.id == id) else {
            return Vec::new();
        };
        let DiffState::Shown(compared) = &mut diff.state else {
            return Vec::new();
        };
        let language = Language::of_file(&diff.source.path, compared.new.line(0));
        compared.old_colors.set_language(language);
        compared.new_colors.set_language(language);
        let count = compared.rows.row_count();
        let gutter = diff_gutter_width(compared.old_lines.max(compared.new_lines));
        let mut tokens = Vec::new();
        (range.start.min(count)..range.end.min(count))
            .map(|row| {
                let row = compared.rows.row(row);
                // A line taken out is a line of the older text; any other
                // is one of the newer.
                let (buffer, colors, line) = match (row.kind, row.old, row.new) {
                    (RowKind::Removed, Some(line), _) => {
                        (&compared.old, &mut compared.old_colors, line)
                    }
                    (_, _, Some(line)) => (&compared.new, &mut compared.new_colors, line),
                    _ => return div().h(px(line_height())),
                };
                let text = buffer.line(line);
                colors.tokens(buffer, line, &mut tokens);
                let highlights: Vec<(Range<usize>, HighlightStyle)> = display_colors(text, &tokens);
                div()
                    .h(px(line_height()))
                    // The colour behind a row goes all the way across,
                    // however short its line.
                    .min_w_full()
                    .pl(gutter)
                    .pr(px(RIGHT_MARGIN))
                    .flex()
                    .items_center()
                    .when_some(row_color(row.kind), |row, color| row.bg(color))
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_color(theme.text)
                            .child(StyledText::new(display_text(text)).with_highlights(highlights)),
                    )
            })
            .collect()
    }

    /// What the gutter shows beside each of the rows `rows` of the
    /// comparison in the pane `pane`.
    fn diff_marks(&self, pane: PaneId, rows: Range<usize>) -> Vec<DiffMark> {
        let diff = self.pane_index(pane).and_then(|index| self.diff_at(index));
        let Some(DiffState::Shown(compared)) = diff.map(|diff| &diff.state) else {
            return Vec::new();
        };
        let count = compared.rows.row_count();
        rows.take_while(|row| *row < count)
            .map(|row| {
                let row = compared.rows.row(row);
                DiffMark {
                    kind: row.kind,
                    old: row.old,
                    new: row.new,
                }
            })
            .collect()
    }
}

impl Compared {
    fn new(old: Option<&str>, new: Option<&str>) -> Self {
        let (old_lines, new_lines) = diff::line_counts(old, new);
        Self {
            rows: Unified::between(old, new),
            old: Buffer::new(old.unwrap_or("")),
            new: Buffer::new(new.unwrap_or("")),
            old_colors: Highlighter::default(),
            new_colors: Highlighter::default(),
            old_lines,
            new_lines,
        }
    }

    /// The sign and the text of `row`.
    fn text_of(&self, row: DiffRow) -> (char, &str) {
        match (row.kind, row.old, row.new) {
            (RowKind::Removed, Some(line), _) => ('-', self.old.line(line)),
            (RowKind::Added, _, Some(line)) => ('+', self.new.line(line)),
            (_, _, Some(line)) => (' ', self.new.line(line)),
            _ => (' ', ""),
        }
    }

    /// The row of the widest line of the two texts, which the list is as
    /// wide as.
    fn widest_row(&self) -> Option<usize> {
        let width = |buffer: &Buffer, lines: usize| {
            let line = buffer.widest_line();
            (line < lines).then(|| {
                let text = buffer.line(line);
                let tabs = text.bytes().filter(|byte| *byte == b'\t').count();
                (text.len() + tabs * (TAB_WIDTH - 1), line)
            })
        };
        let old = width(&self.old, self.old_lines);
        let new = width(&self.new, self.new_lines);
        match (old, new) {
            (Some((old_width, line)), Some((new_width, _))) if old_width > new_width => {
                Some(self.rows.row_of_old(line))
            }
            (_, Some((_, line))) => Some(self.rows.row_of_new(line)),
            (Some((_, line)), None) => Some(self.rows.row_of_old(line)),
            (None, None) => None,
        }
    }
}

/// Reads the two texts `source` names and compares them. `unsaved` is the
/// text of the file as it is being edited, when that is not on disk yet;
/// `shown` stands for the texts that are shown already. Blocking.
fn read(source: &DiffSource, unsaved: Option<String>, shown: Option<u64>) -> Read {
    if let Some(given) = &source.given {
        if given.binary {
            return Read::Note("This file is binary, so its changes can't be shown.".to_string());
        }
        return compared(given.before.clone(), given.after.clone(), shown);
    }
    let kept = |inside: &Path, kept| git::file_text(&source.root, inside, kept);
    let was = source.renamed_from.as_deref().unwrap_or(&source.inside);
    let (old, new) = if source.staged {
        (kept(was, Kept::Head), kept(&source.inside, Kept::Index))
    } else {
        // A file left to settle has nothing staged that is one text: it
        // is shown against the last commit, marks of the merge and all.
        let old = if source.change == Change::Conflicted {
            Kept::Head
        } else {
            Kept::Index
        };
        let new = match unsaved {
            Some(text) => Ok(FileText::Text(text)),
            None => git::working_text(&source.path),
        };
        (kept(&source.inside, old), new)
    };
    let (old, new) = match (old, new) {
        (Ok(old), Ok(new)) => (old, new),
        (Err(error), _) | (_, Err(error)) => {
            return Read::Note(format!("Couldn't compare this file: {error}"));
        }
    };
    let text = |side: &FileText| match side {
        FileText::Text(text) => Ok(Some(text.clone())),
        FileText::Missing => Ok(None),
        FileText::Binary => Err("This file is binary, so its changes can't be shown."),
        FileText::TooLarge(_) => Err("This file is too large to compare."),
    };
    match (text(&old), text(&new)) {
        (Err(note), _) | (_, Err(note)) => Read::Note(note.to_string()),
        (Ok(old), Ok(new)) => compared(old, new, shown),
    }
}

/// The two texts compared, unless they are the ones shown already.
fn compared(old: Option<String>, new: Option<String>, shown: Option<u64>) -> Read {
    if old.is_none() && new.is_none() {
        return Read::Gone;
    }
    // Texts that are shown already are not compared again.
    let mut hasher = DefaultHasher::new();
    (&old, &new).hash(&mut hasher);
    let texts = hasher.finish();
    if shown == Some(texts) {
        return Read::Same;
    }
    let compared = Compared::new(old.as_deref(), new.as_deref());
    Read::Compared(Box::new(compared), texts)
}

/// What is behind a row of kind `kind`, if anything.
fn row_color(kind: RowKind) -> Option<Hsla> {
    let theme = theme();
    match kind {
        RowKind::Same => None,
        RowKind::Removed => Some(theme.diff_removed),
        RowKind::Added => Some(theme.diff_added),
    }
}

/// How wide the two columns of line numbers and the column of signs are
/// together, for texts of at most `lines` lines.
fn diff_gutter_width(lines: usize) -> Pixels {
    let digits = lines.max(1).to_string().len() as f32;
    px(2. * (digits * char_width() + NUMBER_GAP) + SIGN_WIDTH)
}

/// Room to the left of each column of line numbers.
const NUMBER_GAP: f32 = 10.;
/// The column of `+` and `-`, with room on both sides.
const SIGN_WIDTH: f32 = 24.;

/// The line numbers of both texts and the signs. Drawn over the left edge
/// of the list, as a file's are, to stay in place when the rows are
/// scrolled sideways.
struct DiffGutter {
    width: Pixels,
    editor: Entity<Editor>,
    pane: PaneId,
}

impl UniformListDecoration for DiffGutter {
    fn compute(
        &self,
        visible_range: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll_offset: Point<Pixels>,
        item_height: Pixels,
        _item_count: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = theme();
        let marks = self
            .editor
            .read(cx)
            .diff_marks(self.pane, visible_range.clone());
        let column = (self.width - px(SIGN_WIDTH)) / 2.;
        let number = |line: Option<usize>| {
            div()
                .w(column)
                .flex_none()
                .flex()
                .justify_end()
                .children(line.map(|line| (line + 1).to_string()))
        };
        div()
            .absolute()
            .left(-scroll_offset.x)
            .top(-scroll_offset.y)
            .w(self.width)
            .h(bounds.size.height)
            .overflow_hidden()
            .bg(theme.background)
            .font_family(CODE_FONT)
            .text_size(px(font_size()))
            .text_color(theme.text_muted)
            .children(visible_range.zip(marks).map(|(row, mark)| {
                let sign = match mark.kind {
                    RowKind::Same => "",
                    RowKind::Removed => "-",
                    RowKind::Added => "+",
                };
                div()
                    .absolute()
                    .top(item_height * row as f32 + scroll_offset.y)
                    .h(item_height)
                    .w_full()
                    .flex()
                    .items_center()
                    .when_some(row_color(mark.kind), |row, color| row.bg(color))
                    .child(number(mark.old))
                    .child(number(mark.new))
                    .child(
                        div()
                            .w(px(SIGN_WIDTH))
                            .flex_none()
                            .flex()
                            .justify_center()
                            .text_color(theme.text)
                            .child(sign),
                    )
            }))
            .into_any_element()
    }
}
