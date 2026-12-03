use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::tools::{ExecutionMode, Tool, ToolCtx, ToolOutput};

use super::super::runner::TeammateRequest;
use super::super::Team;

pub(super) struct SpawnTeammate {
    team: Arc<Team>,
}

impl SpawnTeammate {
    pub(super) fn new(team: Arc<Team>) -> Self {
        Self { team }
    }
}

#[async_trait]
impl Tool for SpawnTeammate {
    fn name(&self) -> &str {
        "spawn_teammate"
    }

    fn description(&self) -> &str {
        "Start a background teammate with its own context and tools. It works on the task you describe, updates the shared task board, and reports back to your inbox. Use check_messages to collect its report."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "Short unique teammate name, e.g. parser or tester"},
                "role": {"type": "string", "description": "One-line role, e.g. backend engineer or reviewer"},
                "prompt": {"type": "string", "description": "Complete assignment: what to do, where to look, and what to report"},
                "tools": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Optional tool whitelist (team tools are always available)"
                },
                "isolate": {
                    "type": "boolean",
                    "description": "Run this teammate in an isolated detached git worktree so parallel edits cannot collide"
                },
                "model": {
                    "type": "string",
                    "description": "Optional provider/model override (e.g. 'openai/gpt-5', 'deepseek/deepseek-chat', 'lmstudio/qwen2.5-7b-instruct') to run this teammate on a different API"
                }
            },
            "required": ["name", "prompt"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, _ctx: &ToolCtx) -> ToolOutput {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let role = args.get("role").and_then(Value::as_str).unwrap_or_default();
        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let tools = args.get("tools").and_then(Value::as_array).map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        });
        let isolate = args
            .get("isolate")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let model = args
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let request = TeammateRequest {
            name: name.to_string(),
            role: role.to_string(),
            prompt: prompt.to_string(),
            tools,
            isolate,
            model,
        };
        match self.team.spawn(request).await {
            Ok(name) => ToolOutput::ok(format!(
                "teammate '{name}' started in the background; its report will arrive in your inbox (check_messages)"
            )),
            Err(error) => ToolOutput::error(error),
        }
    }

    fn summary(&self, args: &Value) -> String {
        let name = args.get("name").and_then(Value::as_str).unwrap_or("?");
        let role = args
            .get("role")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let model = args
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (role, model) {
            (Some(r), Some(m)) => format!("{name} · {r} [{m}]"),
            (Some(r), None) => format!("{name} · {r}"),
            (None, Some(m)) => format!("{name} [{m}]"),
            (None, None) => name.to_string(),
        }
    }
}
