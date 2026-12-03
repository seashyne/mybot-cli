use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::tools::{ExecutionMode, Tool, ToolCtx, ToolOutput};

use super::super::Team;
use super::super::worktree::IsolatedWorktree;

/// Merge a teammate's worktree back after the lead reviewed the report.
pub(super) struct MergeWorktree {
    team: Arc<Team>,
}

impl MergeWorktree {
    pub(super) fn new(team: Arc<Team>) -> Self {
        Self { team }
    }
}

#[async_trait]
impl Tool for MergeWorktree {
    fn name(&self) -> &str {
        "merge_worktree"
    }

    fn description(&self) -> &str {
        "Merge a teammate's finished worktree into the current branch after you review its diff. Commits the worktree, runs `git merge --no-ff`, aborts cleanly on conflict and keeps the worktree, and removes it after a successful merge."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "Teammate name whose worktree should be merged, e.g. parser"}
            },
            "required": ["name"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, _ctx: &ToolCtx) -> ToolOutput {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            return ToolOutput::error("name is required");
        }
        let Some(handle) = self.team.worktree(name).await else {
            return ToolOutput::error(format!(
                "no pending worktree for '{name}'; it was already merged, produced no changes, or never ran in isolation"
            ));
        };
        let worktree = IsolatedWorktree {
            repo_root: handle.repo_root,
            path: handle.path,
        };
        match worktree.merge_into_branch(name) {
            Ok(summary) => {
                worktree.remove();
                self.team.forget_worktree(name).await;
                self.team.publish().await;
                ToolOutput::ok(summary)
            }
            Err(error) => {
                if error.contains("no changes") {
                    worktree.remove();
                    self.team.forget_worktree(name).await;
                }
                ToolOutput::error(error)
            }
        }
    }

    fn summary(&self, args: &Value) -> String {
        let name = args.get("name").and_then(Value::as_str).unwrap_or("?");
        format!("merge worktree {name}")
    }
}
