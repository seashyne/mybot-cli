use super::*;

use std::sync::{Mutex, MutexGuard};

use crate::tools::TodoItem;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct EnvGuard {
    _dir: tempfile::TempDir,
    _lock: MutexGuard<'static, ()>,
}

fn with_home() -> EnvGuard {
    let lock = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: ENV_LOCK serialises every test that touches MYBOT_HOME.
    unsafe {
        std::env::set_var("MYBOT_HOME", dir.path());
    }
    EnvGuard {
        _dir: dir,
        _lock: lock,
    }
}

#[test]
fn round_trip_messages() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    let id = session.id().to_string();

    session.append(&Message::user("hello")).unwrap();
    session
        .append(&Message::assistant_text("hi there"))
        .unwrap();

    let loaded = Session::open(&id).unwrap();
    assert_eq!(loaded.messages.len(), 2);
    assert_eq!(loaded.title(), "hello");
    assert_eq!(loaded.header.provider, "mock");
}

#[test]
fn tolerates_corrupt_tail() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    session.append(&Message::user("one")).unwrap();
    let id = session.id().to_string();

    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&session.path)
        .unwrap();
    writeln!(file, "{{not json").unwrap();

    let loaded = Session::open(&id).unwrap();
    assert_eq!(loaded.messages.len(), 1);
}

#[test]
fn latest_for_cwd_finds_session() {
    let _guard = with_home();
    let dir = tempfile::tempdir().unwrap();
    let session = Session::create(dir.path(), "mock", "m").unwrap();
    let latest = Session::latest_for_cwd(dir.path()).unwrap();
    assert_eq!(latest.as_deref(), Some(session.id()));
}

#[test]
fn missing_session_errors() {
    let _guard = with_home();
    assert!(Session::open("does-not-exist").is_err());
}

#[test]
fn compact_entry_replays_only_summary() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    session.append(&Message::user("old question")).unwrap();
    session
        .append(&Message::assistant_text("old answer"))
        .unwrap();
    session.append_compact("handoff summary").unwrap();

    assert_eq!(session.messages.len(), 1);
    assert!(session.messages[0].text().contains("handoff summary"));
    assert_eq!(session.title(), "(compacted session)");

    let loaded = Session::open(session.id()).unwrap();
    assert_eq!(loaded.messages.len(), 1);
    assert!(loaded.messages[0].text().contains("handoff summary"));
    assert!(!loaded.messages[0].text().contains("old question"));
}

#[test]
fn multiple_compactions_keep_latest_summary() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    session.append(&Message::user("before")).unwrap();
    session.append_compact("first summary").unwrap();
    session.append(&Message::user("after")).unwrap();
    session.append_compact("second summary").unwrap();

    let loaded = Session::open(session.id()).unwrap();
    assert_eq!(loaded.messages.len(), 1);
    assert!(loaded.messages[0].text().contains("second summary"));
    assert!(!loaded.messages[0].text().contains("first summary"));
}

#[test]
fn messages_after_compaction_still_replay() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    session.append_compact("summary of earlier work").unwrap();
    session.append(&Message::user("new question")).unwrap();
    session
        .append(&Message::assistant_text("new answer"))
        .unwrap();

    let loaded = Session::open(session.id()).unwrap();
    assert_eq!(loaded.messages.len(), 3);
    assert!(
        loaded.messages[0]
            .text()
            .contains("summary of earlier work")
    );
    assert_eq!(loaded.title(), "new question");
}

#[test]
fn todos_round_trip_and_replace() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    assert!(session.todos.is_empty());

    let first = vec![
        TodoItem {
            content: "write code".into(),
            status: "in_progress".into(),
            priority: "high".into(),
        },
        TodoItem {
            content: "test".into(),
            status: "pending".into(),
            priority: "medium".into(),
        },
    ];
    session.append_todos(&first).unwrap();

    let loaded = Session::open(session.id()).unwrap();
    assert_eq!(loaded.todos, first);

    let second = vec![TodoItem {
        content: "ship".into(),
        status: "pending".into(),
        priority: "low".into(),
    }];
    let mut loaded = loaded;
    loaded.append_todos(&second).unwrap();

    let loaded = Session::open(loaded.id()).unwrap();
    assert_eq!(loaded.todos, second);
}

#[test]
fn clearing_todos_replays_an_empty_list() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    session
        .append_todos(&[TodoItem {
            content: "one".into(),
            status: "pending".into(),
            priority: "medium".into(),
        }])
        .unwrap();
    session.append_todos(&[]).unwrap();

    let loaded = Session::open(session.id()).unwrap();
    assert!(loaded.todos.is_empty());
}

#[test]
fn suggestions_round_trip_and_replace() {
    let _guard = with_home();
    let cwd = std::env::temp_dir();
    let mut session = Session::create(&cwd, "mock", "mock-model").unwrap();
    assert!(session.suggestions.is_empty());

    let first = vec![crate::suggest::Suggestion {
        title: "Add tests".into(),
        why: "no coverage".into(),
        priority: "high".into(),
    }];
    session.append_suggestions(&first).unwrap();
    assert_eq!(Session::open(session.id()).unwrap().suggestions, first);

    session.append_suggestions(&[]).unwrap();
    assert!(Session::open(session.id()).unwrap().suggestions.is_empty());
}
