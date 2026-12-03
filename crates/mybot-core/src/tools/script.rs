use async_trait::async_trait;
use serde_json::{Value, json};

use super::truncate::head_tail;
use super::{ExecutionMode, Tool, ToolCtx, ToolOutput, arg_u64, display_path};
use crate::scripts::{
    ScriptSet, ScriptSource, is_valid_entry, module_dir, run_command, write_module,
};

const MAX_SOURCE_BYTES: usize = 32 * 1024;

pub struct ScriptTool;

#[async_trait]
impl Tool for ScriptTool {
    fn name(&self) -> &'static str {
        "script"
    }

    fn description(&self) -> &'static str {
        "List, read, write, or run reusable script modules stored in ~/.mybot/scripts/<name>/ or <project>/.mybot/scripts/<name>/. A module has a SCRIPT.md and an entry file (main.sh, main.py, main.js, main.ts). `run` executes the entry in the working directory."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["list", "read", "write", "run"],
                    "description": "list (default), read one module, write/replace one module, or run one module"
                },
                "name": {"type": "string", "description": "Module name, lowercase words joined with '-' (read/write/run)"},
                "scope": {"type": "string", "enum": ["project", "user"], "description": "Where write stores the module (default project)"},
                "description": {"type": "string", "description": "One sentence describing what the script does (write only)"},
                "entry": {"type": "string", "description": "Entry file name, default main.sh (write only)"},
                "content": {"type": "string", "description": "Script source (write only)"},
                "args": {"type": "string", "description": "Shell arguments appended to the run command (run only)"},
                "timeout": {"type": "integer", "description": "Timeout in seconds, default 120, max 300 (run only)"}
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
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();

        match action.as_str() {
            "list" => {
                let set = ScriptSet::discover(&ctx.cwd);
                let mut out = format!(
                    "Script modules: {}\nuser: {}\nproject: {}\n",
                    set.len(),
                    crate::scripts::root_user().display(),
                    crate::scripts::root_project(&ctx.cwd).display()
                );
                if set.is_empty() {
                    out.push_str("\nNo modules yet. Create one with action=write, name=<id>, content=<source>.\n");
                } else {
                    out.push('\n');
                    for script in &set.scripts {
                        out.push_str(&format!(
                            "- {} ({}) {} — {}\n",
                            script.name,
                            script.source.label(),
                            display_path(&ctx.cwd, &script.entry),
                            script.description
                        ));
                    }
                }
                ToolOutput::ok(out)
            }
            "read" => {
                if name.is_empty() {
                    return ToolOutput::error("read requires a script name");
                }
                let set = ScriptSet::discover(&ctx.cwd);
                let Some(script) = set.get(name) else {
                    return ToolOutput::error(format!(
                        "unknown script '{name}' (available: {})",
                        names(&set)
                    ));
                };
                let source = match tokio::fs::read_to_string(&script.entry).await {
                    Ok(text) => text,
                    Err(error) => {
                        return ToolOutput::error(format!(
                            "cannot read {}: {error}",
                            script.entry.display()
                        ));
                    }
                };
                let (source, truncated) = head_tail(&source, MAX_SOURCE_BYTES);
                let mut out = format!(
                    "# script: {} ({})\nentry: {}\ntimeout: {}s\ndescription: {}\n",
                    script.name,
                    script.source.label(),
                    display_path(&ctx.cwd, &script.entry),
                    script.timeout,
                    script.description
                );
                if !script.body.is_empty() {
                    out.push_str("\nnotes:\n");
                    out.push_str(&script.body);
                    out.push('\n');
                }
                out.push_str("\nsource:\n");
                out.push_str(&source);
                if truncated {
                    out.push_str("\n[source truncated]");
                }
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                ToolOutput::ok(out)
            }
            "write" => {
                if name.is_empty() {
                    return ToolOutput::error("write requires a script name");
                }
                if !crate::skills::is_valid_name(name) {
                    return ToolOutput::error(
                        "script name must use lowercase letters, digits, '-' or '_'",
                    );
                }
                let content = args
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if content.trim().is_empty() {
                    return ToolOutput::error("write requires non-empty content");
                }
                let entry = args
                    .get("entry")
                    .and_then(Value::as_str)
                    .unwrap_or("main.sh");
                if !is_valid_entry(entry) {
                    return ToolOutput::error(
                        "entry must be a plain file name inside the module folder",
                    );
                }
                let source = args
                    .get("scope")
                    .and_then(Value::as_str)
                    .and_then(ScriptSource::parse)
                    .unwrap_or(ScriptSource::Project);
                let description = args
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let timeout = arg_u64(args, "timeout").unwrap_or(120);
                let dir = module_dir(&ctx.cwd, source, name);
                let entry_path = dir.join(entry);
                ctx.checkpoints
                    .record_before_write(&dir.join("SCRIPT.md"), display_path(&ctx.cwd, &dir));
                ctx.checkpoints
                    .record_before_write(&entry_path, display_path(&ctx.cwd, &entry_path));

                match write_module(&dir, name, description, entry, content, timeout) {
                    Ok(entry) => ToolOutput::ok(format!(
                        "Wrote script module '{}' to {} (entry: {})",
                        name,
                        display_path(&ctx.cwd, &dir),
                        display_path(&ctx.cwd, &entry)
                    )),
                    Err(error) => ToolOutput::error(format!(
                        "cannot write script module {}: {error}",
                        dir.display()
                    )),
                }
            }
            "run" => {
                if name.is_empty() {
                    return ToolOutput::error("run requires a script name");
                }
                let set = ScriptSet::discover(&ctx.cwd);
                let Some(script) = set.get(name) else {
                    return ToolOutput::error(format!(
                        "unknown script '{name}' (available: {})",
                        names(&set)
                    ));
                };
                let run_args = args.get("args").and_then(Value::as_str).unwrap_or("");
                let command = match run_command(script, run_args) {
                    Ok(command) => command,
                    Err(error) => return ToolOutput::error(error),
                };
                let timeout = arg_u64(args, "timeout")
                    .unwrap_or(script.timeout)
                    .clamp(1, super::exec::MAX_TIMEOUT_SECS);
                super::exec::run_shell(&command, ctx, timeout).await
            }
            other => ToolOutput::error(format!(
                "unknown action '{other}' (expected list, read, write, or run)"
            )),
        }
    }

    fn summary(&self, args: &Value) -> String {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
        match args.get("name").and_then(Value::as_str) {
            Some(name) if !name.trim().is_empty() => format!("script {action} {name}"),
            _ => format!("script {action}"),
        }
    }
}

fn names(set: &ScriptSet) -> String {
    if set.is_empty() {
        "none".to_string()
    } else {
        set.names().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx(dir: &std::path::Path) -> ToolCtx {
        ToolCtx::for_test(dir.to_path_buf())
    }

    #[tokio::test]
    async fn writes_reads_and_lists_a_module() {
        let dir = tempfile::tempdir().unwrap();
        let tool = ScriptTool;
        let out = tool
            .execute(
                &json!({
                    "action": "write",
                    "name": "greet",
                    "description": "say hello",
                    "content": "echo hello\n"
                }),
                &ctx(dir.path()),
            )
            .await;
        assert!(!out.is_error, "{}", out.content);

        let out = tool
            .execute(
                &json!({"action": "read", "name": "greet"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(out.content.contains("say hello"));
        assert!(out.content.contains("echo hello"));

        let out = tool
            .execute(&json!({"action": "list"}), &ctx(dir.path()))
            .await;
        assert!(out.content.contains("greet"));
    }

    #[tokio::test]
    async fn runs_a_project_script() {
        let dir = tempfile::tempdir().unwrap();
        let tool = ScriptTool;
        tool.execute(
            &json!({"action": "write", "name": "echoer", "content": "echo ran-ok\n"}),
            &ctx(dir.path()),
        )
        .await;

        let out = tool
            .execute(
                &json!({"action": "run", "name": "echoer"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert!(out.content.contains("ran-ok"));
    }

    #[tokio::test]
    async fn rejects_invalid_names_and_entries() {
        let dir = tempfile::tempdir().unwrap();
        let tool = ScriptTool;
        let out = tool
            .execute(
                &json!({"action": "write", "name": "../evil", "content": "x"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(out.is_error);

        let out = tool
            .execute(
                &json!({"action": "write", "name": "ok", "entry": "../x.sh", "content": "x"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(out.is_error);
    }

    #[tokio::test]
    async fn unknown_script_lists_available_names() {
        let dir = tempfile::tempdir().unwrap();
        let tool = ScriptTool;
        tool.execute(
            &json!({"action": "write", "name": "kept", "content": "echo\n"}),
            &ctx(dir.path()),
        )
        .await;
        let out = tool
            .execute(
                &json!({"action": "read", "name": "missing"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(out.is_error);
        assert!(out.content.contains("kept"));
    }
}
