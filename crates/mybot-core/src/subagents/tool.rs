use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::agent::{Agent, AgentEvent, AgentOptions};
use crate::config::Config;
use crate::mcp::McpManager;
use crate::permissions::{PermissionEngine, Prompter};
use crate::providers::{self, Provider, RetryPolicy};
use crate::skills::SkillSet;
use crate::tools::{ExecutionMode, Tool, ToolCtx, ToolOutput, ToolRegistry};

use super::{AgentDefinition, AgentSet};

const MAX_STEPS: usize = 24;
const MAX_OUTPUT_BYTES: usize = 16 * 1024;

const SUBAGENT_RULES: &str = r#"<subagent-rules>
You are a subagent working on one focused task for the parent agent.
- Work only on the task you were given; do not broaden the scope.
- You cannot ask the user questions. If you are blocked, stop and explain why.
- Do not spawn other agents.
- Finish with a concise report: what you did, what you found, and what the parent must know.
</subagent-rules>"#;

/// Resolved provider and generation parameters for one sub-agent or teammate.
pub struct ResolvedRuntime {
    pub provider: Arc<dyn Provider>,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
    pub thinking_budget: Option<u32>,
    pub retry: RetryPolicy,
    pub label: Option<String>,
}

/// Everything a sub-agent needs that the parent agent already built.
pub struct AgentRuntime {
    pub provider: Arc<dyn Provider>,
    /// Optional shared config used when a sub-agent or teammate targets another API/model.
    pub config: Option<Arc<RwLock<Config>>>,
    pub permissions: Arc<PermissionEngine>,
    pub prompter: Arc<dyn Prompter>,
    pub base_system: Vec<String>,
    pub cwd: PathBuf,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
    pub thinking_budget: Option<u32>,
    pub retry: RetryPolicy,
    pub skills: Arc<SkillSet>,
    pub mcp: Option<Arc<McpManager>>,
    pub agents: Arc<AgentSet>,
    /// File claims shared with the lead, teammates, and other sub-agents.
    pub files: Arc<crate::claims::Shared>,
}

impl AgentRuntime {
    pub fn update_config(&self, next: Config) {
        if let Some(lock) = &self.config
            && let Ok(mut guard) = lock.write()
        {
            *guard = next;
        }
    }

    pub fn resolve_model(&self, model: Option<&str>) -> std::result::Result<ResolvedRuntime, String> {
        let spec = model.map(str::trim).filter(|s| !s.is_empty());
        let Some(spec) = spec else {
            return Ok(ResolvedRuntime {
                provider: self.provider.clone(),
                max_tokens: self.max_tokens,
                temperature: self.temperature,
                thinking_budget: self.thinking_budget,
                retry: self.retry,
                label: None,
            });
        };

        let Some(lock) = &self.config else {
            return Err(format!(
                "cannot resolve model '{spec}': multi-provider config is not attached"
            ));
        };
        let cfg = lock
            .read()
            .map_err(|_| "provider config lock poisoned".to_string())?
            .clone();

        // Allow specifying just the provider name (e.g. "openai") to use its configured model.
        let normalized = if !spec.contains('/') && cfg.providers.contains_key(spec) {
            let entry = &cfg.providers[spec];
            let default_m = entry
                .model
                .as_deref()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| entry.kind.default_model());
            format!("{spec}/{default_m}")
        } else {
            spec.to_string()
        };

        let resolved = cfg.resolve(Some(&normalized)).map_err(|e| e.to_string())?;
        let built: Arc<dyn Provider> =
            Arc::from(providers::build(&resolved).map_err(|e| e.to_string())?);
        let label = format!("{}/{}", resolved.name, resolved.model);
        Ok(ResolvedRuntime {
            provider: built,
            max_tokens: resolved.max_tokens,
            temperature: resolved.temperature,
            thinking_budget: resolved.thinking_budget,
            retry: RetryPolicy::from_resolved(&resolved),
            label: Some(label),
        })
    }
}

pub struct AgentTool {
    runtime: Arc<AgentRuntime>,
}

impl AgentTool {
    pub fn new(runtime: Arc<AgentRuntime>) -> Self {
        Self { runtime }
    }

    fn registry(&self, definition: Option<&AgentDefinition>) -> ToolRegistry {
        let mut registry = ToolRegistry::with_skills(self.runtime.skills.clone());
        if let Some(mcp) = &self.runtime.mcp {
            for tool in mcp.tools() {
                registry.register(tool);
            }
        }
        if let Some(definition) = definition
            && let Some(allowed) = &definition.tools {
                registry.retain(allowed);
            }
        registry
    }
}

#[async_trait]
impl Tool for AgentTool {
    fn name(&self) -> &str {
        "agent"
    }

    fn description(&self) -> &str {
        "Delegate a focused, self-contained task to a sub-agent and return its report. Multiple `agent` calls in one turn run in parallel. Optionally pass `model` (e.g. `provider/model`) to target a different configured API/model."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "description": {
                    "type": "string",
                    "description": "Short label shown in the transcript (3-6 words)"
                },
                "prompt": {
                    "type": "string",
                    "description": "Complete task for the sub-agent, including what to inspect and what to report"
                },
                "subagent_type": {
                    "type": "string",
                    "description": "Optional agent type from the <subagents> list; omit for a general agent"
                },
                "model": {
                    "type": "string",
                    "description": "Optional provider/model override (e.g. 'openai/gpt-5', 'lmstudio/qwen2.5-7b-instruct') to run on a specific API"
                }
            },
            "required": ["description", "prompt"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Parallel
    }

    async fn execute(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if prompt.is_empty() {
            return ToolOutput::error("agent requires a non-empty prompt");
        }

        let kind = args
            .get("subagent_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let definition = match kind {
            None => None,
            Some(name) => match self.runtime.agents.get(name) {
                Some(definition) => Some(definition.clone()),
                None => {
                    return ToolOutput::error(format!(
                        "unknown subagent_type '{name}' (available: {})",
                        self.runtime.agents.names().join(", ")
                    ));
                }
            },
        };

        let requested_model = args
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| definition.as_ref().and_then(|d| d.model.clone()));

        let resolved = match self.runtime.resolve_model(requested_model.as_deref()) {
            Ok(resolved) => resolved,
            Err(error) => return ToolOutput::error(error),
        };

        let mut system = self.runtime.base_system.clone();
        if let Some(definition) = &definition {
            system.push(format!(
                "<subagent name=\"{}\">\n{}\n</subagent>",
                definition.name, definition.body
            ));
        }
        system.push(SUBAGENT_RULES.to_string());

        let tools = Arc::new(self.registry(definition.as_ref()));
        let mut agent = Agent::new(AgentOptions {
            provider: resolved.provider,
            tools,
            permissions: self.runtime.permissions.clone(),
            prompter: self.runtime.prompter.clone(),
            system,
            cwd: self.runtime.cwd.clone(),
            max_tokens: resolved.max_tokens,
            temperature: resolved.temperature,
            thinking_budget: resolved.thinking_budget,
            max_steps: Some(MAX_STEPS),
            session: None,
            messages: Vec::new(),
            initial_todos: Vec::new(),
            initial_suggestions: Vec::new(),
            retry: resolved.retry,
        });

        let identity = format!(
            "sub:{}",
            definition
                .as_ref()
                .map(|definition| definition.name.as_str())
                .unwrap_or("general")
        );
        let guard = crate::claims::FileGuard::new(self.runtime.files.clone(), identity);
        agent.set_file_claims(guard.clone());

        let (tx, rx) = mpsc::channel(256);
        let collector = tokio::spawn(collect(rx));
        let result = agent.run_turn(prompt, &tx, &ctx.cancel).await;
        drop(tx);
        let (text, trace) = collector.await.unwrap_or_default();
        guard.release().await;

        let name = definition
            .as_ref()
            .map(|definition| definition.name.as_str())
            .unwrap_or("general");
        let model_attr = resolved
            .label
            .as_deref()
            .map(|m| format!(" model=\"{m}\""))
            .unwrap_or_default();

        match result {
            Ok(_) => {
                let mut content = format!("<subagent name=\"{name}\"{model_attr} status=\"ok\">\n");
                if text.trim().is_empty() {
                    content.push_str("(the subagent returned no text)\n");
                } else {
                    content.push_str(text.trim());
                    content.push('\n');
                }
                if !trace.is_empty() {
                    content.push_str("\n<tools>\n");
                    for item in trace.iter().take(20) {
                        content.push_str(&format!("- {item}\n"));
                    }
                    content.push_str("</tools>\n");
                }
                content.push_str("</subagent>");
                ToolOutput::ok(cap(content))
            }
            Err(error) => {
                let mut content = format!("subagent '{name}' failed: {error}");
                if !text.trim().is_empty() {
                    content.push_str("\n\npartial report:\n");
                    content.push_str(text.trim());
                }
                if !trace.is_empty() {
                    content.push_str("\n\ntool trace:\n");
                    for item in trace.iter().take(20) {
                        content.push_str(&format!("- {item}\n"));
                    }
                }
                ToolOutput::error(cap(content))
            }
        }
    }

    fn summary(&self, args: &Value) -> String {
        let description = args
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("subagent");
        let kind = args
            .get("subagent_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let model = args
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (kind, model) {
            (Some(k), Some(m)) => format!("agent {k} [{m}] · {description}"),
            (Some(k), None) => format!("agent {k} · {description}"),
            (None, Some(m)) => format!("agent [{m}] · {description}"),
            (None, None) => format!("agent · {description}"),
        }
    }
}

async fn collect(mut rx: mpsc::Receiver<AgentEvent>) -> (String, Vec<String>) {
    let mut current = String::new();
    let mut last_turn = String::new();
    let mut trace = Vec::new();

    while let Some(event) = rx.recv().await {
        match event {
            AgentEvent::TurnStart { .. } => current.clear(),
            AgentEvent::TextDelta(text) => current.push_str(&text),
            AgentEvent::TurnEnd { .. } => {
                if !current.trim().is_empty() {
                    last_turn = current.clone();
                }
                current.clear();
            }
            AgentEvent::ToolCall { name, summary, .. } => {
                trace.push(format!("{name}: {summary}"));
            }
            AgentEvent::Error(error) => trace.push(format!("error: {error}")),
            _ => {}
        }
    }

    (last_turn, trace)
}

fn cap(mut text: String) -> String {
    if text.len() <= MAX_OUTPUT_BYTES {
        return text;
    }
    let mut end = MAX_OUTPUT_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str("\n[subagent output truncated]");
    text
}
