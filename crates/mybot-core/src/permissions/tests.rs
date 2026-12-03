use super::*;
use crate::config::{PermissionMode, Rule};

fn engine(mode: PermissionMode) -> PermissionEngine {
    PermissionEngine::new(mode, std::env::temp_dir(), Vec::new())
}

fn request(tool: &str, detail: &str) -> PermissionRequest {
    PermissionRequest {
        tool: tool.into(),
        summary: detail.into(),
        detail: detail.into(),
        always_rule: None,
        scope: RequestScope::General,
    }
}

fn scoped(tool: &str, detail: &str, scope: RequestScope) -> PermissionRequest {
    PermissionRequest {
        scope,
        ..request(tool, detail)
    }
}

#[tokio::test]
async fn auto_allows_safe_bash() {
    let decision = engine(PermissionMode::Auto)
        .check(&request("bash", "ls"), None, &DenyPrompter)
        .await;
    assert_eq!(decision, Decision::AllowOnce);
}

#[tokio::test]
async fn auto_denies_risky_bash_without_prompter() {
    let decision = engine(PermissionMode::Auto)
        .check(&request("bash", "npm install"), None, &DenyPrompter)
        .await;
    assert_eq!(decision, Decision::Deny);
}

#[tokio::test]
async fn hard_deny_beats_full_mode() {
    let decision = engine(PermissionMode::Full)
        .check(&request("bash", "rm -rf /"), None, &DenyPrompter)
        .await;
    assert_eq!(decision, Decision::Deny);
}

#[tokio::test]
async fn allow_rule_beats_ask_mode() {
    let rules = vec![Rule {
        tool: "bash".into(),
        matcher: RuleMatcher::Command,
        pattern: "npm *".into(),
        behavior: RuleBehavior::Allow,
    }];
    let engine = PermissionEngine::new(PermissionMode::Ask, std::env::temp_dir(), rules);
    let decision = engine
        .check(&request("bash", "npm test"), None, &DenyPrompter)
        .await;
    assert_eq!(decision, Decision::AllowOnce);
}

#[tokio::test]
async fn deny_rule_beats_auto() {
    let rules = vec![Rule {
        tool: "bash".into(),
        matcher: RuleMatcher::Command,
        pattern: "ls*".into(),
        behavior: RuleBehavior::Deny,
    }];
    let engine = PermissionEngine::new(PermissionMode::Auto, std::env::temp_dir(), rules);
    let decision = engine
        .check(&request("bash", "ls -la"), None, &DenyPrompter)
        .await;
    assert_eq!(decision, Decision::Deny);
}

#[tokio::test]
async fn switching_the_mode_takes_effect_immediately() {
    let engine = engine(PermissionMode::Ask);
    assert_eq!(engine.mode(), PermissionMode::Ask);

    engine.set_mode(PermissionMode::Full);
    let decision = engine
        .check(&request("write", "notes.txt"), None, &DenyPrompter)
        .await;
    assert_eq!(engine.mode(), PermissionMode::Full);
    assert_eq!(decision, Decision::AllowOnce);
}

#[tokio::test]
async fn script_reads_are_allowed_but_runs_are_not() {
    let engine = engine(PermissionMode::Auto);
    let read = scoped("script", "script list", RequestScope::Read);
    assert_eq!(
        engine.check(&read, None, &DenyPrompter).await,
        Decision::AllowOnce
    );

    let run = scoped("script", "script run lint", RequestScope::Execute);
    assert_eq!(
        engine.check(&run, None, &DenyPrompter).await,
        Decision::Deny
    );
}

#[tokio::test]
async fn patch_is_never_auto_allowed() {
    let decision = engine(PermissionMode::Auto)
        .check(&request("patch", "patch (2 files)"), None, &DenyPrompter)
        .await;
    assert_eq!(decision, Decision::Deny);
}

#[tokio::test]
async fn global_memory_writes_need_permission() {
    let engine = engine(PermissionMode::Auto);
    let project = scoped("memory", "memory write note", RequestScope::General);
    assert_eq!(
        engine.check(&project, None, &DenyPrompter).await,
        Decision::AllowOnce
    );

    let global = scoped("memory", "memory write note", RequestScope::GlobalWrite);
    assert_eq!(
        engine.check(&global, None, &DenyPrompter).await,
        Decision::Deny
    );
}

#[test]
fn request_for_derives_the_scope() {
    let cwd = std::env::temp_dir();
    let script = request_for(
        "script",
        "script run lint".into(),
        "lint".into(),
        &serde_json::json!({"action": "run", "name": "lint"}),
        &cwd,
    );
    assert_eq!(script.scope, RequestScope::Execute);

    let list = request_for(
        "script",
        "script list".into(),
        "list".into(),
        &serde_json::json!({"action": "list"}),
        &cwd,
    );
    assert_eq!(list.scope, RequestScope::Read);

    let memory = request_for(
        "memory",
        "memory write note".into(),
        "note".into(),
        &serde_json::json!({"action": "write", "scope": "global"}),
        &cwd,
    );
    assert_eq!(memory.scope, RequestScope::GlobalWrite);
}

#[test]
fn path_containment() {
    let dir = tempfile::tempdir().unwrap();
    let inside = dir.path().join("a/b.txt");
    assert!(is_inside(dir.path(), &inside));
    assert!(!is_inside(dir.path(), Path::new("/etc/passwd")));
}
