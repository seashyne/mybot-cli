use std::path::{Path, PathBuf};

use super::patch::{FilePatch, Hunk, HunkKind, HunkLine};
use super::{display_path, resolve_path};

#[derive(Debug)]
pub(crate) struct AppliedFile {
    pub path: PathBuf,
    pub display: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Validate one file section and return its new content without writing.
pub(crate) fn apply_file(patch: &FilePatch, cwd: &Path) -> Result<AppliedFile, String> {
    let raw = patch
        .new_path
        .as_deref()
        .or(patch.old_path.as_deref())
        .ok_or_else(|| "patch: file section has no path".to_string())?;
    let path = resolve_path(cwd, raw);
    if !crate::permissions::is_inside(cwd, &path) {
        return Err(format!(
            "patch: refusing to write outside the working directory: {raw}"
        ));
    }
    let display = display_path(cwd, &path);

    let before = if patch.old_path.is_none() {
        None
    } else {
        match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) => {
                return Err(format!("patch: cannot read {display}: {error}"));
            }
        }
    };

    if patch.new_path.is_none() {
        return Ok(AppliedFile {
            path,
            display,
            before,
            after: None,
        });
    }

    let content = before.clone().unwrap_or_default();
    let after = apply_hunks(&content, &patch.hunks, &display)?;
    Ok(AppliedFile {
        path,
        display,
        before,
        after: Some(after),
    })
}

fn apply_hunks(content: &str, hunks: &[Hunk], display: &str) -> Result<String, String> {
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines: Vec<String> = content.split_inclusive('\n').map(str::to_string).collect();
    let mut delta: isize = 0;

    for (index, hunk) in hunks.iter().enumerate() {
        let old_block: Vec<&HunkLine> = hunk
            .lines
            .iter()
            .filter(|line| line.kind != HunkKind::Add)
            .collect();
        let target = (hunk.old_start as isize - 1 + delta).max(0) as usize;
        let position = find_block(&lines, &old_block, target).ok_or_else(|| {
            format!(
                "patch: hunk #{} does not apply to {display} (context does not match)",
                index + 1
            )
        })?;

        let mut replacement: Vec<String> = Vec::with_capacity(hunk.lines.len());
        let mut old_index = 0;
        for line in &hunk.lines {
            match line.kind {
                HunkKind::Context => {
                    replacement.push(lines[position + old_index].clone());
                    old_index += 1;
                }
                HunkKind::Remove => {
                    old_index += 1;
                }
                HunkKind::Add => {
                    if line.no_newline {
                        replacement.push(line.text.clone());
                    } else {
                        replacement.push(format!("{}{newline}", line.text));
                    }
                }
            }
        }

        let removed = old_block.len();
        lines.splice(position..position + removed, replacement.iter().cloned());
        delta += replacement.len() as isize - removed as isize;
    }

    Ok(lines.concat())
}

fn find_block(lines: &[String], block: &[&HunkLine], target: usize) -> Option<usize> {
    if block.is_empty() {
        return Some(target.min(lines.len()));
    }
    if block.len() > lines.len() {
        return None;
    }
    let last = lines.len() - block.len();
    let start = target.min(last);
    if block_matches(lines, block, start, false) {
        return Some(start);
    }
    if let Some(position) =
        (0..=last).find(|&position| block_matches(lines, block, position, false))
    {
        return Some(position);
    }
    (0..=last).find(|&position| block_matches(lines, block, position, true))
}

fn block_matches(lines: &[String], block: &[&HunkLine], position: usize, fuzzy: bool) -> bool {
    block.iter().enumerate().all(|(offset, line)| {
        let actual = strip_eol(&lines[position + offset]);
        if fuzzy {
            actual.trim() == line.text.trim()
        } else {
            actual == line.text
        }
    })
}

fn strip_eol(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::patch::parse;

    fn apply(dir: &Path, diff: &str) -> Result<AppliedFile, String> {
        let files = parse(diff)?;
        apply_file(&files[0], dir)
    }

    #[test]
    fn applies_a_hunk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();
        let file = apply(
            dir.path(),
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n",
        )
        .unwrap();
        assert_eq!(file.after.as_deref(), Some("one\nTWO\nthree\n"));
    }

    #[test]
    fn creates_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = apply(
            dir.path(),
            "--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+a\n+b\n",
        )
        .unwrap();
        assert!(file.before.is_none());
        assert_eq!(file.after.as_deref(), Some("a\nb\n"));
    }

    #[test]
    fn deletes_a_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("old.txt"), "bye\n").unwrap();
        let file = apply(
            dir.path(),
            "--- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n",
        )
        .unwrap();
        assert_eq!(file.before.as_deref(), Some("bye\n"));
        assert!(file.after.is_none());
    }

    #[test]
    fn rejects_paths_outside_the_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        let error = apply(
            dir.path(),
            "--- a/ok.txt\n+++ b/../outside.txt\n@@ -1 +1 @@\n-a\n+b\n",
        )
        .unwrap_err();
        assert!(error.contains("outside the working directory"));
    }

    #[test]
    fn keeps_missing_final_newline() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\ntwo").unwrap();
        let file = apply(
            dir.path(),
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n one\n-two\n\\ No newline at end of file\n+TWO\n\\ No newline at end of file\n",
        )
        .unwrap();
        assert_eq!(file.after.as_deref(), Some("one\nTWO"));
    }

    #[test]
    fn fuzzy_matches_indentation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn main() {\n    let x = 1;\n}\n").unwrap();
        let file = apply(
            dir.path(),
            "--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,3 @@\n fn main() {\n-let x = 1;\n+    let x = 2;\n }\n",
        )
        .unwrap();
        assert_eq!(
            file.after.as_deref(),
            Some("fn main() {\n    let x = 2;\n}\n")
        );
    }
}
