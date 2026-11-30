use super::*;

fn store() -> (tempfile::TempDir, BacklogStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = BacklogStore::load_from(dir.path());
    (dir, store)
}

#[test]
fn add_update_and_persist() {
    let (_dir, mut store) = store();
    let first = store.add("write the parser", "high").unwrap();
    assert_eq!(first.id, "b1");
    assert_eq!(first.status, "pending");
    assert_eq!(first.priority, "high");

    let second = store.add("write tests", "low").unwrap();
    assert_eq!(second.id, "b2");
    store.save().unwrap();

    let mut loaded = BacklogStore::load_from(store.root.clone());
    assert_eq!(loaded.items.len(), 2);
    assert_eq!(loaded.open_count(), 2);

    let updated = loaded
        .update("b1", Some("in_progress"), None, Some("urgent"))
        .unwrap();
    assert_eq!(updated.status, "in_progress");
    assert_eq!(updated.priority, "high");
    loaded.save().unwrap();

    let loaded = BacklogStore::load_from(store.root.clone());
    assert_eq!(loaded.get("b1").unwrap().status, "in_progress");
}

#[test]
fn ids_do_not_reuse_removed_numbers() {
    let (_dir, mut store) = store();
    store.add("one", "medium").unwrap();
    store.add("two", "medium").unwrap();
    store.remove("b2");
    store.save().unwrap();

    let mut loaded = BacklogStore::load_from(store.root.clone());
    let next = loaded.add("three", "medium").unwrap();
    assert_eq!(next.id, "b3");
}

#[test]
fn prompt_block_lists_only_open_items() {
    let (_dir, mut store) = store();
    assert!(store.prompt_block().is_none());

    store.add("keep me", "high").unwrap();
    store.add("finish me", "medium").unwrap();
    store.update("b2", Some("completed"), None, None).unwrap();

    let block = store.prompt_block().unwrap();
    assert!(block.contains("[b1] pending (high) keep me"));
    assert!(!block.contains("finish me"));
}

#[test]
fn render_hides_completed_unless_asked() {
    let (_dir, mut store) = store();
    store.add("open", "medium").unwrap();
    store.add("done", "low").unwrap();
    store.update("b2", Some("completed"), None, None).unwrap();

    assert!(!store.render(false).contains("done"));
    assert!(store.render(true).contains("done"));
}

#[test]
fn clear_completed_removes_only_done_items() {
    let (_dir, mut store) = store();
    store.add("open", "medium").unwrap();
    store.add("done", "low").unwrap();
    store.update("b2", Some("completed"), None, None).unwrap();

    assert_eq!(store.clear_completed(), 1);
    assert_eq!(store.items.len(), 1);
    assert_eq!(store.items[0].id, "b1");
}

#[test]
fn invalid_status_is_rejected() {
    let (_dir, mut store) = store();
    store.add("one", "medium").unwrap();
    assert!(store.update("b1", Some("nonsense"), None, None).is_err());
    assert!(store.update("missing", Some("done"), None, None).is_err());
}

#[test]
fn normalizes_aliases() {
    assert_eq!(normalize_status("doing"), Some("in_progress"));
    assert_eq!(normalize_status("DONE"), Some("completed"));
    assert_eq!(normalize_status("re-open"), None);
    assert_eq!(normalize_priority("urgent"), "high");
    assert_eq!(normalize_priority("later"), "low");
    assert_eq!(normalize_priority("whatever"), "medium");
}

#[test]
fn empty_backlog_has_no_prompt_block() {
    let (_dir, store) = store();
    assert!(store.open_items().next().is_none());
    assert!(store.prompt_block().is_none());
}
