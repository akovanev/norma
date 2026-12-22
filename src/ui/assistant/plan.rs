//! A conversation with the orchestrator (`model::orchestration::run`):
//! chosen in the menu of models (Orchestrator, over Claude Code's and
//! Ollama's), or begun by `/orchestrate …` typed to either, which opens a
//! conversation of its own for it. What is said there is planned; the
//! plan waits on a card over the message, which lists its tasks with the
//! models each would be asked on (the default, then the fallback, as the
//! setup has them) and the files two tasks side by side would both
//! change, with Run and Discard plan. Run hands the tasks out, each an
//! agent of the conversation (in the Agents list, with a tab of its own);
//! Discard plan, asked once more in place, lets the plan go. A task's
//! Edit opens, under its row, the models of one provider at a time, and
//! one picked there is the task's at once. What a run is given is the setup and the
//! models as they are when it is asked (`run_settings`), and its copies
//! go where `main.rs` says (`use_runs`), cleared away as the app starts.

use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

use gpui::{
    Bounds, ClickEvent, Context, Div, FontWeight, Pixels, ScrollHandle, SharedString, Stateful,
    Window, canvas, div, prelude::*, px,
};

use super::{AssistantEvent, AssistantPanel, Offers};
use crate::{
    model::{
        agent::{Model, Provider, Session},
        orchestration::{
            Pick,
            integrate::{Applied, Changes},
            room,
            route::route,
            run::{Known, Proposal, Settings},
            verify,
        },
    },
    ui::theme::theme,
};

/// What a run of a conversation with the orchestrator changed, put
/// together: it waits to be applied or let go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChangesCard {
    pub(super) changes: Changes,
    /// Apply was clicked, and the workspace applies them.
    pub(super) applying: bool,
}

/// What a conversation with the orchestrator has made and not yet run.
#[derive(Debug, Clone)]
pub(super) struct PlanCard {
    pub(super) proposal: Proposal,
    pub(super) state: PlanState,
    /// The model each task is first given to, by the task's id, where
    /// the user chose one on the card; the rest go as the setup says.
    pub(super) chosen: HashMap<String, Pick>,
    /// The task whose model is being chosen, if one is.
    pub(super) editing: Option<TaskEdit>,
    /// Discard plan was clicked once: the card asks whether to, and only
    /// a second, explicit click lets the plan go.
    pub(super) confirm_discard: bool,
    /// Where the list of tasks is scrolled to, so a task being edited is
    /// brought into view with its models.
    scroll: ScrollHandle,
}

impl PlanCard {
    /// A plan as it is made: waiting, nothing chosen on it.
    pub(super) fn new(proposal: Proposal) -> Self {
        Self {
            proposal,
            state: PlanState::Waiting,
            chosen: HashMap::new(),
            editing: None,
            confirm_discard: false,
            scroll: ScrollHandle::new(),
        }
    }

    /// The model chosen on the card for the task at `index`.
    fn chosen_for(&self, index: usize) -> Option<&Pick> {
        let task = self.proposal.plan.tasks.get(index)?;
        self.chosen.get(&task.id)
    }
}

/// A task's model being chosen on the card: which task, by its place in
/// the plan, and what of the models is shown. What is picked is the
/// task's at once (`PlanCard::chosen`), so nothing is kept here of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TaskEdit {
    index: usize,
    /// The provider whose models are listed: one at a time.
    provider: Provider,
    /// Whether its older models are listed too.
    older: bool,
}

/// A row of the list of models under a task being edited.
#[derive(Debug, Clone, PartialEq)]
enum EditRow {
    /// Takes the choice away: the task goes as the setup says.
    Setup {
        ticked: bool,
    },
    Model {
        model: Model,
        ticked: bool,
    },
    /// Under the model chosen: how hard it is to think, none as its
    /// provider has it, then each level it lists.
    Efforts {
        pick: Pick,
        levels: Vec<String>,
    },
    /// Shows the provider's older models.
    Older,
    /// Why the provider lists none, with Try again.
    Note(String),
}

impl EditRow {
    fn label(&self) -> String {
        match self {
            EditRow::Setup { .. } => AS_THE_SETUP_SAYS.to_string(),
            EditRow::Model { model, .. } => model.name.clone(),
            EditRow::Efforts { pick, levels } => {
                let mark = |name: &str, on: bool| {
                    if on {
                        format!("[{name}]")
                    } else {
                        name.to_string()
                    }
                };
                std::iter::once(mark(DEFAULT_EFFORT, pick.effort.is_none()))
                    .chain(
                        levels
                            .iter()
                            .map(|level| mark(level, pick.effort.as_ref() == Some(level))),
                    )
                    .fold("effort:".to_string(), |all, one| format!("{all} {one}"))
            }
            EditRow::Older => SHOW_OLDER.to_string(),
            EditRow::Note(note) => note.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlanState {
    /// Waits for Run or Discard plan, on its card.
    Waiting,
    /// Run was clicked: it is being run, and the card is not drawn. A run
    /// that could not begin (no repository) leaves it waiting again.
    Running,
}

/// Where each button of the card was painted last, by name: for the test,
/// which clicks there.
pub(super) type PlanButtons = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;
/// Where each task's Edit was painted last, by the task's place.
pub(super) type EditButtons = Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>;

/// The most a card's list of tasks is tall before it scrolls: a task's
/// row and all of its models' editor fit.
const TASKS_MOST: f32 = 300.;
/// The most the list of files a run changed is tall before it scrolls.
const CHANGES_MOST: f32 = 200.;
/// How tall a row of the list of models under a task being edited is.
const MODEL_ROW_HEIGHT: f32 = 22.;
/// The most that list is tall before it scrolls: eight rows.
const MODELS_MOST: f32 = MODEL_ROW_HEIGHT * 8.;
/// The first row of that list, which takes a choice away.
const AS_THE_SETUP_SAYS: &str = "As the setup says";
/// The row that shows a provider's older models.
const SHOW_OLDER: &str = "Show older models";
/// The effort a model has when none is chosen: as its provider has it.
const DEFAULT_EFFORT: &str = "Default";
/// Where the plan card's Discard plan was painted is kept by this name,
/// apart from the Discard of the card of what a run changed.
const DISCARD_PLAN: &str = "plan-discard";
/// The note a conversation is given when it is switched to the
/// orchestrator, or from it, after something was said in it.
const SWITCHED: &str =
    "Switched. What was said above is told to the new model with your next message.";
/// Why the orchestrator is not turned off while what a run changed waits.
const APPLY_FIRST: &str =
    "Apply or discard what the run changed first, then switch to another model.";
/// What `/orchestrate` is typed as.
const ORCHESTRATE: &str = "/orchestrate";

/// What follows `/orchestrate` in `text`, if that is what was typed.
pub(super) fn orchestrate_rest(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(ORCHESTRATE)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

impl AssistantPanel {
    // ---- What tests ask ----

    /// The tasks on the plan card of the conversation shown, if one
    /// waits: `1. Login form · simple · qwen3.6 → Haiku 5.5`, with
    /// `after …` where it needs others, then a line for each file two
    /// tasks side by side both change.
    pub fn plan_rows(&self) -> Option<Vec<String>> {
        let card = self.waiting_plan()?;
        let plan = &card.proposal.plan;
        let mut rows: Vec<String> = plan
            .tasks
            .iter()
            .zip(&card.proposal.routes)
            .enumerate()
            .map(|(index, (task, route))| {
                let models = route
                    .tries
                    .iter()
                    .map(|pick| pick.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" → ");
                let after = if task.needs.is_empty() {
                    String::new()
                } else {
                    format!(" · after {}", task.needs.join(", "))
                };
                format!(
                    "{}. {} · {} · {}{after}",
                    index + 1,
                    task.title,
                    task.kind.key(),
                    if models.is_empty() {
                        "no model"
                    } else {
                        &models
                    }
                )
            })
            .collect();
        rows.extend(shared_lines(&card.proposal));
        Some(rows)
    }

    /// The middle of the card's button `name`, where it was painted in
    /// the last frame, if it was: `run` and `discard` (Discard plan)
    /// while the card neither asks whether to discard nor has a task
    /// edited, `keep` and `confirm-discard` while it asks, `task-done`
    /// while a task is edited. The card notes them afresh at each draw.
    pub fn plan_button(&self, name: &str) -> Option<(f32, f32)> {
        self.waiting_plan()?;
        let name = if name == "discard" {
            DISCARD_PLAN
        } else {
            name
        };
        let bounds = *self.plan_buttons.borrow().get(name)?;
        let center = bounds.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }

    /// Whether the plan card asks whether to discard the plan.
    pub fn plan_asks_discard(&self) -> bool {
        self.waiting_plan().is_some_and(|card| card.confirm_discard)
    }

    /// The files on the card of what a run changed, if one is drawn in
    /// the conversation shown: `M src/a.rs`, then a line for each task
    /// whose work was left out.
    pub fn changes_rows(&self) -> Option<Vec<String>> {
        let card = self.waiting_changes()?;
        let changes = &card.changes;
        Some(
            changes
                .files
                .iter()
                .map(|change| format!("{} {}", change.letter(), shown_path(&change.path)))
                .chain(left_out_lines(changes).into_iter().map(|(_, line)| line))
                .collect(),
        )
    }

    /// The middle of the button `name` (`apply`, `discard`) of the card of
    /// what a run changed, where it was painted last, if it is drawn.
    pub fn changes_button(&self, name: &str) -> Option<(f32, f32)> {
        self.waiting_changes()?;
        let bounds = *self.plan_buttons.borrow().get(name)?;
        let center = bounds.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }

    /// The middle of the Edit of the task at `index` on the plan card,
    /// where it was painted last, if the card is drawn. It is there
    /// whether or not it shows (under the mouse, or while that task is
    /// edited).
    pub fn plan_task_edit_button(&self, index: usize) -> Option<(f32, f32)> {
        self.waiting_plan()?;
        let bounds = *self.plan_edit_buttons.borrow().get(&index)?;
        let center = bounds.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }

    /// The task whose model is being chosen on the plan card, and the
    /// model chosen for it, with its effort (`Opus 5.5 · high`; none: as
    /// the setup says).
    pub fn task_editing(&self) -> Option<(usize, Option<String>)> {
        let card = self.waiting_plan()?;
        let edit = card.editing.as_ref()?;
        Some((edit.index, card.chosen_for(edit.index).map(Pick::label)))
    }

    /// What the editor under the task being edited shows: first its
    /// switch of providers, the one shown in brackets (`[Claude Code]
    /// Codex Ollama`), then `As the setup says` and that provider's
    /// models, the levels of effort under the one chosen (`effort:
    /// [Default] low high`), `Show older models`, or why it has none.
    pub fn task_edit_rows(&self) -> Option<Vec<String>> {
        let card = self.waiting_plan()?;
        let edit = card.editing.as_ref()?;
        let switch = self
            .edit_providers()
            .into_iter()
            .map(|provider| {
                if provider == edit.provider {
                    format!("[{}]", provider.name())
                } else {
                    provider.name().to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        Some(
            std::iter::once(switch)
                .chain(self.edit_rows(card, edit).iter().map(EditRow::label))
                .collect(),
        )
    }

    /// The providers the editor has a segment for, as the menus of the
    /// setup list them: Claude Code, Codex (only where it may be asked),
    /// Ollama; one that is not set up has none.
    fn edit_providers(&self) -> Vec<Provider> {
        Provider::CHAT
            .into_iter()
            .filter(|provider| self.edit_offers(*provider).is_some())
            .collect()
    }

    /// What `provider` offers, if the editor lists it at all.
    fn edit_offers(&self, provider: Provider) -> Option<&Offers> {
        if self.is_missing(provider) {
            return None;
        }
        match provider {
            Provider::Claude => Some(&self.claude),
            Provider::Ollama => Some(&self.ollama),
            Provider::Codex if self.codex_listed() => Some(&self.codex),
            Provider::Orchestrator | Provider::Codex => None,
        }
    }

    /// The rows under the editor's switch: the provider shown's models,
    /// the newer first, the older behind a row of their own unless asked
    /// for or one of them is the choice.
    fn edit_rows(&self, card: &PlanCard, edit: &TaskEdit) -> Vec<EditRow> {
        let chosen = card.chosen_for(edit.index);
        let mut rows = vec![EditRow::Setup {
            ticked: chosen.is_none(),
        }];
        match self.edit_offers(edit.provider) {
            None => {}
            Some(Offers::Unknown | Offers::Asking) => {
                rows.push(EditRow::Note(format!("Asking {}…", edit.provider.name())));
            }
            Some(Offers::Failed(why)) => rows.push(EditRow::Note(why.clone())),
            Some(Offers::Known(models)) if models.is_empty() => {
                rows.push(EditRow::Note("No models.".to_string()));
            }
            Some(Offers::Known(models)) => {
                let is_chosen = |model: &Model| chosen.is_some_and(|pick| pick.is(model));
                let any_older = models.iter().any(|model| model.more);
                let older = edit.older || models.iter().any(|model| model.more && is_chosen(model));
                let newer = models.iter().filter(|model| !model.more);
                let rest = models.iter().filter(|model| model.more && older);
                for model in newer.chain(rest) {
                    let ticked = is_chosen(model);
                    rows.push(EditRow::Model {
                        model: model.clone(),
                        ticked,
                    });
                    if let Some(pick) = chosen.filter(|_| ticked && !model.efforts.is_empty()) {
                        rows.push(EditRow::Efforts {
                            pick: pick.clone(),
                            levels: model.efforts.clone(),
                        });
                    }
                }
                if any_older && !older {
                    rows.push(EditRow::Older);
                }
            }
        }
        rows
    }

    fn waiting_changes(&self) -> Option<&ChangesCard> {
        let chat = self.shown()?;
        chat.changes
            .as_ref()
            .filter(|card| !card.applying && !chat.busy)
    }

    fn waiting_plan(&self) -> Option<&PlanCard> {
        let chat = self.shown()?;
        chat.plan
            .as_ref()
            .filter(|card| card.state == PlanState::Waiting && !chat.busy)
    }

    fn waiting_plan_mut(&mut self) -> Option<&mut PlanCard> {
        let chat = self.shown_mut()?;
        if chat.busy {
            return None;
        }
        chat.plan
            .as_mut()
            .filter(|card| card.state == PlanState::Waiting)
    }

    // ---- A task's model, chosen on the card ----

    /// Opens the models under the task at `index` of the plan that
    /// waits, on the provider of the model chosen for it, else of the
    /// first model it would be asked on, else the first there is; only
    /// one task is edited at a time. The list of tasks is scrolled so
    /// the task and its models are in view.
    pub fn edit_task(&mut self, index: usize, cx: &mut Context<Self>) {
        let providers = self.edit_providers();
        let Some(card) = self.waiting_plan_mut() else {
            return;
        };
        if index >= card.proposal.plan.tasks.len() {
            return;
        }
        let first = card
            .chosen_for(index)
            .or_else(|| card.proposal.routes.get(index)?.tries.first())
            .map(|pick| pick.provider);
        let provider = first
            .filter(|provider| providers.contains(provider))
            .or_else(|| providers.first().copied())
            .unwrap_or(Provider::Claude);
        card.editing = Some(TaskEdit {
            index,
            provider,
            older: false,
        });
        card.confirm_discard = false;
        card.scroll.scroll_to_item(index);
        // What is not known yet is asked, as the menu of models asks it;
        // and what could not be asked is asked again, or a provider that
        // failed once would stay so on every card.
        let asked = |offers: &Offers| matches!(offers, Offers::Unknown | Offers::Failed(_));
        if providers
            .iter()
            .filter_map(|provider| self.edit_offers(*provider))
            .any(asked)
        {
            self.ask_models(cx);
        }
        cx.notify();
    }

    /// Shows `provider`'s models under the task being edited, if the
    /// editor has a segment for it.
    pub fn show_task_edit_provider(&mut self, provider: Provider, cx: &mut Context<Self>) {
        if !self.edit_providers().contains(&provider) {
            return;
        }
        let Some(edit) = self
            .waiting_plan_mut()
            .and_then(|card| card.editing.as_mut())
        else {
            return;
        };
        edit.provider = provider;
        edit.older = false;
        cx.notify();
    }

    /// Lists the older models of the provider shown too.
    pub fn show_older_task_models(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = self
            .waiting_plan_mut()
            .and_then(|card| card.editing.as_mut())
        {
            edit.older = true;
            cx.notify();
        }
    }

    /// Asks the providers for their models again: Try again, beside why
    /// one lists none.
    pub fn ask_task_models_again(&mut self, cx: &mut Context<Self>) {
        self.ask_models(cx);
        cx.notify();
    }

    /// Gives the task being edited to `pick` first (none: as the setup
    /// says), at once, and shows what it will be asked on now. The
    /// editor stays open.
    pub fn choose_task_model(&mut self, pick: Option<Pick>, cx: &mut Context<Self>) {
        let settings = self.run_settings();
        let Some(card) = self.waiting_plan_mut() else {
            return;
        };
        let Some(index) = card.editing.as_ref().map(|edit| edit.index) else {
            return;
        };
        let Some(task) = card.proposal.plan.tasks.get(index) else {
            return;
        };
        let (id, work) = (task.id.clone(), task.kind.work());
        match pick {
            Some(pick) => {
                card.chosen.insert(id.clone(), pick);
            }
            None => {
                card.chosen.remove(&id);
            }
        }
        let tries = route(
            &settings.setup,
            work,
            card.chosen.get(&id),
            settings.claude.offered(),
            settings.ollama.offered(),
            settings.codex.offered(),
        );
        if let Some(slot) = card.proposal.routes.get_mut(index) {
            *slot = tries;
        }
        cx.notify();
    }

    /// Closes the models under the task being edited: Done. What was
    /// chosen there stays.
    pub fn close_task_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.waiting_plan_mut()
            && card.editing.take().is_some()
        {
            cx.notify();
        }
    }

    /// Discard plan, clicked once: the card asks whether to, in place.
    /// Nothing is let go yet. Not while a task is edited, when the
    /// button is not drawn.
    pub fn ask_discard_plan(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.waiting_plan_mut()
            && card.editing.is_none()
        {
            card.confirm_discard = true;
            cx.notify();
        }
    }

    /// Keep, in answer to whether to discard the plan: it stays.
    pub fn keep_plan(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.waiting_plan_mut() {
            card.confirm_discard = false;
            cx.notify();
        }
    }

    // ---- What a run is given ----

    /// Keeps the copies of runs in `folder`, and clears away, on a
    /// background thread, what runs that never ended left there. Only
    /// `main.rs` says where; elsewhere they go into the temp folder.
    pub fn use_runs(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if let Some(folder) = &folder {
            let left = folder.clone();
            cx.background_spawn(async move {
                room::clear_away(&left);
            })
            .detach();
        }
        self.runs = folder;
    }

    /// What a run hands its work out by, as things are now.
    pub(super) fn run_settings(&self) -> Settings {
        Settings {
            setup: self.orchestration_kept.setup.clone(),
            claude: self.known_of(Provider::Claude, &self.claude),
            ollama: self.known_of(Provider::Ollama, &self.ollama),
            // Where Codex may not be asked its models are none.
            codex: if self.codex_listed() {
                self.known_of(Provider::Codex, &self.codex)
            } else if self.is_missing(Provider::Codex) {
                Known::Missing
            } else {
                Known::Absent
            },
            runs: self.runs.clone().unwrap_or_else(|| {
                std::env::temp_dir().join(format!("norma-runs-{}", std::process::id()))
            }),
        }
    }

    // ---- Choosing, running, letting go ----

    /// Has the conversation shown talk to the orchestrator, in place,
    /// unless it or an agent of it is at work (then a new one does).
    /// Chosen in a conversation with the orchestrator, it is turned off
    /// again: the conversation is with Claude Code, on the model that
    /// planned, in place; not while what a run changed waits to be
    /// applied or let go (it says so), and while something is at work a
    /// new one is, and the run's stays as it was. Switched after something was said, the
    /// conversation says so, and what was said is told to the new
    /// provider with the next message (`Chat::carries_earlier`).
    pub fn choose_orchestrator(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let back = self.back_provider();
        let index = self.active;
        let Some(chat) = self.shown_mut() else {
            return;
        };
        // Switched in place while nothing is at work: what was said stays,
        // and is told to the new provider with the next message
        // (`Chat::carries_earlier`).
        let idle = !chat.active();
        if chat.provider == Provider::Orchestrator {
            let model = chat.model.clone();
            // What a run changed and nobody applied or let go is its
            // session's: the switch waits for Apply or Discard.
            let waiting = chat
                .changes
                .as_ref()
                .is_some_and(|card| card.applying || !card.changes.files.is_empty());
            if idle && waiting && chat.agent_of.is_none() {
                chat.refused = Some(APPLY_FIRST.into());
            } else if idle && chat.agent_of.is_none() {
                self.leave_orchestrator(index, true);
            } else {
                // At work: what it does stays where it is, and Claude
                // Code has a conversation of its own.
                let mut new = self.new_conversation();
                new.provider = back;
                // A level the model does not take is not asked of it.
                new.effort = new.effort.filter(|effort| {
                    model
                        .as_ref()
                        .is_none_or(|model| model.efforts.contains(effort))
                });
                new.model = model;
                self.chats.push(new);
                self.active = self.chats.len() - 1;
            }
        } else if idle && chat.agent_of.is_none() {
            let said = !chat.parts.is_empty();
            chat.session = None;
            chat._woken = None;
            chat.resume = None;
            chat.running = None;
            chat.provider = Provider::Orchestrator;
            chat.effort = None;
            chat.model = None;
            chat.refused = None;
            chat.deactivated = false;
            chat.fix_hint = false;
            chat.plan = None;
            if said {
                chat.note(SWITCHED, false);
            }
        } else {
            self.open_orchestrator(String::new());
        }
        self.save(self.active, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Claude Code, or where it is not set up the first provider that is:
    /// what a conversation with the orchestrator turns back to.
    fn back_provider(&self) -> Provider {
        if self.is_missing(Provider::Claude) {
            self.first_provider()
        } else {
            Provider::Claude
        }
    }

    /// Turns the conversation at `index` from the orchestrator back to
    /// Claude Code (or the first provider there is) in place: its session
    /// goes, so the next message carries what was said
    /// (`Chat::carries_earlier`). `note` says so in the conversation. The
    /// notice and the hint of an end of a run are the caller's to set.
    fn leave_orchestrator(&mut self, index: usize, note: bool) {
        let back = self.back_provider();
        let Some(chat) = self.chats.get_mut(index) else {
            return;
        };
        let model = chat.model.clone();
        let said = !chat.parts.is_empty();
        chat.session = None;
        chat._woken = None;
        chat.resume = None;
        chat.running = None;
        chat.provider = back;
        chat.refused = None;
        chat.deactivated = false;
        chat.fix_hint = false;
        chat.plan = None;
        chat.changes = None;
        if said {
            chat.effort = chat.effort.clone().filter(|effort| {
                model
                    .as_ref()
                    .is_none_or(|model| model.efforts.contains(effort))
            });
            if note {
                chat.note(SWITCHED, false);
            }
        }
    }

    /// Opens a new conversation with the orchestrator, `message` typed in
    /// it.
    pub(super) fn open_orchestrator(&mut self, message: String) {
        let mut chat = self.new_conversation();
        chat.provider = Provider::Orchestrator;
        chat.model = None;
        chat.effort = None;
        chat.message.set_text(&message);
        self.chats.push(chat);
        self.active = self.chats.len() - 1;
    }

    /// Runs the plan that waits in the conversation shown, by the setup
    /// as it is now.
    pub fn run_plan(&mut self, cx: &mut Context<Self>) {
        let settings = self.run_settings();
        let Some(chat) = self.shown_mut() else {
            return;
        };
        let Some(card) = chat.plan.as_mut() else {
            return;
        };
        if card.state != PlanState::Waiting || chat.busy {
            return;
        }
        card.state = PlanState::Running;
        card.editing = None;
        card.confirm_discard = false;
        // Cloned, not taken: a run that could not begin leaves the plan
        // waiting, with what was chosen.
        let chosen = card.chosen.clone();
        let review = chat.review;
        if let Some(session) = &chat.session {
            session.set_run_settings(settings);
            session.run(chosen, review);
        }
        cx.notify();
    }

    /// Lets the plan that waits in the conversation shown go: at once,
    /// with no question. The card's own button asks first
    /// (`ask_discard_plan`), and calls this only when answered Discard.
    pub fn cancel_plan(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        let Some(chat) = self.chats.get_mut(index) else {
            return;
        };
        if chat.plan.take().is_none() {
            return;
        }
        if let Some(session) = &chat.session {
            session.stop();
        }
        chat.note("The plan was let go.", false);
        self.save(index, cx);
        cx.notify();
    }

    /// Applies what the run of the conversation shown changed: the
    /// workspace does, by the editor's rules, and says back what came of
    /// it ([`AssistantPanel::applied`]).
    pub fn apply_changes(&mut self, cx: &mut Context<Self>) {
        if self.applying.is_some() {
            return;
        }
        let Some(chat) = self.shown_mut() else {
            return;
        };
        let Some(card) = chat.changes.as_mut().filter(|card| !card.applying) else {
            return;
        };
        card.applying = true;
        let changes = card.changes.clone();
        let id = chat.id;
        self.applying = Some(id);
        cx.emit(AssistantEvent::Apply(changes));
        cx.notify();
    }

    /// Lets go of what the run of the conversation shown changed, and of
    /// its copies.
    pub fn discard_changes(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        let Some(chat) = self.chats.get_mut(index) else {
            return;
        };
        if chat.changes.as_ref().is_none_or(|card| card.applying) {
            return;
        }
        chat.changes = None;
        if let Some(session) = &chat.session {
            session.discard();
        }
        chat.note("What the run changed was let go.", false);
        if chat.provider == Provider::Orchestrator {
            self.leave_orchestrator(index, false);
            self.chats[index].deactivated = true;
        }
        self.save(index, cx);
        cx.notify();
    }

    /// Shows the file at `at` of the card of what the run changed, as it
    /// was and as the run made it.
    pub fn compare_change(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(card) = self.waiting_changes() else {
            return;
        };
        let Some(change) = card.changes.files.get(at) else {
            return;
        };
        cx.emit(AssistantEvent::Compare(
            card.changes.top.clone(),
            change.clone(),
        ));
    }

    /// What came of applying what a run changed, from the workspace: said
    /// in its conversation, and the run's copies let go.
    pub fn applied(&mut self, results: Vec<(PathBuf, Applied)>, cx: &mut Context<Self>) {
        let Some(id) = self.applying.take() else {
            return;
        };
        let Some(index) = self.index_of(id) else {
            return;
        };
        let chat = &mut self.chats[index];
        let (top, findings) = chat
            .changes
            .take()
            .map(|card| (card.changes.top, card.changes.findings))
            .unwrap_or_default();
        if let Some(session) = &chat.session {
            session.discard();
        }
        let shown = |path: &PathBuf| shown_path(path.strip_prefix(&top).unwrap_or(path));
        let written = results
            .iter()
            .filter(|(_, applied)| matches!(applied, Applied::Written { .. }))
            .count();
        let merged: Vec<String> = results
            .iter()
            .filter(|(_, applied)| *applied == Applied::Written { merged: true })
            .map(|(path, _)| shown(path))
            .collect();
        let trashed = results
            .iter()
            .filter(|(_, applied)| *applied == Applied::Trashed)
            .count();
        let left: Vec<String> = results
            .iter()
            .filter_map(|(path, applied)| match applied {
                Applied::Left(why) => Some(format!("{}: {why}", shown(path))),
                _ => None,
            })
            .collect();
        let mut text = format!(
            "Applied: {written} {} written, {trashed} put in the Trash.",
            if written == 1 { "file" } else { "files" }
        );
        if !merged.is_empty() {
            text.push_str(&format!(
                " Merged with what was there: {}.",
                merged.join(", ")
            ));
        }
        if !left.is_empty() {
            // Each reason is a sentence of its own.
            text.push_str(&format!(" Left as they are: {}", left.join(" ")));
        }
        chat.note(&text, !left.is_empty());
        // The run is over: the conversation is Claude Code's again.
        if chat.provider == Provider::Orchestrator {
            self.leave_orchestrator(index, false);
            let chat = &mut self.chats[index];
            chat.deactivated = true;
            chat.fix_hint = findings > 0;
        }
        self.save(index, cx);
        cx.notify();
    }

    /// Tells the orchestrator of the conversation at `index` how to hand
    /// work out now, before it is asked for a plan.
    pub(super) fn tell_run_settings(&self, session: &Session) {
        session.set_run_settings(self.run_settings());
    }

    // ---- Drawing ----

    /// The card of the plan that waits, over the message.
    pub(super) fn render_plan(&self, cx: &mut Context<Self>) -> Option<Div> {
        let card = self.waiting_plan()?;
        let theme = theme();
        self.plan_buttons.borrow_mut().clear();
        self.plan_edit_buttons.borrow_mut().clear();
        let plan = &card.proposal.plan;
        let id = self.shown().map_or(0, |chat| chat.id.0);
        let tasks: Vec<Div> = plan
            .tasks
            .iter()
            .zip(&card.proposal.routes)
            .enumerate()
            .map(|(index, (task, route))| {
                let edit = card.editing.as_ref().filter(|edit| edit.index == index);
                let editor = edit.map(|edit| self.render_task_editor(id, card, edit, cx));
                let models = if route.tries.is_empty() {
                    "no model can be asked".to_string()
                } else {
                    route
                        .tries
                        .iter()
                        .map(Pick::label)
                        .collect::<Vec<_>>()
                        .join(" → ")
                };
                let under = (!task.needs.is_empty()).then(|| {
                    div()
                        .pl(px(18.))
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(SharedString::from(format!(
                            "after {}",
                            task.needs.join(", ")
                        )))
                });
                let group = SharedString::from(format!("plan-task-{index}"));
                div()
                    .py_0p5()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(("plan-task", index))
                            .group(group.clone())
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(14.))
                                    .flex_none()
                                    .text_color(theme.text_muted)
                                    .child(SharedString::from(format!("{}.", index + 1))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(SharedString::from(task.title.clone())),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .child(task.kind.key()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .max_w(px(180.))
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(if route.tries.is_empty() {
                                        theme.error
                                    } else {
                                        theme.text_muted
                                    })
                                    .child(SharedString::from(models)),
                            )
                            .child(self.render_edit_button(index, group, edit.is_some(), cx)),
                    )
                    .children(under)
                    .children(editor)
            })
            .collect();
        let shared = shared_lines(&card.proposal).into_iter().map(|line| {
            div()
                .pt_1()
                .text_size(px(11.))
                .text_color(theme.warning)
                .child(SharedString::from(line))
        });
        let button = |name: &'static str, label: &'static str, strong: bool| {
            card_button(name, label, strong).child(self.spot(name))
        };
        // While a task's models are open the card's own buttons are not
        // drawn at all: nothing can move under the mouse onto them when
        // the editor closes.
        let buttons =
            if card.editing.is_some() {
                None
            } else if card.confirm_discard {
                // Keep is where Discard plan was, so a second click there
                // keeps the plan; Discard is beside the question, away from
                // both Discard plan and Run.
                Some(
                    div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(button("keep", "Keep", false).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.keep_plan(cx)),
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .child("Discard this plan?"),
                        )
                        .child(
                            button("confirm-discard", "Discard", false)
                                .border_color(theme.error)
                                .text_color(theme.error)
                                .on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_plan(cx)),
                                ),
                        ),
                )
            } else {
                Some(
                    div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(button(DISCARD_PLAN, "Discard plan", false).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.ask_discard_plan(cx)),
                        ))
                        .child(button("run", "Run", true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.run_plan(cx)),
                        )),
                )
            };
        Some(
            div()
                .mx_3()
                .mb_2()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.sidebar)
                .text_size(px(13.))
                .text_color(theme.text)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(SharedString::from(format!(
                                    "Plan · {} {}",
                                    plan.tasks.len(),
                                    if plan.tasks.len() == 1 {
                                        "task"
                                    } else {
                                        "tasks"
                                    }
                                ))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(theme.text_muted)
                                .child("Nothing is done until it is run."),
                        ),
                )
                .child(
                    div()
                        .id(("plan-tasks", id))
                        .max_h(px(TASKS_MOST))
                        .overflow_y_scroll()
                        .track_scroll(&card.scroll)
                        .flex()
                        .flex_col()
                        .children(tasks)
                        .children(shared),
                )
                .children(buttons),
        )
    }
}

impl AssistantPanel {
    /// The Edit at the right end of the row of the task at `index`: shown
    /// under the mouse, and always while that task is edited. Where it is
    /// is noted whether or not it shows, by a wrapper that always paints.
    fn render_edit_button(
        &self,
        index: usize,
        group: SharedString,
        editing: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = theme();
        let spots = self.plan_edit_buttons.clone();
        let button = div()
            .id(("plan-task-edit", index))
            .h(px(18.))
            .px_1p5()
            .flex()
            .items_center()
            .rounded_sm()
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .text_size(px(11.))
            .text_color(theme.text)
            .when(editing, |button| button.bg(theme.selected))
            .when(!editing, |button| {
                button
                    .invisible()
                    .group_hover(group, |style| style.visible())
            })
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // Clicked on the task being edited, it closes its models.
                if editing {
                    this.close_task_edit(cx);
                } else {
                    this.edit_task(index, cx);
                }
            }))
            .child("Edit");
        div()
            .relative()
            .flex_none()
            .child(
                canvas(
                    move |bounds, _, _| {
                        spots.borrow_mut().insert(index, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(button)
    }

    /// Notes where the button it is put in was painted, by `name`: for
    /// the test, which clicks there.
    fn spot(&self, name: &'static str) -> impl IntoElement + use<> {
        let spots = self.plan_buttons.clone();
        canvas(
            move |bounds, _, _| {
                spots.borrow_mut().insert(name, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The models under the task being edited: a switch of providers,
    /// the models of the one shown, the choice ticked, and Done. A model
    /// clicked is the task's at once.
    fn render_task_editor(
        &self,
        id: u64,
        card: &PlanCard,
        edit: &TaskEdit,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = theme();
        let segments = self
            .edit_providers()
            .into_iter()
            .enumerate()
            .map(|(at, provider)| {
                let shown = provider == edit.provider;
                div()
                    .id(("plan-task-provider", at))
                    .h(px(20.))
                    .px_2()
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .when(shown, |segment| {
                        segment.bg(theme.selected).text_color(theme.text)
                    })
                    .when(!shown, |segment| segment.text_color(theme.text_muted))
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.show_task_edit_provider(provider, cx)
                    }))
                    .child(provider.name())
            });
        let row = |at: usize| {
            div()
                .id(("plan-task-model", at))
                .h(px(MODEL_ROW_HEIGHT))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .rounded_sm()
                .text_size(px(12.))
        };
        let choice = |at: usize, label: String, ticked: bool, pick: Option<Pick>| {
            row(at)
                .cursor_pointer()
                .when(ticked, |row| row.bg(theme.selected))
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    // The model chosen, clicked again, keeps its effort.
                    if !ticked {
                        this.choose_task_model(pick.clone(), cx);
                    }
                }))
                .child(
                    div()
                        .w(px(10.))
                        .flex_none()
                        .text_color(theme.accent)
                        .child(if ticked { "✓" } else { "" }),
                )
                .child(div().min_w_0().truncate().child(SharedString::from(label)))
        };
        let rows = self
            .edit_rows(card, edit)
            .into_iter()
            .enumerate()
            .map(|(at, row_of)| match row_of {
                EditRow::Setup { ticked } => {
                    choice(at, AS_THE_SETUP_SAYS.to_string(), ticked, None).into_any_element()
                }
                EditRow::Model { model, ticked } => {
                    choice(at, model.name.clone(), ticked, Some(Pick::of(&model)))
                        .into_any_element()
                }
                EditRow::Efforts { pick, levels } => {
                    let chips = std::iter::once(None)
                        .chain(levels.into_iter().map(Some))
                        .enumerate()
                        .map(|(chip, level)| {
                            let on = pick.effort == level;
                            let label = level.clone().unwrap_or_else(|| DEFAULT_EFFORT.to_string());
                            let pick = pick.clone().with_effort(level);
                            div()
                                .id(("plan-task-effort", chip))
                                .h(px(18.))
                                .px_1p5()
                                .flex()
                                .flex_none()
                                .items_center()
                                .rounded_sm()
                                .border_1()
                                .cursor_pointer()
                                .text_size(px(11.))
                                .when(on, |chip| {
                                    chip.bg(theme.selected)
                                        .border_color(theme.accent)
                                        .text_color(theme.text)
                                })
                                .when(!on, |chip| {
                                    chip.border_color(theme.border).text_color(theme.text_muted)
                                })
                                .hover(|style| style.bg(theme.hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.choose_task_model(Some(pick.clone()), cx)
                                }))
                                .child(SharedString::from(label))
                        });
                    div()
                        .pl(px(26.))
                        .pr_2()
                        .py_0p5()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.text_muted)
                                .child("Effort"),
                        )
                        .children(chips)
                        .into_any_element()
                }
                EditRow::Older => row(at)
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(theme.link)
                    .hover(|style| style.bg(theme.hover))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.show_older_task_models(cx)),
                    )
                    .child(div().w(px(10.)).flex_none())
                    .child(SHOW_OLDER)
                    .into_any_element(),
                EditRow::Note(note) => row(at)
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(div().w(px(10.)).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(note)),
                    )
                    .child(
                        div()
                            .id("plan-task-models-again")
                            .flex_none()
                            .cursor_pointer()
                            .text_color(theme.link)
                            .hover(|style| style.underline())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.ask_task_models_again(cx)
                            }))
                            .child("Try again"),
                    )
                    .into_any_element(),
            });
        div()
            .ml(px(22.))
            .mt_1()
            .mb_1()
            .p_1()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .children(segments),
            )
            .child(
                div()
                    // By the provider too, so each list scrolls from its top.
                    .id((
                        SharedString::from(format!("plan-task-models-{}", edit.provider.name())),
                        id as usize,
                    ))
                    .max_h(px(MODELS_MOST))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            // Done is at the left: under it, once the editor is closed,
            // is Discard plan, which only asks, never Run.
            .child(
                div().flex().child(
                    card_button("plan-task-done", "Done", false)
                        .h(px(22.))
                        .child(self.spot("task-done"))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.close_task_edit(cx)),
                        ),
                ),
            )
    }

    /// The card of what a run changed, over the message: each file, a
    /// click on which compares it, what was left out, Discard and Apply.
    pub(super) fn render_changes(&self, cx: &mut Context<Self>) -> Option<Div> {
        let card = self.waiting_changes()?;
        let theme = theme();
        if self.waiting_plan().is_none() {
            self.plan_buttons.borrow_mut().clear();
        }
        let changes = &card.changes;
        let id = self.shown().map_or(0, |chat| chat.id.0);
        let files = changes.files.iter().enumerate().map(|(at, change)| {
            let letter = change.letter();
            div()
                .id(("run-change", at))
                .py_0p5()
                .px_1()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.compare_change(at, cx);
                }))
                .child(
                    div()
                        .w(px(12.))
                        .flex_none()
                        .text_color(match letter {
                            'A' => theme.git_added,
                            'D' => theme.git_deleted,
                            _ => theme.git_modified,
                        })
                        .child(SharedString::from(letter.to_string())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(shown_path(&change.path))),
                )
        });
        let left = left_out_lines(changes).into_iter().map(|(warns, line)| {
            div()
                .pt_1()
                .text_size(px(11.))
                .text_color(if warns {
                    theme.warning
                } else {
                    theme.text_muted
                })
                .child(SharedString::from(line))
        });
        let button = |name: &'static str, label: &'static str, strong: bool| {
            let spots = self.plan_buttons.clone();
            div()
                .id(name)
                .relative()
                .h(px(26.))
                .px_3()
                .flex()
                .items_center()
                .rounded_md()
                .border_1()
                .cursor_pointer()
                .text_size(px(12.))
                .when(strong, |button| {
                    button
                        .bg(theme.accent)
                        .border_color(theme.accent)
                        .text_color(theme.on_accent)
                })
                .when(!strong, |button| {
                    button
                        .border_color(theme.border)
                        .text_color(theme.text)
                        .hover(|style| style.bg(theme.hover))
                })
                .child(
                    canvas(
                        move |bounds, _, _| {
                            spots.borrow_mut().insert(name, bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(label)
        };
        let count = changes.files.len();
        Some(
            div()
                .mx_3()
                .mb_2()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.sidebar)
                .text_size(px(13.))
                .text_color(theme.text)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(SharedString::from(format!(
                                    "Changes · {count} {}",
                                    if count == 1 { "file" } else { "files" }
                                ))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(theme.text_muted)
                                .child(
                                    "Click a file to compare it. Nothing is written until applied.",
                                ),
                        ),
                )
                .child(
                    div()
                        .id(("run-changes", id))
                        .max_h(px(CHANGES_MOST))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(files)
                        .children(left),
                )
                .child(
                    div()
                        .pt_1()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(button("discard", "Discard", false).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.discard_changes(cx)),
                        ))
                        .child(button("apply", "Apply", true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.apply_changes(cx)),
                        )),
                ),
        )
    }
}

/// A path from the top of a repository on, as it is shown: with `/`.
/// A button of the plan card, `strong` the one that stands out.
fn card_button(name: &'static str, label: &'static str, strong: bool) -> Stateful<Div> {
    let theme = theme();
    div()
        .id(name)
        .relative()
        .h(px(26.))
        .px_3()
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .cursor_pointer()
        .text_size(px(12.))
        .when(strong, |button| {
            button
                .bg(theme.accent)
                .border_color(theme.accent)
                .text_color(theme.on_accent)
        })
        .when(!strong, |button| {
            button
                .border_color(theme.border)
                .text_color(theme.text)
                .hover(|style| style.bg(theme.hover))
        })
        .child(label)
}

fn shown_path(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// What the card says under the files, each line with whether it warns:
/// of each task whose work collided and was given to the integrator,
/// what Norma found of it in the result ("brought it in" only where
/// that was verified); of one that went in by itself, only what is in
/// doubt; the tasks left out; and, where the integrator worked on the
/// result, a command that failed or was not heard to end, or that none
/// was run.
fn left_out_lines(changes: &Changes) -> Vec<(bool, String)> {
    let delivered = changes.delivered.iter().filter_map(|task| {
        let title = &task.title;
        let found = format!("{}: {}", task.verdict.label(), task.verdict.why());
        match (task.collided, task.verdict.is_verified()) {
            (true, true) => Some((
                false,
                format!("“{title}” collided; the integrator brought it in, {found}"),
            )),
            (true, false) => Some((
                true,
                format!("“{title}” collided and was given to the integrator; {found}"),
            )),
            (false, false) => Some((true, format!("“{title}” is {found}"))),
            (false, true) => None,
        }
    });
    let left_out = changes
        .left_out
        .iter()
        .map(|(title, why)| (true, format!("“{title}” was left out: {why}")));
    let commands = changes
        .commands
        .as_deref()
        .map(|ran| verify::commands_note(Some(ran)))
        .filter(|(warns, _)| *warns);
    delivered.chain(left_out).chain(commands).collect()
}

/// The files two tasks of the plan that may run side by side both name,
/// as the card warns of them.
fn shared_lines(proposal: &Proposal) -> Vec<String> {
    proposal
        .plan
        .shared_files()
        .into_iter()
        .map(|(file, ids)| format!("{file} is changed by {} side by side", ids.join(" and ")))
        .collect()
}
