use serde_json::{Value, json};

use mybot_core::agent::{AgentEvent, CompactOutcome};
use mybot_core::permissions::PermissionRequest;

/// Everything one HTTP turn stream can carry. The agent events are forwarded
/// verbatim; approvals are interleaved because they block the tool loop until
/// the client answers.
pub enum ServerEvent {
    Agent(AgentEvent),
    Approval {
        id: String,
        request: PermissionRequest,
    },
    Failed(String),
}

impl ServerEvent {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Agent(event) => agent_json(event),
            Self::Approval { id, request } => json!({
                "type": "approval",
                "id": id,
                "tool": request.tool,
                "summary": request.summary,
                "detail": request.detail,
            }),
            Self::Failed(message) => json!({"type": "failed", "message": message}),
        }
    }
}

fn agent_json(event: &AgentEvent) -> Value {
    match event {
        AgentEvent::TurnStart { step } => json!({"type": "turn_start", "step": step}),
        AgentEvent::TextDelta(text) => json!({"type": "text_delta", "text": text}),
        AgentEvent::ThinkingDelta(text) => json!({"type": "thinking_delta", "text": text}),
        AgentEvent::ToolCall {
            id,
            name,
            summary,
            diff,
        } => {
            json!({
                "type": "tool_call",
                "id": id,
                "name": name,
                "summary": summary,
                "diff": diff,
            })
        }
        AgentEvent::ToolStart { id, name } => json!({"type": "tool_start", "id": id, "name": name}),
        AgentEvent::ToolEnd {
            id,
            name,
            content,
            is_error,
        } => json!({
            "type": "tool_end",
            "id": id,
            "name": name,
            "content": content,
            "isError": is_error,
        }),
        AgentEvent::Usage { input, output } => {
            json!({"type": "usage", "input": input, "output": output})
        }
        AgentEvent::TurnEnd { stop_reason } => {
            json!({"type": "turn_end", "stopReason": stop_reason})
        }
        AgentEvent::ModelName(name) => json!({"type": "model", "model": name}),
        AgentEvent::Retry {
            attempt,
            max_retries,
            delay_ms,
            error,
        } => json!({
            "type": "retry",
            "attempt": attempt,
            "maxRetries": max_retries,
            "delayMs": delay_ms,
            "error": error,
        }),
        AgentEvent::CompactStart { messages, tokens } => json!({
            "type": "compact_start",
            "messages": messages,
            "tokens": tokens,
        }),
        AgentEvent::CompactEnd(outcome) => match outcome {
            CompactOutcome::Compacted(report) => json!({
                "type": "compact_end",
                "status": "compacted",
                "messagesBefore": report.messages_before,
                "messagesAfter": report.messages_after,
                "tokensBefore": report.tokens_before,
                "tokensAfter": report.tokens_after,
                "summaryChars": report.summary_chars,
                "truncated": report.truncated,
            }),
            CompactOutcome::Empty => json!({"type": "compact_end", "status": "empty"}),
            CompactOutcome::Cancelled => json!({"type": "compact_end", "status": "cancelled"}),
        },
        AgentEvent::Done { stop_reason } => json!({"type": "done", "stopReason": stop_reason}),
        AgentEvent::Todos(todos) => json!({"type": "todos", "todos": todos}),
        AgentEvent::Suggestions(suggestions) => {
            json!({"type": "suggestions", "suggestions": suggestions})
        }
        AgentEvent::Team(snapshot) => json!({"type": "team", "team": snapshot}),
        AgentEvent::Error(message) => json!({"type": "error", "message": message}),
    }
}
