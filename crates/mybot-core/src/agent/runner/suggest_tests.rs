use std::sync::Arc;

use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::config::PermissionMode;
use crate::permissions::DenyPrompter;
use crate::providers::mock::MockProvider;
use crate::providers::{ProviderEvent, RetryPolicy};
use crate::protocol::StopReason;
use crate::session::SessionHeader;
use crate::tools::ToolRegistry;

#[tokio::test]
async fn suggest_persists_items_and_updates_the_system_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let session = Arc::new(Mutex::new(crate::session::Session {
        header: SessionHeader {
            v: 1,
            id: "s1".into(),
            cwd: dir.path().to_string_lossy().to_string(),
            provider: "mock".into(),
            model: "mock-model".into(),
            created_at: chrono::Utc::now(),
        },
        messages: Vec::new(),
        todos: Vec::new(),
        suggestions: Vec::new(),
        path: path.clone(),
    }));

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            ProviderEvent::ToolCallStart {
                index: 0,
                id: "call_suggest".into(),
                name: "suggest".into(),
            },
            ProviderEvent::ToolCallArgsDelta {
                index: 0,
                json: r#"{"items":[{"title":"Add parser tests","why":"no coverage","priority":"high"},{"title":"Document the tool"}]}"#
                    .into(),
            },
            ProviderEvent::MessageStop {
                stop_reason: StopReason::ToolUse,
            },
        ],
        vec![
            ProviderEvent::TextDelta("done".into()),
            ProviderEvent::MessageStop {
                stop_reason: StopReason::EndTurn,
            },
        ],
    ]));

    let mut agent = Agent::new(AgentOptions {
        provider,
        tools: Arc::new(ToolRegistry::with_defaults()),
        permissions: Arc::new(PermissionEngine::new(
            PermissionMode::Auto,
            dir.path().to_path_buf(),
            Vec::new(),
        )),
        prompter: Arc::new(DenyPrompter),
        system: vec!["test".into()],
        cwd: dir.path().to_path_buf(),
        max_tokens: 100,
        temperature: None,
        thinking_budget: None,
        max_steps: None,
        session: Some(session.clone()),
        messages: Vec::new(),
        initial_todos: Vec::new(),
        initial_suggestions: Vec::new(),
        retry: RetryPolicy::default(),
    });

    let (tx, mut rx) = mpsc::channel(64);
    let cancel = CancellationToken::new();
    agent.run_turn("finish the feature", &tx, &cancel).await.unwrap();

    let mut emitted = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let AgentEvent::Suggestions(items) = event {
            emitted = items;
        }
    }
    assert_eq!(emitted.len(), 2);
    assert_eq!(emitted[0].title, "Add parser tests");
    assert_eq!(emitted[0].priority, "high");
    assert_eq!(emitted[1].priority, "medium");

    assert_eq!(session.lock().await.suggestions.len(), 2);
    let stored = std::fs::read_to_string(&path).unwrap();
    assert!(stored.contains("\"suggestions\""), "ledger: {stored}");
    assert!(stored.contains("Add parser tests"), "ledger: {stored}");
    assert!(
        agent
            .system()
            .iter()
            .any(|part| part.contains("<suggestions>") && part.contains("Add parser tests")),
        "system: {:?}",
        agent.system()
    );
}
