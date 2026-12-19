//! Which model a piece of work gets, and which takes it if that one
//! fails: the one place that says so. A task's own choice (made on the
//! plan card) comes first, else the default of its kind; then the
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

/// Whether the two picks are the same model.
fn same(one: &Pick, other: &Pick) -> bool {
    one.provider == other.provider && one.id == other.id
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
) -> Route {
    let first = match chosen {
        Some(pick) => Some(pick.clone()),
        None => setup.resolve(work, Which::Default, claude, ollama),
    };
    let then = setup.resolve(work, Which::Fallback, claude, ollama);
    let mut route = Route::default();
    for pick in [first, then].into_iter().flatten() {
        let known = route
            .tries
            .iter()
            .chain(&route.passed)
            .any(|other| same(other, &pick));
        if known {
            continue;
        }
        if is_offered(&pick, claude, ollama) == Some(false) {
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

    #[test]
    fn the_default_then_the_fallback() {
        let setup = Setup::default();
        let (claude, ollama) = (claude(), ollama());
        let (claude, ollama) = (Offered::Known(&claude), Offered::Known(&ollama));
        let simple = route(&setup, Work::Simple, None, claude, ollama);
        assert_eq!(names(&simple.tries), ["qwen3.6", "Haiku 5.5"]);
        assert!(simple.passed.is_empty());
        assert_eq!(simple.first().unwrap().provider, Provider::Ollama);
        // The planner and the integrator are routed the same way.
        let planner = route(&setup, Work::Planner, None, claude, ollama);
        assert_eq!(names(&planner.tries), ["Opus 5.5", "Sonnet 5.5"]);
        // Hard work has no fallback as Norma starts.
        let hard = route(&setup, Work::Hard, None, claude, ollama);
        assert_eq!(names(&hard.tries), ["Opus 5.5"]);
    }

    #[test]
    fn a_tasks_own_choice_comes_first_and_its_kinds_fallback_after() {
        let setup = Setup::default();
        let (claude, ollama) = (claude(), ollama());
        let fable = Pick::of(&claude[1]);
        let medium = route(
            &setup,
            Work::Medium,
            Some(&fable),
            Offered::Known(&claude),
            Offered::Known(&ollama),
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
        );
        assert_eq!(names(&again.tries), ["Opus 5.5"]);
    }

    #[test]
    fn a_model_that_cant_be_asked_is_passed_over_at_once() {
        let mut setup = Setup::default();
        let (claude, ollama) = (claude(), ollama());
        let gone = Pick {
            provider: Provider::Ollama,
            id: "gone:1b".to_string(),
            name: "gone".to_string(),
        };
        setup.set(Work::Simple, Which::Default, Slot::Model(gone));
        let simple = route(
            &setup,
            Work::Simple,
            None,
            Offered::Known(&claude),
            Offered::Known(&ollama),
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
        );
        assert_eq!(names(&without.tries), ["Haiku 5.5"]);
        assert_eq!(names(&without.passed), ["gone"]);
        // Neither there: nothing can do it.
        let nothing = route(&setup, Work::Simple, None, Offered::Absent, Offered::Absent);
        assert!(!nothing.can_run());
        assert_eq!(names(&nothing.passed), ["gone", "Haiku"]);
    }

    #[test]
    fn a_model_not_known_yet_is_kept() {
        let setup = Setup::default();
        let look = route(&setup, Work::Look, None, Offered::Unknown, Offered::Unknown);
        assert_eq!(names(&look.tries), ["Haiku", "Sonnet"]);
        // None set as the fallback leaves the default alone.
        let mut alone = Setup::default();
        alone.set(Work::Look, Which::Fallback, Slot::Nothing);
        let look = route(&alone, Work::Look, None, Offered::Unknown, Offered::Unknown);
        assert_eq!(names(&look.tries), ["Haiku"]);
    }
}
