use super::*;

use crate::{
    agent::Provider,
    chats::{Chat, Part},
    issues::{Entry, Epic, Issue, Thread},
    session::{Session, TerminalEntry},
};

fn temp_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("norma-projects-{name}-{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    fs::canonicalize(folder).unwrap()
}

fn paths(folders: &[&str]) -> Vec<PathBuf> {
    folders.iter().map(PathBuf::from).collect()
}

fn names(projects: &Projects) -> Vec<&str> {
    projects
        .all()
        .iter()
        .map(|project| project.name.as_str())
        .collect()
}

fn chat(title: &str) -> Chat {
    Chat {
        id: chats::new_id(),
        title: title.to_string(),
        provider: Provider::Claude,
        model: None,
        effort: None,
        subagents: false,
        review: false,
        resume: Some("session-1".to_string()),
        folder: None,
        task: None,
        created: 100,
        updated: 100,
        parts: vec![Part::Mine {
            text: format!("{title} 😀"),
            images: Vec::new(),
        }],
    }
}

fn session(name: &str) -> Session {
    Session {
        terminals: vec![TerminalEntry {
            number: 1,
            name: Some(name.to_string()),
            folder: None,
        }],
        shown: true,
        ..Session::default()
    }
}

#[test]
fn an_id_is_unlike_any_other_and_plain_text() {
    let (one, other) = (ProjectId::new(), ProjectId::new());
    assert_ne!(one, other);
    for id in [&one, &other] {
        assert!(!id.as_str().is_empty());
        assert!(
            id.as_str()
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-'),
            "{id}"
        );
    }
    let id = ProjectId::from("19c1f0a2b3c-5e0a1-0");
    assert_eq!(id.as_str(), "19c1f0a2b3c-5e0a1-0");
    assert_eq!(id.to_string(), "19c1f0a2b3c-5e0a1-0");
    assert_eq!(
        serde_json::to_string(&id).unwrap(),
        "\"19c1f0a2b3c-5e0a1-0\""
    );
    let read: ProjectId = serde_json::from_str("\"19c1f0a2b3c-5e0a1-0\"").unwrap();
    assert_eq!(read, id);
    assert_eq!(ProjectId::from("x".to_string()), ProjectId::from("x"));
}

#[test]
fn a_project_is_added_with_a_name_of_its_own() {
    let mut projects = Projects::default();
    assert!(projects.is_empty());
    let norma = projects
        .add("  Norma \n", paths(&["/work/norma"]), None, 10)
        .unwrap();
    let made = projects.get(&norma).unwrap();
    assert_eq!(made.name, "Norma");
    assert_eq!(made.folders, paths(&["/work/norma"]));
    assert_eq!(made.workspace_file, None);
    assert_eq!((made.created, made.opened), (10, 10));
    assert!(!made.adopted);
    assert_eq!(made.key(), Key::project(&norma));
    assert_eq!(made.first_folder(), Some(Path::new("/work/norma")));

    // A blank name, and one another project has, capitals aside, are
    // refused in plain words, and nothing is added.
    assert_eq!(
        projects.add(" \t", paths(&["/x"]), None, 11),
        Err("A project needs a name.".to_string())
    );
    assert_eq!(
        projects.add("norma", paths(&["/x"]), None, 11),
        Err("There is already a project named “Norma”.".to_string())
    );
    assert_eq!(
        projects.add(" NORMA ", &[], None, 11),
        Err("There is already a project named “Norma”.".to_string())
    );
    assert_eq!(projects.all().len(), 1);

    // One with no folders, and one made of a workspace file.
    let empty = projects.add("Notes", Vec::new(), None, 12).unwrap();
    assert!(projects.get(&empty).unwrap().folders.is_empty());
    assert_eq!(projects.get(&empty).unwrap().old_key(), None);
    assert_eq!(projects.get(&empty).unwrap().first_folder(), None);
    let team = projects
        .add(
            "Team",
            paths(&["/work/app"]),
            Some(PathBuf::from("/work/team.norma-workspace")),
            13,
        )
        .unwrap();
    assert_ne!(team, norma);
    assert_ne!(team, empty);
    // What was kept before there were projects was kept for the file, or
    // else for the folders.
    assert_eq!(
        projects.get(&team).unwrap().old_key(),
        Key::of(Some(Path::new("/work/team.norma-workspace")), &[])
    );
    assert_eq!(
        projects.get(&norma).unwrap().old_key(),
        Key::of(None, &paths(&["/work/norma"]))
    );
    assert_eq!(projects.get(&ProjectId::from("nobody")), None);
}

#[test]
fn the_newest_opened_is_first() {
    let mut projects = Projects::default();
    let a = projects.add("a", paths(&["/a"]), None, 10).unwrap();
    let b = projects.add("b", paths(&["/b"]), None, 20).unwrap();
    let c = projects.add("c", paths(&["/c"]), None, 30).unwrap();
    assert_eq!(names(&projects), ["c", "b", "a"]);
    assert!(projects.opened(&a, 40));
    assert_eq!(names(&projects), ["a", "c", "b"]);
    assert_eq!(projects.get(&a).unwrap().opened, 40);
    assert_eq!(projects.get(&a).unwrap().created, 10);
    assert!(projects.opened(&b, 50));
    assert_eq!(names(&projects), ["b", "a", "c"]);
    assert!(!projects.opened(&ProjectId::from("nobody"), 60));
    // Opened at one moment: the newest made first, then by name.
    let mut same = Projects::default();
    same.add("zeta", &[], None, 5).unwrap();
    same.add("Alpha", &[], None, 5).unwrap();
    same.add("beta", &[], None, 5).unwrap();
    assert_eq!(names(&same), ["Alpha", "beta", "zeta"]);

    // Forgetting one forgets only its entry.
    assert!(projects.remove(&c));
    assert!(!projects.remove(&c));
    assert_eq!(names(&projects), ["b", "a"]);
    assert_eq!(projects.get(&c), None);
}

#[test]
fn a_project_is_renamed_to_a_name_no_other_has() {
    let mut projects = Projects::default();
    let app = projects.add("app", paths(&["/app"]), None, 10).unwrap();
    let docs = projects.add("docs", paths(&["/docs"]), None, 20).unwrap();
    assert_eq!(projects.rename(&app, "  Client  "), Ok(()));
    assert_eq!(projects.get(&app).unwrap().name, "Client");
    assert_eq!(
        projects.rename(&app, "  "),
        Err("A project needs a name.".to_string())
    );
    assert_eq!(
        projects.rename(&app, "DOCS"),
        Err("There is already a project named “docs”.".to_string())
    );
    assert_eq!(projects.get(&app).unwrap().name, "Client");
    // Its own name, in other capitals or as it is, is taken.
    assert_eq!(projects.rename(&app, "client"), Ok(()));
    assert_eq!(projects.rename(&app, "client"), Ok(()));
    assert_eq!(projects.get(&app).unwrap().name, "client");
    // The name let go is free again.
    assert_eq!(projects.rename(&docs, "app"), Ok(()));
    assert_eq!(
        projects.rename(&ProjectId::from("nobody"), "x"),
        Err("There is no such project.".to_string())
    );
    // Nothing else of it changed.
    assert_eq!(projects.get(&app).unwrap().folders, paths(&["/app"]));
    assert_eq!(projects.get(&app).unwrap().opened, 10);
}

#[test]
fn folders_are_kept_once_each_in_the_order_of_their_names() {
    let mut projects = Projects::default();
    let id = projects
        .add(
            "work",
            paths(&["/w/zeta", "/w/Alpha", "/w/beta", "/w/Alpha", ""]),
            None,
            10,
        )
        .unwrap();
    let folders = |projects: &Projects| projects.get(&id).unwrap().folders.clone();
    // By name, capitals aside: not as paths are sorted (`Alpha`, `zeta`,
    // `beta` would be `/w/Alpha`, `/w/beta`, `/w/zeta` either way, so a
    // capital that sorts first is added below).
    assert_eq!(
        folders(&projects),
        paths(&["/w/Alpha", "/w/beta", "/w/zeta"])
    );
    assert!(projects.attach(&id, "/w/Gamma"));
    assert!(projects.attach(&id, PathBuf::from("/elsewhere/Zed")));
    assert!(projects.attach(&id, Path::new("/other/beta")));
    assert_eq!(
        folders(&projects),
        paths(&[
            "/w/Alpha",
            // Two of one name: by their paths.
            "/other/beta",
            "/w/beta",
            "/w/Gamma",
            "/elsewhere/Zed",
            "/w/zeta",
        ])
    );
    // The first folder is the first by name, wherever it is.
    assert_eq!(
        projects.get(&id).unwrap().first_folder(),
        Some(Path::new("/w/Alpha"))
    );
    // One it has, or none at all, changes nothing.
    assert!(!projects.attach(&id, "/w/Gamma"));
    assert!(!projects.attach(&id, ""));
    assert!(!projects.attach(&ProjectId::from("nobody"), "/x"));
    assert_eq!(folders(&projects).len(), 6);

    assert!(projects.detach(&id, "/w/Alpha"));
    assert!(!projects.detach(&id, Path::new("/w/Alpha")));
    assert!(!projects.detach(&ProjectId::from("nobody"), "/w/beta"));
    assert_eq!(folders(&projects)[0], PathBuf::from("/other/beta"));

    assert!(projects.set_folders(&id, paths(&["/b", "/A", "/b"])));
    assert_eq!(folders(&projects), paths(&["/A", "/b"]));
    // The same ones, however given, are no change.
    let same = paths(&["/A", "/b", "/A"]);
    assert!(!projects.set_folders(&id, &same));
    assert!(!projects.set_folders(&id, &same[..]));
    assert!(projects.set_folders(&id, Vec::new()));
    assert!(folders(&projects).is_empty());
    assert!(!projects.set_folders(&ProjectId::from("nobody"), paths(&["/x"])));
    // None of it is the project's key.
    assert_eq!(projects.get(&id).unwrap().key(), Key::project(&id));
}

#[test]
fn a_project_is_found_by_its_folders_and_by_its_workspace_file() {
    let mut projects = Projects::default();
    let both = projects
        .add("both", paths(&["/work/app", "/work/docs"]), None, 10)
        .unwrap();
    let app = projects
        .add("app", paths(&["/work/app"]), None, 20)
        .unwrap();
    let found = |projects: &Projects, folders: &[&str]| {
        projects
            .of_folders(&paths(folders))
            .map(|project| project.id.clone())
    };
    // The same set, in any order, each counted once.
    assert_eq!(
        found(&projects, &["/work/docs", "/work/app"]),
        Some(both.clone())
    );
    assert_eq!(
        found(&projects, &["/work/app", "/work/docs", "/work/app"]),
        Some(both.clone())
    );
    assert_eq!(found(&projects, &["/work/app"]), Some(app.clone()));
    // Not a part of a project's, nor more than it has.
    assert_eq!(found(&projects, &["/work/docs"]), None);
    assert_eq!(found(&projects, &["/work/app", "/work/docs", "/x"]), None);
    // No folders are nobody's, though a project may have none.
    let file = PathBuf::from("/work/team.norma-workspace");
    let team = projects.add("team", &[], Some(file.clone()), 30).unwrap();
    assert_eq!(found(&projects, &[]), None);
    assert_eq!(
        projects.of_workspace_file(&file).map(|project| &project.id),
        Some(&team)
    );
    assert_eq!(
        projects.of_workspace_file(Path::new("/work/other.norma-workspace")),
        None
    );
    // Of two with the same folders, the one made of no workspace file,
    // however lately the other was opened; then the one opened last.
    assert!(projects.set_folders(&team, paths(&["/work/app"])));
    assert!(projects.opened(&team, 99));
    assert_eq!(found(&projects, &["/work/app"]), Some(app.clone()));
    assert!(projects.remove(&app));
    assert_eq!(found(&projects, &["/work/app"]), Some(team));
    let again = projects.add("again", paths(&["/work/docs", "/work/app"]), None, 100);
    assert_eq!(found(&projects, &["/work/app", "/work/docs"]), again.ok());
    assert_ne!(found(&projects, &["/work/app", "/work/docs"]), Some(both));
}

#[test]
fn folders_opened_are_the_project_of_those_folders_or_a_new_one() {
    let mut projects = Projects::default();
    assert_eq!(projects.for_folders(&[], 1), None);
    assert!(projects.is_empty());
    let app = projects
        .for_folders(&paths(&["/work/app", "/work/docs"]), 10)
        .unwrap();
    let project = projects.get(&app).unwrap();
    assert_eq!(project.name, "app");
    assert_eq!(project.folders, paths(&["/work/app", "/work/docs"]));
    assert_eq!((project.created, project.opened), (10, 10));
    assert!(!project.adopted);
    // The same folders in another order are the same project, opened
    // again.
    let again = projects
        .for_folders(&paths(&["/work/docs", "/work/app", "/work/docs"]), 20)
        .unwrap();
    assert_eq!(again, app);
    assert_eq!(projects.all().len(), 1);
    assert_eq!(projects.get(&app).unwrap().opened, 20);
    // A part of them is another project, named apart.
    let alone = projects.for_folders(&paths(&["/x/app"]), 30).unwrap();
    assert_ne!(alone, app);
    assert_eq!(projects.get(&alone).unwrap().name, "app 2");
    assert_eq!(projects.all()[0].id, alone);
    // A folder attached later is found with the project's own.
    assert!(projects.attach(&alone, "/x/lib"));
    assert_eq!(
        projects.for_folders(&paths(&["/x/lib", "/x/app"]), 40),
        Some(alone)
    );
}

#[test]
fn a_workspace_file_opened_is_its_project_with_the_folders_it_lists() {
    let mut projects = Projects::default();
    let file = PathBuf::from("/work/team.norma-workspace");
    let team = projects.for_workspace_file(&file, &paths(&["/work/b", "/work/a"]), 10);
    let project = projects.get(&team).unwrap();
    assert_eq!(project.name, "team");
    assert_eq!(project.workspace_file.as_deref(), Some(file.as_path()));
    assert_eq!(project.folders, paths(&["/work/a", "/work/b"]));
    // Opened again, the file says what its folders are now.
    let again = projects.for_workspace_file(&file, &paths(&["/work/c"]), 20);
    assert_eq!(again, team);
    let project = projects.get(&team).unwrap();
    assert_eq!(project.folders, paths(&["/work/c"]));
    assert_eq!(project.opened, 20);
    // Another file of the same name is another project.
    let other = projects.for_workspace_file(Path::new("/x/team.norma-workspace"), &[], 30);
    assert_eq!(projects.get(&other).unwrap().name, "team 2");
    // A project saved as a file is found by it.
    let app = projects.for_folders(&paths(&["/work/app"]), 40).unwrap();
    let saved = PathBuf::from("/work/app.norma-workspace");
    assert!(projects.set_workspace_file(&app, Some(saved.clone())));
    assert!(!projects.set_workspace_file(&app, Some(saved.clone())));
    assert_eq!(
        projects.for_workspace_file(&saved, &paths(&["/work/app"]), 50),
        app
    );
}

#[test]
fn only_a_project_that_has_not_taken_over_adopts() {
    let mut projects = Projects::default();
    let app = projects.for_folders(&paths(&["/work/app"]), 10).unwrap();
    let project = projects.get(&app).unwrap().clone();
    assert_eq!(
        to_adopt(&project),
        Some((
            Key::of(None, &paths(&["/work/app"])).unwrap(),
            Key::project(&app)
        ))
    );
    projects.set_adopted(&app, true);
    assert_eq!(to_adopt(projects.get(&app).unwrap()), None);
    // With neither folders nor a file there was nothing before.
    let empty = projects.add("empty", &[], None, 20).unwrap();
    assert_eq!(to_adopt(projects.get(&empty).unwrap()), None);
    assert!(now_millis() > 1_700_000_000_000);
}

#[test]
fn a_new_project_is_named_after_its_folder() {
    let mut projects = Projects::default();
    assert_eq!(projects.name_for("/work/norma"), "norma");
    for expected in ["norma", "norma 2", "norma 3"] {
        let name = projects.name_for(Path::new("/work/norma"));
        assert_eq!(name, expected);
        // Whatever it says, `add` takes.
        projects
            .add(&name, paths(&["/work/norma"]), None, 10)
            .unwrap();
    }
    // Capitals aside, as `add` tells names apart.
    assert_eq!(projects.name_for(PathBuf::from("/other/NORMA")), "NORMA 4");
    let id = projects.all()[0].id.clone();
    projects.rename(&id, "Docs 2").unwrap();
    assert_eq!(projects.name_for("/x/docs"), "docs");
    projects.add("docs", &[], None, 11).unwrap();
    assert_eq!(projects.name_for("/x/docs"), "docs 3");
    // A folder with no last component is named by all of it.
    assert_eq!(projects.name_for("/"), "/");
    assert_eq!(projects.name_for(""), "Project");
}

#[test]
fn the_projects_are_kept_and_read_back() {
    let temp = temp_folder("kept");
    let file = temp.join("nested/projects.json");
    let store = Store::new(file.clone());
    // No file: no projects, and nothing was ever kept.
    assert!(!store.exists());
    assert!(store.load().is_empty());

    let mut projects = Projects::default();
    let norma = projects
        .add("norma", paths(&["/work/norma", "/work/docs"]), None, 10)
        .unwrap();
    let team = projects
        .add(
            "team 😀",
            &[],
            Some(PathBuf::from("/work/team.norma-workspace")),
            20,
        )
        .unwrap();
    assert!(projects.set_adopted(&norma, true));
    assert!(!projects.set_adopted(&norma, true));
    assert!(!projects.set_adopted(&ProjectId::from("nobody"), true));
    store.save(1, &projects).unwrap();
    assert!(store.exists());
    assert_eq!(store.load(), projects);
    // And by a later run, which starts with nothing in mind.
    assert_eq!(Store::new(file.clone()).load(), projects);
    // As text, whatever order its parts are written in: `workspace_file`
    // and `adopted` only when set.
    let written: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        written,
        serde_json::json!({
            "projects": [
                {
                    "id": team.as_str(),
                    "name": "team 😀",
                    "folders": [],
                    "workspace_file": "/work/team.norma-workspace",
                    "created": 20,
                    "opened": 20
                },
                {
                    "id": norma.as_str(),
                    "name": "norma",
                    "folders": ["/work/docs", "/work/norma"],
                    "created": 10,
                    "opened": 10,
                    "adopted": true
                }
            ]
        })
    );

    // Older projects that arrive late are dropped; newer ones are kept.
    store.save(0, &Projects::default()).unwrap();
    assert_eq!(store.load(), projects);
    let mut newer = projects.clone();
    newer.rename(&team, "team").unwrap();
    newer.opened(&norma, 30);
    store.save(2, &newer).unwrap();
    assert_eq!(store.load(), newer);
    assert_eq!(names(&store.load()), ["norma", "team"]);
    store.save(1, &projects).unwrap();
    assert_eq!(store.load(), newer);
    fs::remove_dir_all(temp).ok();
}

#[test]
fn whatever_the_file_there_is_an_answer() {
    let temp = temp_folder("broken");
    let file = temp.join("projects.json");
    let store = Store::new(file.clone());
    for broken in [
        "",
        "not json",
        "[]",
        "{}",
        "3",
        "{\"projects\": 3}",
        "{\"projects\": {}}",
        "{\"projects\": [3, null, \"x\", [], {}]}",
        "\u{feff}{\"projects\": []}",
    ] {
        fs::write(&file, broken).unwrap();
        assert!(store.load().is_empty(), "{broken}");
    }
    // Bytes that are no text at all.
    fs::write(&file, [0xff, 0xfe, 0x00, 0x7b]).unwrap();
    assert!(store.load().is_empty());

    // What is understood is used and put right; the rest is passed over.
    fs::write(
        &file,
        r#"{"projects": [
            {"id": "a1", "name": " app ", "folders": ["/w/zeta", 4, "", "/w/Alpha", "/w/zeta"],
             "created": 5, "opened": 7, "adopted": true, "more": [1]},
            {"id": "a1", "name": "the same id again"},
            {"name": "no id"},
            {"id": "", "name": "a blank id"},
            {"id": 7, "name": "an id that is no text"},
            {"id": "b2", "name": "APP", "opened": 9},
            {"id": "c3", "folders": ["/w/docs"], "opened": "soon", "adopted": "yes"},
            {"id": "d4", "name": "  ", "workspace_file": "/w/team.norma-workspace",
             "folders": "none"},
            {"id": "e5", "workspace_file": 3, "created": -4}
        ]}"#,
    )
    .unwrap();
    let projects = store.load();
    let read: Vec<(&str, &str)> = projects
        .all()
        .iter()
        .map(|project| (project.id.as_str(), project.name.as_str()))
        .collect();
    // The newest opened first; then, opened at one moment, by name. A
    // name another has is told apart, in the order of the file; one
    // missing is the folder's, the file's, or `Project`.
    assert_eq!(
        read,
        [
            ("b2", "APP 2"),
            ("a1", "app"),
            ("c3", "docs"),
            ("e5", "Project"),
            ("d4", "team"),
        ]
    );
    let app = projects.get(&ProjectId::from("a1")).unwrap();
    assert_eq!(app.folders, paths(&["/w/Alpha", "/w/zeta"]));
    assert_eq!((app.created, app.opened, app.adopted), (5, 7, true));
    let docs = projects.get(&ProjectId::from("c3")).unwrap();
    assert_eq!((docs.created, docs.opened, docs.adopted), (0, 0, false));
    let team = projects.get(&ProjectId::from("d4")).unwrap();
    assert_eq!(
        team.workspace_file,
        Some(PathBuf::from("/w/team.norma-workspace"))
    );
    assert!(team.folders.is_empty());
    assert_eq!(
        projects.get(&ProjectId::from("e5")).unwrap().workspace_file,
        None
    );
    // What was read is written and read back as it is.
    store.save(1, &projects).unwrap();
    assert_eq!(store.load(), projects);
    fs::remove_dir_all(temp).ok();
}

#[test]
fn every_start_of_a_projects_file_is_read() {
    let mut projects = Projects::default();
    projects
        .add(
            "norma 😀 ж",
            paths(&["/work/nörma", "/work/docs"]),
            None,
            10,
        )
        .unwrap();
    projects
        .add(
            "team",
            &[],
            Some(PathBuf::from("/work/team.norma-workspace")),
            20,
        )
        .unwrap();
    let id = projects.all()[0].id.clone();
    projects.set_adopted(&id, true);
    let text = serde_json::to_string_pretty(&projects.to_json()).unwrap();
    for end in 0..=text.len() {
        // Cut anywhere, inside a letter of several bytes too.
        let start = String::from_utf8_lossy(&text.as_bytes()[..end]);
        let read = serde_json::from_str::<Value>(&start)
            .map(|value| Projects::from_json(&value))
            .unwrap_or_default();
        assert!(read.all().len() <= 2);
    }
    let whole: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(Projects::from_json(&whole), projects);
}

#[test]
fn the_first_projects_are_made_of_what_was_opened_lately() {
    let entries = [
        recent::Entry::Folders(paths(&["/work/zeta", "/work/App"])),
        recent::Entry::Workspace(PathBuf::from("/work/team.norma-workspace")),
        recent::Entry::Folders(paths(&["/other/app"])),
        // The same folders as the first, in another order: one project.
        recent::Entry::Folders(paths(&["/work/App", "/work/zeta"])),
        recent::Entry::Workspace(PathBuf::from("/elsewhere/App.norma-workspace")),
        recent::Entry::Workspace(PathBuf::from("/work/team.norma-workspace")),
        recent::Entry::Folders(Vec::new()),
    ];
    let projects = from_recent(&entries, 1000);
    // In the order of the list, each named after its first folder (the
    // first by name, as the tree has it) or its file, told apart capitals
    // aside.
    assert_eq!(names(&projects), ["App", "team", "app 2", "App 3"]);
    let all = projects.all();
    assert_eq!(all[0].folders, paths(&["/work/App", "/work/zeta"]));
    assert_eq!(all[0].workspace_file, None);
    assert!(all[1].folders.is_empty());
    assert_eq!(
        all[1].workspace_file,
        Some(PathBuf::from("/work/team.norma-workspace"))
    );
    assert_eq!(all[2].folders, paths(&["/other/app"]));
    assert_eq!(
        all[3].workspace_file,
        Some(PathBuf::from("/elsewhere/App.norma-workspace"))
    );
    let opened: Vec<u64> = all.iter().map(|project| project.opened).collect();
    assert_eq!(opened, [1000, 999, 998, 996]);
    for project in all {
        assert_eq!(project.created, 1000);
        // What was kept for it before is still to be copied, from here.
        assert!(!project.adopted);
        assert_eq!(
            project.old_key(),
            Key::of(project.workspace_file.as_deref(), &project.folders)
        );
        assert!(project.old_key().is_some());
    }
    let ids: std::collections::HashSet<&ProjectId> =
        all.iter().map(|project| &project.id).collect();
    assert_eq!(ids.len(), 4);
    // They are found again by what they were made of.
    assert_eq!(
        projects
            .of_folders(&paths(&["/work/zeta", "/work/App"]))
            .map(|project| project.name.as_str()),
        Some("App")
    );
    assert_eq!(
        projects
            .of_workspace_file(Path::new("/work/team.norma-workspace"))
            .map(|project| project.name.as_str()),
        Some("team")
    );
    // Nothing opened lately: no projects. A time too small is no panic.
    assert!(from_recent(&[], 1000).is_empty());
    assert_eq!(from_recent(&entries, 1).all().len(), 4);
    // They are kept as any others are.
    let temp = temp_folder("recent");
    let store = Store::new(temp.join("projects.json"));
    store.save(1, &projects).unwrap();
    assert_eq!(store.load(), projects);
    fs::remove_dir_all(temp).ok();
}

#[test]
fn the_scratch_folder_is_made_once_and_never_emptied() {
    let temp = temp_folder("scratch");
    let app = temp.join("Norma");
    let folder = scratch(&app).unwrap();
    assert_eq!(folder, app.join("scratch"));
    assert!(folder.is_dir());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    // What is put there stays, however often it is asked for.
    fs::write(folder.join("notes.md"), "kept").unwrap();
    assert_eq!(scratch(&app).unwrap(), folder);
    assert_eq!(fs::read_to_string(folder.join("notes.md")).unwrap(), "kept");
    // Where a file is in the way, an error, not a panic.
    fs::write(temp.join("file"), "").unwrap();
    assert!(scratch(&temp.join("file")).is_err());
    fs::remove_dir_all(temp).ok();
}

#[test]
fn a_project_takes_over_what_was_kept_for_its_folders() {
    let temp = temp_folder("adopt");
    let sessions = session::Store::new(temp.join("sessions"));
    let chats = chats::Store::new(temp.join("chats"));
    let issues = issues::Store::new(temp.join("issues"));
    let folders = paths(&["/work/app", "/work/docs"]);
    let old = Key::of(None, &folders).unwrap();

    // What was kept before there were projects.
    let (first, second) = (chat("first"), chat("second"));
    chats.save(1, &old, &first).unwrap();
    chats.save(1, &old, &second).unwrap();
    let (task, other) = (Issue::new(1, "Fix save"), Issue::new(2, "Other"));
    issues.save(1, &old, &task).unwrap();
    issues.save(1, &old, &other).unwrap();
    let epic = Epic::new("Editor");
    issues.save_epic(1, &old, &epic).unwrap();
    let mut thread = Thread::default();
    thread.add(Entry::note("a note"));
    issues.save_thread(1, &old, &task.id, &thread).unwrap();
    sessions.save(1, &old, &session("old")).unwrap();

    let mut projects = Projects::default();
    let id = projects.add("app", &folders, None, 10).unwrap();
    let project = projects.get(&id).unwrap().clone();
    assert_eq!(project.old_key(), Some(old.clone()));
    let new = project.key();
    assert!(chats.list(&new).is_empty());

    // The project has a conversation of its own already, with the id of
    // one kept before: it is left as it is.
    let mut own = first.clone();
    own.title = "the project's own".to_string();
    chats.save(1, &new, &own).unwrap();

    let adopted = adopt(&old, &new, Some(&sessions), Some(&chats), Some(&issues)).unwrap();
    assert_eq!(
        adopted,
        Adopted {
            session: true,
            chats: 1,
            issues: 2,
        }
    );
    assert!(!adopted.is_nothing());
    assert_eq!(chats.load(&new, &first.id).unwrap(), own);
    assert_eq!(chats.load(&new, &second.id).unwrap(), second);
    assert_eq!(chats.list(&new).len(), 2);
    assert_eq!(issues.list(&new).len(), 2);
    assert_eq!(issues.load(&new, &task.id).unwrap(), task);
    assert_eq!(issues.list_epics(&new), std::slice::from_ref(&epic));
    assert_eq!(issues.load_thread(&new, &task.id).unwrap(), thread);
    assert_eq!(sessions.load(&new), Some(session("old")));

    // Copied, not moved: all of it is still kept as it was.
    assert_eq!(chats.load(&old, &first.id).unwrap(), first);
    assert_eq!(chats.list(&old).len(), 2);
    assert_eq!(issues.list(&old).len(), 2);
    assert_eq!(issues.list_epics(&old), [epic]);
    assert_eq!(issues.load_thread(&old, &task.id).unwrap(), thread);
    assert_eq!(sessions.load(&old), Some(session("old")));

    // What the project has since is never written over, and a second
    // time copies nothing.
    let mut changed = second.clone();
    changed.title = "changed in the project".to_string();
    chats.save(2, &new, &changed).unwrap();
    let mut done = task.clone();
    done.rename("Fix save, done");
    issues.save(2, &new, &done).unwrap();
    sessions.save(2, &new, &session("new")).unwrap();
    let again = adopt(&old, &new, Some(&sessions), Some(&chats), Some(&issues)).unwrap();
    assert_eq!(again, Adopted::default());
    assert!(again.is_nothing());
    assert_eq!(chats.load(&new, &second.id).unwrap(), changed);
    assert_eq!(issues.load(&new, &task.id).unwrap(), done);
    assert_eq!(sessions.load(&new), Some(session("new")));
    // Nor by a later run, which has nothing in mind.
    let later = (
        session::Store::new(temp.join("sessions")),
        chats::Store::new(temp.join("chats")),
        issues::Store::new(temp.join("issues")),
    );
    let again = adopt(&old, &new, Some(&later.0), Some(&later.1), Some(&later.2)).unwrap();
    assert!(again.is_nothing());
    assert_eq!(later.1.load(&new, &second.id).unwrap(), changed);
    assert_eq!(later.2.load(&new, &task.id).unwrap(), done);
    assert_eq!(later.0.load(&new), Some(session("new")));

    // What is kept for the project stays where it is whatever folders it
    // has, and when it is forgotten.
    assert!(projects.attach(&id, "/work/more"));
    assert!(projects.detach(&id, "/work/app"));
    assert_eq!(projects.get(&id).unwrap().key(), new);
    assert!(projects.remove(&id));
    assert_eq!(chats.list(&new).len(), 2);
    assert_eq!(issues.list(&new).len(), 2);
    assert_eq!(sessions.load(&new), Some(session("new")));
    fs::remove_dir_all(temp).ok();
}

#[test]
fn adopting_takes_only_the_stores_given_and_only_what_is_there() {
    let temp = temp_folder("adopt-some");
    let sessions = session::Store::new(temp.join("sessions"));
    let chats = chats::Store::new(temp.join("chats"));
    let issues = issues::Store::new(temp.join("issues"));
    let file = PathBuf::from("/work/team.norma-workspace");
    let old = Key::of(Some(&file), &[]).unwrap();
    let new = Key::project(&ProjectId::new());

    // Nothing kept: nothing copied, and nothing made on disk.
    let nothing = adopt(&old, &new, Some(&sessions), Some(&chats), Some(&issues)).unwrap();
    assert!(nothing.is_nothing());
    assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
    assert!(adopt(&old, &new, None, None, None).unwrap().is_nothing());

    let kept = chat("kept");
    chats.save(1, &old, &kept).unwrap();
    issues.save(1, &old, &Issue::new(1, "task")).unwrap();
    sessions.save(1, &old, &session("old")).unwrap();
    // One store at a time.
    let only_chats = adopt(&old, &new, None, Some(&chats), None).unwrap();
    assert_eq!(
        only_chats,
        Adopted {
            chats: 1,
            ..Adopted::default()
        }
    );
    assert!(issues.list(&new).is_empty());
    assert_eq!(sessions.load(&new), None);
    let rest = adopt(&old, &new, Some(&sessions), Some(&chats), Some(&issues)).unwrap();
    assert_eq!(
        rest,
        Adopted {
            session: true,
            chats: 0,
            issues: 1,
        }
    );
    // A key is not adopted from itself, and the place with no project
    // takes what it is given as any key does.
    assert!(
        adopt(&old, &old, Some(&sessions), Some(&chats), Some(&issues))
            .unwrap()
            .is_nothing()
    );
    let none = Key::no_project();
    assert_eq!(
        adopt(&new, &none, None, Some(&chats), None).unwrap().chats,
        1
    );
    assert_eq!(chats.load(&none, &kept.id).unwrap(), kept);
    assert_eq!(chats.load(&old, &kept.id).unwrap(), kept);
    fs::remove_dir_all(temp).ok();
}
