//! Which model a piece of work gets, and which takes it if that one
//! fails: the one place that says so. A task's own choice (made on the
//! plan card) comes first (passed over for the default where it can't be
//! asked), else the default of its kind; then the
//! fallback of its kind. A model that can't be asked now (its provider is
//! not there, or no longer offers it) is passed over at once, so the
//! fallback does the work from the start. Knows nothing about the UI.

use super::{Offered, Pick, Setup, Which, Work, is_offered};

/// The models to ask for a piece of work, in order, and those passed
/// over.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Route {
    /// What is asked first, then what takes the work if that fails: at
    /// most two, each once. Empty when no model can be asked.
    pub tries: Vec<Pick>,
    /// The models that would have been asked but can't be now, in the
    /// order they would have been: to say why the work went elsewhere.
    pub passed: Vec<Pick>,
}

impl Route {
    /// Whether any model can be asked.
    pub fn can_run(&self) -> bool {
        !self.tries.is_empty()
    }

    /// The model asked first.
    pub fn first(&self) -> Option<&Pick> {
        self.tries.first()
    }
}

/// Whether the two picks are the same model, whatever their effort.
fn same(one: &Pick, other: &Pick) -> bool {
    one.same_model(other)
}

/// The models to ask for `work`: `chosen` (the task's own choice) or the
/// default of its kind, then the fallback of its kind, as the setup has
/// them with the models offered now. A model whose provider's models are
/// not known yet is kept: asking it is how that is found out.
pub fn route(
    setup: &Setup,
    work: Work,
    chosen: Option<&Pick>,
    claude: Offered,
    ollama: Offered,
    codex: Offered,
) -> Route {
    let mut route = Route::default();
    // A choice that can't be asked is passed over for the default, as a
    // planner of Claude Code's is where Claude Code is not set up.
    let chosen = match chosen {
        Some(pick) if is_offered(pick, claude, ollama, codex) == Some(false) => {
            route.passed.push(pick.clone());
            None
        }
        chosen => chosen,
    };
    let default = setup.resolve(work, Which::Default);
    let first = match chosen {
        // A choice that says no effort, of the default's model (the
        // conversation's planner, named by its id alone), thinks as the
        // default was set to.
        Some(pick)
            if pick.effort.is_none()
                && default
                    .as_ref()
                    .is_some_and(|default| default.same_model(pick)) =>
        {
            default
        }
        Some(pick) => Some(pick.clone()),
        None => default,
    };
    let then = setup.resolve(work, Which::Fallback);
    for pick in [first, then].into_iter().flatten() {
        let known = route
            .tries
            .iter()
            .chain(&route.passed)
            .any(|other| same(other, &pick));
        if known {
            continue;
        }
        if is_offered(&pick, claude, ollama, codex) == Some(false) {
            route.passed.push(pick);
        } else {
            route.tries.push(pick);
        }
    }
    route
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent::{Model, Provider},
        orchestration::Slot,
    };

    fn model(provider: Provider, id: &str, name: &str) -> Model {
        Model {
            provider,
            id: id.to_string(),
            name: name.to_string(),
            note: String::new(),
            resolved: String::new(),
            more: false,
            efforts: Vec::new(),
        }
    }

    fn claude() -> Vec<Model> {
        vec![
            model(Provider::Claude, "opus", "Opus 5.5"),
            model(Provider::Claude, "fable", "Fable 5.2"),
            model(Provider::Claude, "sonnet", "Sonnet 5.5"),
            model(Provider::Claude, "haiku", "Haiku 5.5"),
        ]
    }

    fn ollama() -> Vec<Model> {
        vec![model(Provider::Ollama, "qwen3.6:latest", "qwen3.6")]
    }

    fn names(picks: &[Pick]) -> Vec<&str> {
        picks.iter().map(|pick| pick.name.as_str()).collect()
    }

    /// A setup with a model in each place (every place starts with
    /// none): Claude Code's, and Ollama's for simple work.
    fn set_up() -> Setup {
        let (claude, ollama) = (claude(), ollama());
        let [opus, _, sonnet, haiku] = [0, 1, 2, 3].map(|at| Some(Pick::of(&claude[at])));
        let qwen = Some(Pick::of(&ollama[0]));
        let mut setup = Setup::default();
        for (work, default, fallback) in [
            (Work::Planner, &opus, &sonnet),
            (Work::Simple, &qwen, &haiku),
            (Work::Look, &haiku, &sonnet),
            (Work::Medium, &sonnet, &opus),
            (Work::Hard, &opus, &None),
            (Work::Integrator, &opus, &sonnet),
            (Work::Review, &opus, &sonnet),
        ] {
            for (which, pick) in [(Which::Default, default), (Which::Fallback, fallback)] {
                if let Some(pick) = pick {
                    setup.set(work, which, Slot::Model(pick.clone()));
                }
            }
        }
        setup
    }

    #[test]
    fn a_setup_never_touched_asks_only_what_was_chosen() {
        let setup = Setup::default();
        let (claude, ollama) = (claude(), ollama());
        let (claude, ollama) = (Offered::Known(&claude), Offered::Known(&ollama));
        let none = route(&setup, Work::Medium, None, claude, ollama, Offered::Absent);
        assert!(!none.can_run());
        assert!(none.passed.is_empty());
        // The conversation's planner is still asked.
        let opus = Pick::of(&self::claude()[0]);
        let planner = route(
            &setup,
            Work::Planner,
            Some(&opus),
            claude,
            ollama,
            Offered::Absent,
        );
        assert_eq!(names(&planner.tries), ["Opus 5.5"]);
    }

    #[test]
    fn the_default_then_the_fallback() {
        let setup = set_up();
        let (claude, ollama) = (claude(), ollama());
        let (claude, ollama) = (Offered::Known(&claude), Offered::Known(&ollama));
        let simple = route(&setup, Work::Simple, None, claude, ollama, Offered::Absent);
        assert_eq!(names(&simple.tries), ["qwen3.6", "Haiku 5.5"]);
        assert!(simple.passed.is_empty());
        assert_eq!(simple.first().unwrap().provider, Provider::Ollama);
        // The planner and the integrator are routed the same way.
        let planner = route(&setup, Work::Planner, None, claude, ollama, Offered::Absent);
        assert_eq!(names(&planner.tries), ["Opus 5.5", "Sonnet 5.5"]);
        // Hard work has no fallback here.
        let hard = route(&setup, Work::Hard, None, claude, ollama, Offered::Absent);
        assert_eq!(names(&hard.tries), ["Opus 5.5"]);
    }

    #[test]
    fn a_tasks_own_choice_comes_first_and_its_kinds_fallback_after() {
        let setup = set_up();
        let (claude, ollama) = (claude(), ollama());
        let fable = Pick::of(&claude[1]);
        let medium = route(
            &setup,
            Work::Medium,
            Some(&fable),
            Offered::Known(&claude),
            Offered::Known(&ollama),
            Offered::Absent,
        );
        assert_eq!(names(&medium.tries), ["Fable 5.2", "Opus 5.5"]);
        // Chosen as its own fallback, it is asked once.
        let opus = Pick::of(&claude[0]);
        let again = route(
            &setup,
            Work::Medium,
            Some(&opus),
            Offered::Known(&claude),
            Offered::Known(&ollama),
            Offered::Absent,
        );
        assert_eq!(names(&again.tries), ["Opus 5.5"]);
    }

    #[test]
    fn a_model_that_cant_be_asked_is_passed_over_at_once() {
        let mut setup = set_up();
        let (claude, ollama) = (claude(), ollama());
        let gone = Pick {
            provider: Provider::Ollama,
            id: "gone:1b".to_string(),
            name: "gone".to_string(),
            effort: None,
        };
        setup.set(Work::Simple, Which::Default, Slot::Model(gone));
        let simple = route(
            &setup,
            Work::Simple,
            None,
            Offered::Known(&claude),
            Offered::Known(&ollama),
            Offered::Absent,
        );
        assert_eq!(names(&simple.tries), ["Haiku 5.5"]);
        assert_eq!(names(&simple.passed), ["gone"]);
        // Ollama not running: its first model is none, so the fallback
        // does the simple work from the start.
        let without = route(
            &setup,
            Work::Simple,
            None,
            Offered::Known(&claude),
            Offered::Absent,
            Offered::Absent,
        );
        assert_eq!(names(&without.tries), ["Haiku 5.5"]);
        assert_eq!(names(&without.passed), ["gone"]);
        // Neither there: nothing can do it.
        let nothing = route(
            &setup,
            Work::Simple,
            None,
            Offered::Absent,
            Offered::Absent,
            Offered::Absent,
        );
        assert!(!nothing.can_run());
        assert_eq!(names(&nothing.passed), ["gone", "Haiku 5.5"]);
    }

    #[test]
    fn a_model_of_codexs_is_asked_where_codex_offers_it() {
        let codex = vec![model(Provider::Codex, "gpt-6", "GPT-6")];
        let (claude, ollama) = (claude(), ollama());
        let mut setup = set_up();
        setup.set(
            Work::Medium,
            Which::Default,
            Slot::Model(Pick::of(&codex[0])),
        );
        let route_with = |codex: Offered| {
            route(
                &setup,
                Work::Medium,
                None,
                Offered::Known(&claude),
                Offered::Known(&ollama),
                codex,
            )
        };
        // Offered: asked first, the kind's fallback after.
        let offered = route_with(Offered::Known(&codex));
        assert_eq!(names(&offered.tries), ["GPT-6", "Opus 5.5"]);
        // Not known yet: kept, asking is how that is found out.
        assert_eq!(
            names(&route_with(Offered::Unknown).tries),
            ["GPT-6", "Opus 5.5"]
        );
        // Not there, or no longer offering it: passed over at once.
        let absent = route_with(Offered::Absent);
        assert_eq!(names(&absent.tries), ["Opus 5.5"]);
        assert_eq!(names(&absent.passed), ["GPT-6"]);
        let gone = route_with(Offered::Known(&[]));
        assert_eq!(names(&gone.passed), ["GPT-6"]);
    }

    #[test]
    fn a_model_not_known_yet_is_kept() {
        let setup = set_up();
        let look = route(
            &setup,
            Work::Look,
            None,
            Offered::Unknown,
            Offered::Unknown,
            Offered::Absent,
        );
        assert_eq!(names(&look.tries), ["Haiku 5.5", "Sonnet 5.5"]);
        // None set as the fallback leaves the default alone.
        let mut alone = set_up();
        alone.set(Work::Look, Which::Fallback, Slot::Nothing);
        let look = route(
            &alone,
            Work::Look,
            None,
            Offered::Unknown,
            Offered::Unknown,
            Offered::Absent,
        );
        assert_eq!(names(&look.tries), ["Haiku 5.5"]);
    }

    #[test]
    fn a_choice_that_cant_be_asked_gives_way_to_the_default() {
        let codex = vec![
            model(Provider::Codex, "gpt-6", "GPT-6"),
            model(Provider::Codex, "gpt-5", "GPT-5"),
        ];
        let mut setup = Setup::default();
        setup.set(
            Work::Planner,
            Which::Default,
            Slot::Model(Pick::of(&codex[0])),
        );
        setup.set(
            Work::Planner,
            Which::Fallback,
            Slot::Model(Pick::of(&codex[1])),
        );
        // The conversation's model of Claude Code's plans, but Claude
        // Code is not set up: Codex's models plan as the setup has them.
        let opus = Pick::of(&claude()[0]);
        let planner = route(
            &setup,
            Work::Planner,
            Some(&opus),
            Offered::Missing,
            Offered::Missing,
            Offered::Known(&codex),
        );
        assert_eq!(names(&planner.tries), ["GPT-6", "GPT-5"]);
        assert_eq!(names(&planner.passed), ["Opus 5.5"]);
    }

    #[test]
    fn an_effort_goes_with_its_model_and_never_makes_another() {
        let (claude, ollama) = (claude(), ollama());
        let (claude, ollama) = (Offered::Known(&claude), Offered::Known(&ollama));
        let high = |id: &str, name: &str| {
            Pick {
                provider: Provider::Claude,
                id: id.to_string(),
                name: name.to_string(),
                effort: None,
            }
            .with_effort(Some("high".to_string()))
        };
        let mut setup = set_up();
        setup.set(
            Work::Planner,
            Which::Default,
            Slot::Model(high("opus", "Opus 5.5")),
        );
        // The conversation's planner names its model alone: it thinks as
        // the place was set to.
        let named = Pick {
            provider: Provider::Claude,
            id: "opus".to_string(),
            name: "opus".to_string(),
            effort: None,
        };
        let planner = route(
            &setup,
            Work::Planner,
            Some(&named),
            claude,
            ollama,
            Offered::Absent,
        );
        assert_eq!(planner.tries[0], high("opus", "Opus 5.5"));
        assert_eq!(names(&planner.tries), ["Opus 5.5", "Sonnet 5.5"]);
        // Another model chosen keeps its own.
        let sonnet = route(
            &setup,
            Work::Planner,
            Some(&Pick::of(&self::claude()[2])),
            claude,
            ollama,
            Offered::Absent,
        );
        assert_eq!(sonnet.tries[0].effort, None);
        // The same model as the fallback, at another effort, is asked
        // once.
        setup.set(
            Work::Planner,
            Which::Fallback,
            Slot::Model(Pick::of(&self::claude()[0])),
        );
        let once = route(&setup, Work::Planner, None, claude, ollama, Offered::Absent);
        assert_eq!(once.tries, [high("opus", "Opus 5.5")]);
    }
}
