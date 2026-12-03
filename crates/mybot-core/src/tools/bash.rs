use async_trait::async_trait;
use serde_json::{Value, json};

use super::exec::{self, DEFAULT_TIMEOUT_SECS, MAX_TIMEOUT_SECS};
use super::{ExecutionMode, Tool, ToolCtx, ToolOutput, arg_str, arg_u64};

pub struct BashTool;

#[async_trait]
impl Tool for BashTool {
    fn name(&self) -> &'static str {
        "bash"
    }

    fn description(&self) -> &'static str {
        "Run a shell command with bash in the working directory. Returns stdout and stderr. Commands are killed when the timeout expires. For background teammates, commands that are not read-only are serialised with other teammates, and git commands that rewrite the checkout or push are refused."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "Shell command to run"},
                "timeout": {
                    "type": "integer",
                    "description": "Timeout in seconds (default 120, max 300)"
                }
            },
            "required": ["command"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(command) = arg_str(args, "command") else {
            return ToolOutput::error("missing required argument: command");
        };
        if command.trim().is_empty() {
            return ToolOutput::error("command must not be empty");
        }

        let timeout = arg_u64(args, "timeout")
            .unwrap_or(DEFAULT_TIMEOUT_SECS)
            .clamp(1, MAX_TIMEOUT_SECS);

        exec::run_shell(command, ctx, timeout).await
    }

    fn summary(&self, args: &Value) -> String {
        let command = arg_str(args, "command").unwrap_or_default();
        let first_line = command.lines().next().unwrap_or_default();
        if first_line.chars().count() > 120 {
            format!("$ {}…", first_line.chars().take(120).collect::<String>())
        } else {
            format!("$ {first_line}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tokio_util::sync::CancellationToken;

    fn ctx(dir: &std::path::Path) -> ToolCtx {
        ToolCtx {
            cwd: dir.to_path_buf(),
            cancel: CancellationToken::new(),
            todos: Arc::new(Mutex::new(Vec::new())),
            suggestions: Arc::new(Mutex::new(Vec::new())),
            files: None,
            checkpoints: crate::tools::checkpoint::CheckpointStore::new(),
            sandbox: crate::config::SandboxMode::Auto,
        }
    }

    #[tokio::test]
    async fn captures_stdout() {
        let dir = tempfile::tempdir().unwrap();
        let out = BashTool
            .execute(&json!({"command": "echo hello"}), &ctx(dir.path()))
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert!(out.content.contains("hello"));
    }

    #[tokio::test]
    async fn captures_stderr_and_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let out = BashTool
            .execute(
                &json!({"command": "echo oops >&2; exit 3"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(out.is_error);
        assert!(out.content.contains("oops"));
        assert!(out.content.contains("exit code: 3"));
    }

    #[tokio::test]
    async fn runs_in_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("marker.txt"), "x").unwrap();
        let out = BashTool
            .execute(&json!({"command": "ls"}), &ctx(dir.path()))
            .await;
        assert!(out.content.contains("marker.txt"));
    }

    #[tokio::test]
    async fn times_out() {
        let dir = tempfile::tempdir().unwrap();
        let out = BashTool
            .execute(
                &json!({"command": "sleep 5", "timeout": 1}),
                &ctx(dir.path()),
            )
            .await;
        assert!(out.is_error);
        assert!(out.content.contains("timed out"));
    }

    fn guarded(
        dir: &std::path::Path,
        agent: &str,
        isolated: bool,
        lease: Arc<crate::bash_guard::BashLease>,
    ) -> ToolCtx {
        let guard = crate::claims::FileGuard::new(crate::claims::Shared::new(), agent);
        guard.set_bash_policy(Arc::new(crate::bash_guard::BashPolicy {
            agent: agent.to_string(),
            isolated,
            lease,
        }));
        ToolCtx {
            files: Some(guard),
            ..ctx(dir)
        }
    }

    #[tokio::test]
    async fn teammates_get_their_own_agent_and_tmpdir() {
        let dir = tempfile::tempdir().unwrap();
        let out = BashTool
            .execute(
                &json!({"command": "echo \"$MYBOT_AGENT:$TMPDIR\""}),
                &guarded(
                    dir.path(),
                    "parser",
                    false,
                    crate::bash_guard::BashLease::new(),
                ),
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert!(out.content.contains("parser:"), "{}", out.content);
        assert!(out.content.contains("mybot-"), "{}", out.content);
    }

    #[tokio::test]
    async fn a_shared_tree_refuses_git_history_rewrites() {
        let dir = tempfile::tempdir().unwrap();
        let out = BashTool
            .execute(
                &json!({"command": "git reset --hard"}),
                &guarded(
                    dir.path(),
                    "parser",
                    false,
                    crate::bash_guard::BashLease::new(),
                ),
            )
            .await;
        assert!(out.is_error);
        assert!(out.content.contains("shared checkout"), "{}", out.content);
    }

    #[tokio::test]
    async fn non_read_only_commands_wait_for_the_lease() {
        let dir = tempfile::tempdir().unwrap();
        let lease = crate::bash_guard::BashLease::new();
        let first = guarded(dir.path(), "alice", false, lease.clone());
        let second = guarded(dir.path(), "bob", false, lease);
        let started = std::time::Instant::now();
        let args = json!({"command": "sleep 0.4"});
        let (a, b) = tokio::join!(
            BashTool.execute(&args, &first),
            BashTool.execute(&args, &second),
        );
        assert!(!a.is_error, "{}", a.content);
        assert!(!b.is_error, "{}", b.content);
        assert!(
            started.elapsed() >= std::time::Duration::from_millis(700),
            "commands ran in parallel: {:?}",
            started.elapsed()
        );
    }
}
