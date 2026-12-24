//! Projects as the workspace opens them: folders opened are a project's,
//! a folder added is the project's, and what is kept (tasks,
//! conversations) is kept for the project or for No project, apart.

use std::{fs, path::PathBuf};

use norma::app::actions::{ZoomIn, ZoomOut};
use norma::model::{
    agent::{Event, Provider},
    chats::{self, Chat, Part},
    issues::{self, Issue},
    projects::ProjectId,
    recent::{Entry, Recent},
    session::{self, Key, Session},
};
use norma::ui::layout::issues_add_center;

use crate::harness::{TASKS_RIGHT, Ui};

fn rows(ui: &mut Ui) -> Vec<String> {
    ui.sidebar(|sidebar, _, _| sidebar.issue_rows())
}

/// Draws until the tasks of what is open are read.
fn read(ui: &mut Ui) {
    ui.wait_until("the tasks to be read", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issues_known())
    });
}

fn new_issue(ui: &mut Ui, title: &str) {
    let (x, y) = issues_add_center(TASKS_RIGHT, ui.tasks_top());
    ui.click(x, y);
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_some()));
    ui.type_text(title);
    ui.key("enter");
}

fn current(ui: &mut Ui) -> Option<ProjectId> {
    ui.workspace(|workspace, _, _| workspace.current_project().cloned())
}

fn folders_of(ui: &mut Ui, id: &ProjectId) -> Vec<PathBuf> {
    ui.workspace(|workspace, _, _| workspace.projects().get(id).unwrap().folders.clone())
}

/// Says something in the conversation shown, and its turn ends: it is
/// kept, for what is open.
fn say(ui: &mut Ui, text: &str) {
    ui.assistant(|assistant, _, cx| {
        assistant.user_said(text);
        assistant.hear(
            vec![
                Event::Said {
                    block: "a1".to_string(),
                    text: "Noted.".to_string(),
                },
                Event::TurnEnded { failure: None },
            ],
            cx,
        );
    });
}

/// The conversations kept on disk for `key`.
fn kept_chats(store: &chats::Store, key: &Key) -> usize {
    store.list(key).len()
}

/// How many keys conversations are kept for in `folder`.
fn chat_keys(folder: &std::path::Path) -> usize {
    fs::read_dir(folder).map_or(0, |entries| entries.count())
}

fn zoom(ui: &mut Ui) -> u32 {
    ui.editor(|editor, _, _| editor.zoom_percent())
}

/// A conversation as it was kept before there were projects.
fn old_chat(title: &str) -> Chat {
    Chat {
        id: chats::new_id(),
        title: title.to_string(),
        provider: Provider::Claude,
        model: None,
        effort: None,
        subagents: false,
        review: false,
        resume: None,
        folder: None,
        task: None,
        created: 100,
        updated: 100,
        parts: vec![Part::Mine {
            text: title.to_string(),
            images: Vec::new(),
        }],
    }
}

pub fn opened_as_projects() {
    let mut ui = Ui::new("projects");
    let root = ui.project();
    let docs = ui.docs();
    // The app's own folder, the scenario's.
    let app = ui.temp.join("app");
    fs::create_dir_all(&app).unwrap();
    // What was opened before there were projects: the docs folder, with
    // a task, a conversation and what was left open (a zoom) kept for it.
    let mut recent = Recent::default();
    recent.add(Entry::Folders(vec![docs.clone()]));
    let recent_file = app.join("recent.json");
    norma::model::recent::Store::new(recent_file.clone())
        .save(1, &recent)
        .unwrap();
    let issues_store = issues::Store::new(app.join("issues"));
    let old = Key::of(None, std::slice::from_ref(&docs)).unwrap();
    issues_store
        .save(1, &old, &Issue::new(1, "Kept before projects"))
        .unwrap();
    let chats_store = chats::Store::new(app.join("chats"));
    chats_store
        .save(1, &old, &old_chat("Asked before projects"))
        .unwrap();
    session::Store::new(app.join("sessions"))
        .save(
            1,
            &old,
            &Session {
                zoom: Some(130),
                ..Session::default()
            },
        )
        .unwrap();
    let projects_file = app.join("projects.json");
    {
        let (chats, issues, recent, projects, sessions) = (
            app.join("chats"),
            app.join("issues"),
            recent_file.clone(),
            projects_file.clone(),
            app.join("sessions"),
        );
        ui.workspace(move |workspace, window, cx| {
            workspace.use_sessions(Some(sessions));
            workspace.use_chats(Some(chats), cx);
            workspace.use_issues(Some(issues), cx);
            workspace.use_recent(Some(recent), cx);
            workspace.use_projects(Some(projects), window, cx);
        });
    }
    ui.wait_until("the projects to be read", |ui| {
        ui.workspace(|workspace, _, _| workspace.projects_are_known())
    });
    // The first run with projects makes them of what was opened lately,
    // and keeps them. The window is in No project, which has a scratch
    // folder of its own beside the projects.
    let names = |ui: &mut Ui| {
        ui.workspace(|workspace, _, _| {
            workspace
                .projects()
                .all()
                .iter()
                .map(|project| project.name.clone())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(names(&mut ui), ["docs"]);
    assert_eq!(current(&mut ui), None);
    ui.wait_until("the projects to be kept", |_| projects_file.is_file());
    assert!(app.join("scratch").is_dir());

    // Folders opened are a project, made now and named after the folder.
    ui.open_folders(&[&root]);
    let project = current(&mut ui).expect("a project");
    assert_eq!(names(&mut ui), ["project", "docs"]);
    assert_eq!(folders_of(&mut ui, &project), std::slice::from_ref(&root));
    ui.show_tasks();
    read(&mut ui);
    assert!(rows(&mut ui).is_empty());
    new_issue(&mut ui, "In the project");
    assert_eq!(rows(&mut ui), ["#1 [Not started] In the project"]);
    ui.toggle_assistant();
    say(&mut ui, "About the project");
    let in_project = Key::project(&project);
    ui.wait_until("the project's chat to be kept", |_| {
        kept_chats(&chats_store, &in_project) == 1
    });
    // Beside the old folder's key, the project's alone.
    assert_eq!(chat_keys(&app.join("chats")), 2);

    // A folder added is the project's: the same key, so the same tasks
    // and conversations, nothing copied.
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    assert_eq!(current(&mut ui), Some(project.clone()));
    assert_eq!(folders_of(&mut ui, &project), [docs.clone(), root.clone()]);
    read(&mut ui);
    assert_eq!(rows(&mut ui), ["#1 [Not started] In the project"]);
    say(&mut ui, "Still the project");
    ui.draw();
    assert_eq!(kept_chats(&chats_store, &in_project), 1);
    // Kept under no key of folders: nothing was copied.
    assert_eq!(chat_keys(&app.join("chats")), 2);
    assert_eq!(issues_store.list(&in_project).len(), 1);

    // No project has tasks and conversations of its own.
    ui.workspace(|workspace, window, cx| workspace.switch_project(None, window, cx));
    assert_eq!(current(&mut ui), None);
    assert!(ui.rows().is_empty());
    read(&mut ui);
    assert!(rows(&mut ui).is_empty());
    new_issue(&mut ui, "Loose");
    say(&mut ui, "About nothing in particular");
    let none = Key::no_project();
    ui.wait_until("No project's chat to be kept", |_| {
        kept_chats(&chats_store, &none) == 1
    });
    assert_eq!(kept_chats(&chats_store, &in_project), 1);
    // The orchestrator refuses to plan there, in plain words.
    ui.assistant(|assistant, window, cx| assistant.focus_message(window, cx));
    ui.type_text("/orchestrate tidy up");
    ui.key("enter");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.refusal())
            .as_deref(),
        Some("The orchestrator works in a project: open a folder first.")
    );

    // Back in the project, its own; and back again, No project's.
    let back = project.clone();
    ui.workspace(move |workspace, window, cx| workspace.switch_project(Some(back), window, cx));
    read(&mut ui);
    assert_eq!(rows(&mut ui), ["#1 [Not started] In the project"]);
    assert_eq!(folders_of(&mut ui, &project), [docs.clone(), root.clone()]);
    assert_eq!(ui.rows().first().map(String::as_str), Some("docs"));
    ui.workspace(|workspace, window, cx| workspace.switch_project(None, window, cx));
    read(&mut ui);
    assert_eq!(rows(&mut ui), ["#1 [Not started] Loose"]);

    // The project made of the docs folder before takes over, once, what
    // was kept for the folder then.
    ui.open_folders(&[&docs]);
    read(&mut ui);
    let docs_project = current(&mut ui).expect("the docs project");
    assert_ne!(docs_project, project);
    assert_eq!(rows(&mut ui), ["#1 [Not started] Kept before projects"]);
    ui.wait_until("what was left open, taken over", |ui| zoom(ui) == 130);
    assert_eq!(
        chats_store
            .list(&Key::project(&docs_project))
            .iter()
            .map(|chat| chat.title.as_str())
            .collect::<Vec<_>>(),
        ["Asked before projects"]
    );
    assert!(
        ui.workspace(|workspace, _, _| {
            workspace.projects().get(&docs_project).unwrap().adopted
        })
    );
    // Copied, not moved.
    assert_eq!(issues_store.list(&old).len(), 1);
    assert_eq!(kept_chats(&chats_store, &old), 1);

    // A project whose every folder was removed keeps them, so that it is
    // found by them again.
    ui.action(ZoomOut);
    ui.workspace(|workspace, _, cx| {
        let roots: Vec<_> = workspace
            .sidebar()
            .read(cx)
            .tree()
            .rows()
            .iter()
            .filter(|row| row.depth == 0)
            .map(|row| row.root)
            .collect();
        workspace.sidebar().clone().update(cx, |sidebar, cx| {
            for root in roots {
                sidebar.remove_folder(root, cx);
            }
        });
    });
    assert!(ui.rows().is_empty());
    assert_eq!(current(&mut ui), Some(docs_project.clone()));
    assert_eq!(
        folders_of(&mut ui, &docs_project),
        std::slice::from_ref(&docs)
    );
    ui.workspace(|workspace, window, cx| workspace.switch_project(None, window, cx));
    ui.open_folders(&[&docs]);
    read(&mut ui);
    assert_eq!(current(&mut ui), Some(docs_project));
    assert_eq!(rows(&mut ui), ["#1 [Not started] Kept before projects"]);
    fs::remove_dir_all(&app).ok();
}

/// What was left open in No project is there again in the next run, as
/// `main.rs` enters it with nothing on the command line.
pub fn no_project_remembered() {
    let app = std::env::temp_dir().join(format!("norma-ui-no-project-app-{}", std::process::id()));
    fs::remove_dir_all(&app).ok();
    let start = |app: &std::path::Path| {
        let mut ui = Ui::new("no-project");
        let (sessions, projects) = (app.join("sessions"), app.join("projects.json"));
        ui.workspace(move |workspace, window, cx| {
            workspace.use_sessions(Some(sessions));
            workspace.use_projects(Some(projects), window, cx);
            workspace.switch_project(None, window, cx);
        });
        ui
    };
    let mut ui = start(&app);
    let loose = ui.docs().join("guide.md");
    ui.wait_until("No project to be entered", |ui| {
        ui.workspace(|workspace, _, _| workspace.projects_are_known())
    });
    ui.workspace(|workspace, _, cx| workspace.open_file(loose.clone(), cx));
    ui.action(ZoomIn);
    ui.draw();
    assert_eq!(ui.tab_titles(), ["guide.md"]);
    assert!(ui.workspace(|workspace, window, cx| workspace.may_close(window, cx)));
    ui.cx.update(|cx| cx.shutdown());
    drop(ui);

    // The scenario's folder went with the last run.
    fs::create_dir_all(loose.parent().unwrap()).unwrap();
    fs::write(&loose, "# Guide\n").unwrap();
    let mut ui = start(&app);
    ui.wait_until("No project's tab of the last run", |ui| {
        ui.tab_titles() == ["guide.md"]
    });
    assert_eq!(zoom(&mut ui), 110);
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.current_project().cloned()),
        None
    );
    fs::remove_dir_all(&app).ok();
}
