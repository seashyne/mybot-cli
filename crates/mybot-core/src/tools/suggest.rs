use async_trait::async_trait;
use serde_json::{Value, json};

use crate::suggest::{self, Suggestion};

use super::{ExecutionMode, Tool, ToolCtx, ToolOutput};

/// Propose follow-up tasks for the user to pick up next.
pub struct SuggestTool;

#[async_trait]
impl Tool for SuggestTool {
    fn name(&self) -> &'static str {
        "suggest"
    }

    fn description(&self) -> &'static str {
        "Propose 2-3 concrete next tasks once you have finished and verified a piece of work. The suggestions are shown to the user, who can add them to the durable project backlog with `/next`. Do not call this mid-task or when there is nothing useful left to do."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 3,
                    "description": "Follow-up tasks, most useful first",
                    "items": {
                        "type": "object",
                        "properties": {
                            "title": {
                                "type": "string",
                                "description": "Short imperative task, for example 'Add tests for the patch parser'"
                            },
                            "why": {
                                "type": "string",
                                "description": "One sentence on why this matters now"
                            },
                            "priority": {
                                "type": "string",
                                "enum": ["high", "medium", "low"]
                            }
                        },
                        "required": ["title"]
                    }
                }
            },
            "required": ["items"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let raw = args.get("items").cloned().unwrap_or(Value::Null);
        let items = match serde_json::from_value::<Vec<Suggestion>>(raw) {
            Ok(items) => suggest::normalize(items),
            Err(error) => {
                return ToolOutput::error(format!(
                    "items must be an array of {{title, why, priority}}: {error}"
                ));
            }
        };
        if items.is_empty() {
            return ToolOutput::error("provide at least one suggestion with a non-empty title");
        }
        *ctx.suggestions.lock().await = items.clone();
        ToolOutput::ok(format!(
            "proposed {} next step(s):\n{}",
            items.len(),
            suggest::render(&items)
        ))
    }

    fn summary(&self, args: &Value) -> String {
        let count = args
            .get("items")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        format!("suggest {count} next step(s)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_normalized_items_to_the_context() {
        let ctx = ToolCtx::for_test(std::env::temp_dir());
        let out = SuggestTool
            .execute(
                &json!({"items": [
                    {"title": "Add tests", "why": "no coverage", "priority": "high"},
                    {"title": "  "},
                ]}),
                &ctx,
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert!(out.content.contains("1 next step(s)"));
        let items = ctx.suggestions.lock().await.clone();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Add tests");
        assert_eq!(items[0].priority, "high");
    }

    #[tokio::test]
    async fn rejects_an_empty_list() {
        let ctx = ToolCtx::for_test(std::env::temp_dir());
        let out = SuggestTool.execute(&json!({"items": []}), &ctx).await;
        assert!(out.is_error);
        assert!(ctx.suggestions.lock().await.is_empty());
    }
}
