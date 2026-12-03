use async_trait::async_trait;
use serde_json::{Value, json};

use super::{ExecutionMode, Tool, ToolCtx, ToolOutput, arg_str, display_path, resolve_path};

pub struct WriteTool;

#[async_trait]
impl Tool for WriteTool {
    fn name(&self) -> &'static str {
        "write"
    }

    fn description(&self) -> &'static str {
        "Write content to a file, creating parent directories as needed. Overwrites existing files unless append is true."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Destination file path"
                },
                "content": {
                    "type": "string",
                    "description": "Full file content to write"
                },
                "append": {
                    "type": "boolean",
                    "description": "Append to the end instead of overwriting (default false)"
                }
            },
            "required": ["path", "content"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(raw_path) = arg_str(args, "path") else {
            return ToolOutput::error("missing required argument: path");
        };
        let Some(content) = arg_str(args, "content") else {
            return ToolOutput::error("missing required argument: content");
        };
        let path = resolve_path(&ctx.cwd, raw_path);
        let existed = path.exists();
        let append = super::arg_bool(args, "append").unwrap_or(false);

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(error) = tokio::fs::create_dir_all(parent).await
        {
            return ToolOutput::error(format!(
                "cannot create directory {}: {error}",
                parent.display()
            ));
        }

        if let Some(files) = &ctx.files {
            if existed
                && !append
                && let Err(error) = files.check_unchanged(&path).await
            {
                return ToolOutput::error(error);
            }
            if let Err(error) = files.claim(&path).await {
                return ToolOutput::error(error);
            }
        }

        ctx.checkpoints
            .record_before_write(&path, display_path(&ctx.cwd, &path));

        if append {
            use tokio::io::AsyncWriteExt;

            let mut file = match tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .await
            {
                Ok(file) => file,
                Err(error) => {
                    return ToolOutput::error(format!("cannot open {}: {error}", path.display()));
                }
            };
            if let Err(error) = file.write_all(content.as_bytes()).await {
                return ToolOutput::error(format!("cannot write {}: {error}", path.display()));
            }
            // `tokio::fs::File` only copies the bytes into an internal buffer and
            // writes them from a background task, so without an explicit flush
            // the file can still hold the old content when the tool reports
            // success (and the bytes can be lost if the process exits).
            if let Err(error) = file.flush().await {
                return ToolOutput::error(format!("cannot flush {}: {error}", path.display()));
            }
            if let Some(files) = &ctx.files {
                files.note_write(&path).await;
            }
            return ToolOutput::ok(format!(
                "Appended {} bytes to {}",
                content.len(),
                display_path(&ctx.cwd, &path)
            ));
        }

        if let Err(error) = super::fs_atomic::write_atomic(&path, content.as_bytes()).await {
            return ToolOutput::error(format!("cannot write {}: {error}", path.display()));
        }
        if let Some(files) = &ctx.files {
            files.note_write(&path).await;
        }

        ToolOutput::ok(format!(
            "Wrote {} bytes to {} ({})",
            content.len(),
            display_path(&ctx.cwd, &path),
            if existed { "overwritten" } else { "created" }
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn ctx(dir: &std::path::Path) -> ToolCtx {
        ToolCtx::for_test(dir.to_path_buf())
    }

    fn guarded(dir: &std::path::Path, guard: Arc<crate::claims::FileGuard>) -> ToolCtx {
        let mut ctx = ctx(dir);
        ctx.files = Some(guard);
        ctx
    }

    #[tokio::test]
    async fn refuses_a_file_another_agent_is_editing() {
        let dir = tempfile::tempdir().unwrap();
        let shared = crate::claims::Shared::new();
        crate::claims::FileGuard::new(shared.clone(), "alice")
            .claim(&dir.path().join("x.txt"))
            .await
            .unwrap();

        let out = WriteTool
            .execute(
                &json!({"path": "x.txt", "content": "new"}),
                &guarded(
                    dir.path(),
                    crate::claims::FileGuard::new(shared, "lead"),
                ),
            )
            .await;
        assert!(out.is_error, "{}", out.content);
        assert!(out.content.contains("@alice"), "{}", out.content);
    }

    #[tokio::test]
    async fn refuses_to_overwrite_a_file_changed_after_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.txt");
        std::fs::write(&file, "v1").unwrap();
        let shared = crate::claims::Shared::new();
        let lead = crate::claims::FileGuard::new(shared.clone(), "lead");
        lead.note_read(&file).await;
        std::fs::write(&file, "v2 from bob").unwrap();
        crate::claims::FileGuard::new(shared, "bob")
            .note_write(&file)
            .await;

        let out = WriteTool
            .execute(&json!({"path": "x.txt", "content": "v3"}), &guarded(dir.path(), lead))
            .await;
        assert!(out.is_error, "{}", out.content);
        assert!(out.content.contains("@bob"), "{}", out.content);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "v2 from bob");
    }

    #[tokio::test]
    async fn creates_parent_directories() {
        let dir = tempfile::tempdir().unwrap();
        let out = WriteTool
            .execute(
                &json!({"path": "a/b/c.txt", "content": "hello"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        let written = std::fs::read_to_string(dir.path().join("a/b/c.txt")).unwrap();
        assert_eq!(written, "hello");
        assert!(out.content.contains("created"));
    }

    #[tokio::test]
    async fn reports_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("x.txt"), "old").unwrap();
        let out = WriteTool
            .execute(
                &json!({"path": "x.txt", "content": "new"}),
                &ctx(dir.path()),
            )
            .await;
        assert!(out.content.contains("overwritten"));
    }

    #[tokio::test]
    async fn appends_without_rewriting() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("log.txt"), "one\n").unwrap();
        let out = WriteTool
            .execute(
                &json!({"path": "log.txt", "content": "two\n", "append": true}),
                &ctx(dir.path()),
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert!(out.content.contains("Appended"));
        // The bytes must be on disk when the tool reports success.
        assert_eq!(
            std::fs::read_to_string(dir.path().join("log.txt")).unwrap(),
            "one\ntwo\n"
        );

        let out = WriteTool
            .execute(
                &json!({"path": "log.txt", "content": "three\n", "append": true}),
                &ctx(dir.path()),
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("log.txt")).unwrap(),
            "one\ntwo\nthree\n"
        );
    }
}
