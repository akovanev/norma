//! The chains of models the user makes (`model::chains`): MODEL CHAINS,
//! a row of the list of sessions under MCP SERVERS, opens a sheet over
//! the assistant, in place of the conversation, that lists them, each
//! with its models in order and what can be done to it (Edit, Delete),
//! and Add over them. Adding and editing is a form in the same sheet: a
//! name, a few words on what it is for, the model, and the one to fall
//! back on, each chosen from a menu of the models Ollama has, where one
//! that is not there is greyed out.
//!
//! A chain is not chosen for a conversation: Claude Code hands it a task
//! through Norma's own MCP server (`model::agent::delegate`), which a
//! conversation's Claude Code is given while there are chains. Its first
//! model answers, the next when that one fails. The description is what
//! tells Claude Code when to.
//!
//! The chains are for the whole app, kept in a file beside the settings
//! once `main.rs` says where (`use_chains`).

use std::{path::PathBuf, sync::Arc};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    Pixels, Point, SharedString, Stateful, Window, anchored, deferred, div, prelude::*, px,
};

use super::{AssistantPanel, ChatId, MENU_ROW_HEIGHT, Offers};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::{
        agent::{self, Model, Provider},
        chains::{self, Chain, Chains, Link, Store},
        text_field::TextField,
    },
    ui::{
        icons::{self, icon},
        settings::{sessions_height, sessions_text},
        theme::theme,
    },
};

/// How tall the row of the list of sessions that opens the sheet is, at
/// the default size of the sessions' text: under MCP SERVERS and a line,
/// over a line and Agents.
pub const CHAINS_ENTRY_HEIGHT: f32 = 28.;
/// How much room a line between two rows at the bottom of the list of
/// sessions takes, with what is over and under it.
pub const ENTRY_LINE_HEIGHT: f32 = 9.;
/// How tall a chain's row of the sheet is, and how wide each button of
/// the sheet.
pub const CHAIN_ROW_HEIGHT: f32 = 48.;
pub const CHAIN_BUTTON_WIDTH: f32 = 64.;
/// How tall each part of the form is: what it is called (20), the field
/// or the button under that (28), and the room under them.
pub const FORM_ROW_HEIGHT: f32 = 56.;
/// What the sheet says while there are no chains.
const NONE_YET: &str = "No chains yet. A chain is a model of Ollama's with another to fall \
     back on. Claude Code can hand it a task it can do without the files, such as \
     summarising or drafting from what it is given: the first model answers, the fallback \
     when that one can't.";

/// The chains, and where they are kept.
pub(super) struct ChainList {
    pub(super) list: Chains,
    /// Where they are kept between runs, once
    /// [`AssistantPanel::use_chains`] has been called.
    store: Option<Arc<Store>>,
    /// Whether what was kept has been read. Until it has, nothing is
    /// changed, or a list of one would replace the one that is kept.
    loaded: bool,
    /// Counts what was handed over to be written, so that what was
    /// handed over last is what stays.
    turn: u64,
}

impl Default for ChainList {
    fn default() -> Self {
        Self {
            list: Chains::default(),
            store: None,
            // With nowhere to read from, there is nothing to wait for.
            loaded: true,
            turn: 0,
        }
    }
}

/// The sheet, open over the assistant.
pub(super) struct ChainsSheet {
    /// The conversation it was opened over: once another is shown, it is
    /// put away.
    pub(super) chat: ChatId,
    /// The chain being made or changed, in place of the list.
    form: Option<Form>,
    /// The chain whose Delete was clicked once: the next click on it
    /// takes the chain out.
    confirming: Option<String>,
    /// The menu of models is open for one of the form's two, where it
    /// was asked for.
    picking: Option<(Slot, Point<Pixels>)>,
    /// The keyboard is to go to the sheet when it is next drawn.
    focus_pending: bool,
}

/// A chain as it is being made or changed.
struct Form {
    /// The chain's id: a new one's, or the one of the chain changed.
    id: String,
    is_new: bool,
    name: TextField,
    description: TextField,
    /// Which of the two is typed in.
    field: Field,
    model: Option<Link>,
    fallback: Option<Link>,
    /// The models after those two, of a chain whose file has more: kept
    /// as they are.
    rest: Vec<Link>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Description,
}

/// Which model of the form a menu chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Model,
    Fallback,
}

/// A row of the menu a model of the form is chosen from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pick {
    /// No fallback.
    None,
    Heading(Provider),
    Model(Model),
    /// The model the form has, which its provider does not offer: greyed
    /// out.
    Missing(Link),
    /// Why a provider has no models to choose: greyed out.
    Note(String),
}

impl Form {
    fn chain(&self) -> Chain {
        Chain {
            id: self.id.clone(),
            name: self.name.text().to_string(),
            description: self.description.text().to_string(),
            models: self
                .model
                .iter()
                .chain(&self.fallback)
                .chain(&self.rest)
                .cloned()
                .collect(),
        }
    }

    fn typed(&mut self) -> &mut TextField {
        match self.field {
            Field::Name => &mut self.name,
            Field::Description => &mut self.description,
        }
    }
}

impl AssistantPanel {
    // ---- What tests and the workspace ask ----

    /// Keeps the chains in `file` from now on, and reads what was kept
    /// there. Only `main.rs` calls this, so the UI test never touches
    /// the chains of whoever runs it; without it they are only kept
    /// while the app runs.
    pub fn use_chains(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(file) = file else {
            return;
        };
        let store = Arc::new(Store::new(file));
        self.chains.store = Some(store.clone());
        self.chains.loaded = false;
        cx.spawn(async move |this, cx| {
            let kept = cx.background_spawn(async move { store.load() }).await;
            this.update(cx, |this, cx| {
                // Nothing was changed meanwhile: it waits for this.
                this.chains.list = kept;
                this.chains.loaded = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The chains, in the order they were made.
    pub fn chains(&self) -> Vec<Chain> {
        self.chains.list.all().to_vec()
    }

    /// The rows of the sheet of chains, if it is open and lists them:
    /// `Local first · qwen → Opus 5.5 · what it is for`, a model that is
    /// not there in brackets.
    pub fn chains_rows(&self) -> Option<Vec<String>> {
        let sheet = self.shown_chains()?;
        if sheet.form.is_some() {
            return None;
        }
        Some(
            self.chains
                .list
                .all()
                .iter()
                .map(|chain| {
                    let models = chain
                        .models
                        .iter()
                        .map(|link| match self.is_missing(link) {
                            true => format!("({})", link.name),
                            false => link.name.clone(),
                        })
                        .collect::<Vec<_>>()
                        .join(" → ");
                    match chain.description.is_empty() {
                        true => format!("{} · {models}", chain.name),
                        false => format!("{} · {models} · {}", chain.name, chain.description),
                    }
                })
                .collect(),
        )
    }

    /// What the sheet says over its list or under its form, if it is
    /// open: that there are no chains, or why the form can't be kept.
    pub fn chains_note(&self) -> Option<String> {
        let sheet = self.shown_chains()?;
        if !self.chains.loaded {
            return Some("Reading the chains…".to_string());
        }
        match &sheet.form {
            Some(form) => self.chains.list.why_not(&form.chain()).map(str::to_string),
            None if self.chains.list.is_empty() => Some(NONE_YET.to_string()),
            None => None,
        }
    }

    /// The form of the sheet, if a chain is being made or changed: its
    /// name, its description, its model and its fallback, as they are
    /// shown (a model that is not there in brackets, none as nothing).
    pub fn chain_form(&self) -> Option<[String; 4]> {
        let form = self.shown_chains()?.form.as_ref()?;
        let shown = |link: &Option<Link>| match link {
            Some(link) if self.is_missing(link) => format!("({})", link.name),
            Some(link) => link.name.clone(),
            None => String::new(),
        };
        Some([
            form.name.text().to_string(),
            form.description.text().to_string(),
            shown(&form.model),
            shown(&form.fallback),
        ])
    }

    /// The rows of the menu a model of the form is chosen from, if it is
    /// open: `[Ollama]` for a provider, a model by its name, in brackets
    /// what is greyed out.
    pub fn chain_picker(&self) -> Option<Vec<String>> {
        let (slot, _) = self.shown_chains()?.picking?;
        Some(
            self.picks(slot)
                .into_iter()
                .map(|pick| match pick {
                    Pick::None => "None".to_string(),
                    Pick::Heading(provider) => format!("[{}]", provider.name()),
                    Pick::Model(model) => model.name,
                    Pick::Missing(link) => format!("({})", link.name),
                    Pick::Note(note) => format!("({note})"),
                })
                .collect(),
        )
    }

    /// Whether Ollama's models are known, or known not to be had. For
    /// tests, which wait for it.
    pub fn chain_models_are_settled(&self) -> bool {
        matches!(self.ollama, Offers::Known(_) | Offers::Failed(_))
    }

    /// Whether the sheet has the keyboard.
    pub fn chains_focused(&self, window: &Window) -> bool {
        self.chains_focus.is_focused(window)
    }

    // ---- The chains and the models ----

    /// What the conversation `caller`'s Claude Code is given as
    /// `--mcp-config`: Norma's own server, started now if it was not,
    /// with a key for it alone. Nothing while there are no chains, or
    /// Ollama may not be asked (only `main.rs` lets the real one be, or
    /// a test gives one of its own).
    pub(super) fn delegate_config(&mut self, caller: u64) -> Option<String> {
        if !self.chains.loaded
            || self.chains.list.is_empty()
            || !(self.installed || self.ollama_host.is_some())
        {
            return None;
        }
        if self.delegate.is_none() {
            match agent::delegate::Server::start(self.chains.list.clone(), self.ollama_host.clone())
            {
                Ok(server) => self.delegate = Some(server),
                Err(error) => {
                    eprintln!("norma: the server for the chains could not be started: {error}");
                    return None;
                }
            }
        }
        let server = self.delegate.as_ref()?;
        Some(server.config(&server.key_for(caller)))
    }

    /// The conversation `id` is over, or its Claude Code is: what it
    /// handed to a chain is stopped, and its keys are taken back.
    pub(super) fn end_delegated(&self, id: ChatId) {
        if let Some(server) = &self.delegate {
            server.forget(id.0);
        }
    }

    /// Where Norma's own server listens, once it was started. For tests.
    pub fn delegate_address(&self) -> Option<std::net::SocketAddr> {
        Some(self.delegate.as_ref()?.address())
    }

    /// What Ollama offers, as far as is known.
    fn offered(&self) -> &Offers {
        &self.ollama
    }

    /// Whether the model of `link` is known not to be there: Ollama does
    /// not offer it, or can't be asked. One while Ollama was not asked
    /// yet, or is being asked, is not.
    pub(super) fn is_missing(&self, link: &Link) -> bool {
        match self.offered() {
            Offers::Known(models) => !models.iter().any(|model| link.is(model)),
            Offers::Failed(_) => true,
            Offers::Unknown | Offers::Asking => false,
        }
    }

    // ---- Opening and closing ----

    pub(super) fn shown_chains(&self) -> Option<&ChainsSheet> {
        let shown = self.shown()?.id;
        self.chains_sheet
            .as_ref()
            .filter(|sheet| sheet.chat == shown)
    }

    /// Opens the sheet over the assistant, with the keyboard in it, and
    /// asks Ollama what it has, so that a model that is not there is told
    /// from one that is.
    pub fn open_chains(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.shown().map(|chat| chat.id) else {
            return;
        };
        self.menu = None;
        // One sheet at a time.
        self.servers = None;
        self.chains_sheet = Some(ChainsSheet {
            chat,
            form: None,
            confirming: None,
            picking: None,
            focus_pending: true,
        });
        // Only Ollama's models go in a chain: no Claude Code is started.
        self.ask_ollama(cx);
        cx.notify();
    }

    /// Puts the sheet away, and gives the keyboard back to the message.
    /// A chain being made is dropped.
    pub fn close_chains(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chains_sheet.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// Puts the sheet away once the conversation it was opened over is
    /// no longer shown (another tab, a new chat, a session opened).
    pub(super) fn drop_stale_chains(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown().map(|chat| chat.id);
        if self
            .chains_sheet
            .as_ref()
            .is_some_and(|sheet| Some(sheet.chat) != shown)
        {
            self.chains_sheet = None;
            if self.chains_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
        }
    }

    // ---- Making, changing and taking out ----

    /// Shows the form for a new chain, in place of the list.
    pub fn add_chain(&mut self, cx: &mut Context<Self>) {
        if !self.chains.loaded {
            return;
        }
        let Some(sheet) = &mut self.chains_sheet else {
            return;
        };
        sheet.confirming = None;
        sheet.picking = None;
        sheet.form = Some(Form {
            id: chains::new_id(),
            is_new: true,
            name: TextField::default(),
            description: TextField::default(),
            field: Field::Name,
            model: None,
            fallback: None,
            rest: Vec::new(),
        });
        cx.notify();
    }

    /// Shows the form for the chain `id`, as it is.
    pub fn edit_chain(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.chains.loaded {
            return;
        }
        let Some(chain) = self.chains.list.get(id) else {
            return;
        };
        let form = Form {
            id: chain.id.clone(),
            is_new: false,
            name: TextField::new(&chain.name),
            description: TextField::new(&chain.description),
            field: Field::Name,
            model: chain.models.first().cloned(),
            fallback: chain.models.get(1).cloned(),
            rest: chain.models.iter().skip(2).cloned().collect(),
        };
        let Some(sheet) = &mut self.chains_sheet else {
            return;
        };
        sheet.confirming = None;
        sheet.picking = None;
        sheet.form = Some(form);
        cx.notify();
    }

    /// Types `text` into the field of the form that has the caret, up to
    /// its first line break.
    pub fn type_in_chain(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(form) = self.form_mut() {
            form.typed().insert(text.lines().next().unwrap_or_default());
            cx.notify();
        }
    }

    /// Puts the caret into the other field of the form.
    pub fn next_chain_field(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.form_mut() {
            form.field = match form.field {
                Field::Name => Field::Description,
                Field::Description => Field::Name,
            };
            cx.notify();
        }
    }

    /// Makes `model` the form's model, or its fallback; no model is no
    /// fallback.
    pub fn pick_chain_model(&mut self, slot: Slot, model: Option<&Model>, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.chains_sheet else {
            return;
        };
        sheet.picking = None;
        if let Some(form) = &mut sheet.form {
            let link = model.map(Link::of);
            match slot {
                Slot::Model if link.is_some() => form.model = link,
                Slot::Model => {}
                Slot::Fallback => form.fallback = link,
            }
        }
        cx.notify();
    }

    /// Keeps the chain of the form, if it can be kept, and shows the
    /// list again.
    pub fn save_chain(&mut self, cx: &mut Context<Self>) {
        if !self.chains.loaded {
            return;
        }
        let Some(chain) = self.form_mut().map(|form| form.chain()) else {
            return;
        };
        if !self.chains.list.put(chain) {
            return;
        }
        if let Some(sheet) = &mut self.chains_sheet {
            sheet.form = None;
            sheet.picking = None;
        }
        self.chains_changed(cx);
    }

    /// Drops what is in the form, and shows the list again.
    pub fn cancel_chain(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.chains_sheet {
            sheet.form = None;
            sheet.picking = None;
            cx.notify();
        }
    }

    /// Takes the chain `id` out, and stops the tasks it was handed.
    pub fn delete_chain(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.chains.loaded || !self.chains.list.remove(id) {
            return;
        }
        if let Some(sheet) = &mut self.chains_sheet {
            sheet.confirming = None;
        }
        if let Some(server) = &self.delegate {
            server.cancel_chain(id);
        }
        self.chains_changed(cx);
    }

    /// The first click on a chain's Delete asks for a second, which
    /// takes it out.
    fn click_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let confirmed = self
            .chains_sheet
            .as_ref()
            .is_some_and(|sheet| sheet.confirming.as_deref() == Some(id));
        if confirmed {
            self.delete_chain(id, cx);
        } else if let Some(sheet) = &mut self.chains_sheet {
            sheet.confirming = Some(id.to_string());
            cx.notify();
        }
    }

    fn form_mut(&mut self) -> Option<&mut Form> {
        self.chains_sheet.as_mut()?.form.as_mut()
    }

    /// The chains changed: they are written, on a background thread, and
    /// drawn again.
    fn chains_changed(&mut self, cx: &mut Context<Self>) {
        self.chains.turn += 1;
        // What Claude Code is offered is what there is now.
        if let Some(server) = &self.delegate {
            server.set_chains(self.chains.list.clone());
        }
        if let Some(store) = self.chains.store.clone() {
            let (turn, list) = (self.chains.turn, self.chains.list.clone());
            cx.background_spawn(async move {
                if let Err(error) = store.save(turn, &list) {
                    eprintln!("norma: the chains could not be kept: {error}");
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// The rows of the menu the form's `slot` is chosen from: no
    /// fallback first, for the fallback; then the models Ollama has, or
    /// why it has none, and the model the form has if Ollama does not
    /// have it. Only Ollama's: Claude Code is the one handing the task.
    fn picks(&self, slot: Slot) -> Vec<Pick> {
        let mut picks = Vec::new();
        if slot == Slot::Fallback {
            picks.push(Pick::None);
        }
        let form = self.shown_chains().and_then(|sheet| sheet.form.as_ref());
        let has = form.and_then(|form| match slot {
            Slot::Model => form.model.as_ref(),
            Slot::Fallback => form.fallback.as_ref(),
        });
        picks.push(Pick::Heading(Provider::Ollama));
        match self.offered() {
            Offers::Unknown | Offers::Asking => {
                picks.push(Pick::Note("Asking Ollama…".to_string()))
            }
            Offers::Failed(why) => picks.push(Pick::Note(why.clone())),
            Offers::Known(models) if models.is_empty() => {
                picks.push(Pick::Note("No models.".to_string()));
            }
            Offers::Known(models) => picks.extend(models.iter().cloned().map(Pick::Model)),
        }
        if let Some(link) = has.filter(|link| self.is_missing(link)) {
            picks.push(Pick::Missing(link.clone()));
        }
        picks
    }

    // ---- The keys ----

    fn chains_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sheet) = &mut self.chains_sheet else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let key = keystroke.key.as_str();
        if key == "escape" {
            // The menu first, then the form, then the sheet.
            let put_away = sheet.picking.take().is_some()
                || sheet.confirming.take().is_some()
                || sheet.form.take().is_some();
            if !put_away {
                self.close_chains(window, cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let Some(form) = &mut sheet.form else {
            // Nothing is typed in the list.
            if !is_shortcut {
                cx.stop_propagation();
            }
            return;
        };
        match key {
            "tab" => {
                self.next_chain_field(cx);
            }
            "enter" => self.save_chain(cx),
            "left" => form.typed().move_left(),
            "right" => form.typed().move_right(),
            "home" => form.typed().move_to_start(),
            "end" => form.typed().move_to_end(),
            "backspace" => form.typed().backspace(),
            "delete" => form.typed().delete(),
            "up" | "down" => {}
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => form.typed().insert(typed),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn paste_in_chain(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.type_in_chain(&text, cx);
        }
    }

    // ---- Drawing ----

    /// The row of the list of sessions that opens the sheet, and puts it
    /// away again: under MCP SERVERS, over Agents, a line each side.
    pub(super) fn render_chains_entry(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let open = self.shown_chains().is_some();
        div()
            .id("chains-entry")
            .h(px(sessions_height(CHAINS_ENTRY_HEIGHT)))
            .mx_2()
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .rounded_md()
            .cursor_pointer()
            .text_size(sessions_text(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .when(open, |row| row.bg(theme.selected))
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                if this.shown_chains().is_some() {
                    this.close_chains(window, cx);
                } else {
                    this.open_chains(cx);
                }
            }))
            .child("MODEL CHAINS")
    }

    /// The sheet, in place of the conversation and the message.
    pub(super) fn render_chains(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let focus: FocusHandle = self.chains_focus.clone();
        let Some(sheet) = self.chains_sheet.as_mut() else {
            return div();
        };
        if std::mem::take(&mut sheet.focus_pending) {
            window.focus(&focus, cx);
        }
        let focused = focus.is_focused(window);
        let editing = self
            .chains_sheet
            .as_ref()
            .and_then(|sheet| sheet.form.as_ref())
            .map(|form| form.is_new);
        let can_change = self.chains.loaded;
        let button = |id: &'static str, label: &'static str, live: bool| {
            div()
                .id(id)
                .w(px(CHAIN_BUTTON_WIDTH))
                .h(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_size(px(12.))
                .text_color(if live { theme.text } else { theme.text_muted })
                .when(live, |button| {
                    button.cursor_pointer().hover(|style| style.bg(theme.hover))
                })
                .child(label)
        };
        let add = editing.is_none().then(|| {
            button("chains-add", "Add", can_change).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.add_chain(cx);
                },
            ))
        });
        let header = div()
            .h(px(40.))
            .px_3()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child(match editing {
                        None => "Model chains",
                        Some(true) => "New chain",
                        Some(false) => "Edit chain",
                    }),
            )
            .children(add)
            .child(
                div()
                    .id("chains-close")
                    .size(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_chains(window, cx);
                    }))
                    .child(icon(icons::CROSS, theme.text_muted).size(px(14.))),
            );
        let body = match editing {
            Some(_) => self.render_chain_form(focused, cx),
            None => self.render_chain_rows(cx),
        };
        let menu = self
            .chains_sheet
            .as_ref()
            .and_then(|sheet| sheet.picking)
            .map(|(slot, position)| self.render_picks(slot, position, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb_2()
            .text_size(px(13.))
            .text_color(theme.text)
            .track_focus(&focus)
            .key_context("ChainsSheet")
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.chains_key_down(event, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_in_chain(cx)))
            // What would act on the message or the file beside it does
            // nothing here.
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
            // A press anywhere in it keeps the keyboard in the sheet, and
            // puts the menu of models away (a press in the menu does not
            // come this far).
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.chains_focus, cx);
                    if let Some(sheet) = &mut this.chains_sheet
                        && sheet.picking.take().is_some()
                    {
                        cx.notify();
                    }
                }),
            )
            .child(header)
            .child(body)
            .children(menu)
    }

    /// The list of chains, or what is said while there are none.
    fn render_chain_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let note = self.chains_note().map(|note| {
            div()
                .px_3()
                .pt_2()
                .flex_none()
                .text_size(px(12.))
                .line_height(gpui::relative(1.5))
                .text_color(theme.text_muted)
                .child(SharedString::from(note))
        });
        let confirming = self
            .shown_chains()
            .and_then(|sheet| sheet.confirming.clone());
        let can_change = self.chains.loaded;
        let rows = self
            .chains
            .list
            .all()
            .iter()
            .enumerate()
            .map(|(index, chain)| {
                // Its models in order, one that is not there greyed out.
                let models = chain.models.iter().enumerate().flat_map(|(at, link)| {
                    let missing = self.is_missing(link);
                    let arrow = (at > 0).then(|| {
                        div()
                            .flex_none()
                            .text_color(theme.text_muted)
                            .child("→")
                            .into_any_element()
                    });
                    let name = div()
                        .flex_none()
                        .text_color(if missing { theme.idle } else { theme.text })
                        .when(missing, |name| name.line_through())
                        .child(SharedString::from(link.name.clone()))
                        .into_any_element();
                    arrow.into_iter().chain([name])
                });
                let asked = confirming.as_deref() == Some(&chain.id);
                let (edit_id, delete_id) = (chain.id.clone(), chain.id.clone());
                let small = |id: (&'static str, usize), label: &'static str| {
                    div()
                        .id(id)
                        .w(px(CHAIN_BUTTON_WIDTH))
                        .h(px(22.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(12.))
                        .when(can_change, |button| {
                            button.cursor_pointer().hover(|style| style.bg(theme.hover))
                        })
                        .child(label)
                };
                div()
                    .w_full()
                    .h(px(CHAIN_ROW_HEIGHT))
                    .px_3()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(SharedString::from(chain.name.clone())),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .text_size(px(12.))
                                            .children(models),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .child(SharedString::from(chain.description.clone())),
                            ),
                    )
                    .child(small(("chain-edit", index), "Edit").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.edit_chain(&edit_id, cx);
                        },
                    )))
                    .child(
                        small(
                            ("chain-delete", index),
                            if asked { "Sure?" } else { "Delete" },
                        )
                        .when(asked, |button| {
                            button.text_color(theme.error).border_color(theme.error)
                        })
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.click_delete(&delete_id, cx);
                            },
                        )),
                    )
            });
        div()
            .id("chain-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(note)
            .child(div().h(px(8.)).flex_none())
            .children(rows)
            .into_any_element()
    }

    /// The form a chain is made and changed in.
    fn render_chain_form(&self, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let Some(form) = self.shown_chains().and_then(|sheet| sheet.form.as_ref()) else {
            return div().into_any_element();
        };
        let why_not = self.chains.list.why_not(&form.chain());
        let can_keep = why_not.is_none() && self.chains.loaded;
        let part = |label: &'static str, under: AnyElement| {
            div()
                .h(px(FORM_ROW_HEIGHT))
                .flex_none()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(label),
                )
                .child(under)
        };
        let field = |id: &'static str, text: &TextField, which: Field, hint: &'static str| {
            let active = focused && form.field == which;
            let (before, after) = text.around_caret();
            div()
                .id(id)
                .h(px(28.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .overflow_hidden()
                .bg(theme.background)
                .border_1()
                .border_color(if active { theme.accent } else { theme.border })
                .rounded_md()
                .cursor_text()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(form) = this.form_mut() {
                        form.field = which;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(SharedString::from(before.to_string())),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(14.))
                        .when(active, |caret| caret.bg(theme.text)),
                )
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(SharedString::from(after.to_string())),
                )
                .when(text.text().is_empty(), |field| {
                    field.child(div().flex_none().text_color(theme.text_muted).child(hint))
                })
                .into_any_element()
        };
        let model = |id: &'static str, link: &Option<Link>, slot: Slot, none: &'static str| {
            let missing = link.as_ref().is_some_and(|link| self.is_missing(link));
            let shown = match link {
                Some(link) if missing => format!("{} · not there", link.name),
                Some(link) => format!("{} · {}", link.name, link.provider.name()),
                None => none.to_string(),
            };
            div()
                .id(id)
                .h(px(28.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                // The sheet behind is not told of the press, which would
                // put the menu away before the click opens it.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    window.focus(&this.chains_focus, cx);
                    if let Some(sheet) = &mut this.chains_sheet {
                        sheet.picking = match sheet.picking {
                            Some((open, _)) if open == slot => None,
                            _ => Some((slot, event.position())),
                        };
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(if link.is_none() || missing {
                            theme.text_muted
                        } else {
                            theme.text
                        })
                        .child(SharedString::from(shown)),
                )
                .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(12.)))
                .into_any_element()
        };
        let button = |id: &'static str, label: &'static str, live: bool| {
            div()
                .id(id)
                .w(px(CHAIN_BUTTON_WIDTH))
                .h(px(28.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_size(px(12.))
                .text_color(if live { theme.text } else { theme.text_muted })
                .when(live, |button| {
                    button.cursor_pointer().hover(|style| style.bg(theme.hover))
                })
                .child(label)
        };
        div()
            .flex_1()
            .min_h_0()
            .px_3()
            .pt_2()
            .flex()
            .flex_col()
            .child(part(
                "NAME",
                field("chain-name", &form.name, Field::Name, "Local first"),
            ))
            .child(part(
                "DESCRIPTION",
                field(
                    "chain-description",
                    &form.description,
                    Field::Description,
                    "What it is for",
                ),
            ))
            .child(part(
                "MODEL",
                model("chain-model", &form.model, Slot::Model, "Choose a model…"),
            ))
            .child(part(
                "FALLBACK",
                model("chain-fallback", &form.fallback, Slot::Fallback, "None"),
            ))
            .child(
                div()
                    .h(px(20.))
                    .flex_none()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .child(why_not.unwrap_or("")),
            )
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(button("chain-cancel", "Cancel", true).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.cancel_chain(cx);
                        },
                    )))
                    .child(button("chain-save", "Save", can_keep).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.save_chain(cx);
                        },
                    ))),
            )
            .into_any_element()
    }

    /// The menu a model of the form is chosen from, under where it was
    /// asked for.
    fn render_picks(
        &self,
        slot: Slot,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let form = self.shown_chains().and_then(|sheet| sheet.form.as_ref());
        let has = form.and_then(|form| match slot {
            Slot::Model => form.model.clone(),
            Slot::Fallback => form.fallback.clone(),
        });
        let rows = self
            .picks(slot)
            .into_iter()
            .enumerate()
            .map(|(index, pick)| {
                let row = div()
                    .id(("chain-pick", index))
                    .h(px(MENU_ROW_HEIGHT))
                    .px_3()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    // The sheet behind is not told of the press, which
                    // would put the menu away before the click.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                let tick = |ticked: bool| {
                    div()
                        .w(px(10.))
                        .flex_none()
                        .child(if ticked { "✓" } else { "" })
                };
                let greyed = |row: Stateful<Div>, text: String| {
                    row.text_color(theme.idle)
                        .child(tick(false))
                        .child(div().min_w_0().truncate().child(SharedString::from(text)))
                        .into_any_element()
                };
                match pick {
                    Pick::Heading(provider) => row
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(provider.name())
                        .into_any_element(),
                    Pick::Note(note) => greyed(row, note),
                    Pick::Missing(link) => greyed(row, format!("{} · not there", link.name)),
                    Pick::None => row
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pick_chain_model(slot, None, cx);
                        }))
                        .child(tick(has.is_none()))
                        .child("None")
                        .into_any_element(),
                    Pick::Model(model) => {
                        let ticked = has.as_ref().is_some_and(|link| link.is(&model));
                        let name = SharedString::from(model.name.clone());
                        row.cursor_pointer()
                            .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.pick_chain_model(slot, Some(&model), cx);
                            }))
                            .child(tick(ticked))
                            .child(div().min_w_0().truncate().child(name))
                            .into_any_element()
                    }
                }
            });
        let list = div()
            .id("chain-picks")
            .w(px(260.))
            .max_h(px(MENU_ROW_HEIGHT * 12.))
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
                .position(position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }
}
