use async_trait::async_trait;
use serde_json::{Value, json};

use super::edit_match::strip_read_gutter;
use super::{ExecutionMode, Tool, ToolCtx, ToolOutput, arg_str, display_path, resolve_path};

pub struct EditLinesTool;

#[derive(Debug, Clone)]
struct LineEdit {
    index: usize,
    start: usize,
    end: usize,
    new: String,
    expected: Option<String>,
}

#[async_trait]
impl Tool for EditLinesTool {
    fn name(&self) -> &'static str {
        "edit_lines"
    }

    fn description(&self) -> &'static str {
        "Replace whole lines by 1-based line number. Use this when you know the exact lines from `read` output and text matching is awkward. Edits are applied atomically and bottom-up; an optional expectedText guards against stale line numbers."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File to edit"},
                "edits": {
                    "type": "array",
                    "description": "Line ranges to replace; ranges must not overlap",
                    "items": {
                        "type": "object",
                        "properties": {
                            "startLine": {"type": "integer", "description": "First line to replace (1-based)"},
                            "endLine": {"type": "integer", "description": "Last line to replace, inclusive (defaults to startLine)"},
                            "expectedText": {"type": "string", "description": "Optional guard: the current text of those lines"},
                            "newText": {"type": "string", "description": "Replacement text; empty deletes the lines"}
                        },
                        "required": ["startLine", "newText"]
                    }
                }
            },
            "required": ["path", "edits"]
        })
    }

    fn execution_mode(&self) -> ExecutionMode {
        ExecutionMode::Sequential
    }

    async fn execute(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let edits = match parse_edits(args) {
            Ok(edits) => edits,
            Err(error) => return ToolOutput::error(error),
        };
        let Some(raw_path) = arg_str(args, "path").or_else(|| arg_str(args, "file_path")) else {
            return ToolOutput::error("missing required argument: path");
        };
        let path = resolve_path(&ctx.cwd, raw_path);

        if let Some(files) = &ctx.files
            && let Err(error) = files.claim(&path).await
        {
            return ToolOutput::error(error);
        }

        let original = match tokio::fs::read_to_string(&path).await {
            Ok(text) => text,
            Err(error) => {
                return ToolOutput::error(format!("cannot read {}: {error}", path.display()));
            }
        };

        let updated = match apply_line_edits(&original, &edits) {
            Ok(updated) => updated,
            Err(error) => return ToolOutput::error(error),
        };
        if updated == original {
            return ToolOutput::ok(format!(
                "No changes made to {}",
                display_path(&ctx.cwd, &path)
            ));
        }

        ctx.checkpoints
            .record_before_write(&path, display_path(&ctx.cwd, &path));
        if let Err(error) = super::fs_atomic::write_atomic(&path, updated.as_bytes()).await {
            return ToolOutput::error(format!("cannot write {}: {error}", path.display()));
        }
        if let Some(files) = &ctx.files {
            files.note_write(&path).await;
        }

        ToolOutput::ok(format!(
            "Edited {} ({} line edit{})",
            display_path(&ctx.cwd, &path),
            edits.len(),
            if edits.len() == 1 { "" } else { "s" }
        ))
    }

    fn summary(&self, args: &Value) -> String {
        let path = arg_str(args, "path")
            .or_else(|| arg_str(args, "file_path"))
            .unwrap_or_default();
        let count = args
            .get("edits")
            .and_then(Value::as_array)
            .map(|edits| edits.len())
            .unwrap_or(0);
        format!(
            "edit_lines {path} ({count} edit{})",
            if count == 1 { "" } else { "s" }
        )
    }
}

fn parse_edits(args: &Value) -> Result<Vec<LineEdit>, String> {
    let Some(list) = args.get("edits").and_then(Value::as_array) else {
        return Err("missing required argument: edits".into());
    };
    if list.is_empty() {
        return Err("edits must not be empty".into());
    }

    let mut edits = Vec::with_capacity(list.len());
    for (index, entry) in list.iter().enumerate() {
        let number = index + 1;
        let start = entry
            .get("startLine")
            .or_else(|| entry.get("start_line"))
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("edit #{number}: missing startLine"))?
            as usize;
        let end = entry
            .get("endLine")
            .or_else(|| entry.get("end_line"))
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(start);
        let new = entry
            .get("newText")
            .or_else(|| entry.get("new_text"))
            .and_then(Value::as_str)
            .ok_or_else(|| format!("edit #{number}: missing newText"))?;
        let expected = entry
            .get("expectedText")
            .or_else(|| entry.get("expected_text"))
            .and_then(Value::as_str)
            .map(str::to_string);

        edits.push(LineEdit {
            index: number,
            start,
            end,
            new: new.to_string(),
            expected,
        });
    }
    Ok(edits)
}

fn apply_line_edits(original: &str, edits: &[LineEdit]) -> Result<String, String> {
    let mut chunks: Vec<String> = original.split_inclusive('\n').map(str::to_string).collect();
    let original_len = chunks.len();
    let crlf = original.contains("\r\n");
    let mut ordered: Vec<&LineEdit> = edits.iter().collect();
    ordered.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));

    // Highest line that the next (lower) edit may still touch.
    let mut ceiling = usize::MAX;
    for edit in ordered {
        let number = edit.index;
        if edit.start == 0 {
            return Err(format!("edit #{number}: startLine is 1-based"));
        }
        if edit.end < edit.start {
            return Err(format!(
                "edit #{number}: endLine {} is before startLine {}",
                edit.end, edit.start
            ));
        }
        if edit.end > original_len {
            return Err(format!(
                "edit #{number}: line range {}..{} is past the end of the file ({original_len} lines)",
                edit.start, edit.end
            ));
        }
        if edit.end > ceiling {
            return Err(format!(
                "edit #{number}: line range {}..{} overlaps another edit",
                edit.start, edit.end
            ));
        }

        let current = chunks[edit.start - 1..edit.end].concat();
        if let Some(expected) = &edit.expected {
            let expected = strip_read_gutter(expected).0;
            if !same_text(&current, &expected) {
                return Err(format!(
                    "edit #{number}: expectedText does not match lines {}..{}\nactual:\n{}",
                    edit.start,
                    edit.end,
                    head(&current, 600)
                ));
            }
        }

        let mut new = strip_read_gutter(&edit.new).0;
        new = normalise_newlines(&new, crlf);
        if !new.is_empty()
            && !new.ends_with('\n')
            && (edit.end < original_len || original.ends_with('\n'))
        {
            new.push_str(if crlf { "\r\n" } else { "\n" });
        }
        if new.is_empty() {
            chunks.drain(edit.start - 1..edit.end);
        } else {
            chunks.splice(edit.start - 1..edit.end, [new]);
        }
        ceiling = edit.start - 1;
    }

    let mut out = chunks.concat();
    if !original.is_empty()
        && !original.ends_with('\n')
        && let Some(stripped) = out.strip_suffix('\n')
    {
        out = stripped.strip_suffix('\r').unwrap_or(stripped).to_string();
    }
    Ok(out)
}

fn same_text(actual: &str, expected: &str) -> bool {
    actual.trim_end_matches(['\n', '\r']) == expected.trim_end_matches(['\n', '\r'])
}

fn normalise_newlines(text: &str, crlf: bool) -> String {
    if crlf {
        text.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        text.replace("\r\n", "\n")
    }
}

fn head(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(index: usize, start: usize, end: usize, new: &str) -> LineEdit {
        LineEdit {
            index,
            start,
            end,
            new: new.to_string(),
            expected: None,
        }
    }

    #[test]
    fn replaces_one_line() {
        let out = apply_line_edits("a\nb\nc\n", &[edit(1, 2, 2, "B")]).unwrap();
        assert_eq!(out, "a\nB\nc\n");
    }

    #[test]
    fn applies_ranges_bottom_up() {
        let out = apply_line_edits(
            "1\n2\n3\n4\n",
            &[edit(1, 1, 2, "one\ntwo"), edit(2, 4, 4, "four")],
        )
        .unwrap();
        assert_eq!(out, "one\ntwo\n3\nfour\n");
    }

    #[test]
    fn rejects_overlap() {
        let error =
            apply_line_edits("a\nb\nc\n", &[edit(1, 1, 2, "x"), edit(2, 2, 3, "y")]).unwrap_err();
        assert!(error.contains("overlaps"));
    }

    #[test]
    fn keeps_crlf() {
        let out = apply_line_edits("a\r\nb\r\nc\r\n", &[edit(1, 2, 2, "B")]).unwrap();
        assert_eq!(out, "a\r\nB\r\nc\r\n");
    }

    #[test]
    fn deletes_lines_without_adding_a_final_newline() {
        let out = apply_line_edits("a\nb", &[edit(1, 2, 2, "")]).unwrap();
        assert_eq!(out, "a");
    }

    #[test]
    fn rejects_past_the_end() {
        let error = apply_line_edits("a\n", &[edit(1, 5, 5, "x")]).unwrap_err();
        assert!(error.contains("past the end"));
    }

    #[test]
    fn expected_text_mismatch_is_an_error() {
        let mut entry = edit(1, 1, 1, "x");
        entry.expected = Some("wrong".into());
        let error = apply_line_edits("a\nb\n", &[entry]).unwrap_err();
        assert!(error.contains("expectedText"));
        assert!(error.contains("actual"));
    }
}
