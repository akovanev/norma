//! A plan: what the user asked for, split by the planner into tasks, each
//! with what it needs done first and how hard it is. Read from the
//! planner's answer loosely, since a model writes JSON its own way (in a
//! fenced block or not, with words around it, with names for the fields
//! of its own choosing), and refused, with why, where it makes no sense:
//! no tasks, too many, two with one id, a task that needs one not in the
//! plan, or tasks that need each other. Knows nothing about the UI.
//!
//! The planner is asked for this ([`prompt`]):
//!
//! ```json
//! {
//!   "summary": "Login and registration, with tests.",
//!   "tasks": [
//!     {
//!       "id": "login",
//!       "title": "Login form",
//!       "task": "Add a login form to src/ui/login.tsx …",
//!       "needs": [],
//!       "kind": "simple",
//!       "files": ["src/ui/login.tsx"]
//!     }
//!   ]
//! }
//! ```
//!
//! Whatever the text, an answer, not a panic: it is read as it comes.

use std::fmt;

use serde_json::Value;

use super::Work;

/// The most tasks a plan may have.
pub const MOST_TASKS: usize = 12;
/// The longest a task's title is kept, in characters; what is longer is
/// cut, with an ellipsis.
pub const LONGEST_TITLE: usize = 80;
/// The longest a summary is kept, in characters.
pub const LONGEST_SUMMARY: usize = 400;
/// How many places in an answer a plan is looked for at, at most, where
/// it is not in a fenced block: each `{` or `[`, from the start.
const MOST_TRIES: usize = 64;

/// How hard a task is, as the planner says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Small and plain: a local model can do it.
    Simple,
    /// It only reads, to find something out; it changes nothing.
    Look,
    Medium,
    Hard,
}

impl Kind {
    /// The kind of work it is, which says which model does it.
    pub fn work(self) -> Work {
        match self {
            Kind::Simple => Work::Simple,
            Kind::Look => Work::Look,
            Kind::Medium => Work::Medium,
            Kind::Hard => Work::Hard,
        }
    }

    /// What names it in a plan.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Simple => "simple",
            Kind::Look => "look",
            Kind::Medium => "medium",
            Kind::Hard => "hard",
        }
    }

    /// The kind a word names, loosely: `easy` is simple, `research` is
    /// looking. `None` for a word that names none.
    fn of_word(word: &str) -> Option<Kind> {
        let word = word.trim().to_lowercase().replace(['_', ' '], "-");
        Some(match word.as_str() {
            "simple" | "easy" | "trivial" | "small" | "low" | "basic" => Kind::Simple,
            "look" | "looking" | "read" | "read-only" | "readonly" | "research" | "explore"
            | "investigate" | "analysis" | "analyse" | "analyze" => Kind::Look,
            "medium" | "moderate" | "normal" | "mid" | "intermediate" => Kind::Medium,
            "hard" | "complex" | "difficult" | "high" | "large" | "tricky" => Kind::Hard,
            _ => return None,
        })
    }
}

/// A task of a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Names it in the plan: what other tasks say they need.
    pub id: String,
    /// A few words, to list it by.
    pub title: String,
    /// What to do, in full: what its worker is told.
    pub todo: String,
    /// The ids of the tasks that are to be done before it, each once.
    pub needs: Vec<String>,
    pub kind: Kind,
    /// The files it expects to touch, as the planner wrote them: to show,
    /// and to warn where two tasks that may run at once name the same.
    pub files: Vec<String>,
}

/// A plan the planner made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// What the planner said of the plan as a whole; may be empty.
    pub summary: String,
    /// In the order the planner wrote them, never empty, at most
    /// [`MOST_TASKS`].
    pub tasks: Vec<Task>,
}

/// Why an answer is not a plan that can be run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// No plan could be found in it.
    NoPlan,
    /// A plan with no tasks.
    NoTasks,
    /// More tasks than [`MOST_TASKS`]: how many.
    TooMany(usize),
    /// The task at this place (counted from 1) says nothing of what to
    /// do.
    NothingToDo(usize),
    /// Two tasks have this id.
    SameId(String),
    /// A task needs one that is not in the plan.
    UnknownNeed { task: String, need: String },
    /// A task needs itself.
    NeedsItself(String),
    /// Tasks that need each other, in a ring: each needs the next, and
    /// the last the first.
    Ring(Vec<String>),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NoPlan => write!(f, "The planner's answer has no plan in it."),
            Refusal::NoTasks => write!(f, "The plan has no tasks."),
            Refusal::TooMany(count) => write!(
                f,
                "The plan has {count} tasks; at most {MOST_TASKS} can be run."
            ),
            Refusal::NothingToDo(place) => {
                write!(f, "Task {place} of the plan says nothing of what to do.")
            }
            Refusal::SameId(id) => write!(f, "Two tasks of the plan are called “{id}”."),
            Refusal::UnknownNeed { task, need } => {
                write!(f, "Task “{task}” needs “{need}”, which is not in the plan.")
            }
            Refusal::NeedsItself(task) => write!(f, "Task “{task}” needs itself."),
            Refusal::Ring(ids) => {
                let mut ring = ids.clone();
                ring.extend(ids.first().cloned());
                let ring: Vec<String> = ring.iter().map(|id| format!("“{id}”")).collect();
                write!(f, "Tasks need each other: {}.", ring.join(" → "))
            }
        }
    }
}

impl std::error::Error for Refusal {}

/// What the planner is told of the shape of its answer, after the
/// request.
const FORMAT: &str = r#"Split the request above into tasks that other agents will do, side by side where they can. Look at the code first, as much as you need; change nothing.

Each task is done by an agent of its own, in a copy of the folder as it is now, that sees nothing of the other tasks but what the tasks it needs have changed. So say in each task everything its agent must know: which files, what to change, how to tell it is done. Make a task need another only when it builds on what that one changes. Give each task the kind that fits it:
- "simple": a small, plain change a small local model can make;
- "look": reading only, to find something out for the tasks after it; it changes nothing;
- "medium": a change that needs some thought;
- "hard": design, or the tricky parts.

At most 12 tasks. "needs" lists the ids of the tasks to be done first. Answer with the plan alone, as JSON in a ```json block, in this shape:

```json
{
  "summary": "One or two sentences on the plan as a whole.",
  "tasks": [
    {
      "id": "find-helpers",
      "title": "A few words",
      "task": "Everything its agent is to do, in full.",
      "needs": [],
      "kind": "look",
      "files": []
    },
    {
      "id": "add-form",
      "title": "A few words",
      "task": "Everything its agent is to do, in full.",
      "needs": ["find-helpers"],
      "kind": "simple",
      "files": ["the files it expects to change"]
    }
  ]
}
```"#;

/// What the planner is asked, for `request`.
pub fn prompt(request: &str) -> String {
    format!("{}\n\n---\n\n{FORMAT}", request.trim())
}

/// The plan in a planner's `answer`, or why there is none that can be
/// run. The plan is looked for in the last fenced block that holds one,
/// then in the answer as it is, then at each `{` or `[` from the start.
pub fn read(answer: &str) -> Result<Plan, Refusal> {
    let value = find(answer).ok_or(Refusal::NoPlan)?;
    let plan = from_value(&value)?;
    plan.check()?;
    Ok(plan)
}

/// The JSON in `answer` that looks like a plan.
fn find(answer: &str) -> Option<Value> {
    let parsed = |text: &str| serde_json::from_str::<Value>(text.trim()).ok();
    if let Some(value) = fences(answer)
        .into_iter()
        .rev()
        .filter_map(parsed)
        .find(looks_like_plan)
    {
        return Some(value);
    }
    if let Some(value) = parsed(answer).filter(looks_like_plan) {
        return Some(value);
    }
    answer
        .char_indices()
        .filter(|(_, letter)| matches!(letter, '{' | '['))
        .take(MOST_TRIES)
        .find_map(|(at, _)| {
            // The first value from there, whatever follows it.
            serde_json::Deserializer::from_str(&answer[at..])
                .into_iter::<Value>()
                .next()?
                .ok()
                .filter(looks_like_plan)
        })
}

/// What is inside each fenced block of `text`, in order; one that is not
/// closed runs to the end.
pub(crate) fn fences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut open: Option<(usize, &str)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let fence = if trimmed.starts_with("```") {
            Some("```")
        } else if trimmed.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        match (open, fence) {
            (None, Some(mark)) => open = Some((at + line.len(), mark)),
            (Some((start, mark)), Some(this)) if this == mark && trimmed.trim() == mark => {
                found.push(&text[start..at]);
                open = None;
            }
            _ => {}
        }
        at += line.len();
    }
    if let Some((start, _)) = open {
        found.push(&text[start.min(text.len())..]);
    }
    found
}

/// The list of tasks in `value`, wherever a plan keeps it: under
/// `tasks` (or `plan`, or `plan.tasks`), or `value` itself.
fn tasks_of(value: &Value) -> Option<&Vec<Value>> {
    match value {
        Value::Array(tasks) => Some(tasks),
        Value::Object(fields) => {
            for key in ["tasks", "plan", "steps", "subtasks"] {
                match fields.get(key) {
                    Some(Value::Array(tasks)) => return Some(tasks),
                    Some(inner @ Value::Object(_)) => {
                        if let Some(tasks) = tasks_of(inner) {
                            return Some(tasks);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        _ => None,
    }
}

/// Whether `value` is shaped as a plan: a list of tasks that are each an
/// object, kept where a plan keeps it.
fn looks_like_plan(value: &Value) -> bool {
    tasks_of(value).is_some_and(|tasks| tasks.iter().all(Value::is_object))
}

/// The first of `keys` that `fields` has as text (or a number), trimmed,
/// and not empty.
pub(crate) fn text_of(fields: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| match fields.get(*key)? {
        Value::String(text) => Some(text.trim().to_string()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

/// The first of `keys` that `fields` has as a list of texts (or one
/// text), each trimmed, empty ones left out.
pub(crate) fn texts_of(fields: &serde_json::Map<String, Value>, keys: &[&str]) -> Vec<String> {
    let one = |value: &Value| match value {
        Value::String(text) => Some(text.trim().to_string()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    };
    let Some(value) = keys.iter().find_map(|key| fields.get(*key)) else {
        return Vec::new();
    };
    match value {
        Value::Array(items) => items.iter().filter_map(one).collect(),
        other => one(other).into_iter().collect(),
    }
}

/// `text` cut to `most` characters, with an ellipsis where it was cut.
pub(crate) fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let mut kept: String = text.chars().take(most.saturating_sub(1)).collect();
    kept.truncate(kept.trim_end().len());
    kept.push('…');
    kept
}

/// The plan in `value`, read loosely; refused only where a task says
/// nothing of what to do, or there are none or too many.
fn from_value(value: &Value) -> Result<Plan, Refusal> {
    let tasks = tasks_of(value).ok_or(Refusal::NoPlan)?;
    if tasks.is_empty() {
        return Err(Refusal::NoTasks);
    }
    if tasks.len() > MOST_TASKS {
        return Err(Refusal::TooMany(tasks.len()));
    }
    let summary = match value {
        Value::Object(fields) => text_of(fields, &["summary", "overview", "goal", "description"])
            .map(|summary| cut(&summary, LONGEST_SUMMARY))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let mut read = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let Value::Object(fields) = task else {
            return Err(Refusal::NoPlan);
        };
        let place = index + 1;
        let todo = text_of(
            fields,
            &[
                "task",
                "todo",
                "prompt",
                "instructions",
                "details",
                "description",
            ],
        );
        let title = text_of(fields, &["title", "name", "summary"]);
        let (title, todo) = match (title, todo) {
            (Some(title), Some(todo)) => (title, todo),
            (Some(title), None) => (title.clone(), title),
            (None, Some(todo)) => (todo.lines().next().unwrap_or_default().to_string(), todo),
            (None, None) => return Err(Refusal::NothingToDo(place)),
        };
        let id = text_of(fields, &["id", "key", "name"]).unwrap_or_else(|| place.to_string());
        let mut needs: Vec<String> = Vec::new();
        for need in texts_of(
            fields,
            &[
                "needs",
                "depends_on",
                "dependsOn",
                "dependencies",
                "depends",
                "after",
                "requires",
            ],
        ) {
            if !needs.contains(&need) {
                needs.push(need);
            }
        }
        let kind = text_of(
            fields,
            &["kind", "difficulty", "complexity", "level", "type"],
        )
        .and_then(|word| Kind::of_word(&word))
        // A task said to be of no kind known is taken as in the
        // middle: neither handed to a small model nor to the dearest.
        .unwrap_or(Kind::Medium);
        let mut files: Vec<String> = Vec::new();
        for file in texts_of(fields, &["files", "paths", "file", "touches"]) {
            if !files.contains(&file) {
                files.push(file);
            }
        }
        read.push(Task {
            id,
            title: cut(&title, LONGEST_TITLE),
            todo,
            needs,
            kind,
            files,
        });
    }
    Ok(Plan {
        summary,
        tasks: read,
    })
}

impl Plan {
    /// The task called `id`.
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }

    fn place_of(&self, id: &str) -> Option<usize> {
        self.tasks.iter().position(|task| task.id == id)
    }

    /// Why the plan can't be run, if it can't.
    pub fn check(&self) -> Result<(), Refusal> {
        if self.tasks.is_empty() {
            return Err(Refusal::NoTasks);
        }
        if self.tasks.len() > MOST_TASKS {
            return Err(Refusal::TooMany(self.tasks.len()));
        }
        for (index, task) in self.tasks.iter().enumerate() {
            if self.tasks[..index].iter().any(|other| other.id == task.id) {
                return Err(Refusal::SameId(task.id.clone()));
            }
        }
        for task in &self.tasks {
            for need in &task.needs {
                if *need == task.id {
                    return Err(Refusal::NeedsItself(task.id.clone()));
                }
                if self.task(need).is_none() {
                    return Err(Refusal::UnknownNeed {
                        task: task.id.clone(),
                        need: need.clone(),
                    });
                }
            }
        }
        if let Some(ring) = self.ring() {
            return Err(Refusal::Ring(ring));
        }
        Ok(())
    }

    /// Tasks that need each other, if any do: the first ring found, from
    /// the task of it written first.
    fn ring(&self) -> Option<Vec<String>> {
        #[derive(Clone, Copy, PartialEq)]
        enum Mark {
            Unseen,
            OnPath,
            Done,
        }
        let mut marks = vec![Mark::Unseen; self.tasks.len()];
        for start in 0..self.tasks.len() {
            if marks[start] != Mark::Unseen {
                continue;
            }
            // Walked by hand, not by recursion: each place on the path and
            // how many of its needs were looked at.
            let mut path: Vec<(usize, usize)> = vec![(start, 0)];
            marks[start] = Mark::OnPath;
            while let Some(&mut (at, ref mut next)) = path.last_mut() {
                let needs = &self.tasks[at].needs;
                if *next == needs.len() {
                    marks[at] = Mark::Done;
                    path.pop();
                    continue;
                }
                let need = &needs[*next];
                *next += 1;
                let Some(to) = self.place_of(need) else {
                    continue;
                };
                match marks[to] {
                    Mark::Done => {}
                    Mark::Unseen => {
                        marks[to] = Mark::OnPath;
                        path.push((to, 0));
                    }
                    Mark::OnPath => {
                        let from = path.iter().position(|(place, _)| *place == to)?;
                        let mut ring: Vec<String> = path[from..]
                            .iter()
                            .map(|(place, _)| self.tasks[*place].id.clone())
                            .collect();
                        // Begin it at the task of it written first.
                        let first = ring
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, id)| self.place_of(id))
                            .map_or(0, |(index, _)| index);
                        ring.rotate_left(first);
                        return Some(ring);
                    }
                }
            }
        }
        None
    }

    /// The tasks in an order they can be done in, one after another:
    /// each after all it needs, otherwise as written. Of a plan that
    /// [`check`](Plan::check)s.
    pub fn order(&self) -> Vec<&Task> {
        let mut done: Vec<bool> = vec![false; self.tasks.len()];
        let mut order = Vec::new();
        while order.len() < self.tasks.len() {
            let ready = self.tasks.iter().enumerate().find(|(index, task)| {
                !done[*index]
                    && task
                        .needs
                        .iter()
                        .all(|need| self.place_of(need).is_none_or(|place| done[place]))
            });
            let Some((index, task)) = ready else {
                // A ring: what is left, as written.
                order.extend(
                    self.tasks
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| !done[*index])
                        .map(|(_, task)| task),
                );
                break;
            };
            done[index] = true;
            order.push(task);
        }
        order
    }

    /// Whether the task `from` needs `to`, itself or through others.
    pub fn depends_on(&self, from: &str, to: &str) -> bool {
        let mut seen: Vec<&str> = Vec::new();
        let mut left: Vec<&str> = vec![from];
        while let Some(at) = left.pop() {
            let Some(task) = self.task(at) else {
                continue;
            };
            for need in &task.needs {
                if need == to {
                    return true;
                }
                if !seen.contains(&need.as_str()) {
                    seen.push(need);
                    left.push(need);
                }
            }
        }
        false
    }

    /// The files named by more than one task of those that may run at
    /// once (neither needs the other), each with the ids of those tasks,
    /// in the order first named.
    pub fn shared_files(&self) -> Vec<(String, Vec<String>)> {
        let mut shared: Vec<(String, Vec<String>)> = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            for other in &self.tasks[index + 1..] {
                if self.depends_on(&task.id, &other.id) || self.depends_on(&other.id, &task.id) {
                    continue;
                }
                for file in task.files.iter().filter(|file| other.files.contains(file)) {
                    let at = match shared.iter().position(|(name, _)| name == file) {
                        Some(at) => at,
                        None => {
                            shared.push((file.clone(), Vec::new()));
                            shared.len() - 1
                        }
                    };
                    for id in [&task.id, &other.id] {
                        if !shared[at].1.contains(id) {
                            shared[at].1.push(id.clone());
                        }
                    }
                }
            }
        }
        shared
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer as a planner writes one: words, then the plan in a
    /// fenced block, with letters of several bytes.
    const ANSWER: &str = r#"I looked at `src/auth/` first. Here is the plan — «вход» and «регистрация» 🙂:

```json
{
  "summary": "Login and registration pages, the checks behind them, and tests.",
  "tasks": [
    {
      "id": "look",
      "title": "Find how forms are built",
      "task": "Read src/ui/forms and say which helpers a new form should use.",
      "needs": [],
      "kind": "look",
      "files": []
    },
    {
      "id": "login",
      "title": "Login form — «вход»",
      "task": "Add a login form in src/ui/login.tsx with the helpers found.",
      "needs": ["look"],
      "kind": "simple",
      "files": ["src/ui/login.tsx", "src/ui/routes.ts"]
    },
    {
      "id": "register",
      "title": "Registration form",
      "task": "Add a registration form in src/ui/register.tsx.",
      "needs": ["look"],
      "kind": "simple",
      "files": ["src/ui/register.tsx", "src/ui/routes.ts"]
    },
    {
      "id": "checks",
      "title": "Checks on the server",
      "task": "Check the fields of both forms on the server.",
      "kind": "medium",
      "files": ["src/server/auth.rs"]
    },
    {
      "id": "tests",
      "title": "Tests",
      "task": "Write tests of both forms and the checks.",
      "needs": ["login", "register", "checks"],
      "kind": "hard",
      "files": ["tests/auth.rs", "src/ui/routes.ts"]
    }
  ]
}
```

Tell me if you want it split otherwise."#;

    fn ids(tasks: &[&Task]) -> Vec<String> {
        tasks.iter().map(|task| task.id.clone()).collect()
    }

    fn task(id: &str, needs: &[&str]) -> Task {
        Task {
            id: id.to_string(),
            title: id.to_string(),
            todo: format!("Do {id}."),
            needs: needs.iter().map(ToString::to_string).collect(),
            kind: Kind::Medium,
            files: Vec::new(),
        }
    }

    fn plan(tasks: Vec<Task>) -> Plan {
        Plan {
            summary: String::new(),
            tasks,
        }
    }

    #[test]
    fn a_plan_is_read_from_its_fenced_block() {
        let plan = read(ANSWER).unwrap();
        assert_eq!(
            plan.summary,
            "Login and registration pages, the checks behind them, and tests."
        );
        assert_eq!(
            plan.tasks
                .iter()
                .map(|task| (task.id.as_str(), task.kind))
                .collect::<Vec<_>>(),
            [
                ("look", Kind::Look),
                ("login", Kind::Simple),
                ("register", Kind::Simple),
                ("checks", Kind::Medium),
                ("tests", Kind::Hard),
            ]
        );
        let login = plan.task("login").unwrap();
        assert_eq!(login.title, "Login form — «вход»");
        assert_eq!(
            login.todo,
            "Add a login form in src/ui/login.tsx with the helpers found."
        );
        assert_eq!(login.needs, ["look"]);
        assert_eq!(login.files, ["src/ui/login.tsx", "src/ui/routes.ts"]);
        assert!(plan.task("checks").unwrap().needs.is_empty());
        assert_eq!(Kind::Look.work(), Work::Look);
        assert_eq!(Kind::Simple.key(), "simple");
    }

    #[test]
    fn the_shape_the_planner_is_asked_for_is_read() {
        let prompt = prompt("  Add login.  ");
        assert!(prompt.starts_with("Add login.\n\n---\n\n"));
        // Its example is a plan that can be run, so a model that copies
        // its shape is not refused.
        let plan = read(&prompt).unwrap();
        assert_eq!(plan.tasks.len(), 2);
        assert_eq!(plan.tasks[1].id, "add-form");
        assert_eq!(plan.tasks[1].needs, ["find-helpers"]);
        assert_eq!(plan.tasks[1].kind, Kind::Simple);
        assert!(prompt.contains(&format!("At most {MOST_TASKS} tasks")));
    }

    #[test]
    fn a_plan_is_found_wherever_it_is_written() {
        // Bare, with nothing around it.
        let bare = r#"{"tasks":[{"id":"a","task":"Do a."}]}"#;
        assert_eq!(read(bare).unwrap().tasks[0].id, "a");
        // In words, with no fence, and braces in the words before it.
        let worded =
            r#"Use {curly} braces? No. Plan: {"tasks":[{"id":"a","task":"Do a."}]} Done {."#;
        assert_eq!(read(worded).unwrap().tasks[0].todo, "Do a.");
        // A list of tasks alone, in a fence with no language, or tildes.
        let listed = "```\n[{\"id\":\"a\",\"task\":\"Do a.\"}]\n```";
        assert_eq!(read(listed).unwrap().tasks.len(), 1);
        let tildes = "~~~json\n{\"tasks\":[{\"task\":\"Do a.\"}]}\n~~~";
        assert_eq!(read(tildes).unwrap().tasks[0].id, "1");
        // Of several blocks, the last that is a plan: a draft, then the
        // plan, then an example of something else.
        let drafts = "```json\n{\"tasks\":[{\"id\":\"draft\",\"task\":\"x\"}]}\n```\n\
             Better:\n```json\n{\"tasks\":[{\"id\":\"final\",\"task\":\"y\"}]}\n```\n\
             ```json\n{\"note\": 1}\n```";
        assert_eq!(read(drafts).unwrap().tasks[0].id, "final");
        // Kept under `plan`.
        let nested = r#"{"plan":{"tasks":[{"id":"a","task":"Do a."}]}}"#;
        assert_eq!(read(nested).unwrap().tasks[0].id, "a");
    }

    #[test]
    fn fields_are_read_by_the_names_models_give_them() {
        let answer = r#"{"overview":"Two steps.","steps":[
            {"id":1,"name":"First","description":"Do the first.","difficulty":"Easy","file":"a.rs"},
            {"id":2,"prompt":"Do the second.\nCarefully.","depends_on":1,"complexity":"COMPLEX","paths":["b.rs","b.rs"]},
            {"id":3,"title":"Third","dependencies":[1,"2",2],"level":"read only"},
            {"id":4,"title":"Fourth","task":"Do it.","kind":"whatever"}
        ]}"#;
        let plan = read(answer).unwrap();
        assert_eq!(plan.summary, "Two steps.");
        let [first, second, third, fourth] = &plan.tasks[..] else {
            panic!("four tasks");
        };
        assert_eq!(
            (first.id.as_str(), first.title.as_str(), first.kind),
            ("1", "First", Kind::Simple)
        );
        assert_eq!(first.files, ["a.rs"]);
        // A title from the first line of what to do.
        assert_eq!(second.title, "Do the second.");
        assert_eq!(second.todo, "Do the second.\nCarefully.");
        assert_eq!(second.needs, ["1"]);
        assert_eq!(second.kind, Kind::Hard);
        assert_eq!(second.files, ["b.rs"]);
        // What to do from the title, each need once.
        assert_eq!(third.todo, "Third");
        assert_eq!(third.needs, ["1", "2"]);
        assert_eq!(third.kind, Kind::Look);
        // A kind no word names is taken as medium.
        assert_eq!(fourth.kind, Kind::Medium);
    }

    #[test]
    fn a_long_title_is_cut_between_letters() {
        let title = "ё".repeat(LONGEST_TITLE + 5);
        let answer = format!(r#"{{"tasks":[{{"title":"{title}"}}]}}"#);
        let plan = read(&answer).unwrap();
        assert_eq!(plan.tasks[0].title.chars().count(), LONGEST_TITLE);
        assert!(plan.tasks[0].title.ends_with('…'));
        // What to do is kept whole.
        assert_eq!(plan.tasks[0].todo, title);
    }

    #[test]
    fn what_makes_no_sense_is_refused_with_why() {
        let refused = |answer: &str| read(answer).unwrap_err();
        assert_eq!(refused("Sorry, I can't."), Refusal::NoPlan);
        assert_eq!(refused(r#"{"summary":"none"}"#), Refusal::NoPlan);
        assert_eq!(refused(r#"{"tasks":[]}"#), Refusal::NoTasks);
        let many: Vec<String> = (0..=MOST_TASKS)
            .map(|at| format!(r#"{{"id":"t{at}","task":"x"}}"#))
            .collect();
        assert_eq!(
            refused(&format!(r#"{{"tasks":[{}]}}"#, many.join(","))),
            Refusal::TooMany(MOST_TASKS + 1)
        );
        assert_eq!(
            refused(r#"{"tasks":[{"id":"a","task":"x"},{"id":"b","files":["c"]}]}"#),
            Refusal::NothingToDo(2)
        );
        assert_eq!(
            refused(r#"{"tasks":[{"id":"a","task":"x"},{"id":"a","task":"y"}]}"#),
            Refusal::SameId("a".to_string())
        );
        assert_eq!(
            refused(r#"{"tasks":[{"id":"a","task":"x","needs":["zz"]}]}"#),
            Refusal::UnknownNeed {
                task: "a".to_string(),
                need: "zz".to_string()
            }
        );
        assert_eq!(
            refused(r#"{"tasks":[{"id":"a","task":"x","needs":"a"}]}"#),
            Refusal::NeedsItself("a".to_string())
        );
        // What is said of each.
        assert_eq!(
            Refusal::UnknownNeed {
                task: "a".to_string(),
                need: "zz".to_string()
            }
            .to_string(),
            "Task “a” needs “zz”, which is not in the plan."
        );
        assert_eq!(
            Refusal::TooMany(13).to_string(),
            "The plan has 13 tasks; at most 12 can be run."
        );
    }

    #[test]
    fn tasks_that_need_each_other_are_refused_by_their_ring() {
        // c → d → e → c, written after a and b, which are fine.
        let ringed = plan(vec![
            task("a", &[]),
            task("b", &["a"]),
            task("e", &["c"]),
            task("c", &["b", "d"]),
            task("d", &["e"]),
        ]);
        let refusal = ringed.check().unwrap_err();
        assert_eq!(
            refusal,
            Refusal::Ring(vec!["e".to_string(), "c".to_string(), "d".to_string()])
        );
        assert_eq!(
            refusal.to_string(),
            "Tasks need each other: “e” → “c” → “d” → “e”."
        );
        // Two that need each other.
        let pair = plan(vec![task("x", &["y"]), task("y", &["x"])]);
        assert_eq!(
            pair.check(),
            Err(Refusal::Ring(vec!["x".to_string(), "y".to_string()]))
        );
        // A diamond is no ring.
        let diamond = plan(vec![
            task("top", &[]),
            task("left", &["top"]),
            task("right", &["top"]),
            task("bottom", &["left", "right"]),
        ]);
        assert_eq!(diamond.check(), Ok(()));
    }

    #[test]
    fn tasks_are_ordered_after_what_they_need() {
        let read = read(ANSWER).unwrap();
        assert_eq!(
            ids(&read.order()),
            ["look", "login", "register", "checks", "tests"]
        );
        // Written before what it needs, it comes after it.
        let backwards = plan(vec![task("b", &["a"]), task("c", &[]), task("a", &[])]);
        assert_eq!(ids(&backwards.order()), ["c", "a", "b"]);
        assert!(read.depends_on("tests", "look"));
        assert!(!read.depends_on("login", "register"));
        assert!(!read.depends_on("look", "tests"));
    }

    #[test]
    fn a_file_named_by_tasks_that_may_run_at_once_is_said() {
        let plan = read(ANSWER).unwrap();
        // `tests` names routes.ts too, but it needs both forms done
        // first, so it never runs beside them.
        assert_eq!(
            plan.shared_files(),
            [(
                "src/ui/routes.ts".to_string(),
                vec!["login".to_string(), "register".to_string()]
            )]
        );
    }

    #[test]
    fn every_start_of_an_answer_is_read() {
        // The answer is read as it comes, wherever it was cut: in a
        // letter of several bytes, a string, a fence. Each start is an
        // answer; none panics.
        let ends = ANSWER
            .char_indices()
            .map(|(index, _)| index)
            .chain([ANSWER.len()]);
        let mut plans = 0;
        for end in ends {
            if let Ok(plan) = read(&ANSWER[..end]) {
                assert_eq!(plan.check(), Ok(()));
                plans += 1;
            }
        }
        // Once the closing brace has come, it is a plan.
        assert!(plans > 0);
        // A start of the prompt's own example too, and of nonsense.
        for text in [FORMAT, "{[{[\"\\u12", "```json\n{\"tasks\":[{\"task\":\"ё"] {
            let ends = text
                .char_indices()
                .map(|(index, _)| index)
                .chain([text.len()]);
            for end in ends {
                let _ = read(&text[..end]);
            }
        }
    }
}
