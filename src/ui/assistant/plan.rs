//! A conversation with the orchestrator (`model::orchestration::run`):
//! chosen in the menu of models (Orchestrator, over Claude Code's and
//! Ollama's), or begun by `/orchestrate …` typed to either, which opens a
//! conversation of its own for it. What is said there is planned; the
//! plan waits on a card over the message, which lists its tasks with the
//! models each would be asked on (the default, then the fallback, as the
//! setup has them) and the files two tasks side by side would both
//! change, with Run and Cancel. Run hands the tasks out, each an agent
//! of the conversation (in the Agents list, with a tab of its own);
//! Cancel lets the plan go. What a run is given is the setup and the
//! models as they are when it is asked (`run_settings`), and its copies
//! go where `main.rs` says (`use_runs`), cleared away as the app starts.

use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

use gpui::{
    Bounds, ClickEvent, Context, Div, FontWeight, Pixels, SharedString, Stateful, Window, canvas,
    div, prelude::*, px,
};

use super::{AssistantEvent, AssistantPanel, Offers, orchestration::MenuRow};
use crate::{
    model::{
        agent::{Provider, Session},
        orchestration::{
            Pick,
            integrate::{Applied, Changes},
            room,
            route::route,
            run::{Known, Proposal, Settings},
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlanCard {
    pub(super) proposal: Proposal,
    pub(super) state: PlanState,
    /// The model each task is first given to, by the task's id, where
    /// the user chose one on the card; the rest go as the setup says.
    pub(super) chosen: HashMap<String, Pick>,
    /// The task whose model is being chosen, by its place in the plan,
    /// and the model picked so far (none: as the setup says), which is
    /// kept only by Save.
    pub(super) editing: Option<(usize, Option<Pick>)>,
}

impl PlanCard {
    /// A plan as it is made: waiting, nothing chosen on it.
    pub(super) fn new(proposal: Proposal) -> Self {
        Self {
            proposal,
            state: PlanState::Waiting,
            chosen: HashMap::new(),
            editing: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlanState {
    /// Waits for Run or Cancel, on its card.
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

/// The most a card's list of tasks is tall before it scrolls.
const TASKS_MOST: f32 = 200.;
/// The most the list of models under a task being edited is tall before
/// it scrolls, so it and its buttons fit in the list of tasks.
const MODELS_MOST: f32 = 100.;
/// How tall a row of that list is.
const MODEL_ROW_HEIGHT: f32 = 20.;
/// The first row of that list, which takes a choice away.
const AS_THE_SETUP_SAYS: &str = "As the setup says";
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

    /// The middle of the card's button `name` (`run`, `cancel`), where it
    /// was painted last, if the card is drawn.
    pub fn plan_button(&self, name: &str) -> Option<(f32, f32)> {
        self.waiting_plan()?;
        let bounds = *self.plan_buttons.borrow().get(name)?;
        let center = bounds.center();
        Some((f32::from(center.x), f32::from(center.y)))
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
                .chain(left_out_lines(changes))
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
    /// name of the model picked so far (none: as the setup says).
    pub fn task_editing(&self) -> Option<(usize, Option<String>)> {
        let (index, draft) = self.waiting_plan()?.editing.as_ref()?;
        Some((*index, draft.as_ref().map(|pick| pick.name.clone())))
    }

    /// The rows of the list of models under the task being edited:
    /// `As the setup says`, then each provider's name over its models, or
    /// why it has none.
    pub fn task_edit_rows(&self) -> Option<Vec<String>> {
        self.waiting_plan()?.editing.as_ref()?;
        Some(
            std::iter::once(AS_THE_SETUP_SAYS.to_string())
                .chain(self.providers_rows().iter().map(MenuRow::label))
                .collect(),
        )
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

    /// Opens the list of models under the task at `index` of the plan
    /// that waits, the model chosen for it so far picked; only one task
    /// is edited at a time.
    pub fn edit_task(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(card) = self.waiting_plan_mut() else {
            return;
        };
        let Some(task) = card.proposal.plan.tasks.get(index) else {
            return;
        };
        let draft = card.chosen.get(&task.id).cloned();
        card.editing = Some((index, draft));
        // What is not known yet is asked, as the menu of models asks it.
        let unknown = |offers: &Offers| matches!(offers, Offers::Unknown);
        if unknown(&self.claude)
            || unknown(&self.ollama)
            || (self.codex_listed() && unknown(&self.codex))
        {
            self.ask_models(cx);
        }
        cx.notify();
    }

    /// Picks `pick` for the task being edited (none: as the setup says),
    /// not kept until Save.
    pub fn draft_task_model(&mut self, pick: Option<Pick>, cx: &mut Context<Self>) {
        let Some((_, draft)) = self
            .waiting_plan_mut()
            .and_then(|card| card.editing.as_mut())
        else {
            return;
        };
        *draft = pick;
        cx.notify();
    }

    /// Keeps the model picked for the task being edited, and shows what
    /// it will be asked on now.
    pub fn save_task_edit(&mut self, cx: &mut Context<Self>) {
        let settings = self.run_settings();
        let Some(card) = self.waiting_plan_mut() else {
            return;
        };
        let Some((index, draft)) = card.editing.take() else {
            return;
        };
        let Some(task) = card.proposal.plan.tasks.get(index) else {
            return;
        };
        let (id, work) = (task.id.clone(), task.kind.work());
        match draft {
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

    /// Closes the list of models under the task being edited, nothing
    /// changed.
    pub fn cancel_task_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.waiting_plan_mut()
            && card.editing.take().is_some()
        {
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
        // A model picked and not saved is let go.
        card.editing = None;
        // Cloned, not taken: a run that could not begin leaves the plan
        // waiting, with what was chosen.
        let chosen = card.chosen.clone();
        if let Some(session) = &chat.session {
            session.set_run_settings(settings);
            session.run(chosen);
        }
        cx.notify();
    }

    /// Lets the plan that waits in the conversation shown go.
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
                let draft = card
                    .editing
                    .as_ref()
                    .filter(|(at, _)| *at == index)
                    .map(|(_, draft)| draft);
                let editor = draft.map(|draft| self.render_task_editor(id, draft.as_ref(), cx));
                let models = if route.tries.is_empty() {
                    "no model can be asked".to_string()
                } else {
                    route
                        .tries
                        .iter()
                        .map(|pick| pick.name.as_str())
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
                            .child(self.render_edit_button(index, group, draft.is_some(), cx)),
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
            let spots = self.plan_buttons.clone();
            card_button(name, label, strong)
                // Where it is painted, for the test that clicks it.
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
                        .flex()
                        .flex_col()
                        .children(tasks)
                        .children(shared),
                )
                .child(
                    div()
                        .pt_1()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(button("cancel", "Cancel", false).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_plan(cx)),
                        ))
                        .child(button("run", "Run", true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.run_plan(cx)),
                        )),
                ),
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
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.edit_task(index, cx)))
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

    /// The list of models under the task being edited, `draft` picked
    /// (none: as the setup says), with Cancel and Save.
    fn render_task_editor(&self, id: u64, draft: Option<&Pick>, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let choice = |at: usize, label: String, ticked: bool, pick: Option<Pick>| {
            div()
                .id(("plan-task-model", at))
                .h(px(MODEL_ROW_HEIGHT))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .rounded_sm()
                .cursor_pointer()
                .text_size(px(12.))
                .when(ticked, |row| row.bg(theme.selected))
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.draft_task_model(pick.clone(), cx)
                }))
                .child(
                    div()
                        .w(px(10.))
                        .flex_none()
                        .child(if ticked { "✓" } else { "" }),
                )
                .child(div().min_w_0().truncate().child(SharedString::from(label)))
        };
        let first = choice(0, AS_THE_SETUP_SAYS.to_string(), draft.is_none(), None);
        let rows = self
            .providers_rows()
            .into_iter()
            .enumerate()
            .map(|(at, row)| match row {
                MenuRow::Model(model) => {
                    let ticked = draft.is_some_and(|pick| pick.is(&model));
                    choice(at + 1, model.name.clone(), ticked, Some(Pick::of(&model)))
                        .into_any_element()
                }
                MenuRow::Heading(_) => div()
                    .h(px(MODEL_ROW_HEIGHT))
                    .px_2()
                    .flex()
                    .flex_none()
                    .items_center()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_muted)
                    .child(SharedString::from(row.label()))
                    .into_any_element(),
                _ => div()
                    .h(px(MODEL_ROW_HEIGHT))
                    .px_2()
                    .flex()
                    .flex_none()
                    .items_center()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(row.label())),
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
                    .id(("plan-task-models", id))
                    .max_h(px(MODELS_MOST))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(first)
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(card_button("plan-task-cancel", "Cancel", false).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_task_edit(cx)),
                    ))
                    .child(card_button("plan-task-save", "Save", true).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.save_task_edit(cx)),
                    )),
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
        let left = left_out_lines(changes).into_iter().map(|line| {
            div()
                .pt_1()
                .text_size(px(11.))
                .text_color(theme.warning)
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
                        .max_h(px(TASKS_MOST))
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

/// What the card says of the tasks whose work collided: put in by the
/// integrator, or left out.
fn left_out_lines(changes: &Changes) -> Vec<String> {
    changes
        .settled
        .iter()
        .map(|title| format!("“{title}” collided, and was put in by the integrator"))
        .chain(
            changes
                .left_out
                .iter()
                .map(|(title, why)| format!("“{title}” was left out: {why}")),
        )
        .collect()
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
