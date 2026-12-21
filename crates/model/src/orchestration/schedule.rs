//! Which tasks of a plan may start now: those whose needs are done, while
//! fewer tasks of their provider run than may at once, in the order the
//! plan wrote them. A task that fails is given to the next model of its
//! route, once; one that fails with none left, or that the user stopped
//! or refused, fails, and what needs it, however far down, is skipped.
//! Stop starts nothing more. No threads and no clock: a table of states,
//! told what happened and asked what next. Knows nothing about the UI.

use std::collections::HashMap;

use super::{
    Offered, Pick, Setup,
    plan::Plan,
    route::{Route, route},
};
use crate::agent::Provider;

/// Where a task is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Waits for tasks it needs.
    Waiting,
    /// All it needs is done: it starts once a place is free for its
    /// provider.
    Ready,
    /// A model works on it (or asks the user for leave).
    Running,
    Done,
    /// It failed, with what went wrong last.
    Failed(String),
    /// It was not started because a task it needs (this one) did not get
    /// done.
    Skipped(String),
    /// It was stopped, or never started because the run was.
    Stopped,
}

impl State {
    /// Whether nothing more will happen to it.
    pub fn is_over(&self) -> bool {
        matches!(
            self,
            State::Done | State::Failed(_) | State::Skipped(_) | State::Stopped
        )
    }

    /// Whether what needs it can go ahead.
    fn is_done(&self) -> bool {
        *self == State::Done
    }

    /// Whether what needs it can never go ahead.
    fn blocks(&self) -> bool {
        matches!(self, State::Failed(_) | State::Skipped(_) | State::Stopped)
    }
}

/// How a task's work ended, as its worker's turn says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// It failed: the turn ended with a failure, the worker died, or a
    /// task that was to change files changed none. The next model of
    /// its route takes it, if there is one.
    Failed(String),
    /// It is not to be tried again: the user refused leave a tool asked
    /// for.
    Refused(String),
    /// It was stopped.
    Stopped,
}

/// A task to start now, on a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub id: String,
    pub pick: Pick,
    /// Which try of its route this is: 0 for the first model, 1 for the
    /// one after it.
    pub attempt: usize,
}

#[derive(Debug, Clone)]
struct Entry {
    id: String,
    /// The places, in the plan, of the tasks it needs.
    needs: Vec<usize>,
    route: Route,
    /// The try of its route it is on.
    attempt: usize,
    state: State,
    /// What went wrong with each try that failed, in order.
    failures: Vec<String>,
}

/// The tasks of a plan, where each is, and how many of each provider may
/// run at once.
#[derive(Debug, Clone)]
pub struct Schedule {
    entries: Vec<Entry>,
    claude_at_once: u32,
    ollama_at_once: u32,
    codex_at_once: u32,
    stopping: bool,
}

impl Schedule {
    /// The schedule of `plan`, each task routed by the setup as it is now,
    /// with the models offered: a task's own choice in `chosen`, by its id.
    pub fn new(
        plan: &Plan,
        setup: &Setup,
        chosen: &HashMap<String, Pick>,
        claude: Offered,
        ollama: Offered,
        codex: Offered,
    ) -> Self {
        let routes = plan
            .tasks
            .iter()
            .map(|task| {
                route(
                    setup,
                    task.kind.work(),
                    chosen.get(&task.id),
                    claude,
                    ollama,
                    codex,
                )
            })
            .collect();
        Self::with_routes(
            plan,
            routes,
            setup.at_once(Provider::Claude),
            setup.at_once(Provider::Ollama),
            setup.at_once(Provider::Codex),
        )
    }

    /// The schedule of `plan` with a route for each task, in the plan's
    /// order, and how many of each provider may run at once (at least
    /// one). Of a plan that checks.
    pub fn with_routes(
        plan: &Plan,
        routes: Vec<Route>,
        claude_at_once: u32,
        ollama_at_once: u32,
        codex_at_once: u32,
    ) -> Self {
        let place = |id: &str| plan.tasks.iter().position(|task| task.id == id);
        let mut routes = routes.into_iter();
        let entries = plan
            .tasks
            .iter()
            .map(|task| Entry {
                id: task.id.clone(),
                needs: task.needs.iter().filter_map(|need| place(need)).collect(),
                route: routes.next().unwrap_or_default(),
                attempt: 0,
                state: State::Waiting,
                failures: Vec::new(),
            })
            .collect();
        let mut schedule = Self {
            entries,
            claude_at_once: claude_at_once.max(1),
            ollama_at_once: ollama_at_once.max(1),
            codex_at_once: codex_at_once.max(1),
            stopping: false,
        };
        schedule.settle();
        schedule
    }

    fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Where the task `id` is.
    pub fn state(&self, id: &str) -> Option<&State> {
        Some(&self.entry(id)?.state)
    }

    /// The models the task `id` is to be asked on, and those passed over.
    pub fn route(&self, id: &str) -> Option<&Route> {
        Some(&self.entry(id)?.route)
    }

    /// What went wrong with each try of the task `id` that failed.
    pub fn failures(&self, id: &str) -> &[String] {
        self.entry(id).map_or(&[], |entry| &entry.failures)
    }

    /// The model the task `id` is on, or would be next.
    pub fn model(&self, id: &str) -> Option<&Pick> {
        let entry = self.entry(id)?;
        entry.route.tries.get(entry.attempt)
    }

    /// The model the running task `id` would be given to if it failed
    /// now: none once Stop was asked for, or with no model left.
    pub fn next_model(&self, id: &str) -> Option<&Pick> {
        let entry = self.entry(id)?;
        if self.stopping || entry.state != State::Running {
            return None;
        }
        entry.route.tries.get(entry.attempt + 1)
    }

    /// How many tasks of `provider` are running.
    pub fn running(&self, provider: Provider) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state == State::Running)
            .filter(|entry| {
                entry
                    .route
                    .tries
                    .get(entry.attempt)
                    .is_some_and(|pick| pick.provider == provider)
            })
            .count()
    }

    fn at_once(&self, provider: Provider) -> usize {
        match provider {
            Provider::Claude => self.claude_at_once,
            Provider::Ollama => self.ollama_at_once,
            Provider::Codex => self.codex_at_once,
            Provider::Orchestrator => 1,
        }
        .try_into()
        .unwrap_or(usize::MAX)
    }

    /// Whether Stop was asked for.
    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    /// Whether nothing more will happen to any task.
    pub fn is_over(&self) -> bool {
        self.entries.iter().all(|entry| entry.state.is_over())
    }

    /// Brings each task that waits up to date with what it needs, until
    /// nothing changes: one whose need did not get done is skipped (and
    /// so what needs it), one whose needs are all done is ready, or fails
    /// at once if no model can be asked for it.
    fn settle(&mut self) {
        loop {
            let mut changed = false;
            for index in 0..self.entries.len() {
                if self.entries[index].state != State::Waiting {
                    continue;
                }
                let blocked = self.entries[index]
                    .needs
                    .iter()
                    .find(|need| self.entries[**need].state.blocks())
                    .map(|need| self.entries[*need].id.clone());
                let ready = self.entries[index]
                    .needs
                    .iter()
                    .all(|need| self.entries[*need].state.is_done());
                let entry = &mut self.entries[index];
                if let Some(need) = blocked {
                    entry.state = State::Skipped(need);
                } else if ready {
                    entry.state = if entry.route.can_run() {
                        State::Ready
                    } else {
                        State::Failed(no_model(&entry.route))
                    };
                } else {
                    continue;
                }
                changed = true;
            }
            if !changed {
                break;
            }
        }
    }

    /// The tasks to start now, each marked running: those that are ready,
    /// in the order the plan wrote them, while fewer of their provider run
    /// than may at once. Nothing once Stop was asked for.
    pub fn start_ready(&mut self) -> Vec<Start> {
        if self.stopping {
            return Vec::new();
        }
        self.settle();
        let mut starts = Vec::new();
        for index in 0..self.entries.len() {
            if self.entries[index].state != State::Ready {
                continue;
            }
            let entry = &self.entries[index];
            let Some(pick) = entry.route.tries.get(entry.attempt).cloned() else {
                continue;
            };
            if self.running(pick.provider) >= self.at_once(pick.provider) {
                continue;
            }
            let entry = &mut self.entries[index];
            entry.state = State::Running;
            starts.push(Start {
                id: entry.id.clone(),
                pick,
                attempt: entry.attempt,
            });
        }
        starts
    }

    /// Takes how the running task `id` ended. Says whether it was taken:
    /// a task that is not running is told nothing (an end heard twice,
    /// or of a task never started).
    pub fn finished(&mut self, id: &str, outcome: Outcome) -> bool {
        let stopping = self.stopping;
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        if entry.state != State::Running {
            return false;
        }
        entry.state = match outcome {
            Outcome::Done => State::Done,
            Outcome::Failed(why) => {
                entry.failures.push(why.clone());
                // Once Stop is asked for, nothing is tried again.
                if !stopping && entry.attempt + 1 < entry.route.tries.len() {
                    entry.attempt += 1;
                    State::Ready
                } else {
                    State::Failed(why)
                }
            }
            Outcome::Refused(why) => {
                entry.failures.push(why.clone());
                State::Failed(why)
            }
            Outcome::Stopped => State::Stopped,
        };
        self.settle();
        true
    }

    /// Stops the run: what has not started never will, and the ids of
    /// the tasks running are given back, to be stopped. They are over
    /// once [`finished`](Schedule::finished) is told how they ended.
    pub fn stop(&mut self) -> Vec<String> {
        self.stopping = true;
        let mut running = Vec::new();
        for entry in &mut self.entries {
            match entry.state {
                State::Waiting | State::Ready => entry.state = State::Stopped,
                State::Running => running.push(entry.id.clone()),
                _ => {}
            }
        }
        running
    }
}

/// Why a task fails before it starts: no model of its route can be asked.
fn no_model(route: &Route) -> String {
    if route.passed.is_empty() {
        "No model is set for it.".to_string()
    } else {
        let names: Vec<&str> = route.passed.iter().map(|pick| pick.name.as_str()).collect();
        format!(
            "No model can be asked for it: {} not there.",
            names.join(" and ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent::Model,
        orchestration::{
            Slot, Which, Work,
            plan::{Kind, Task},
        },
    };

    fn pick(provider: Provider, id: &str) -> Pick {
        Pick {
            provider,
            id: id.to_string(),
            name: id.to_string(),
            effort: None,
        }
    }

    fn task(id: &str, needs: &[&str], kind: Kind) -> Task {
        Task {
            id: id.to_string(),
            title: id.to_string(),
            todo: format!("Do {id}."),
            needs: needs.iter().map(ToString::to_string).collect(),
            kind,
            files: Vec::new(),
        }
    }

    fn plan(tasks: Vec<Task>) -> Plan {
        let plan = Plan {
            summary: String::new(),
            tasks,
        };
        assert_eq!(plan.check(), Ok(()));
        plan
    }

    /// A route of these models, on Claude Code unless named `local…`.
    fn on(models: &[&str]) -> Route {
        Route {
            tries: models
                .iter()
                .map(|id| {
                    let provider = if id.starts_with("local") {
                        Provider::Ollama
                    } else {
                        Provider::Claude
                    };
                    pick(provider, id)
                })
                .collect(),
            passed: Vec::new(),
        }
    }

    fn started(starts: &[Start]) -> Vec<String> {
        starts
            .iter()
            .map(|start| format!("{}@{}", start.id, start.pick.id))
            .collect()
    }

    fn states(schedule: &Schedule, ids: &[&str]) -> Vec<State> {
        ids.iter()
            .map(|id| schedule.state(id).unwrap().clone())
            .collect()
    }

    #[test]
    fn tasks_start_once_what_they_need_is_done() {
        // look → (login, register) → tests
        let plan = plan(vec![
            task("look", &[], Kind::Look),
            task("login", &["look"], Kind::Simple),
            task("register", &["look"], Kind::Medium),
            task("tests", &["login", "register"], Kind::Hard),
        ]);
        let routes = vec![
            on(&["haiku"]),
            on(&["sonnet"]),
            on(&["sonnet"]),
            on(&["opus"]),
        ];
        let mut schedule = Schedule::with_routes(&plan, routes, 3, 1, 1);
        assert_eq!(
            states(&schedule, &["look", "login"]),
            [State::Ready, State::Waiting]
        );
        assert_eq!(started(&schedule.start_ready()), ["look@haiku"]);
        // Asked again, nothing more can start.
        assert!(schedule.start_ready().is_empty());
        assert!(schedule.finished("look", Outcome::Done));
        // The two that needed it start side by side.
        assert_eq!(
            started(&schedule.start_ready()),
            ["login@sonnet", "register@sonnet"]
        );
        assert_eq!(schedule.running(Provider::Claude), 2);
        schedule.finished("login", Outcome::Done);
        assert!(schedule.start_ready().is_empty());
        assert_eq!(schedule.state("tests"), Some(&State::Waiting));
        schedule.finished("register", Outcome::Done);
        assert_eq!(started(&schedule.start_ready()), ["tests@opus"]);
        assert!(!schedule.is_over());
        schedule.finished("tests", Outcome::Done);
        assert!(schedule.is_over());
    }

    #[test]
    fn no_more_of_a_provider_run_than_may_at_once() {
        let plan = plan(vec![
            task("a", &[], Kind::Simple),
            task("b", &[], Kind::Simple),
            task("c", &[], Kind::Medium),
            task("d", &[], Kind::Medium),
        ]);
        // One of Ollama's at once, one of Claude Code's.
        let routes = vec![
            on(&["local-qwen"]),
            on(&["local-qwen"]),
            on(&["sonnet"]),
            on(&["sonnet"]),
        ];
        let mut schedule = Schedule::with_routes(&plan, routes, 1, 1, 1);
        assert_eq!(
            started(&schedule.start_ready()),
            ["a@local-qwen", "c@sonnet"]
        );
        assert_eq!(states(&schedule, &["b", "d"]), [State::Ready, State::Ready]);
        // A place freed is taken by the next of that provider only.
        schedule.finished("a", Outcome::Done);
        assert_eq!(started(&schedule.start_ready()), ["b@local-qwen"]);
        schedule.finished("c", Outcome::Done);
        assert_eq!(started(&schedule.start_ready()), ["d@sonnet"]);
        // At least one at once, whatever was said.
        let mut least = Schedule::with_routes(&plan, vec![on(&["x"]); 4], 0, 0, 1);
        assert_eq!(least.start_ready().len(), 1);
    }

    #[test]
    fn a_failed_task_is_given_to_its_fallback_once() {
        let plan = plan(vec![
            task("a", &[], Kind::Simple),
            task("b", &["a"], Kind::Medium),
        ]);
        let routes = vec![on(&["local-qwen", "haiku"]), on(&["sonnet", "opus"])];
        let mut schedule = Schedule::with_routes(&plan, routes, 3, 1, 1);
        assert_eq!(started(&schedule.start_ready()), ["a@local-qwen"]);
        schedule.finished("a", Outcome::Failed("It changed nothing.".to_string()));
        assert_eq!(schedule.state("a"), Some(&State::Ready));
        assert_eq!(schedule.model("a").unwrap().id, "haiku");
        let fallback = schedule.start_ready();
        assert_eq!(started(&fallback), ["a@haiku"]);
        assert_eq!(fallback[0].attempt, 1);
        schedule.finished("a", Outcome::Done);
        assert_eq!(schedule.failures("a"), ["It changed nothing."]);
        assert_eq!(started(&schedule.start_ready()), ["b@sonnet"]);
        // The fallback fails too: it fails, with what went wrong last.
        schedule.finished("b", Outcome::Failed("first".to_string()));
        assert_eq!(started(&schedule.start_ready()), ["b@opus"]);
        schedule.finished("b", Outcome::Failed("second".to_string()));
        assert_eq!(
            schedule.state("b"),
            Some(&State::Failed("second".to_string()))
        );
        assert_eq!(schedule.failures("b"), ["first", "second"]);
        assert!(schedule.is_over());
    }

    #[test]
    fn what_needs_a_failed_task_is_skipped_however_far_down() {
        // a → b → c, and d apart.
        let plan = plan(vec![
            task("a", &[], Kind::Medium),
            task("b", &["a"], Kind::Medium),
            task("c", &["b"], Kind::Medium),
            task("d", &[], Kind::Medium),
        ]);
        let mut schedule = Schedule::with_routes(&plan, vec![on(&["sonnet"]); 4], 3, 1, 1);
        assert_eq!(started(&schedule.start_ready()), ["a@sonnet", "d@sonnet"]);
        // No fallback: it fails at once.
        schedule.finished("a", Outcome::Failed("broke".to_string()));
        assert_eq!(
            states(&schedule, &["a", "b", "c", "d"]),
            [
                State::Failed("broke".to_string()),
                State::Skipped("a".to_string()),
                State::Skipped("b".to_string()),
                State::Running,
            ]
        );
        // What does not need it goes on.
        schedule.finished("d", Outcome::Done);
        assert!(schedule.is_over());
    }

    #[test]
    fn a_task_refused_or_stopped_is_not_tried_again() {
        let plan = plan(vec![
            task("a", &[], Kind::Medium),
            task("b", &[], Kind::Medium),
            task("c", &["b"], Kind::Medium),
        ]);
        let mut schedule = Schedule::with_routes(&plan, vec![on(&["sonnet", "opus"]); 3], 3, 1, 1);
        schedule.start_ready();
        schedule.finished("a", Outcome::Refused("Bash was denied.".to_string()));
        assert_eq!(
            schedule.state("a"),
            Some(&State::Failed("Bash was denied.".to_string()))
        );
        schedule.finished("b", Outcome::Stopped);
        assert_eq!(
            states(&schedule, &["b", "c"]),
            [State::Stopped, State::Skipped("b".to_string())]
        );
        assert!(schedule.start_ready().is_empty());
        assert!(schedule.is_over());
    }

    #[test]
    fn a_task_no_model_can_be_asked_for_fails_when_its_turn_comes() {
        let plan = plan(vec![
            task("a", &[], Kind::Simple),
            task("b", &["a"], Kind::Medium),
            task("c", &[], Kind::Medium),
        ]);
        let gone = Route {
            tries: Vec::new(),
            passed: vec![
                pick(Provider::Ollama, "qwen"),
                pick(Provider::Claude, "haiku"),
            ],
        };
        let mut schedule =
            Schedule::with_routes(&plan, vec![gone, on(&["sonnet"]), on(&["sonnet"])], 3, 1, 1);
        assert_eq!(
            schedule.state("a"),
            Some(&State::Failed(
                "No model can be asked for it: qwen and haiku not there.".to_string()
            ))
        );
        assert_eq!(schedule.state("b"), Some(&State::Skipped("a".to_string())));
        assert_eq!(started(&schedule.start_ready()), ["c@sonnet"]);
        let none = Schedule::with_routes(&plan, vec![Route::default(); 3], 3, 1, 1);
        assert_eq!(
            none.state("c"),
            Some(&State::Failed("No model is set for it.".to_string()))
        );
    }

    #[test]
    fn stop_starts_nothing_more() {
        let plan = plan(vec![
            task("a", &[], Kind::Medium),
            task("b", &["a"], Kind::Medium),
            task("c", &[], Kind::Simple),
            task("d", &[], Kind::Simple),
        ]);
        let routes = vec![
            on(&["sonnet", "opus"]),
            on(&["sonnet"]),
            on(&["local-qwen"]),
            on(&["local-qwen"]),
        ];
        let mut schedule = Schedule::with_routes(&plan, routes, 3, 1, 1);
        assert_eq!(
            started(&schedule.start_ready()),
            ["a@sonnet", "c@local-qwen"]
        );
        // The running are given back to be stopped; the rest never start.
        assert_eq!(schedule.stop(), ["a", "c"]);
        assert!(schedule.is_stopping());
        assert_eq!(
            states(&schedule, &["b", "d"]),
            [State::Stopped, State::Stopped]
        );
        assert!(!schedule.is_over());
        // A failure now is not given to the fallback.
        schedule.finished("a", Outcome::Failed("interrupted".to_string()));
        assert_eq!(
            schedule.state("a"),
            Some(&State::Failed("interrupted".to_string()))
        );
        // One that got done before it heard is done.
        schedule.finished("c", Outcome::Done);
        assert!(schedule.start_ready().is_empty());
        assert!(schedule.is_over());
    }

    #[test]
    fn an_end_heard_of_a_task_not_running_is_passed_over() {
        let plan = plan(vec![
            task("a", &[], Kind::Medium),
            task("b", &["a"], Kind::Medium),
        ]);
        let mut schedule = Schedule::with_routes(&plan, vec![on(&["sonnet"]); 2], 3, 1, 1);
        assert!(!schedule.finished("a", Outcome::Done), "not started yet");
        assert!(!schedule.finished("nobody", Outcome::Done));
        schedule.start_ready();
        assert!(schedule.finished("a", Outcome::Done));
        assert!(!schedule.finished("a", Outcome::Failed("late".to_string())));
        assert_eq!(schedule.state("a"), Some(&State::Done));
    }

    #[test]
    fn tasks_are_routed_by_the_setup_and_their_own_choice() {
        let claude: Vec<Model> = ["opus", "sonnet", "haiku", "fable"]
            .iter()
            .map(|id| Model {
                provider: Provider::Claude,
                id: id.to_string(),
                name: id.to_string(),
                note: String::new(),
                resolved: String::new(),
                more: false,
                efforts: Vec::new(),
            })
            .collect();
        let plan = plan(vec![
            task("a", &[], Kind::Simple),
            task("b", &[], Kind::Hard),
            task("c", &[], Kind::Look),
        ]);
        let mut setup = Setup::default();
        setup.set_at_once(Provider::Claude, 2);
        let ollama = pick(Provider::Ollama, "qwen3.6:latest");
        setup.set(Work::Simple, Which::Default, Slot::Model(ollama));
        setup.set(
            Work::Simple,
            Which::Fallback,
            Slot::Model(Pick::of(&claude[2])),
        );
        setup.set(
            Work::Hard,
            Which::Default,
            Slot::Model(Pick::of(&claude[0])),
        );
        setup.set(
            Work::Look,
            Which::Default,
            Slot::Model(Pick::of(&claude[2])),
        );
        let chosen = HashMap::from([("b".to_string(), pick(Provider::Claude, "fable"))]);
        let mut schedule = Schedule::new(
            &plan,
            &setup,
            &chosen,
            Offered::Known(&claude),
            Offered::Absent,
            Offered::Absent,
        );
        // Ollama is not running, so its model is passed over: the simple
        // task goes to its fallback.
        let a = schedule.route("a").unwrap();
        assert_eq!(a.tries, [Pick::of(&claude[2])]);
        assert_eq!(a.passed.len(), 1);
        // The hard task's own choice, and no fallback, as none was set.
        let b = schedule.route("b").unwrap();
        assert_eq!(b.tries, [pick(Provider::Claude, "fable")]);
        // The look task has no fallback set.
        assert_eq!(schedule.route("c").unwrap().tries.len(), 1);
        // Two of Claude Code's at once, as set.
        assert_eq!(started(&schedule.start_ready()), ["a@haiku", "b@fable"]);
        assert_eq!(schedule.state("c"), Some(&State::Ready));
    }
}
