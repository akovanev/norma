use super::*;

fn temp_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("norma-issues-{name}-{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn key(folder: &str) -> Key {
    Key::of(None, &[PathBuf::from(folder)]).unwrap()
}

fn issue(number: u32, title: &str) -> Issue {
    let mut issue = Issue::new(number, title);
    issue.description = "# Why\n\nbecause 😀".to_string();
    issue.status = Status::InProgress;
    issue.labels = vec!["bug".to_string(), "ui".to_string()];
    issue.needs = vec!["abc-1".to_string()];
    issue
}

#[test]
fn statuses() {
    assert_eq!(Status::default(), Status::Open);
    let labels: Vec<&str> = Status::ALL.iter().map(|status| status.label()).collect();
    assert_eq!(labels, ["Not started", "In progress", "Done", "Closed"]);
    let overs: Vec<bool> = Status::ALL.iter().map(|status| status.is_over()).collect();
    assert_eq!(overs, [false, false, true, true]);
    let mut status = Status::Open;
    let mut seen = Vec::new();
    for _ in 0..4 {
        status = status.next();
        seen.push(status);
    }
    assert_eq!(
        seen,
        [
            Status::InProgress,
            Status::Done,
            Status::Closed,
            Status::Open
        ]
    );
    assert_eq!(
        serde_json::to_string(&Status::InProgress).unwrap(),
        "\"in_progress\""
    );
}

#[test]
fn a_new_issue_is_open_and_trimmed() {
    let made = Issue::new(3, "  Fix it \n");
    assert_eq!(made.title, "Fix it");
    assert_eq!(made.number, 3);
    assert_eq!(made.status, Status::Open);
    assert_eq!(made.created, made.updated);
    assert!(is_id(&made.id));
    assert_ne!(made.id, Issue::new(3, "x").id);
}

#[test]
fn status_and_title_are_changed() {
    let mut made = Issue::new(1, "first");
    made.updated = 5;
    assert!(!made.set_status(Status::Open));
    assert_eq!(made.updated, 5);
    assert!(made.set_status(Status::Done));
    assert_eq!(made.status, Status::Done);
    assert!(made.updated >= 5);

    made.updated = 5;
    assert!(!made.rename("  \n"));
    assert!(!made.rename(" first "));
    assert_eq!(made.updated, 5);
    assert!(made.rename("  second "));
    assert_eq!(made.title, "second");
    assert!(made.updated >= 5);

    // A description is kept as it is written, blanks and all.
    made.updated = 5;
    assert!(!made.describe(""));
    assert_eq!(made.updated, 5);
    let text = "# Заголовок\n\n- one\n- `two`\n";
    assert!(made.describe(text));
    assert_eq!(made.description, text);
    assert!(made.updated >= 5);
    made.updated = 5;
    assert!(!made.describe(text));
    assert_eq!(made.updated, 5);
}

#[test]
fn the_next_number() {
    assert_eq!(next_number(&[]), 1);
    let issues = [issue(4, "a"), issue(9, "b"), issue(2, "c")];
    assert_eq!(next_number(&issues), 10);
    assert_eq!(next_number(&[issue(u32::MAX, "z")]), u32::MAX);
}

#[test]
fn those_not_over_come_first_then_the_newest() {
    let mut one = issue(1, "one");
    let mut two = issue(2, "two");
    let mut three = issue(3, "three");
    let mut four = issue(4, "four");
    one.status = Status::Open;
    two.status = Status::Done;
    three.status = Status::InProgress;
    four.status = Status::Closed;
    let titles: Vec<String> = sorted(vec![one, two, three, four])
        .into_iter()
        .map(|issue| issue.title)
        .collect();
    assert_eq!(titles, ["three", "one", "four", "two"]);
}

#[test]
fn an_issue_is_kept_and_read_again() {
    let store = Store::new(temp_folder("kept"));
    let work = key("/work/app");
    let first = issue(1, "first");
    store.save(1, &work, &first).unwrap();
    assert_eq!(store.load(&work, &first.id).unwrap(), first);
    // As it says what it was kept for, another key does not see it.
    assert!(store.list(&key("/work/other")).is_empty());
    assert!(store.load(&key("/work/other"), &first.id).is_err());

    let second = issue(2, "second");
    store.save(2, &work, &second).unwrap();
    let listed: Vec<String> = store
        .list(&work)
        .into_iter()
        .map(|issue| issue.title)
        .collect();
    assert_eq!(listed, ["second", "first"]);
    assert_eq!(store.list(&work)[1], first);
}

#[test]
fn two_keys_are_kept_apart() {
    let store = Store::new(temp_folder("apart"));
    let (a, b) = (key("/work/a"), key("/work/b"));
    store.save(1, &a, &issue(1, "in a")).unwrap();
    store.save(1, &b, &issue(1, "in b")).unwrap();
    assert_eq!(store.list(&a)[0].title, "in a");
    assert_eq!(store.list(&b)[0].title, "in b");
    assert_eq!(store.list(&a).len(), 1);
}

#[test]
fn a_file_kept_for_another_key_is_passed_over() {
    let folder = temp_folder("collision");
    let store = Store::new(folder.clone());
    let (a, b) = (key("/work/a"), key("/work/b"));
    let kept = issue(1, "in a");
    store.save(1, &a, &kept).unwrap();
    // Put it where b's would be, as a hash collision would.
    fs::rename(store.folder_of(&a), store.folder_of(&b)).unwrap();
    assert!(store.list(&b).is_empty());
    assert!(store.load(&b, &kept.id).is_err());
}

#[test]
fn the_newest_turn_wins() {
    let store = Store::new(temp_folder("turns"));
    let work = key("/work/app");
    let mut kept = issue(1, "newer");
    store.save(5, &work, &kept).unwrap();
    let newer = kept.clone();
    kept.title = "older".to_string();
    store.save(4, &work, &kept).unwrap();
    assert_eq!(store.load(&work, &kept.id).unwrap(), newer);
    // Forgotten, it stays forgotten whatever arrives late.
    store.delete(&work, &kept.id).unwrap();
    store.save(6, &work, &kept).unwrap();
    assert!(store.list(&work).is_empty());
    store.delete(&work, &kept.id).unwrap();
}

#[test]
fn what_is_not_an_issue_is_passed_over() {
    let folder = temp_folder("odd");
    let store = Store::new(folder.clone());
    let work = key("/work/app");
    store.save(1, &work, &issue(1, "good")).unwrap();
    let kept = store.folder_of(&work);
    fs::write(kept.join("abc.json"), "{ not json").unwrap();
    fs::write(kept.join("def.json"), "{\"id\": \"def\"}").unwrap();
    fs::write(kept.join("notes.txt"), "hello").unwrap();
    assert_eq!(store.list(&work).len(), 1);
    // A name that would lead out of the folder is refused.
    assert!(store.load(&work, "../../settings").is_err());
    assert!(store.delete(&work, "../x").is_err());
    let mut odd = issue(2, "odd");
    odd.id = "a/b".to_string();
    assert!(store.save(2, &work, &odd).is_err());
    assert!(!folder.join("a").exists());
}

#[test]
fn a_file_of_an_older_shape_is_read_with_defaults() {
    let work = key("/work/app");
    let mut json = serde_json::json!({
        "id": "abc-1",
        "number": 7,
        "title": "old",
        "created": 10,
        "updated": 20,
    });
    work.write(json.as_object_mut().unwrap());
    let read = read(&work, &json.to_string()).unwrap();
    assert_eq!(read.number, 7);
    assert_eq!(read.description, "");
    assert_eq!(read.status, Status::Open);
    assert!(read.labels.is_empty());
    assert!(read.needs.is_empty());
}

#[test]
fn issues_are_copied_to_another_key() {
    let store = Store::new(temp_folder("copy"));
    let (old, new) = (key("/work/a"), key("/work/a-and-b"));
    let one = issue(1, "one");
    let two = issue(2, "two");
    store.save(1, &old, &one).unwrap();
    store.save(1, &old, &two).unwrap();
    // `new` has its own version of one of them.
    let mut own = one.clone();
    own.title = "own".to_string();
    store.save(1, &new, &own).unwrap();

    assert_eq!(store.copy_to(&old, &new).unwrap(), 1);
    let titles: Vec<String> = store.list(&new).into_iter().map(|i| i.title).collect();
    assert_eq!(titles, ["two", "own"]);
    // Nothing left to copy, and the old ones are still there.
    assert_eq!(store.copy_to(&old, &new).unwrap(), 0);
    assert_eq!(store.list(&old).len(), 2);
    assert_eq!(store.copy_to(&key("/none"), &new).unwrap(), 0);
}

#[test]
fn every_start_of_an_issue_is_read() {
    let work = key("/work/app");
    let mut kept = issue(1, "größe 日本語 😀");
    kept.description = "naïve — ✓ 😀\n- item".to_string();
    let mut json = serde_json::to_value(&kept).unwrap();
    work.write(json.as_object_mut().unwrap());
    let text = serde_json::to_string(&json).unwrap();
    assert_eq!(read(&work, &text), Some(kept));
    for end in 0..=text.len() {
        if text.is_char_boundary(end) {
            // Whatever it is, an answer and not a panic.
            let _ = read(&work, &text[..end]);
        }
    }
}

const REAL: &str = r#"{"id":"66351b9b3c852-5","number":4,"title":"Test4","description":"This is my *first* task.","status":"open","labels":[],"needs":[],"created":1798052519331,"updated":1798056610655,"folders":["/p"]}"#;

#[test]
fn a_real_file_of_today_is_read_unchanged() {
    let read = read(&key("/p"), REAL).unwrap();
    assert_eq!(read.id, "66351b9b3c852-5");
    assert_eq!(read.number, 4);
    assert_eq!(read.description, "This is my *first* task.");
    assert_eq!(read.status, Status::Open);
    assert_eq!(read.created, 1798052519331);
    assert_eq!(read.updated, 1798056610655);
    assert_eq!(read.summary, "");
    assert_eq!(read.parent, None);
    assert_eq!(read.epic, None);
    assert_eq!(read.branch, None);
    assert!(read.links.is_empty());
    // Written again, nothing new is added.
    let json = serde_json::to_value(&read).unwrap();
    let object = json.as_object().unwrap();
    for name in ["summary", "parent", "epic", "branch", "links"] {
        assert!(!object.contains_key(name), "{name}");
    }
}

fn full(number: u32) -> Issue {
    let mut full = issue(number, "größe 日本語 😀");
    full.summary = "naïve — ✓ 😀".to_string();
    full.parent = Some("abc-2".to_string());
    full.epic = Some("abc-3".to_string());
    full.branch = Some("feature/ü".to_string());
    full.add_link("https://example.com/pull/1", "PR 😀");
    full
}

#[test]
fn a_file_with_every_field_roundtrips() {
    let store = Store::new(temp_folder("full"));
    let work = key("/work/app");
    let kept = full(1);
    store.save(1, &work, &kept).unwrap();
    assert_eq!(store.load(&work, &kept.id).unwrap(), kept);
}

fn every_start(text: &str, mut each: impl FnMut(&str)) {
    for end in 0..=text.len() {
        if text.is_char_boundary(end) {
            each(&text[..end]);
        }
    }
}

#[test]
fn every_start_of_a_full_issue_an_epic_and_a_thread_is_read() {
    let work = key("/work/app");
    let kept = full(1);
    let mut json = serde_json::to_value(&kept).unwrap();
    work.write(json.as_object_mut().unwrap());
    let text = serde_json::to_string(&json).unwrap();
    assert_eq!(read(&work, &text), Some(kept));
    every_start(&text, |start| {
        let _ = read(&work, start);
    });

    let epic = Epic::new("Épique 日本語 😀");
    let mut json = serde_json::to_value(&epic).unwrap();
    work.write(json.as_object_mut().unwrap());
    let text = serde_json::to_string(&json).unwrap();
    assert_eq!(read_as(&work, &text, |e: &Epic| &e.id), Some(epic));
    every_start(&text, |start| {
        let _ = read_as(&work, start, |e: &Epic| &e.id);
    });

    let mut thread = Thread::default();
    thread.add(Entry::from_model(
        EntryKind::Review,
        "Opus ✓",
        "naïve 😀\n- item",
        Some("abc-9"),
    ));
    let mut json = serde_json::to_value(&thread).unwrap();
    work.write(json.as_object_mut().unwrap());
    let text = serde_json::to_string(&json).unwrap();
    assert_eq!(
        super::thread::read_thread(&work, &text),
        Some(thread.clone())
    );
    every_start(&text, |start| {
        // Never a panic, and never read as an empty discussion.
        if let Some(read) = super::thread::read_thread(&work, start) {
            assert_eq!(read, thread);
        }
    });
    // The same of a valid file of a shape this build does not know.
    let odd = kept_text(
        &work,
        serde_json::json!({"entries": [{"id": "abc-1", "kind": "poll 😀"}, {"text": "no id"}]}),
    );
    every_start(&odd, |start| {
        assert_eq!(super::thread::read_thread(&work, start), None);
    });
}

#[test]
fn the_new_fields_are_changed() {
    let mut made = Issue::new(1, "a");
    made.updated = 5;
    assert!(!made.summarize(""));
    assert!(made.summarize("short "));
    assert_eq!(made.summary, "short ");
    assert!(made.updated >= 5);
    made.updated = 5;
    assert!(!made.move_to(None));
    assert!(made.move_to(Some("e-1")));
    assert!(!made.move_to(Some("e-1")));
    assert!(made.move_to(None));
    assert_eq!(made.epic, None);
    assert!(made.updated >= 5);

    assert!(!made.add_link("  ", "x"));
    assert!(made.add_link(" https://a.b/1 ", " PR "));
    assert!(!made.add_link("https://a.b/1", "again"));
    assert_eq!(made.links.len(), 1);
    assert_eq!(made.links[0].url, "https://a.b/1");
    assert_eq!(made.links[0].title, "PR");
    assert!(!made.remove_link("https://nope"));
    assert!(made.remove_link("https://a.b/1"));
    assert!(made.links.is_empty());
    // Only http and https: anything else is no link, and changes nothing.
    made.updated = 5;
    for refused in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "ftp://a.b/1",
        "a.b/1",
    ] {
        assert!(!made.add_link(refused, "x"), "{refused}");
    }
    assert!(made.links.is_empty());
    assert_eq!(made.updated, 5);
    assert!(made.add_link("HTTP://A.B/2", ""));
}

#[test]
fn a_branch_is_set_and_forgotten() {
    let mut made = Issue::new(1, "a");
    made.updated = 5;
    assert!(!made.set_branch(None));
    assert!(!made.set_branch(Some("  ")));
    assert_eq!(made.updated, 5);
    assert!(made.set_branch(Some(" task-1-a ")));
    assert_eq!(made.branch.as_deref(), Some("task-1-a"));
    assert!(made.updated >= 5);
    made.updated = 5;
    assert!(!made.set_branch(Some("task-1-a")));
    assert_eq!(made.updated, 5);
    assert!(made.set_branch(None));
    assert_eq!(made.branch, None);
    assert!(made.updated >= 5);
}

#[test]
fn subtasks_are_one_level() {
    let mut parent = Issue::new(1, "parent");
    parent.epic = Some("e-1".to_string());
    let child = Issue::new_subtask(2, " child ", &parent).unwrap();
    assert_eq!(child.parent.as_deref(), Some(parent.id.as_str()));
    assert_eq!(child.epic.as_deref(), Some("e-1"));
    assert_eq!(child.title, "child");
    assert!(Issue::new_subtask(3, "grandchild", &child).is_none());

    let mut other = Issue::new(4, "other");
    assert!(!other.set_parent(Some(&child)));
    assert!(!other.set_parent(Some(&other.clone())));
    assert!(other.set_parent(Some(&parent)));
    assert!(!other.set_parent(Some(&parent)));
    assert!(other.set_parent(None));

    let all = [parent.clone(), child.clone(), other.clone()];
    assert!(can_parent(&all, &other.id, &parent.id));
    assert!(!can_parent(&all, &parent.id, &other.id)); // has a subtask
    assert!(!can_parent(&all, &other.id, &child.id)); // parent is a subtask
    assert!(!can_parent(&all, &other.id, &other.id));
    assert!(!can_parent(&all, &other.id, "nope"));
}

fn numbered(number: u32, parent: Option<&str>, status: Status) -> Issue {
    let mut made = Issue::new(number, &format!("t{number}"));
    made.id = format!("a{number}");
    made.parent = parent.map(str::to_string);
    made.status = status;
    made
}

#[test]
fn subtasks_top_level_progress_and_ids() {
    let issues = vec![
        numbered(1, None, Status::Open),
        numbered(5, Some("a1"), Status::Done),
        numbered(3, Some("a1"), Status::Open),
        numbered(4, Some("a1"), Status::Closed),
        numbered(6, Some("a1"), Status::InProgress),
        numbered(7, Some("a1"), Status::Done),
        numbered(2, Some("gone"), Status::Open),
    ];
    let numbers: Vec<u32> = subtasks_of(&issues, "a1")
        .iter()
        .map(|i| i.number)
        .collect();
    assert_eq!(numbers, [3, 4, 5, 6, 7]);
    assert!(subtasks_of(&issues, "a2").is_empty());
    let tops: Vec<u32> = top_level(&issues).iter().map(|i| i.number).collect();
    assert_eq!(tops, [1, 2]); // the orphan is not lost

    let progress = Progress::of(&subtasks_of(&issues, "a1"));
    assert_eq!(
        progress,
        Progress {
            not_started: 1,
            in_progress: 1,
            done: 2,
            closed: 1
        }
    );
    assert_eq!(progress.total(), 5);
    assert_eq!(progress.label(), "3/5 done");
    assert_eq!(progress.over(), 3);
    assert_eq!(
        progress.words(),
        "1 in progress · 2 done · 1 closed · 1 not started"
    );
    let two_open = Progress {
        not_started: 2,
        ..Progress::default()
    };
    assert_eq!(two_open.words(), "2 not started");
    assert_eq!(Progress::of(&[]).label(), "");
    assert_eq!(Progress::of(&[]).words(), "");
    assert_eq!(
        with_subtasks(&issues, "a1"),
        ["a1", "a3", "a4", "a5", "a6", "a7"]
    );
    assert_eq!(with_subtasks(&issues, "a2"), ["a2"]);
    assert_eq!(with_subtasks(&issues, "zz"), ["zz"]);
    assert_eq!(next_number(&issues), 8);
}

fn epic(name: &str, id: &str, created: u64) -> Epic {
    let mut made = Epic::new(name);
    made.id = id.to_string();
    made.created = created;
    made
}

#[test]
fn epics_are_named_and_sorted() {
    let mut made = Epic::new("  Big ");
    assert_eq!(made.name, "Big");
    made.updated = 5;
    assert!(!made.rename("  "));
    assert!(!made.rename("Big"));
    assert!(made.rename("Bigger"));
    assert!(made.updated >= 5);
    assert!(!made.set_archived(false));
    assert!(made.set_archived(true));

    let mut epics = vec![
        epic("beta", "a2", 30),
        epic("Alpha", "a1", 20),
        epic("alpha", "a0", 40),
        epic("Gamma", "a3", 10),
    ];
    let ids = |epics: &[Epic]| epics.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
    sort_epics(&mut epics, EpicSort::default());
    assert_eq!(ids(&epics), ["a0", "a1", "a2", "a3"]);
    let by = |by, descending| EpicSort { by, descending };
    sort_epics(&mut epics, by(SortBy::Name, true));
    assert_eq!(ids(&epics), ["a3", "a2", "a1", "a0"]);
    sort_epics(&mut epics, by(SortBy::Date, false));
    assert_eq!(ids(&epics), ["a3", "a1", "a2", "a0"]);
    sort_epics(&mut epics, by(SortBy::Date, true));
    assert_eq!(ids(&epics), ["a0", "a2", "a1", "a3"]);
}

fn in_epic(number: u32, epic: Option<&str>, status: Status) -> Issue {
    let mut made = numbered(number, None, status);
    made.epic = epic.map(str::to_string);
    made
}

#[test]
fn issues_are_grouped_under_epics() {
    let mut old = epic("Old", "a9", 1);
    old.archived = true;
    let epics = vec![
        epic("Zed", "a1", 10),
        epic("Ann", "a2", 20),
        epic("Empty", "a3", 30),
        old,
    ];
    let issues = vec![
        in_epic(1, Some("a1"), Status::Done),
        in_epic(2, Some("a1"), Status::Open),
        in_epic(3, Some("a2"), Status::Open),
        in_epic(4, None, Status::Open),
        in_epic(5, Some("gone"), Status::Open),
        in_epic(6, Some("a9"), Status::Open),
        numbered(7, Some("nowhere"), Status::Open), // an orphan subtask
    ];
    let shape = |groups: Vec<Group>| -> Vec<(Option<String>, Vec<u32>)> {
        groups
            .into_iter()
            .map(|g| {
                (
                    g.epic.map(|e| e.name),
                    g.issues.iter().map(|i| i.number).collect(),
                )
            })
            .collect()
    };
    let name_up = EpicSort::default();
    let got = shape(grouped(&issues, &epics, name_up, false));
    assert_eq!(
        got,
        [
            (Some("Ann".to_string()), vec![3]),
            (Some("Empty".to_string()), vec![]),
            (Some("Zed".to_string()), vec![2, 1]),
            // 7 is an orphan (its parent is not there): at the top.
            (None, vec![7, 5, 4]),
        ]
    );
    let by_date = EpicSort {
        by: SortBy::Date,
        descending: true,
    };
    let got = shape(grouped(&issues, &epics, by_date, true));
    let names: Vec<_> = got.iter().map(|g| g.0.clone()).collect();
    assert_eq!(
        names,
        [
            Some("Empty".to_string()),
            Some("Ann".to_string()),
            Some("Zed".to_string()),
            Some("Old".to_string()),
            None
        ]
    );
    assert_eq!(got[3].1, [6]);
    // Nothing loose: no last group.
    let only = [in_epic(1, Some("a1"), Status::Open)];
    assert_eq!(grouped(&only, &epics, name_up, false).len(), 3);
}

#[test]
fn epics_are_kept_listed_and_deleted_without_their_tasks() {
    let store = Store::new(temp_folder("epics"));
    let work = key("/work/app");
    let (b, a) = (Epic::new("beta"), Epic::new("Alpha"));
    store.save_epic(1, &work, &b).unwrap();
    store.save_epic(1, &work, &a).unwrap();
    let mut task = issue(1, "in b");
    task.epic = Some(b.id.clone());
    store.save(1, &work, &task).unwrap();

    let names: Vec<String> = store
        .list_epics(&work)
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["Alpha", "beta"]);
    assert_eq!(store.load_epic(&work, &b.id).unwrap(), b);
    assert!(store.list_epics(&key("/work/other")).is_empty());
    // The issue list does not take the epics for issues.
    assert_eq!(store.list(&work).len(), 1);

    // Newest turn wins.
    let mut newer = b.clone();
    newer.name = "newer".to_string();
    store.save_epic(5, &work, &newer).unwrap();
    store.save_epic(4, &work, &b).unwrap();
    assert_eq!(store.load_epic(&work, &b.id).unwrap().name, "newer");

    store.delete_epic(6, &work, &b.id).unwrap();
    store.delete_epic(7, &work, &b.id).unwrap();
    assert_eq!(store.list_epics(&work).len(), 1);
    assert_eq!(store.list(&work).len(), 1);
    assert_eq!(store.list(&work)[0].epic.as_deref(), Some(b.id.as_str()));
    assert!(store.delete_epic(1, &work, "../x").is_err());
    // A file kept for another key is passed over.
    store.save_epic(1, &work, &Epic::new("x")).unwrap();
    fs::rename(store.folder_of(&work), store.folder_of(&key("/work/b"))).unwrap();
    assert!(store.list_epics(&key("/work/b")).is_empty());
}

#[test]
fn a_thread_is_edited_kept_and_deleted_with_its_issue() {
    let mut thread = Thread::default();
    let note = Entry::note("first");
    let finding = Entry::from_model(EntryKind::Finding, "Opus", "bug", Some("abc-1"));
    let (n, f) = (note.id.clone(), finding.id.clone());
    assert_eq!(note.author, "you");
    assert_eq!(note.kind, EntryKind::Note);
    thread.add(note);
    thread.add(finding);
    assert!(thread.edit(&n, "edited"));
    assert!(!thread.edit(&n, "edited"));
    assert!(!thread.edit("nope", "x"));
    assert_eq!(thread.entries[0].text, "edited");
    assert_eq!(
        serde_json::to_value(thread.entries[1].kind).unwrap(),
        "finding"
    );

    let store = Store::new(temp_folder("thread"));
    let work = key("/work/app");
    let task = issue(1, "task");
    store.save(1, &work, &task).unwrap();
    // None yet: an empty one, not an error.
    assert!(
        store
            .load_thread(&work, &task.id)
            .unwrap()
            .entries
            .is_empty()
    );
    store.save_thread(1, &work, &task.id, &thread).unwrap();
    assert_eq!(store.load_thread(&work, &task.id).unwrap(), thread);
    assert!(
        store
            .load_thread(&key("/work/other"), &task.id)
            .unwrap()
            .entries
            .is_empty()
    );
    // The issue list passes the threads folder over.
    assert_eq!(store.list(&work).len(), 1);
    store
        .save_thread(0, &work, &task.id, &Thread::default())
        .unwrap();
    assert_eq!(store.load_thread(&work, &task.id).unwrap(), thread);

    assert!(thread.remove(&f));
    assert!(!thread.remove(&f));
    assert_eq!(thread.entries.len(), 1);
    store.save_thread(2, &work, &task.id, &thread).unwrap();
    assert_eq!(store.load_thread(&work, &task.id).unwrap().entries.len(), 1);

    store.delete(&work, &task.id).unwrap();
    assert!(
        store
            .load_thread(&work, &task.id)
            .unwrap()
            .entries
            .is_empty()
    );
    let kept = store.threads_of(&work).join(format!("{}.json", task.id));
    assert!(!kept.exists());
    // What of a deleted task's discussion arrives late stays away.
    store.save_thread(99, &work, &task.id, &thread).unwrap();
    assert!(!kept.exists());
    // A thread kept alone can be deleted, and a bad name is refused.
    store.save_thread(3, &work, "abc-1", &thread).unwrap();
    store.delete_thread(4, &work, "abc-1").unwrap();
    assert!(store.save_thread(1, &work, "../x", &thread).is_err());
    assert!(store.load_thread(&work, "../x").is_err());
    // Not readable: an error, and the file is left as it is.
    fs::create_dir_all(store.threads_of(&work)).unwrap();
    let bad = store.threads_of(&work).join("abc-2.json");
    fs::write(&bad, "{ bad").unwrap();
    let error = store.load_thread(&work, "abc-2").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::read_to_string(&bad).unwrap(), "{ bad");
}

/// `json` (an object) as a thread's file kept for `key` says it.
fn kept_text(key: &Key, mut json: serde_json::Value) -> String {
    key.write(json.as_object_mut().unwrap());
    serde_json::to_string(&json).unwrap()
}

#[test]
fn a_thread_of_an_unknown_shape_is_never_read_as_empty() {
    let work = key("/work/app");
    let read = |json: serde_json::Value| super::thread::read_thread(&work, &kept_text(&work, json));
    // A kind this build does not know reads as a note that keeps its word,
    // and is written back with it.
    let unknown = serde_json::json!({"entries": [
        {"id": "abc-1", "kind": "question", "author": "Opus", "text": "why?", "created": 7},
        {"id": "abc-2", "kind": "review", "text": "ok"},
        {"id": "abc-3"},
    ]});
    let thread = read(unknown).unwrap();
    assert_eq!(thread.entries.len(), 3);
    let first = &thread.entries[0];
    assert_eq!(first.kind, EntryKind::Note);
    assert_eq!(first.kind_label(), "question");
    assert!(!first.is_own_note());
    assert_eq!(thread.entries[1].kind, EntryKind::Review);
    assert_eq!(thread.entries[2].kind_label(), "note");
    let written = serde_json::to_value(&thread).unwrap();
    assert_eq!(written["entries"][0]["kind"], "question");
    assert_eq!(written["entries"][1]["kind"], "review");
    assert_eq!(written["entries"][2]["kind"], "note");
    assert_eq!(serde_json::from_value::<Thread>(written).unwrap(), thread);
    // An entry with no id, entries that are not a list, or none at all:
    // the whole discussion can't be read, never an empty one.
    for shape in [
        serde_json::json!({"entries": [{"id": "abc-1"}, {"kind": "note", "text": "x"}]}),
        serde_json::json!({"entries": 5}),
        serde_json::json!({"items": []}),
        serde_json::json!({}),
        serde_json::json!({"entries": [{"id": 3}]}),
    ] {
        assert_eq!(read(shape.clone()), None, "{shape}");
    }
    assert_eq!(
        read(serde_json::json!({"entries": []})),
        Some(Thread::default())
    );

    // Through the store: an error, the file left byte for byte; and one
    // kept for another key with the same file is an error too.
    let store = Store::new(temp_folder("unknown-thread"));
    fs::create_dir_all(store.threads_of(&work)).unwrap();
    let file = store.threads_of(&work).join("abc-9.json");
    let text = kept_text(&work, serde_json::json!({"entries": [{"kind": "poll"}]}));
    fs::write(&file, &text).unwrap();
    assert!(store.load_thread(&work, "abc-9").is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    let other = kept_text(&key("/elsewhere"), serde_json::json!({"entries": []}));
    fs::write(&file, &other).unwrap();
    assert!(store.load_thread(&work, "abc-9").is_err());
    // Copying passes an unreadable one over and carries the rest.
    let fine = issue(1, "fine");
    store.save(1, &work, &fine).unwrap();
    let mut said = Thread::default();
    said.add(Entry::note("kept"));
    store.save_thread(1, &work, &fine.id, &said).unwrap();
    let to = key("/work/app-and-more");
    assert_eq!(store.copy_to(&work, &to).unwrap(), 1);
    assert_eq!(store.load_thread(&to, &fine.id).unwrap(), said);
    assert!(store.load_thread(&to, "abc-9").unwrap().entries.is_empty());
}

#[test]
fn a_deleted_thread_or_epic_takes_newer_saves() {
    let store = Store::new(temp_folder("redelete"));
    let work = key("/work/app");
    let mut thread = Thread::default();
    thread.add(Entry::note("one"));
    store.save_thread(1, &work, "abc-1", &thread).unwrap();
    // Every entry deleted: the file goes, as of turn 2.
    store.delete_thread(2, &work, "abc-1").unwrap();
    // A save that was older arrives late: dropped.
    store.save_thread(1, &work, "abc-1", &thread).unwrap();
    assert!(
        store
            .load_thread(&work, "abc-1")
            .unwrap()
            .entries
            .is_empty()
    );
    // A note added since is written.
    thread.add(Entry::note("two"));
    store.save_thread(3, &work, "abc-1", &thread).unwrap();
    assert_eq!(store.load_thread(&work, "abc-1").unwrap(), thread);
    // A delete older than what was written does nothing.
    store.delete_thread(2, &work, "abc-1").unwrap();
    assert_eq!(store.load_thread(&work, "abc-1").unwrap(), thread);

    let epic = Epic::new("again");
    store.save_epic(1, &work, &epic).unwrap();
    store.delete_epic(2, &work, &epic.id).unwrap();
    store.save_epic(1, &work, &epic).unwrap();
    assert!(store.list_epics(&work).is_empty());
    store.save_epic(3, &work, &epic).unwrap();
    assert_eq!(store.list_epics(&work), [epic]);
}

#[test]
fn touching_a_task_moves_when_it_changed() {
    let mut made = Issue::new(1, "a");
    made.updated = 5;
    made.touch();
    assert!(made.updated > 5);
    let later = made.updated;
    made.touch();
    assert!(made.updated >= later);
}

#[test]
fn subtasks_are_listed_with_the_rest() {
    let store = Store::new(temp_folder("sublist"));
    let work = key("/work/app");
    let parent = issue(1, "parent");
    let child = Issue::new_subtask(2, "child", &parent).unwrap();
    store.save(1, &work, &parent).unwrap();
    store.save(1, &work, &child).unwrap();
    let listed = store.list(&work);
    assert_eq!(listed.len(), 2);
    assert_eq!(subtasks_of(&listed, &parent.id)[0].id, child.id);
}

#[test]
fn copying_carries_epics_and_threads_without_overwriting() {
    let store = Store::new(temp_folder("copyall"));
    let (old, new) = (key("/work/a"), key("/work/a-and-b"));
    let one = issue(1, "one");
    store.save(1, &old, &one).unwrap();
    let (e1, e2) = (Epic::new("one"), Epic::new("two"));
    store.save_epic(1, &old, &e1).unwrap();
    store.save_epic(1, &old, &e2).unwrap();
    let mut own = e1.clone();
    own.name = "own".to_string();
    store.save_epic(1, &new, &own).unwrap();
    let mut t = Thread::default();
    t.add(Entry::note("hello"));
    store.save_thread(1, &old, &one.id, &t).unwrap();
    let mut own_thread = Thread::default();
    own_thread.add(Entry::note("mine"));
    let other = issue(2, "other");
    store.save(1, &old, &other).unwrap();
    store.save_thread(1, &old, &other.id, &t).unwrap();
    store.save_thread(1, &new, &other.id, &own_thread).unwrap();

    assert_eq!(store.copy_to(&old, &new).unwrap(), 2);
    let names: Vec<String> = store.list_epics(&new).into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["own", "two"]);
    assert_eq!(store.load_thread(&new, &one.id).unwrap(), t);
    assert_eq!(store.load_thread(&new, &other.id).unwrap(), own_thread);
    assert_eq!(store.list_epics(&old).len(), 2);
    assert_eq!(store.load_thread(&old, &other.id).unwrap(), t);
    assert_eq!(store.copy_to(&old, &new).unwrap(), 0);
}

#[test]
fn a_failed_delete_leaves_later_saves_working() {
    let store = Store::new(temp_folder("faildel"));
    let work = key("/work/app");
    let kept = issue(1, "kept");
    // A folder where the file should be: it can't be removed as a file.
    let file = store.file_of(&work, &kept.id).unwrap();
    fs::create_dir_all(file.join("inside")).unwrap();
    assert!(store.delete(&work, &kept.id).is_err());
    fs::remove_dir_all(&file).unwrap();
    store.save(1, &work, &kept).unwrap();
    assert_eq!(store.load(&work, &kept.id).unwrap(), kept);
    // Its discussion was left, and is still saved.
    let mut thread = Thread::default();
    thread.add(Entry::note("still"));
    store.save_thread(1, &work, &kept.id, &thread).unwrap();
    assert_eq!(store.load_thread(&work, &kept.id).unwrap(), thread);
    // A discussion that can't be removed is no failure of the task's,
    // which is gone.
    let other = issue(2, "other");
    store.save(1, &work, &other).unwrap();
    let thread_file = store.threads_of(&work).join(format!("{}.json", other.id));
    fs::create_dir_all(thread_file.join("inside")).unwrap();
    store.delete(&work, &other.id).unwrap();
    assert!(store.load(&work, &other.id).is_err());
}

#[test]
fn keys_carry_issues_only_when_nothing_was_left_behind() {
    let of = |folders: &[&str]| {
        let folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
        Key::of(None, &folders).unwrap()
    };
    let workspace = Key::of(Some(Path::new("/w/x.norma-workspace")), &[]).unwrap();
    assert!(carries(&of(&["/a"]), &of(&["/a", "/b"])));
    assert!(carries(&of(&["/a", "/b"]), &of(&["/b", "/a", "/c"])));
    assert!(!carries(&of(&["/a", "/b"]), &of(&["/a"])));
    assert!(!carries(&of(&["/a"]), &of(&["/b"])));
    assert!(carries(&of(&["/a"]), &workspace));
    assert!(carries(&workspace, &workspace));
    assert!(!carries(&workspace, &of(&["/a"])));
}

#[test]
fn a_project_takes_what_was_kept_before_it_and_gives_to_none() {
    use crate::projects::ProjectId;

    let folders = key("/a");
    let workspace = Key::of(Some(Path::new("/w/x.norma-workspace")), &[]).unwrap();
    let project = Key::project(&ProjectId::from("18c5a2b3f00-1f-0"));
    let other = Key::project(&ProjectId::from("18c5a2b3f00-1f-1"));
    let none = Key::no_project();
    // What was kept for folders or a workspace file goes to the project
    // made of them, whatever folders it has.
    assert!(carries(&folders, &project));
    assert!(carries(&workspace, &project));
    // Not back, not to another project, and nothing of the place with no
    // project is anybody else's, nor anybody's its own.
    for from in [&project, &none] {
        for to in [&folders, &workspace, &other, &project, &none] {
            assert_eq!(carries(from, to), from == to, "{from:?} to {to:?}");
        }
    }
    assert!(!carries(&folders, &none));
    assert!(!carries(&workspace, &none));
    // Two keys that are the same carry, and nothing is copied.
    let store = Store::new(temp_folder("same-key"));
    for same in [&folders, &workspace, &project, &none] {
        assert!(carries(same, same));
        store.save(1, same, &issue(1, "kept")).unwrap();
        assert_eq!(store.copy_to(same, same).unwrap(), 0);
        assert_eq!(store.list(same).len(), 1);
    }

    // Copied to a project, the tasks are its own from then on: each key
    // reads only what was written for it.
    let kept = issue(2, "from before");
    store.save(1, &folders, &kept).unwrap();
    assert_eq!(store.copy_to(&folders, &project).unwrap(), 2);
    assert_eq!(store.load(&project, &kept.id).unwrap(), kept);
    assert_eq!(store.list(&project).len(), 3);
    assert!(store.load(&other, &kept.id).is_err());
    assert!(store.load(&none, &kept.id).is_err());
    assert_eq!(store.list(&none).len(), 1);
    // A second time copies nothing.
    assert_eq!(store.copy_to(&folders, &project).unwrap(), 0);
}
