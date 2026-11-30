use std::path::PathBuf;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::backlog::BacklogStore;

use super::{ExecutionMode, Tool, ToolCtx, ToolOutput};

/// Read and update the durable project backlog.
pub struct BacklogTool {
    /// Overrides the project-derived backlog directory (used by tests).
    root: Option<PathBuf>,
}

impl BacklogTool {
    pub fn new() -> Self {
        Self { root: None }
    }

    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self {
            root: Some(root.into()),
        }
    }

    fn store(&self, ctx: &ToolCtx) -> BacklogStore {
        match &self.root {
            Some(root) => BacklogStore::load_from(root.clone()),
            None => BacklogStore::load(&ctx.cwd),
        }
    }
}

impl Default for BacklogTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for BacklogTool {
    fn name(&self) -> &'static str {
        "backlog"
    }

    fn description(&self) -> &'static str {
        "Read and update the durable project backlog that survives new sessions. Use it to list open tasks, add work the user wants remembered, mark a task in_progress or completed, or remove one. The `<backlog>` section in the system prompt lists what is still open."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["list", "add", "update", "remove"],
                    "description": "list open tasks (default), add one, update one, or remove one"
                },
                "id": {
                    "type": "string",
                    "description": "Task id such as b1 (required for update/remove)"
                },
                "content": {
                    "type": "string",
                    "description": "Task text (add; optional replacement for update)"
                },
                "status": {
                    "type": "string",
                    "enum": ["pending", "in_progress", "completed"],
                    "description": "New status (update only)"
                },
                "priority": {
                    "type": "string",
                    "enum": ["high", "medium", "low"],
                    "description": "Priority (add, or update only)"
                },
                "all": {
                    "type": "boolean",
                    "description": "List completed tasks too (list only)"
                }
            },
            "required": ["action"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("list")
            .trim()
            .to_ascii_lowercase();
        let id = args
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();

        let mut store = self.store(ctx);

        match action.as_str() {
            "list" => {
                let all = args.get("all").and_then(Value::as_bool).unwrap_or(false);
                ToolOutput::ok(store.render(all))
            }
            "add" => {
                let content = args
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let priority = args
                    .get("priority")
                    .and_then(Value::as_str)
                    .unwrap_or("medium");
                match store.add(content, priority) {
                    Ok(item) => match store.save() {
                        Ok(()) => ToolOutput::ok(format!(
                            "added [{}] {} ({})",
                            item.id, item.content, item.priority
                        )),
                        Err(error) => ToolOutput::error(error.to_string()),
                    },
                    Err(error) => ToolOutput::error(error),
                }
            }
            "update" => {
                if id.is_empty() {
                    return ToolOutput::error("update requires a task id");
                }
                let status = args
                    .get("status")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let content = args.get("content").and_then(Value::as_str);
                let priority = args.get("priority").and_then(Value::as_str);
                if status.is_none() && content.is_none() && priority.is_none() {
                    return ToolOutput::error("update requires status, content, or priority");
                }
                match store.update(id, status, content, priority) {
                    Ok(item) => match store.save() {
                        Ok(()) => ToolOutput::ok(format!(
                            "updated [{}] {} ({})",
                            item.id, item.status, item.priority
                        )),
                        Err(error) => ToolOutput::error(error.to_string()),
                    },
                    Err(error) => ToolOutput::error(error),
                }
            }
            "remove" => {
                if id.is_empty() {
                    return ToolOutput::error("remove requires a task id");
                }
                if !store.remove(id) {
                    return ToolOutput::error(format!("unknown task '{id}'"));
                }
                match store.save() {
                    Ok(()) => ToolOutput::ok(format!("removed [{id}]")),
                    Err(error) => ToolOutput::error(error.to_string()),
                }
            }
            other => ToolOutput::error(format!(
                "unknown action '{other}' (expected list, add, update, or remove)"
            )),
        }
    }

    fn summary(&self, args: &Value) -> String {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
        match args.get("id").and_then(Value::as_str) {
            Some(id) if !id.trim().is_empty() => format!("backlog {action} {id}"),
            _ => format!("backlog {action}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backlog::BacklogStore;

    fn ctx() -> ToolCtx {
        ToolCtx::for_test(std::env::temp_dir())
    }

    #[tokio::test]
    async fn add_list_update_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let tool = BacklogTool::with_root(dir.path());
        let ctx = ctx();

        let out = tool
            .execute(
                &json!({"action": "add", "content": "ship it", "priority": "high"}),
                &ctx,
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert!(out.content.contains("[b1]"));

        let out = tool.execute(&json!({"action": "list"}), &ctx).await;
        assert!(out.content.contains("ship it"));
        assert!(out.content.contains("1 open"));

        let out = tool
            .execute(
                &json!({"action": "update", "id": "b1", "status": "completed"}),
                &ctx,
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        let stored = BacklogStore::load_from(dir.path());
        assert_eq!(stored.get("b1").unwrap().status, "completed");

        let out = tool
            .execute(&json!({"action": "remove", "id": "b1"}), &ctx)
            .await;
        assert!(!out.is_error);
        assert!(BacklogStore::load_from(dir.path()).items.is_empty());
    }

    #[tokio::test]
    async fn add_requires_content() {
        let dir = tempfile::tempdir().unwrap();
        let tool = BacklogTool::with_root(dir.path());
        let out = tool
            .execute(&json!({"action": "add", "content": "  "}), &ctx())
            .await;
        assert!(out.is_error);
    }

    #[tokio::test]
    async fn update_unknown_id_fails() {
        let dir = tempfile::tempdir().unwrap();
        let tool = BacklogTool::with_root(dir.path());
        let out = tool
            .execute(
                &json!({"action": "update", "id": "b9", "status": "done"}),
                &ctx(),
            )
            .await;
        assert!(out.is_error);
        assert!(out.content.contains("unknown task"));
    }
}
