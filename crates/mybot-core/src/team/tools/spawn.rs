use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::tools::{ExecutionMode, Tool, ToolCtx, ToolOutput};

use super::super::runner::TeammateRequest;
use super::super::Team;

/// Tools that can change files in the working tree (or run something that can).
const WRITE_TOOLS: [&str; 7] = ["write", "edit", "edit_lines", "patch", "bash", "script", "bg_start"];

/// A missing whitelist means the full registry, which can write.
fn may_write(tools: Option<&[String]>) -> bool {
    match tools {
        None => true,
        Some(list) => list.iter().any(|name| WRITE_TOOLS.contains(&name.as_str())),
    }
}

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
        "Start a background teammate with its own context and tools. It works on the task you describe, updates the shared task board, and reports back to your inbox. Use check_messages to collect its report. A teammate whose `tools` can write files is automatically isolated in a git worktree (and you merge it later with merge_worktree); outside a git repository it shares the checkout and relies on file claims. Pass a read-only tool list to run it in the shared checkout."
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
                    "description": "Run this teammate in an isolated detached git worktree when the project is a repository. This is forced on whenever `tools` can write files, so parallel edits never collide; outside git the teammate shares the checkout and uses file claims"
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
            .unwrap_or(false)
            || may_write(tools.as_deref());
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

#[cfg(test)]
mod tests {
    use super::may_write;

    #[test]
    fn write_capable_tool_lists_force_isolation() {
        assert!(may_write(None), "the full registry can write");
        assert!(may_write(Some(&["read".to_string(), "edit".to_string()])));
        assert!(may_write(Some(&["bash".to_string()])));
        assert!(!may_write(Some(&[
            "read".to_string(),
            "grep".to_string(),
            "glob".to_string()
        ])));
    }
}
