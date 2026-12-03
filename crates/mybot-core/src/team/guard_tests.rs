use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::mpsc;

use super::runner::TeammateRequest;
use super::tests::{ctx, runtime};
use super::*;
use crate::config::PermissionMode;
use crate::permissions::PermissionEngine;
use crate::providers::ProviderEvent;
use crate::providers::mock::MockProvider;
use crate::protocol::StopReason;
use crate::tools::ToolRegistry;

#[tokio::test]
async fn merge_worktree_commits_merges_and_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    git(&["init", "-q"]);
    // Windows checkouts default to CRLF; keep the blob bytes as written so the
    // merge result is the same on every platform.
    git(&["config", "core.autocrlf", "false"]);
    std::fs::write(dir.path().join("a.txt"), "v1\n").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-q", "-m", "init"]);

    let worktree = super::worktree::IsolatedWorktree::create(dir.path(), "worker").unwrap();
    std::fs::write(worktree.path.join("a.txt"), "v2\n").unwrap();

    let (tx, _rx) = mpsc::channel(8);
    let team = Arc::new(Team::new(
        Arc::new(runtime(
            Arc::new(MockProvider::simple("unused")),
            dir.path().to_path_buf(),
        )),
        tx,
    ));
    team.remember_worktree("worker", (&worktree).into()).await;
    let mut registry = ToolRegistry::new();
    register_lead(&mut registry, team.clone());
    let tool = registry.get("merge_worktree").unwrap();

    let out = tool.execute(&json!({"name": "worker"}), &ctx()).await;
    assert!(!out.is_error, "{}", out.content);
    let merged = std::fs::read_to_string(dir.path().join("a.txt")).unwrap();
    assert_eq!(
        merged.replace("\r\n", "\n"),
        "v2\n",
        "the merge did not bring the teammate's change"
    );
    assert!(!worktree.path.exists());
    assert!(team.pending_worktrees().await.is_empty());
}

#[tokio::test]
async fn a_teammate_cannot_rewrite_the_shared_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Arc::new(MockProvider::new(vec![
        vec![
            ProviderEvent::ToolCallStart {
                index: 0,
                id: "call_bash".into(),
                name: "bash".into(),
            },
            ProviderEvent::ToolCallArgsDelta {
                index: 0,
                json: r#"{"command":"git reset --hard"}"#.into(),
            },
            ProviderEvent::MessageStop {
                stop_reason: StopReason::ToolUse,
            },
        ],
        vec![
            ProviderEvent::TextDelta("blocked".into()),
            ProviderEvent::MessageStop {
                stop_reason: StopReason::EndTurn,
            },
        ],
    ]));

    let mut rt = runtime(mock.clone(), dir.path().to_path_buf());
    rt.permissions = Arc::new(PermissionEngine::new(
        PermissionMode::Full,
        dir.path().to_path_buf(),
        Vec::new(),
    ));
    let (tx, _rx) = mpsc::channel(16);
    let team = Arc::new(Team::new(Arc::new(rt), tx));
    team.spawn(TeammateRequest {
        name: "writer".into(),
        role: "engineer".into(),
        prompt: "reset the tree".into(),
        tools: Some(vec!["bash".into()]),
        isolate: true,
        model: None,
    })
    .await
    .unwrap();
    assert!(team.wait_idle(Duration::from_secs(5)).await);

    let request = mock.last_request().expect("provider request");
    assert!(
        request
            .messages
            .iter()
            .any(|message| message.text().contains("shared checkout")),
        "the policy error should reach the model: {:?}",
        request.messages
    );
}
