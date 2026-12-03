//! Reusable script modules.
//!
//! A script module is a folder with a `SCRIPT.md` file and one entry file:
//!
//! ```text
//! ~/.mybot/scripts/<name>/SCRIPT.md          # user scope
//! <project>/.mybot/scripts/<name>/SCRIPT.md  # project scope (overrides user)
//! ```
//!
//! `SCRIPT.md` uses the same flat frontmatter as skills: `name`, `description`,
//! `entry`, `timeout`. The entry extension picks the interpreter
//! (`main.sh` → bash, `main.py` → python3, `main.js`/`main.ts` → node).

use std::path::{Path, PathBuf};

use crate::skills::split_frontmatter;

const MAX_PROMPT_BYTES: usize = 2 * 1024;
const INDEX_FILE: &str = "SCRIPT.md";
const ENTRY_CANDIDATES: [&str; 4] = ["main.sh", "main.py", "main.js", "main.ts"];
const DEFAULT_TIMEOUT_SECS: u64 = 120;
const MAX_TIMEOUT_SECS: u64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptSource {
    User,
    Project,
}

impl ScriptSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "user" | "global" => Some(Self::User),
            "project" | "" => Some(Self::Project),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Script {
    pub name: String,
    pub description: String,
    pub body: String,
    pub entry: PathBuf,
    pub dir: PathBuf,
    pub source: ScriptSource,
    pub timeout: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ScriptSet {
    pub scripts: Vec<Script>,
}

impl ScriptSet {
    pub fn discover(cwd: &Path) -> Self {
        Self::from_roots(&[
            (root_user(), ScriptSource::User),
            (root_project(cwd), ScriptSource::Project),
        ])
    }

    pub fn from_roots(roots: &[(PathBuf, ScriptSource)]) -> Self {
        let mut scripts: Vec<Script> = Vec::new();
        for (root, source) in roots {
            for script in load_dir(root, *source) {
                scripts.retain(|existing| existing.name != script.name);
                scripts.push(script);
            }
        }
        scripts.sort_by(|a, b| a.name.cmp(&b.name));
        Self { scripts }
    }

    pub fn get(&self, name: &str) -> Option<&Script> {
        let name = name.trim();
        self.scripts.iter().find(|script| script.name == name)
    }

    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }

    pub fn len(&self) -> usize {
        self.scripts.len()
    }

    pub fn names(&self) -> Vec<&str> {
        self.scripts
            .iter()
            .map(|script| script.name.as_str())
            .collect()
    }

    /// System-prompt section listing runnable modules.
    pub fn prompt_block(&self) -> Option<String> {
        if self.scripts.is_empty() {
            return None;
        }
        let mut block = String::from(
            "<scripts>\nReusable script modules. Run one with the `script` tool (action=run); read it first if you need its details.\n",
        );
        for script in &self.scripts {
            block.push_str(&format!(
                "- {} ({}): {}\n",
                script.name,
                script.source.label(),
                script.description
            ));
        }
        block.push_str("</scripts>");
        Some(cap_bytes(block, MAX_PROMPT_BYTES))
    }
}

pub fn root_user() -> PathBuf {
    crate::config::data_dir().join("scripts")
}

pub fn root_project(cwd: &Path) -> PathBuf {
    cwd.join(".mybot").join("scripts")
}

pub fn module_dir(cwd: &Path, source: ScriptSource, name: &str) -> PathBuf {
    match source {
        ScriptSource::User => root_user().join(name),
        ScriptSource::Project => root_project(cwd).join(name),
    }
}

/// Write (or replace) a module and its entry file. Returns the entry path.
pub fn write_module(
    dir: &Path,
    name: &str,
    description: &str,
    entry_name: &str,
    content: &str,
    timeout: u64,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let entry = dir.join(entry_name);
    let timeout = timeout.clamp(1, MAX_TIMEOUT_SECS);
    let description = description.replace(['\n', '\r'], " ").trim().to_string();
    let script_md = format!(
        "---\nname: {name}\ndescription: {description}\nentry: {entry_name}\ntimeout: {timeout}\n---\n"
    );
    std::fs::write(dir.join(INDEX_FILE), script_md)?;
    std::fs::write(&entry, content)?;
    Ok(entry)
}

/// Shell command that runs the module entry with its interpreter.
pub fn run_command(script: &Script, args: &str) -> Result<String, String> {
    let interpreter = interpreter(&script.entry).ok_or_else(|| {
        format!(
            "script '{}' has an unsupported entry extension: {}",
            script.name,
            script.entry.display()
        )
    })?;
    let mut command = format!(
        "{interpreter} {}",
        shell_quote(&script.entry.to_string_lossy())
    );
    let args = args.trim();
    if !args.is_empty() {
        command.push(' ');
        command.push_str(args);
    }
    Ok(command)
}

pub fn interpreter(entry: &Path) -> Option<&'static str> {
    match entry.extension().and_then(|value| value.to_str()) {
        Some("sh" | "bash") => Some("bash"),
        Some("py") => Some("python3"),
        Some("js" | "mjs" | "cjs" | "ts") => Some("node"),
        _ => None,
    }
}

/// Entry file names must be plain file names inside the module folder.
pub fn is_valid_entry(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

fn load_dir(dir: &Path, source: ScriptSource) -> Vec<Script> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|path| load_module(&path, source))
        .collect()
}

fn load_module(dir: &Path, source: ScriptSource) -> Option<Script> {
    let text = std::fs::read_to_string(dir.join(INDEX_FILE)).ok()?;
    let (meta, body) = split_frontmatter(&text);

    let fallback = dir
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let name = meta.get("name").cloned().unwrap_or(fallback);
    if !crate::skills::is_valid_name(&name) {
        return None;
    }

    let entry_name = meta
        .get("entry")
        .filter(|entry| is_valid_entry(entry))
        .cloned()
        .or_else(|| {
            ENTRY_CANDIDATES
                .iter()
                .find(|candidate| dir.join(candidate).is_file())
                .map(|candidate| candidate.to_string())
        })?;
    let entry = dir.join(&entry_name);
    if !entry.is_file() {
        return None;
    }

    let description = meta.get("description").cloned().unwrap_or_else(|| {
        body.lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim_start_matches('#')
            .trim()
            .to_string()
    });
    let timeout = meta
        .get("timeout")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
        .clamp(1, MAX_TIMEOUT_SECS);

    Some(Script {
        name,
        description,
        body: body.trim().to_string(),
        entry,
        dir: dir.to_path_buf(),
        source,
        timeout,
    })
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn cap_bytes(mut text: String, limit: usize) -> String {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str("\n[scripts truncated]");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(root: &Path, name: &str, description: &str, entry: &str, body: &str) {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(INDEX_FILE),
            format!("---\nname: {name}\ndescription: {description}\nentry: {entry}\n---\n"),
        )
        .unwrap();
        std::fs::write(dir.join(entry), body).unwrap();
    }

    #[test]
    fn project_overrides_user() {
        let user = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        module(user.path(), "lint", "user lint", "main.sh", "echo user\n");
        module(
            project.path(),
            "lint",
            "project lint",
            "main.sh",
            "echo project\n",
        );
        module(project.path(), "fmt", "formatter", "main.py", "print(1)\n");

        let set = ScriptSet::from_roots(&[
            (user.path().to_path_buf(), ScriptSource::User),
            (project.path().to_path_buf(), ScriptSource::Project),
        ]);
        assert_eq!(set.names(), vec!["fmt", "lint"]);
        assert_eq!(set.get("lint").unwrap().description, "project lint");
        assert_eq!(set.get("fmt").unwrap().source, ScriptSource::Project);
    }

    #[test]
    fn discovers_default_entry() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("build");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(INDEX_FILE), "---\nname: build\n---\n").unwrap();
        std::fs::write(dir.join("main.js"), "console.log(1)\n").unwrap();

        let set = ScriptSet::from_roots(&[(root.path().to_path_buf(), ScriptSource::User)]);
        let script = set.get("build").unwrap();
        assert_eq!(script.entry.file_name().unwrap(), "main.js");
        assert_eq!(script.timeout, DEFAULT_TIMEOUT_SECS);
    }

    #[test]
    fn builds_a_quoted_run_command() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("my script.sh");
        std::fs::write(&entry, "echo hi\n").unwrap();
        let script = Script {
            name: "greet".into(),
            description: String::new(),
            body: String::new(),
            entry,
            dir: dir.path().to_path_buf(),
            source: ScriptSource::Project,
            timeout: 10,
        };
        let command = run_command(&script, "one 'two'").unwrap();
        assert!(command.starts_with("bash '"));
        assert!(command.contains("my script.sh'"));
        assert!(command.ends_with("one 'two'"));
    }

    #[test]
    fn prompt_block_lists_modules() {
        let root = tempfile::tempdir().unwrap();
        module(root.path(), "lint", "run the linter", "main.sh", "echo\n");
        let set = ScriptSet::from_roots(&[(root.path().to_path_buf(), ScriptSource::Project)]);
        let block = set.prompt_block().unwrap();
        assert!(block.contains("<scripts>"));
        assert!(block.contains("lint"));
        assert!(block.contains("run the linter"));
    }

    #[test]
    fn rejects_entry_paths_that_escape() {
        assert!(!is_valid_entry("../main.sh"));
        assert!(!is_valid_entry("sub/main.sh"));
        assert!(is_valid_entry("main.sh"));
    }
}
