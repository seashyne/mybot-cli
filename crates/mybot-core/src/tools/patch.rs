use async_trait::async_trait;
use serde_json::{Value, json};

use super::patch_apply::{AppliedFile, apply_file};
use super::{ExecutionMode, Tool, ToolCtx, ToolOutput, arg_str};

pub struct PatchTool;

pub(crate) struct FilePatch {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub hunks: Vec<Hunk>,
}

pub(crate) struct Hunk {
    pub old_start: usize,
    pub lines: Vec<HunkLine>,
}

pub(crate) struct HunkLine {
    pub kind: HunkKind,
    pub text: String,
    pub no_newline: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HunkKind {
    Context,
    Add,
    Remove,
}

#[async_trait]
impl Tool for PatchTool {
    fn name(&self) -> &'static str {
        "patch"
    }

    fn description(&self) -> &'static str {
        "Apply a unified diff (---/+++ with @@ hunks) to one or more files. Every hunk is validated first; if any hunk fails, nothing is written. Paths must stay inside the working directory."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "patch": {
                    "type": "string",
                    "description": "Unified diff text, for example the output of `git diff`"
                }
            },
            "required": ["patch"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(text) = arg_str(args, "patch").or_else(|| arg_str(args, "diff")) else {
            return ToolOutput::error("missing required argument: patch");
        };
        let files = match parse(text) {
            Ok(files) => files,
            Err(error) => return ToolOutput::error(error),
        };

        let mut applied: Vec<AppliedFile> = Vec::with_capacity(files.len());
        for file in &files {
            let target = file.new_path.as_deref().or(file.old_path.as_deref());
            if let (Some(guard), Some(target)) = (&ctx.files, target) {
                let path = super::resolve_path(&ctx.cwd, target);
                if let Err(error) = guard.claim(&path).await {
                    return ToolOutput::error(error);
                }
            }
            match apply_file(file, &ctx.cwd) {
                Ok(result) => applied.push(result),
                Err(error) => return ToolOutput::error(error),
            }
        }

        let hunks: usize = files.iter().map(|file| file.hunks.len()).sum();
        let mut changed = 0usize;
        let mut names = Vec::new();
        let mut skipped = Vec::new();

        for file in applied {
            if file.before == file.after {
                continue;
            }
            if file
                .before
                .as_ref()
                .is_some_and(|content| content.len() as u64 > super::checkpoint::MAX_SNAPSHOT_BYTES)
            {
                skipped.push(file.display.clone());
            }
            ctx.checkpoints
                .record_before_write(&file.path, file.display.clone());
            match &file.after {
                Some(content) => {
                    if let Err(error) =
                        super::fs_atomic::write_atomic(&file.path, content.as_bytes()).await
                    {
                        return ToolOutput::error(format!(
                            "cannot write {}: {error}",
                            file.path.display()
                        ));
                    }
                    names.push(file.display.clone());
                    if let Some(guard) = &ctx.files {
                        guard.note_write(&file.path).await;
                    }
                }
                None => {
                    if let Err(error) = tokio::fs::remove_file(&file.path).await {
                        return ToolOutput::error(format!(
                            "cannot delete {}: {error}",
                            file.path.display()
                        ));
                    }
                    names.push(format!("{} (deleted)", file.display));
                }
            }
            changed += 1;
        }

        if changed == 0 {
            return ToolOutput::ok("Patch made no changes");
        }
        let mut out = format!(
            "Applied {hunks} hunk{} to {changed} file{}: {}",
            if hunks == 1 { "" } else { "s" },
            if changed == 1 { "" } else { "s" },
            names.join(", ")
        );
        if !skipped.is_empty() {
            out.push_str(&format!(
                "\n[undo snapshot skipped for files over 2 MiB: {}]",
                skipped.join(", ")
            ));
        }
        ToolOutput::ok(out)
    }

    fn summary(&self, args: &Value) -> String {
        let text = arg_str(args, "patch")
            .or_else(|| arg_str(args, "diff"))
            .unwrap_or_default();
        let files = text.lines().filter(|line| line.starts_with("+++ ")).count();
        if files == 0 {
            "patch".to_string()
        } else {
            format!("patch ({files} file{})", if files == 1 { "" } else { "s" })
        }
    }
}

pub(crate) fn parse(text: &str) -> Result<Vec<FilePatch>, String> {
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut files = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        if !lines[index].starts_with("--- ") {
            index += 1;
            continue;
        }
        let old_path = parse_path(&lines[index][4..]);
        index += 1;
        let Some(header) = lines.get(index) else {
            return Err("patch: missing +++ header".into());
        };
        if !header.starts_with("+++ ") {
            return Err(format!("patch: expected +++ after --- near line {index}"));
        }
        let new_path = parse_path(&header[4..]);
        index += 1;

        let mut hunks = Vec::new();
        while index < lines.len() && lines[index].starts_with("@@ ") {
            let (old_start, _new_start) = parse_hunk_header(lines[index])?;
            index += 1;
            let mut hunk_lines: Vec<HunkLine> = Vec::new();
            while index < lines.len() {
                let line = lines[index];
                if line.starts_with("@@ ") || line.starts_with("--- ") {
                    break;
                }
                if line.starts_with('\\') {
                    if let Some(last) = hunk_lines.last_mut() {
                        last.no_newline = true;
                    }
                    index += 1;
                    continue;
                }
                let mut chars = line.chars();
                let kind = match chars.next() {
                    Some(' ') => HunkKind::Context,
                    Some('+') => HunkKind::Add,
                    Some('-') => HunkKind::Remove,
                    _ => {
                        return Err(format!("patch: unexpected diff line {index}: {line}"));
                    }
                };
                hunk_lines.push(HunkLine {
                    kind,
                    text: chars.as_str().to_string(),
                    no_newline: false,
                });
                index += 1;
            }
            if hunk_lines.is_empty() {
                return Err(format!("patch: empty hunk near line {index}"));
            }
            hunks.push(Hunk {
                old_start,
                lines: hunk_lines,
            });
        }

        if hunks.is_empty() {
            return Err(format!(
                "patch: no hunks for {}",
                new_path
                    .as_deref()
                    .or(old_path.as_deref())
                    .unwrap_or("file")
            ));
        }
        files.push(FilePatch {
            old_path,
            new_path,
            hunks,
        });
    }

    if files.is_empty() {
        return Err("patch: no file sections found (expected ---/+++ and @@ hunks)".into());
    }
    Ok(files)
}

fn parse_path(raw: &str) -> Option<String> {
    let raw = raw.split('\t').next().unwrap_or(raw).trim();
    if raw == "/dev/null" {
        return None;
    }
    let raw = raw
        .strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw);
    Some(raw.to_string())
}

fn parse_hunk_header(line: &str) -> Result<(usize, usize), String> {
    let rest = line
        .strip_prefix("@@ -")
        .ok_or_else(|| format!("patch: bad hunk header: {line}"))?;
    let (old_part, rest) = rest
        .split_once(" +")
        .ok_or_else(|| format!("patch: bad hunk header: {line}"))?;
    let new_part = rest.split_once(" @@").map(|(part, _)| part).unwrap_or(rest);
    Ok((range_start(old_part)?, range_start(new_part)?))
}

fn range_start(part: &str) -> Result<usize, String> {
    let start = part.split(',').next().unwrap_or("0");
    start
        .parse()
        .map_err(|_| format!("patch: bad line range '{part}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_files() {
        let diff = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n--- a/b.txt\n+++ b/b.txt\n@@ -1,2 +1,2 @@\n keep\n-x\n+y\n";
        let files = parse(diff).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].new_path.as_deref(), Some("a.txt"));
        assert_eq!(files[0].hunks[0].lines.len(), 2);
        assert_eq!(files[1].hunks[0].lines.len(), 3);
    }

    #[test]
    fn parses_creation_and_deletion() {
        let diff = "--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+hi\n--- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n";
        let files = parse(diff).unwrap();
        assert!(files[0].old_path.is_none());
        assert!(files[1].new_path.is_none());
    }

    #[test]
    fn rejects_text_without_hunks() {
        assert!(parse("just some text").is_err());
        assert!(parse("--- a/a\n+++ b/a\n").is_err());
    }

    #[test]
    fn records_no_newline_markers() {
        let diff = "--- a/a\n+++ b/a\n@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";
        let files = parse(diff).unwrap();
        let lines = &files[0].hunks[0].lines;
        assert!(lines[0].no_newline);
        assert!(lines[1].no_newline);
    }

    #[tokio::test]
    async fn applies_multiple_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "two\n").unwrap();
        let diff = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-one\n+ONE\n--- a/b.txt\n+++ b/b.txt\n@@ -1 +1 @@\n-two\n+TWO\n";
        let out = PatchTool
            .execute(
                &json!({"patch": diff}),
                &ToolCtx::for_test(dir.path().to_path_buf()),
            )
            .await;
        assert!(!out.is_error, "{}", out.content);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "ONE\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
            "TWO\n"
        );
    }

    #[tokio::test]
    async fn a_bad_hunk_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "two\n").unwrap();
        let diff = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-one\n+ONE\n--- a/b.txt\n+++ b/b.txt\n@@ -1 +1 @@\n-nope\n+TWO\n";
        let out = PatchTool
            .execute(
                &json!({"patch": diff}),
                &ToolCtx::for_test(dir.path().to_path_buf()),
            )
            .await;
        assert!(out.is_error);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "one\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
            "two\n"
        );
    }
}
