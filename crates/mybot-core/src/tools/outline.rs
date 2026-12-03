//! Cheap, extension-aware file outlines for `read` (`mode: "outline"`).
//!
//! The goal is to show structure (symbols, headings, keys, columns) without
//! shipping a whole file to the model.

use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;

use super::truncate::truncate_line;

const MAX_ENTRIES: usize = 200;
const MAX_BYTES: usize = 8 * 1024;
const MAX_SIGNATURE_CHARS: usize = 200;

/// Render an outline with `N→text` lines, capped so it stays cheap.
pub fn render(path: &Path, text: &str) -> String {
    let entries = entries(path, text);
    if entries.is_empty() {
        return format!("{} has no outline entries\n", path.display());
    }
    let mut out = String::new();
    for (line, signature) in entries {
        let (signature, _) = truncate_line(&signature, MAX_SIGNATURE_CHARS);
        let rendered = format!("{line}→{signature}\n");
        if out.len() + rendered.len() > MAX_BYTES {
            out.push_str("[outline truncated; use mode=lines with offset/limit]\n");
            break;
        }
        out.push_str(&rendered);
    }
    out
}

fn entries(path: &Path, text: &str) -> Vec<(usize, String)> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "rs" => regex_entries(text, rust_regex()),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => regex_entries(text, js_regex()),
        "py" => regex_entries(text, py_regex()),
        "go" => regex_entries(text, go_regex()),
        "md" | "markdown" => markdown_entries(text),
        "json" => json_entries(text),
        "toml" => toml_entries(text),
        "yaml" | "yml" => yaml_entries(text),
        "csv" => table_entries(text, ','),
        "tsv" => table_entries(text, '\t'),
        _ => fallback_entries(text),
    }
}

fn regex_entries(text: &str, regex: &Regex) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if regex.is_match(line) {
            out.push((index + 1, line.trim_end().to_string()));
            if out.len() >= MAX_ENTRIES {
                break;
            }
        }
    }
    if out.is_empty() {
        fallback_entries(text)
    } else {
        out
    }
}

fn rust_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+"[^"]*"\s+)?(?:fn|struct|enum|trait|impl|mod|type|const|static|union)\b"#,
        )
        .expect("valid rust outline regex")
    })
}

fn js_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:function|class|interface|type|enum|const|let|var)\b",
        )
        .expect("valid js outline regex")
    })
}

fn py_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"^\s*(?:async\s+)?(?:def|class)\b").expect("valid python outline regex")
    })
}

fn go_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"^\s*(?:func|type|const|var)\b").expect("valid go outline regex")
    })
}

fn markdown_entries(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            out.push((index + 1, trimmed.trim_end().to_string()));
            if out.len() >= MAX_ENTRIES {
                break;
            }
        }
    }
    if out.is_empty() {
        fallback_entries(text)
    } else {
        out
    }
}

fn json_entries(text: &str) -> Vec<(usize, String)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return fallback_entries(text);
    };
    match value {
        serde_json::Value::Object(map) => map
            .iter()
            .take(MAX_ENTRIES)
            .enumerate()
            .map(|(index, (key, value))| (index + 1, format!("{key}: {}", describe_json(value))))
            .collect(),
        serde_json::Value::Array(items) => {
            vec![(1, format!("[array of {} items]", items.len()))]
        }
        other => vec![(1, describe_json(&other))],
    }
}

fn describe_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => format!("object ({} keys)", map.len()),
        serde_json::Value::Array(items) => format!("array ({} items)", items.len()),
        serde_json::Value::String(text) => {
            format!("string ({} chars)", text.chars().count())
        }
        serde_json::Value::Number(number) => format!("number {number}"),
        serde_json::Value::Bool(value) => format!("bool {value}"),
        serde_json::Value::Null => "null".to_string(),
    }
}

fn toml_entries(text: &str) -> Vec<(usize, String)> {
    let Ok(value) = toml::from_str::<toml::Value>(text) else {
        return fallback_entries(text);
    };
    let toml::Value::Table(table) = value else {
        return vec![(1, describe_toml(&value))];
    };
    table
        .iter()
        .take(MAX_ENTRIES)
        .enumerate()
        .map(|(index, (key, value))| (index + 1, format!("{key}: {}", describe_toml(value))))
        .collect()
}

fn describe_toml(value: &toml::Value) -> String {
    match value {
        toml::Value::Table(table) => format!("table ({} keys)", table.len()),
        toml::Value::Array(items) => format!("array ({} items)", items.len()),
        toml::Value::String(_) => "string".to_string(),
        toml::Value::Integer(number) => format!("integer {number}"),
        toml::Value::Float(number) => format!("float {number}"),
        toml::Value::Boolean(value) => format!("bool {value}"),
        toml::Value::Datetime(value) => format!("datetime {value}"),
    }
}

fn yaml_entries(text: &str) -> Vec<(usize, String)> {
    static KEY: OnceLock<Regex> = OnceLock::new();
    let key =
        KEY.get_or_init(|| Regex::new(r"^[A-Za-z0-9_.-]+\s*:").expect("valid yaml outline regex"));
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim_start().starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if key.is_match(line) {
            out.push((index + 1, line.trim_end().to_string()));
            if out.len() >= MAX_ENTRIES {
                break;
            }
        }
    }
    if out.is_empty() {
        fallback_entries(text)
    } else {
        out
    }
}

fn table_entries(text: &str, delimiter: char) -> Vec<(usize, String)> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let total = text.lines().filter(|line| !line.trim().is_empty()).count();
    let columns = split_row(header, delimiter);
    let mut out = vec![(
        1,
        format!("columns ({total} rows): {}", columns.join(" | ")),
    )];
    for (index, row) in lines.take(5).enumerate() {
        let cells = split_row(row, delimiter);
        out.push((index + 2, format!("row: {}", cells.join(" | "))));
    }
    out
}

fn split_row(line: &str, delimiter: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        if ch == '"' {
            quoted = !quoted;
            current.push(ch);
        } else if ch == delimiter && !quoted {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    cells.push(current.trim().to_string());
    cells
}

fn fallback_entries(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .take(40)
        .enumerate()
        .map(|(index, line)| (index + 1, line.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_outline_finds_items() {
        let text =
            "use std::fmt;\n\npub struct Foo;\n\nimpl Foo {\n    pub async fn run(&self) {}\n}\n";
        let out = render(Path::new("a.rs"), text);
        assert!(out.contains("3→pub struct Foo;"));
        assert!(out.contains("5→impl Foo {"));
        assert!(out.contains("6→    pub async fn run(&self) {}"));
        assert!(!out.contains("use std::fmt"));
    }

    #[test]
    fn markdown_outline_keeps_headings() {
        let out = render(Path::new("a.md"), "# Title\nbody\n## Section\n");
        assert!(out.contains("1→# Title"));
        assert!(out.contains("3→## Section"));
        assert!(!out.contains("body"));
    }

    #[test]
    fn json_outline_lists_keys() {
        let out = render(Path::new("a.json"), r#"{"name":"x","items":[1,2,3]}"#);
        assert!(out.contains("1→items: array (3 items)"));
        assert!(out.contains("2→name: string (1 chars)"));
    }

    #[test]
    fn yaml_outline_lists_top_level_keys() {
        let out = render(Path::new("a.yml"), "services:\n  web:\n    image: x\n");
        assert!(out.contains("1→services:"));
        assert!(!out.contains("image: x"));
    }

    #[test]
    fn csv_outline_shows_columns_and_rows() {
        let out = render(Path::new("a.csv"), "name,age\nAda,36\nLinus,55\n");
        assert!(out.contains("columns (3 rows): name | age"));
        assert!(out.contains("row: Ada | 36"));
    }

    #[test]
    fn unknown_extension_falls_back_to_head() {
        let out = render(Path::new("a.txt"), "one\ntwo\n");
        assert!(out.contains("1→one"));
        assert!(out.contains("2→two"));
    }

    #[test]
    fn caps_entries() {
        let text: String = (0..500)
            .map(|index| format!("fn f{index}() {{}}\n"))
            .collect();
        let out = render(Path::new("a.rs"), &text);
        let lines = out.lines().count();
        assert!(lines <= MAX_ENTRIES, "{lines}");
    }
}
