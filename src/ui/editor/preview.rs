//! The preview of a file, in a tab of its own beside it (View → Open
//! Preview to the Side): Markdown drawn as a document, an OpenAPI or
//! Swagger spec (JSON or YAML) as what its API offers, and an SVG as the
//! picture it draws.
//!
//! Such a tab shows no open file: it is a view (`views`), named by a
//! [`FileId`] no [`OpenFile`](super::OpenFile) has, of the open file it
//! previews. It follows that file's text as it is typed, not the disk:
//! when the text is not the one it was made of (its generation and
//! revision), it is made again on a background thread, one at a time, the
//! newest text winning. It closes with the file.
//!
//! What is drawn is a `list` of items (a block of Markdown, an operation,
//! a schema), so only what is in view is built. Each tab has its own list,
//! for its own scroll (`Tab::list`), told which items changed so that the
//! document stays where it was scrolled to as the text is typed.
//!
//! It follows its file as the file is scrolled and its caret moves: each
//! item knows the line of the text it starts at, and when the caret of
//! the file's tab goes to another line, or else the line at the top of its
//! view changes, the item of that line is brought to the top of each tab
//! of the preview, as far down it as the line is into the item's lines
//! (`follow_previews`). Only a change in the file's tab does this, so the
//! preview can be scrolled by hand in between.
//!
//! Its texts are selected with the mouse and copied, as the assistant's
//! answers are (`assistant::selection`): each tab has its own selection,
//! by item, piece of text and byte, never by pixels, since the items out
//! of view are not built. A press gives the tab the keyboard, a drag
//! selects across items, a double click takes a word, a triple click a
//! line, Shift with a click carries the selection on; Copy takes it as
//! plain text, with the marks of lists put back. Diagrams, pictures and
//! the labels of a spec drawn here (a method, a path, a name) are not
//! selected.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    path::Path,
    rc::Rc,
};

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Div, FontWeight, Hsla, ListAlignment,
    ListOffset, ListState, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels,
    SharedString, StyledImage, SvgRenderer, Window, div, img, list, prelude::*, px, relative,
};

use super::{Editor, FileId, Marked, PaneId, display::CODE_FONT};
use crate::{
    model::{
        follow,
        openapi::{self, Format, Lines, Method, Operation, Schema, Spec},
        svg,
    },
    ui::{
        assistant::selection::{Marker, Piece, Selection, line_at, place_at, word_at},
        markdown_view::{self, Diagram, Diagrams, Drawing, OnLink, Picture, Shown, TEXT_SIZE},
        resize::follow_event,
        theme::{is_dark, theme},
        zoom::{ZoomedList, at_zoom, scaled, wheel_zooms},
    },
};

/// What a file is previewed as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Markdown,
    Spec(Format),
    /// The text of an SVG, drawn as the picture it is.
    Svg,
}

impl Kind {
    /// What the file at `path` is previewed as, if it can be.
    pub(super) fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "md" | "markdown" => Some(Kind::Markdown),
            "svg" => Some(Kind::Svg),
            _ => Format::of(path).map(Kind::Spec),
        }
    }
}

/// A preview that is open in a tab, or in several.
pub(super) struct Preview {
    id: FileId,
    /// The open file it is a preview of.
    file: FileId,
    kind: Kind,
    items: Vec<Item>,
    /// What stands for each item, to tell one that changed.
    hashes: Vec<u64>,
    /// The line of the text each item starts at, if it has one.
    starts: Vec<Option<usize>>,
    /// Which text of the file the items were made of: its generation and
    /// revision.
    made_of: Option<(u64, u64)>,
    /// Whether it was made for the dark theme: its diagrams are drawn in
    /// the colours of one.
    made_dark: bool,
    /// The diagrams drawn for the last text, by what they say and the
    /// theme, for the next to take again.
    diagrams: HashMap<u64, Diagram>,
    /// The items are being made right now.
    making: bool,
    /// Why the last text could not be read (a spec half typed): what is
    /// shown is from the last one that could.
    problem: Option<String>,
}

/// A part of what is previewed, drawn as one item of the list.
enum Item {
    Block(Shown),
    /// What there is to say instead of a document.
    Note(String),
    Head(Box<Head>),
    Group {
        name: SharedString,
        description: Vec<Shown>,
    },
    Operation(Box<OperationItem>),
    SchemasHeading,
    Schema(Box<SchemaItem>),
    /// What an SVG draws.
    Picture(Picture),
}

/// The head of a spec: what the API is called and where it is served.
struct Head {
    title: SharedString,
    version: SharedString,
    dialect: SharedString,
    description: Vec<Shown>,
    servers: Vec<(SharedString, Option<SharedString>)>,
}

struct OperationItem {
    operation: Operation,
    description: Vec<Shown>,
}

struct SchemaItem {
    schema: Schema,
    description: Vec<Shown>,
}

/// Where a tab of a preview is to be scrolled to, to follow its file.
pub(super) struct Follow {
    /// The line of the file to show.
    line: usize,
    /// How many frames it has waited for the item to be measured.
    waited: u8,
}

impl Follow {
    pub(super) fn line(line: usize) -> Self {
        Self { line, waited: 0 }
    }
}

/// How many frames a tab waits for the item it follows to be measured
/// before it leaves it at the item's top.
const FOLLOW_FRAMES: u8 = 3;

/// An item of a preview, what stands for it, and the line of the text it
/// starts at.
type MadeItem = (Item, u64, Option<usize>);

/// What making a preview of a text came to.
struct Made {
    /// `None` when the text could not be read: the items there are stay.
    items: Option<Vec<MadeItem>>,
    problem: Option<String>,
    /// The diagrams drawn, when the items are of Markdown.
    diagrams: Option<Diagrams>,
}

/// Makes the items of a preview of `text`. Blocking.
fn make(kind: Kind, text: &str, mut diagrams: Diagrams) -> Made {
    match kind {
        Kind::Markdown => {
            let mut items: Vec<MadeItem> = markdown_view::prepare(text)
                .into_iter()
                .map(|(mut block, hash, line)| {
                    diagrams.draw(std::slice::from_mut(&mut block));
                    (Item::Block(block), hash, Some(line))
                })
                .collect();
            if items.is_empty() {
                items.push((Item::Note("Nothing to preview yet.".to_string()), 0, None));
            }
            Made {
                items: Some(items),
                problem: None,
                diagrams: Some(diagrams),
            }
        }
        // One item, the picture, standing for the text it was made of. It
        // has no line: the whole text is the one picture, so it does not
        // scroll with the caret. When the text can't be drawn, nothing of
        // what was drawn is given back, so the last picture stays shown
        // (and kept in the windows' store) with a note under it.
        Kind::Svg => match diagrams.picture(text, draw_svg).picture {
            Ok(picture) => Made {
                items: Some(vec![(Item::Picture(picture), hash_of(&text), None)]),
                problem: None,
                diagrams: Some(diagrams),
            },
            Err(problem) => Made {
                items: None,
                problem: Some(problem.to_string()),
                diagrams: None,
            },
        },
        Kind::Spec(format) => match openapi::parse(text, format) {
            Ok(Some(spec)) => Made {
                items: Some(spec_items(spec, &Lines::of(text, format))),
                problem: None,
                diagrams: None,
            },
            Ok(None) => Made {
                items: Some(vec![(
                    Item::Note(
                        "This is not an OpenAPI or Swagger document: it has no “openapi” or \
                         “swagger” at the top."
                            .to_string(),
                    ),
                    1,
                    None,
                )]),
                problem: None,
                diagrams: None,
            },
            Err(problem) => Made {
                items: None,
                problem: Some(problem),
                diagrams: None,
            },
        },
    }
}

/// The SVG `text` made into pixels by `renderer` (GPUI's, which knows the
/// system's fonts), at twice its own size, or fewer pixels for a large one
/// (`svg::MOST_PIXELS`); or what is wrong with it. Blocking.
fn draw_svg(renderer: &SvgRenderer, text: &str) -> Result<Picture, String> {
    let size = svg::size(text)?;
    let parsed = renderer
        .parse_svg(text.as_bytes())
        .map_err(|error| format!("The SVG can't be read: {error}"))?;
    let image = renderer
        .render_parsed(&parsed, size.scale)
        .map_err(|error| format!("The SVG can't be drawn: {error}"))?;
    Ok(Picture {
        image,
        width: size.width,
        height: size.height,
    })
}

/// How tall a picture is drawn at most, at 100%: a narrow one is drawn
/// narrower still, so that a list item a million pixels tall is never
/// laid out.
const PICTURE_MOST_HEIGHT: f32 = 8192.;

/// A picture as large as it is (zoomed), or as wide as the pane where
/// that is less, its sides in proportion.
fn render_picture(picture: &Picture) -> AnyElement {
    let mut width = picture.width;
    if picture.height > PICTURE_MOST_HEIGHT {
        width *= PICTURE_MOST_HEIGHT / picture.height;
    }
    div()
        .w_full()
        .py_4()
        .flex()
        .justify_center()
        .child(
            img(picture.image.clone())
                .w(scaled(width))
                .max_w_full()
                .aspect_ratio(picture.width / picture.height)
                .object_fit(ObjectFit::Contain),
        )
        .into_any_element()
}

/// Takes the pictures of diagrams no longer shown out of the store of
/// pictures of every window, which would keep them otherwise.
fn forget_diagrams(diagrams: HashMap<u64, Diagram>, cx: &mut App) {
    for diagram in diagrams.into_values() {
        if let Ok(picture) = diagram.picture {
            cx.drop_image(picture.image, None);
        }
    }
}

fn hash_of(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The items of `spec`, and the lines they start at in its text, `lines`:
/// the head at the top; an operation at its method, or its path when that
/// is a reference; the schemas at their names. A tag's heading has no
/// line: its operations may be anywhere.
fn spec_items(spec: Spec, lines: &Lines) -> Vec<MadeItem> {
    let swagger = spec.dialect.starts_with("Swagger");
    let mut items = Vec::new();
    let head_hash = hash_of(&(
        &spec.title,
        &spec.version,
        &spec.dialect,
        &spec.description,
        &spec.servers,
    ));
    let blocks = |text: &Option<String>| {
        text.as_deref()
            .map(markdown_view::prepare_blocks)
            .unwrap_or_default()
    };
    items.push((
        Item::Head(Box::new(Head {
            description: blocks(&spec.description),
            title: spec.title.into(),
            version: spec.version.into(),
            dialect: spec.dialect.into(),
            servers: spec
                .servers
                .into_iter()
                .map(|server| (server.url.into(), server.description.map(Into::into)))
                .collect(),
        })),
        head_hash,
        Some(0),
    ));
    for group in spec.groups {
        items.push((
            Item::Group {
                description: blocks(&group.description),
                name: group.name.clone().into(),
            },
            hash_of(&("group", &group.name, &group.description)),
            None,
        ));
        for operation in group.operations {
            let hash = hash_of(&operation);
            let path = operation.path.as_str();
            let line = lines
                .at(&["paths", path, operation.method.key()])
                .or_else(|| lines.at(&["paths", path]));
            items.push((
                Item::Operation(Box::new(OperationItem {
                    description: blocks(&operation.description),
                    operation,
                })),
                hash,
                line,
            ));
        }
    }
    if !spec.schemas.is_empty() {
        let schemas: &[&str] = if swagger {
            &["definitions"]
        } else {
            &["components", "schemas"]
        };
        items.push((Item::SchemasHeading, 2, lines.at(schemas)));
        for schema in spec.schemas {
            let hash = hash_of(&schema);
            let line = lines.at(&[schemas, &[schema.name.as_str()]].concat());
            items.push((
                Item::Schema(Box::new(SchemaItem {
                    description: blocks(&schema.description),
                    schema,
                })),
                hash,
                line,
            ));
        }
    }
    items
}

impl Preview {
    pub(super) fn id(&self) -> FileId {
        self.id
    }

    /// The open file it is a preview of.
    pub(super) fn source(&self) -> FileId {
        self.file
    }

    /// The texts of the item at `item`, in the order they are drawn, as
    /// they are copied: those of its Markdown. A note, a picture and the
    /// labels of a spec have none.
    fn pieces_of(&self, item: usize) -> Vec<Piece> {
        match self.items.get(item) {
            Some(Item::Block(block)) => markdown_view::pieces(std::slice::from_ref(block)),
            Some(Item::Head(head)) => markdown_view::pieces(&head.description),
            Some(Item::Group { description, .. }) => markdown_view::pieces(description),
            Some(Item::Operation(operation)) => markdown_view::pieces(&operation.description),
            Some(Item::Schema(schema)) => markdown_view::pieces(&schema.description),
            _ => Vec::new(),
        }
    }
}

/// What is left of the selection `marked` once the items `changed` of a
/// preview were made again as `count` others: as it was if it is wholly
/// before them, moved with the items after them if it is wholly after,
/// none if any of it was in them.
fn kept_selection(marked: Marked, changed: &Range<usize>, count: usize) -> Option<Marked> {
    let before = |part: usize| part < changed.start;
    let after = |part: usize| part >= changed.end;
    let (anchor, head) = (marked.anchor, marked.head);
    if before(anchor.part) && before(head.part) {
        return Some(marked);
    }
    if after(anchor.part) && after(head.part) {
        let moved = |part: usize| part - changed.len() + count;
        let mut marked = marked;
        marked.anchor.part = moved(anchor.part);
        marked.head.part = moved(head.part);
        return Some(marked);
    }
    None
}

impl Editor {
    pub(super) fn preview_by_id(&self, id: FileId) -> Option<&Preview> {
        self.previews.iter().find(|preview| preview.id == id)
    }

    /// What the tab of the preview `id` is called: "Preview README.md".
    pub(super) fn preview_title(&self, id: FileId) -> Option<String> {
        let preview = self.preview_by_id(id)?;
        let file = self.file_by_id(preview.file)?;
        Some(format!(
            "Preview {}",
            crate::model::paths::display_name(&file.path)
        ))
    }

    /// Whether the file shown in the pane at `pane` can be previewed.
    pub(super) fn can_preview(&self, pane: usize) -> bool {
        self.shown_at(pane).is_some_and(|(_, file)| {
            file.buffer().is_some()
                && match Kind::of(&file.path) {
                    Some(Kind::Markdown | Kind::Svg) => true,
                    // Not every JSON or YAML file is a spec: one is told by
                    // its first lines.
                    Some(Kind::Spec(_)) => file.buffer().is_some_and(|buffer| {
                        let lines = buffer.line_count().min(40);
                        let start: Vec<&str> = (0..lines).map(|line| buffer.line(line)).collect();
                        openapi::looks_like_spec(&start.join("\n"))
                    }),
                    None => false,
                }
        })
    }

    /// Shows a preview of the file shown in the active pane in the pane
    /// to its right, which is made if there is none. A file has one
    /// preview, shown where it is if it is open already. The keyboard
    /// stays in the file, so that what is typed shows in the preview.
    pub fn open_preview(&mut self, cx: &mut Context<Self>) {
        let pane = self.active_pane;
        let Some((_, file)) = self.shown_at(pane) else {
            return;
        };
        if file.buffer().is_none() {
            return;
        }
        let Some(kind) = Kind::of(&file.path) else {
            return;
        };
        let source = file.id;
        let id = self.preview_of(source, kind);
        // It starts where the file is scrolled to.
        for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
            if tab.file == source {
                tab.followed = None;
            }
        }
        let shown = self
            .panes
            .iter()
            .enumerate()
            .find_map(|(at, pane)| Some((at, pane.tab_of(id)?)));
        let (target, index) = match shown {
            Some(found) => found,
            None if pane + 1 < self.panes.len() => {
                let target = pane + 1;
                (target, self.add_tab(target, id))
            }
            None => {
                let mut new = self.new_pane(cx);
                new.tabs.push(super::Tab::new(id));
                self.panes.insert(pane + 1, new);
                (pane + 1, 0)
            }
        };
        self.panes[target].active = index;
        self.panes[target].tabs_scroll.scroll_to_item(index);
        self.refresh_preview(id, cx);
        cx.notify();
    }

    /// The preview of the open file `source`, made with no tab if it has
    /// none yet. It is drawn once its file has been read.
    pub(super) fn preview_of(&mut self, source: FileId, kind: Kind) -> FileId {
        if let Some(preview) = self.previews.iter().find(|preview| preview.file == source) {
            return preview.id;
        }
        let id = FileId(self.next_id);
        self.next_id += 1;
        self.previews.push(Preview {
            id,
            file: source,
            kind,
            items: Vec::new(),
            hashes: Vec::new(),
            starts: Vec::new(),
            made_of: None,
            made_dark: false,
            diagrams: HashMap::new(),
            making: false,
            problem: None,
        });
        id
    }

    /// Makes the preview `id` again if the text of its file is not the one
    /// it was made of, on a background thread. One at a time: a text typed
    /// meanwhile is looked at when that one is done.
    fn refresh_preview(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(preview) = self.preview_by_id(id) else {
            return;
        };
        if preview.making {
            return;
        }
        let Some(file) = self.file_by_id(preview.file) else {
            return;
        };
        let Some(buffer) = file.buffer() else {
            return;
        };
        let text_of = (file.changes.generation(), buffer.revision());
        let dark = is_dark();
        if preview.made_of == Some(text_of) && preview.made_dark == dark {
            return;
        }
        let kind = preview.kind;
        let diagrams = Diagrams::new(cx.svg_renderer(), dark, preview.diagrams.clone());
        let text = buffer.to_file_contents();
        if let Some(preview) = self.previews.iter_mut().find(|preview| preview.id == id) {
            preview.making = true;
        }
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { make(kind, &text, diagrams) })
                .await;
            this.update(cx, |this, cx| {
                this.preview_made(id, (text_of, dark), made, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes in what making the preview `id` of the text `text_of` came
    /// to. The lists of its tabs are told which items changed, so that
    /// they stay where they were scrolled to.
    fn preview_made(
        &mut self,
        id: FileId,
        (text_of, dark): ((u64, u64), bool),
        made: Made,
        cx: &mut Context<Self>,
    ) {
        let drawn = made.diagrams.map(Diagrams::finish);
        let Some(preview) = self.previews.iter_mut().find(|preview| preview.id == id) else {
            // Closed meanwhile: what was drawn for it is shown nowhere.
            if let Some((now, _)) = drawn {
                forget_diagrams(now, cx);
            }
            return;
        };
        preview.making = false;
        preview.made_of = Some(text_of);
        preview.made_dark = dark;
        preview.problem = made.problem;
        if let Some((now, gone)) = drawn {
            preview.diagrams = now;
            for image in gone {
                cx.drop_image(image, None);
            }
        }
        let items = match made.items {
            Some(items) => items,
            // Nothing shown yet: what went wrong is.
            None if preview.items.is_empty() => {
                let note = preview.problem.take().unwrap_or_default();
                vec![(
                    Item::Note(format!("This file can't be read: {note}")),
                    3,
                    None,
                )]
            }
            None => {
                cx.notify();
                return;
            }
        };
        let mut hashes = Vec::with_capacity(items.len());
        let mut starts = Vec::with_capacity(items.len());
        let items: Vec<Item> = items
            .into_iter()
            .map(|(item, hash, start)| {
                hashes.push(hash);
                starts.push(start);
                item
            })
            .collect();
        preview.starts = starts;
        let old = std::mem::replace(&mut preview.hashes, hashes);
        preview.items = items;
        let new = &preview.hashes;
        let same_start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let most_end = old.len().min(new.len()) - same_start;
        let same_end = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(most_end)
            .take_while(|(a, b)| a == b)
            .count();
        let changed = same_start..old.len() - same_end;
        let count = new.len() - same_start - same_end;
        for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
            if tab.file != id {
                continue;
            }
            // What was selected of the items made again goes; the rest is
            // where it was, in texts that are the same.
            tab.marked = tab
                .marked
                .and_then(|marked| kept_selection(marked, &changed, count));
            if let Some(list) = &tab.list {
                // The first document starts at the top: items put in
                // before where the list is scrolled to would push it on.
                if old.is_empty() || list.item_count() != old.len() {
                    list.reset(new.len());
                    tab.marked = None;
                } else if changed.len() == count {
                    // As many as there were: the place scrolled to stays,
                    // to the pixel.
                    list.remeasure_items(changed.clone());
                } else {
                    list.splice(changed.clone(), count);
                }
            }
        }
        // A text typed while this one was made is made next.
        self.refresh_preview(id, cx);
        cx.notify();
    }

    /// Has each preview follow its file: when the caret of the tab of the
    /// file that is looked at (in the active pane, or else the first that
    /// shows it) is on another line than when the preview last followed
    /// it, the preview goes to the caret's line; when only the line at the
    /// top of its view changed (it was scrolled), to that line. Each tab
    /// of the preview is scrolled to it as it is next drawn
    /// (`render_preview`). Called as the editor is drawn.
    pub(super) fn follow_previews(&mut self) {
        for at in 0..self.previews.len() {
            let (id, source) = (self.previews[at].id, self.previews[at].file);
            let shows = |pane: &super::Pane| pane.tab().is_some_and(|tab| tab.file == source);
            let Some(pane) = Some(self.active_pane)
                .filter(|active| self.panes.get(*active).is_some_and(shows))
                .or_else(|| self.panes.iter().position(shows))
            else {
                continue;
            };
            let pane = &mut self.panes[pane];
            let active = pane.active;
            let Some(tab) = pane.tabs.get_mut(active) else {
                continue;
            };
            let caret = tab
                .pending
                .map_or(tab.selection.head, |pending| pending.head)
                .line;
            let top = tab.top_line();
            let line = match tab.followed {
                Some((before, _)) if before != caret => {
                    // The text may scroll to show the caret as it is drawn:
                    // the line at its top then is taken as it is, next time.
                    tab.followed = Some((caret, None));
                    caret
                }
                Some((_, None)) => {
                    tab.followed = Some((caret, Some(top)));
                    continue;
                }
                Some((_, Some(before))) if before == top => continue,
                _ => {
                    tab.followed = Some((caret, Some(top)));
                    top
                }
            };
            for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
                if tab.file == id {
                    tab.follow = Some(Follow::line(line));
                }
            }
        }
    }

    /// Scrolls the list of the tab of a preview to the line of its file it
    /// is to follow, if there is one: the item that shows the line to the
    /// top, and as far up as the line is into it. How tall the item is is
    /// known only once it has been measured, so the first frame brings its
    /// top to the top, and a later one goes on into it.
    fn scroll_to_followed(
        tab: &mut super::Tab,
        state: &ListState,
        starts: &[Option<usize>],
        line_count: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(follow) = tab.follow.as_mut() else {
            return;
        };
        let Some((item, fraction)) = follow::part_at(starts, follow.line, line_count) else {
            tab.follow = None;
            return;
        };
        state.scroll_to(ListOffset {
            item_ix: item,
            offset_in_item: px(0.),
        });
        if fraction <= 0. {
            tab.follow = None;
            return;
        }
        if let Some(bounds) = state.bounds_for_item(item) {
            state.scroll_to(ListOffset {
                item_ix: item,
                offset_in_item: bounds.size.height * fraction,
            });
            tab.follow = None;
        } else if follow.waited >= FOLLOW_FRAMES {
            tab.follow = None;
        } else {
            follow.waited += 1;
            // Drawing again once this frame is done, when the item has been
            // measured.
            cx.spawn(async move |this, cx| this.update(cx, |_, cx| cx.notify()).ok())
                .detach();
        }
    }

    /// Closes the previews of the file `file`, which is closed.
    pub(super) fn close_previews_of(&mut self, file: FileId, cx: &mut Context<Self>) {
        let ids: Vec<FileId> = self
            .previews
            .iter()
            .filter(|preview| preview.file == file)
            .map(|preview| preview.id)
            .collect();
        for id in ids {
            self.remove_preview(id, cx);
        }
    }

    /// Forgets the preview `id`, and the pictures of its diagrams.
    fn drop_preview(&mut self, id: FileId, cx: &mut Context<Self>) {
        if let Some(index) = self.previews.iter().position(|preview| preview.id == id) {
            let preview = self.previews.remove(index);
            forget_diagrams(preview.diagrams, cx);
        }
    }

    /// Closes the preview `id` in every pane.
    pub(super) fn remove_preview(&mut self, id: FileId, cx: &mut Context<Self>) {
        self.drop_preview(id, cx);
        for pane in (0..self.panes.len()).rev() {
            self.take_tab(pane, id);
        }
        cx.notify();
    }

    /// Closes the tab of the preview `id` in the pane at `pane`, and the
    /// preview itself with its last tab.
    pub(super) fn close_preview_tab(&mut self, pane: usize, id: FileId, cx: &mut Context<Self>) {
        self.take_tab(pane, id);
        if !self.panes.iter().any(|pane| pane.tab_of(id).is_some()) {
            self.drop_preview(id, cx);
        }
        cx.notify();
    }

    /// The pane at `index`, which shows a preview: the document, which
    /// scrolls, and under it what went wrong reading the text, if
    /// anything did.
    pub(super) fn render_preview(&mut self, index: usize, cx: &mut Context<Self>) -> Option<Div> {
        let theme = theme();
        let id = self.panes[index].tab()?.file;
        self.preview_by_id(id)?;
        self.refresh_preview(id, cx);
        let preview = self.preview_by_id(id)?;
        let count = preview.items.len();
        let problem = preview.problem.clone();
        // Where the lines are in what is shown, if a line is to be
        // followed to and what is shown was made of the text as it is: a
        // line of a text not made yet waits for it (`preview_made`
        // draws again).
        let following = self.panes[index]
            .tab()
            .is_some_and(|tab| tab.follow.is_some());
        let (line_count, text_of) = self
            .file_by_id(preview.file)
            .and_then(|file| Some((file, file.buffer()?)))
            .map_or((0, None), |(file, buffer)| {
                (
                    buffer.line_count(),
                    Some((file.changes.generation(), buffer.revision())),
                )
            });
        let starts = (following && text_of.is_some() && preview.made_of == text_of)
            .then(|| preview.starts.clone());
        let selecting = self
            .selecting_preview
            .is_some_and(|pane| pane == self.panes[index].id);
        let pane = &mut self.panes[index];
        let pane_id = pane.id;
        let active = pane.active;
        let tab = pane.tabs.get_mut(active)?;
        // Where the texts are is said again as this frame is painted.
        tab.spots.borrow_mut().clear();
        let state = tab
            .list
            .get_or_insert_with(|| {
                ZoomedList::new(ListState::new(count, ListAlignment::Top, px(600.)))
            })
            .at_zoom();
        if state.item_count() != count {
            state.reset(count);
            tab.marked = None;
        }
        if let Some(starts) = starts {
            Self::scroll_to_followed(tab, &state, &starts, line_count, cx);
        }
        let marked = tab.marked;
        let spots = tab.spots.clone();
        let editor = cx.entity();
        let document = list(state, move |item, window, cx: &mut App| {
            let marker = Marker {
                part: item,
                selection: marked,
                spots: spots.clone(),
            };
            editor.update(cx, |editor, cx| {
                editor.render_preview_item(id, item, pane_id, &marker, window, cx)
            })
        })
        .size_full();
        let zooming = cx.entity();
        let body = div()
            .flex_1()
            .min_h_0()
            .relative()
            .bg(theme.background)
            .text_color(theme.text)
            // The keyboard is here while the pane is the active one: Copy
            // takes what is selected (`Editor::copy`), and no other key
            // does anything to what is shown.
            .track_focus(&pane.focus)
            .key_context("Preview")
            // What is shown is selected with the mouse.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.press_preview(pane_id, event, window, cx)
                }),
            )
            .children(selecting.then(|| {
                follow_event(
                    cx.entity(),
                    Self::select_preview_to,
                    Self::stop_selecting_preview,
                )
            }))
            .child(at_zoom(
                div()
                    .size_full()
                    .text_size(scaled(TEXT_SIZE))
                    .line_height(relative(1.55))
                    .child(document),
            ))
            .child(wheel_zooms(move |event, _, cx| {
                zooming.update(cx, |editor, cx| editor.zoom_by_wheel(event, cx));
            }));
        let note = problem.map(|problem| {
            div()
                .flex_none()
                .px_3()
                .py_1()
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.))
                .text_color(theme.warning)
                .child(SharedString::from(format!(
                    "Showing the last text that could be read. {}",
                    problem.lines().next().unwrap_or_default()
                )))
        });
        Some(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(body)
                .children(note),
        )
    }

    /// Item `item` of the preview `id`, as the tab of the pane `pane`
    /// shows it: `marker` marks what is selected of it there.
    fn render_preview_item(
        &mut self,
        id: FileId,
        item: usize,
        pane: PaneId,
        marker: &Marker,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(preview) = self.preview_by_id(id) else {
            return div().into_any_element();
        };
        let Some(shown) = preview.items.get(item) else {
            return div().into_any_element();
        };
        let source = preview.file;
        let editor = cx.weak_entity();
        let on_link: OnLink = Rc::new(move |address, window, cx| {
            editor
                .update(cx, |editor, cx| {
                    // Unless the press and the release selected some of
                    // it (a drag, a double click, Shift), which is what
                    // they were for.
                    if editor.preview_has_selection(pane) {
                        return;
                    }
                    editor.follow_preview_link(source, address, window, cx)
                })
                .ok();
        });
        // Ids inside count from nothing: each item has an id of its own.
        // So do its texts, each a piece of the item.
        let drawing = &mut Drawing::new(&on_link, marker);
        let inner = match shown {
            Item::Block(block) => markdown_view::render(block, drawing),
            Item::Note(note) => div()
                .py_4()
                .text_color(theme().text_muted)
                .child(SharedString::from(note.clone()))
                .into_any_element(),
            Item::Head(head) => render_head(head, drawing),
            Item::Group { name, description } => render_group(name, description, drawing),
            Item::Operation(operation) => render_operation(operation, drawing),
            Item::SchemasHeading => div()
                .pt_6()
                .pb_1()
                .border_b_1()
                .border_color(theme().border)
                .text_size(scaled(21.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Schemas")
                .into_any_element(),
            Item::Schema(schema) => render_schema(schema, drawing),
            Item::Picture(picture) => render_picture(picture),
        };
        let last = item + 1 == preview.items.len();
        div()
            .id(("preview-item", item))
            .w_full()
            .px_6()
            .when(item == 0, |item| item.pt_4())
            .pb_3()
            .when(last, |item| item.pb_8())
            .child(inner)
            .into_any_element()
    }

    /// Goes where a link in the preview of the file `source` leads: a web
    /// page in the browser, a file (named from the folder of the file
    /// previewed) in the editor, in the pane that shows that file, not
    /// the preview's.
    fn follow_preview_link(
        &mut self,
        source: FileId,
        address: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = self
            .file_by_id(source)
            .and_then(|file| file.path.parent())
            .map(Path::to_path_buf);
        if ["http://", "https://", "mailto:"]
            .iter()
            .any(|scheme| address.starts_with(scheme))
        {
            cx.open_url(address);
            return;
        }
        // "docs/a.md#part" is the file, wherever in it; "#part" is in the
        // file itself, which is shown already.
        let path = address.split('#').next().unwrap_or(address);
        let path = path.strip_prefix("file://").unwrap_or(path);
        if path.is_empty() {
            return;
        }
        let path = Path::new(path);
        let path = match (folder, path.is_absolute()) {
            (_, true) => path.to_path_buf(),
            (Some(folder), false) => folder.join(path),
            (None, false) => return,
        };
        let shown_in = self
            .panes
            .iter()
            .position(|pane| pane.tab().is_some_and(|tab| tab.file == source))
            .or_else(|| {
                self.panes
                    .iter()
                    .position(|pane| pane.tab_of(source).is_some())
            });
        if let Some(pane) = shown_in {
            self.focus_pane_at(pane, window, cx);
        }
        self.open(path, cx);
    }

    // ---- Selecting what is shown ----

    /// The tab shown in the pane `pane`, if it shows a preview: the
    /// pane's place, and the tab.
    fn preview_tab_in(&mut self, pane: PaneId) -> Option<(usize, &mut super::Tab)> {
        let index = self.pane_index(pane)?;
        let id = self.panes[index].tab()?.file;
        self.preview_by_id(id)?;
        let pane = &mut self.panes[index];
        let active = pane.active;
        Some((index, pane.tabs.get_mut(active)?))
    }

    /// Whether something is selected in the preview shown in the pane
    /// `pane`.
    fn preview_has_selection(&self, pane: PaneId) -> bool {
        self.pane_index(pane)
            .and_then(|index| self.panes[index].tab())
            .and_then(|tab| tab.marked)
            .is_some_and(|marked| !marked.is_empty())
    }

    /// The mouse went down in the preview shown in the pane `pane`: the
    /// pane takes the keyboard (so that Copy is asked of it, not of the
    /// file beside it), and a selection begins where the mouse is, or is
    /// carried on to there with Shift; twice takes the word, three times
    /// the line.
    fn press_preview(
        &mut self,
        pane: PaneId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.pane_index(pane) else {
            return;
        };
        // First: making the pane the active one forgets a drag begun
        // before it is.
        self.focus_pane_at(index, window, cx);
        let Some((_, tab)) = self.preview_tab_in(pane) else {
            return;
        };
        let id = tab.file;
        let place = place_at(&tab.spots.borrow(), event.position);
        let Some(place) = place else {
            tab.marked = None;
            cx.notify();
            return;
        };
        let text = self
            .preview_by_id(id)
            .and_then(|preview| preview.pieces_of(place.part).get(place.piece).cloned())
            .map(|piece| piece.text)
            .unwrap_or_default();
        let Some((_, tab)) = self.preview_tab_in(pane) else {
            return;
        };
        tab.marked = Some(match (event.click_count, tab.marked) {
            (1, Some(marked)) if event.modifiers.shift => Selection {
                anchor: marked.anchor,
                head: place,
            },
            (1, _) => Selection::at(place),
            (2, _) => Selection::of(place, word_at(&text, place.index)),
            _ => Selection::of(place, line_at(&text, place.index)),
        });
        self.selecting_preview = (event.click_count == 1).then_some(pane);
        cx.notify();
    }

    /// The mouse moved with the button held: the selection ends where it
    /// is now. Past the top or the bottom of what is in view, more comes
    /// into view.
    fn select_preview_to(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.selecting_preview else {
            return;
        };
        // The button was released where the window could not see it.
        if event.pressed_button != Some(MouseButton::Left) {
            self.selecting_preview = None;
            cx.notify();
            return;
        }
        let position = event.position;
        let Some((_, tab)) = self.preview_tab_in(pane) else {
            self.selecting_preview = None;
            return;
        };
        let place = place_at(&tab.spots.borrow(), position);
        if let (Some(place), Some(marked)) = (place, &mut tab.marked) {
            marked.head = place;
        }
        if let Some(list) = &tab.list {
            let view = list.viewport_bounds();
            let past = if position.y < view.top() {
                position.y - view.top()
            } else if position.y > view.bottom() {
                position.y - view.bottom()
            } else {
                px(0.)
            };
            list.scroll_by(past.clamp(px(-40.), px(40.)));
        }
        cx.notify();
    }

    fn stop_selecting_preview(&mut self, cx: &mut Context<Self>) {
        self.selecting_preview = None;
        cx.notify();
    }

    /// Puts what is selected in the preview shown in the pane `pane` on
    /// the clipboard, as plain text.
    pub(super) fn copy_preview(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let copied = self.preview_selected(pane);
        if !copied.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
        }
    }

    /// What is selected in the preview shown in the pane `pane`, as it is
    /// copied.
    fn preview_selected(&self, pane: PaneId) -> String {
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return String::new();
        };
        let (Some(marked), Some(preview)) = (tab.marked, self.preview_by_id(tab.file)) else {
            return String::new();
        };
        marked.text_with_marks(|part| preview.pieces_of(part))
    }

    /// What is selected in the first preview shown that has a selection,
    /// as it would be copied; nothing if none has. For tests.
    pub fn selected_in_preview(&self) -> String {
        self.panes
            .iter()
            .map(|pane| self.preview_selected(pane.id))
            .find(|selected| !selected.is_empty())
            .unwrap_or_default()
    }

    /// The preview looked at: of the file shown in the active pane, or the
    /// one shown there.
    fn preview_looked_at(&self) -> Option<&Preview> {
        let tab = self.panes.get(self.active_pane)?.tab()?;
        match self.file_by_id(tab.file) {
            Some(file) => self.previews.iter().find(|preview| preview.file == file.id),
            None => self.preview_by_id(tab.file),
        }
    }

    /// Follows the link to `address` in the preview of the file shown in
    /// the active pane, as a click on it does. For tests.
    pub fn follow_link_in_preview(
        &mut self,
        address: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, file)) = self.shown() {
            let source = file.id;
            self.follow_preview_link(source, address, window, cx);
        }
    }

    /// What the preview looked at (of the file shown in the active pane,
    /// or shown there) says, an item to a line (or a few); `None` when it
    /// has none. For tests.
    pub fn preview_lines(&self) -> Option<Vec<String>> {
        let preview = self.preview_looked_at()?;
        if preview.made_of.is_none() {
            return Some(vec!["!making".to_string()]);
        }
        let mut lines: Vec<String> = preview.items.iter().map(Item::plain).collect();
        if let Some(problem) = &preview.problem {
            lines.push(format!("!{problem}"));
        }
        Some(lines)
    }

    /// Where item `item` of the preview looked at is drawn, if it is in
    /// view. For tests.
    pub fn preview_item_bounds(&self, item: usize) -> Option<Bounds<Pixels>> {
        let preview = self.preview_looked_at()?;
        self.panes
            .iter()
            .filter_map(|pane| pane.tab().filter(|tab| tab.file == preview.id))
            .find_map(|tab| tab.list.as_ref()?.bounds_for_item(item))
    }

    /// Whether the preview of the file shown in the active pane was made
    /// for the dark theme; `None` when it has none or is not made yet.
    /// For tests.
    pub fn preview_is_dark(&self) -> Option<bool> {
        let (_, file) = self.shown()?;
        let preview = self
            .previews
            .iter()
            .find(|preview| preview.file == file.id)?;
        preview.made_of.map(|_| preview.made_dark)
    }
}

impl Item {
    /// In words, for tests.
    fn plain(&self) -> String {
        match self {
            Item::Block(block) => block.plain(),
            Item::Note(note) => format!("!{note}"),
            Item::Head(head) => format!("{} {} ({})", head.title, head.version, head.dialect),
            Item::Group { name, .. } => format!("## {name}"),
            Item::Operation(item) => {
                let operation = &item.operation;
                let mut line = format!("{} {}", operation.method.name(), operation.path);
                if let Some(summary) = &operation.summary {
                    line.push_str(&format!(" — {summary}"));
                }
                line
            }
            Item::SchemasHeading => "## Schemas".to_string(),
            Item::Schema(item) => {
                let properties: Vec<String> = item
                    .schema
                    .properties
                    .iter()
                    .map(|property| format!("{}: {}", property.name, property.kind))
                    .collect();
                format!("{} {{{}}}", item.schema.name, properties.join(", "))
            }
            Item::Picture(picture) => {
                let size = picture.image.size(0);
                format!(
                    "[picture {}×{}, made of {}×{}]",
                    picture.width, picture.height, size.width.0, size.height.0
                )
            }
        }
    }
}

/// What the API is called, its version, and where it is served.
fn render_head(head: &Head, drawing: &mut Drawing) -> AnyElement {
    let theme = theme();
    let badge = |text: SharedString, color: Hsla| {
        div()
            .flex_none()
            .px_1p5()
            .rounded_sm()
            .border_1()
            .border_color(color.opacity(0.6))
            .text_size(scaled(11.))
            .text_color(color)
            .child(text)
    };
    let servers =
        (!head.servers.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(section_label("Servers"))
                .children(head.servers.iter().map(|(url, description)| {
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            div()
                                .font_family(CODE_FONT)
                                .text_size(scaled(12.5))
                                .child(url.clone()),
                        )
                        .children(description.clone().map(|description| {
                            div().text_color(theme.text_muted).child(description)
                        }))
                }))
        });
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .text_size(scaled(26.))
                        .line_height(relative(1.3))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(head.title.clone()),
                )
                .when(!head.version.is_empty(), |row| {
                    row.child(badge(head.version.clone(), theme.text_muted))
                })
                .child(badge(head.dialect.clone(), theme.line_changed)),
        )
        .when(!head.description.is_empty(), |column| {
            column.child(markdown_view::render_column(&head.description, drawing))
        })
        .children(servers)
        .into_any_element()
}

/// The heading of the operations of a tag.
fn render_group(name: &SharedString, description: &[Shown], drawing: &mut Drawing) -> AnyElement {
    let theme = theme();
    div()
        .pt_5()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .pb_1()
                .border_b_1()
                .border_color(theme.border)
                .text_size(scaled(21.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name.clone()),
        )
        .when(!description.is_empty(), |group| {
            group.child(
                div()
                    .text_color(theme.text_muted)
                    .child(markdown_view::render_column(description, drawing)),
            )
        })
        .into_any_element()
}

/// A small heading inside an operation or a schema.
fn section_label(text: &'static str) -> Div {
    div()
        .pt_1()
        .text_size(scaled(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme().text_muted)
        .child(text)
}

/// The colour of a response's status: green for success, red for an
/// error.
fn status_color(status: &str) -> Hsla {
    let theme = theme();
    match status.as_bytes().first() {
        Some(b'2') => theme.line_changed,
        Some(b'3') => theme.link,
        Some(b'4') => theme.warning,
        Some(b'5') => theme.error,
        _ => theme.text_muted,
    }
}

/// A type, as code.
fn kind(text: &str) -> Div {
    div()
        .font_family(CODE_FONT)
        .text_size(scaled(12.5))
        .text_color(theme().link)
        .child(SharedString::from(text.to_string()))
}

/// One of a list of things (a parameter, a response, a property): what
/// names it on a line that wraps where the pane is narrow, and what it
/// says of itself under that.
fn entry(head: Vec<Div>, detail: Option<String>) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_2()
                .children(head),
        )
        .children(detail.filter(|detail| !detail.is_empty()).map(|detail| {
            div()
                .pl_3()
                .text_size(scaled(12.5))
                .text_color(theme().text_muted)
                .child(SharedString::from(detail))
        }))
}

/// A name in code, marked when it is required.
fn name(text: &str, required: bool) -> Div {
    div()
        .flex()
        .font_family(CODE_FONT)
        .text_size(scaled(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .child(SharedString::from(text.to_string()))
        .when(required, |name| {
            name.child(div().text_color(theme().error).child("*"))
        })
}

/// A word that says something of what is beside it: where a parameter
/// goes, a media type.
fn aside(text: &str) -> Div {
    div()
        .text_size(scaled(11.5))
        .text_color(theme().text_muted)
        .child(SharedString::from(text.to_string()))
}

fn method_badge(method: Method) -> Div {
    let color = theme().method_color(method);
    div()
        .flex_none()
        .w(scaled(64.))
        .py_0p5()
        .flex()
        .justify_center()
        .rounded_sm()
        .bg(color.opacity(0.16))
        .border_1()
        .border_color(color.opacity(0.5))
        .text_size(scaled(11.5))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(method.name())
}

/// An operation: its method, path and summary, and under them what it
/// takes and what it answers.
fn render_operation(item: &OperationItem, drawing: &mut Drawing) -> AnyElement {
    let theme = theme();
    let operation = &item.operation;
    let color = theme.method_color(operation.method);
    let header = div()
        .px_3()
        .py_2()
        .flex()
        .items_center()
        .gap_3()
        .bg(color.opacity(0.07))
        .child(method_badge(operation.method))
        .child(
            div()
                .flex_none()
                .font_family(CODE_FONT)
                .text_size(scaled(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .when(operation.deprecated, |path| path.line_through())
                .child(SharedString::from(operation.path.clone())),
        )
        .children(operation.summary.clone().map(|summary| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.text_muted)
                .child(SharedString::from(summary))
        }))
        .when(operation.deprecated, |header| {
            header.child(
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(theme.warning)
                    .child("deprecated"),
            )
        });

    let mut details = div().px_3().py_2().flex().flex_col().gap_2();
    if !item.description.is_empty() {
        details = details.child(markdown_view::render_column(&item.description, drawing));
    }
    if let Some(id) = &operation.id {
        details = details.child(
            div()
                .flex()
                .gap_2()
                .text_size(scaled(12.))
                .text_color(theme.text_muted)
                .child("Operation")
                .child(
                    div()
                        .font_family(CODE_FONT)
                        .child(SharedString::from(id.clone())),
                ),
        );
    }
    if !operation.parameters.is_empty() {
        details = details.child(section_label("Parameters"));
        for parameter in &operation.parameters {
            details = details.child(entry(
                vec![
                    name(&parameter.name, parameter.required),
                    kind(&parameter.kind),
                    aside(&parameter.location),
                ],
                parameter.description.clone(),
            ));
        }
    }
    if let Some(body) = &operation.body {
        let label = if body.required {
            "Request body (required)"
        } else {
            "Request body"
        };
        details = details.child(section_label(label));
        for media in &body.contents {
            details = details.child(entry(
                vec![kind(&media.kind), aside(&media.media_type)],
                None,
            ));
        }
        if let Some(description) = &body.description {
            details = details.child(
                div()
                    .text_size(scaled(12.5))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(description.clone())),
            );
        }
    }
    if !operation.responses.is_empty() {
        details = details.child(section_label("Responses"));
        for response in &operation.responses {
            let mut head = vec![
                div()
                    .font_family(CODE_FONT)
                    .text_size(scaled(12.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(status_color(&response.status))
                    .child(SharedString::from(response.status.clone())),
                div().text_size(scaled(12.5)).child(SharedString::from(
                    response.description.clone().unwrap_or_default(),
                )),
            ];
            for media in &response.contents {
                head.push(kind(&media.kind));
                head.push(aside(&media.media_type));
            }
            details = details.child(entry(head, None));
        }
    }
    div()
        .rounded_md()
        .border_1()
        .border_color(color.opacity(0.45))
        .overflow_hidden()
        .child(header)
        .child(details.border_t_1().border_color(color.opacity(0.25)))
        .into_any_element()
}

/// A schema: its name and kind, and its properties.
fn render_schema(item: &SchemaItem, drawing: &mut Drawing) -> AnyElement {
    let theme = theme();
    let schema = &item.schema;
    let mut card = div()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .px_3()
        .py_2()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .font_family(CODE_FONT)
                        .text_size(scaled(13.5))
                        .font_weight(FontWeight::BOLD)
                        .child(SharedString::from(schema.name.clone())),
                )
                .child(kind(&schema.kind)),
        );
    if !item.description.is_empty() {
        card = card.child(
            div()
                .text_color(theme.text_muted)
                .child(markdown_view::render_column(&item.description, drawing)),
        );
    }
    for property in &schema.properties {
        card = card.child(entry(
            vec![
                name(&property.name, property.required),
                kind(&property.kind),
            ],
            property.description.clone(),
        ));
    }
    card.into_any_element()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// SVGs with text in several scripts (drawn in the system's fonts, the
    /// emoji in its own), and of sizes that make no sense.
    const SVGS: &[&str] = &[
        r##"<?xml version="1.0" encoding="UTF-8"?>
<!-- a comment ж -->
<svg xmlns="http://www.w3.org/2000/svg" width="240" height="120" viewBox="0 0 240 120">
  <rect x="4" y="4" width="232" height="112" rx="12" fill="#2a7ae2"/>
  <circle cx="60" cy="60" r="36" fill="#f5c542"/>
  <text x="110" y="70" font-size="24" fill="#ffffff">Привет 😀 中文 عربى</text>
</svg>"##,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M1 1 L15 8 L1 15 Z" fill="red"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"><rect width="10" height="10"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="-50" height="-10" viewBox="0 0 -5 -5"><rect width="10" height="10"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1e9"><rect width="1e9" height="1e9" fill="blue"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1"><rect width="1e9" height="1"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1e9 1e9"><text y="5e8" font-size="1e8">ж 😀</text></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1e9 -1e9 1e-9 1e-9" width="100%" height="10cm"/>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e40" height="NaN"/>"#,
    ];

    fn check(renderer: &SvgRenderer, text: &str) {
        if let Ok(picture) = draw_svg(renderer, text) {
            assert!(picture.width > 0. && picture.height > 0., "{text}");
            let size = picture.image.size(0);
            let pixels = size.width.0 as f64 * size.height.0 as f64;
            assert!(pixels <= svg::MOST_PIXELS as f64 * 1.01, "{text}: {size:?}");
        }
    }

    /// An SVG is drawn again at each key typed into it while it is
    /// previewed, and a panic ends a release build: every start of every
    /// SVG must come to an answer, never more pixels than may be.
    #[test]
    fn every_start_of_an_svg_is_drawn() {
        let renderer = SvgRenderer::new(Arc::new(()));
        for text in SVGS {
            for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
                check(&renderer, &text[..end]);
            }
        }
        // Drawn whole, the first is a picture at twice its size.
        let picture = draw_svg(&renderer, SVGS[0]).unwrap();
        assert_eq!((picture.width, picture.height), (240., 120.));
        let size = picture.image.size(0);
        assert_eq!((size.width.0, size.height.0), (480, 240));
        // A large one is made with fewer pixels.
        let picture = draw_svg(&renderer, SVGS[4]).unwrap();
        assert_eq!((picture.width, picture.height), (1e9, 1e9));
        assert!(draw_svg(&renderer, SVGS[2]).is_err());
    }
}
