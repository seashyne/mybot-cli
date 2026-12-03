use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::protocol::Message;
use crate::suggest::Suggestion;
use crate::tools::TodoItem;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionHeader {
    #[serde(default = "default_version")]
    pub v: u32,
    pub id: String,
    pub cwd: String,
    pub provider: String,
    pub model: String,
    pub created_at: DateTime<Utc>,
}

fn default_version() -> u32 {
    1
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Entry {
    Header(SessionHeader),
    Message { message: Message },
    /// A compaction replaces every message before it with one summary.
    Compact { summary: String },
    /// The latest todo list, so a resumed session keeps its work state.
    Todos { todos: Vec<TodoItem> },
    /// The latest proposed follow-ups, so a resumed session can still show them.
    Suggestions { suggestions: Vec<Suggestion> },
}

pub struct Session {
    pub header: SessionHeader,
    pub messages: Vec<Message>,
    pub todos: Vec<TodoItem>,
    pub suggestions: Vec<Suggestion>,
    pub path: PathBuf,
}

impl Session {
    pub fn create(cwd: &Path, provider: &str, model: &str) -> crate::error::Result<Self> {
        crate::config::ensure_dirs()?;
        let header = SessionHeader {
            v: 1,
            id: uuid::Uuid::new_v4().to_string(),
            cwd: cwd.to_string_lossy().to_string(),
            provider: provider.to_string(),
            model: model.to_string(),
            created_at: Utc::now(),
        };
        let path = crate::config::sessions_dir().join(format!("{}.jsonl", header.id));
        let line = serde_json::to_string(&Entry::Header(header.clone()))?;
        std::fs::write(&path, format!("{line}\n"))?;
        Ok(Self {
            header,
            messages: Vec::new(),
            todos: Vec::new(),
            suggestions: Vec::new(),
            path,
        })
    }

    pub fn open(id: &str) -> crate::error::Result<Self> {
        let path = find_session_file(id)?;
        let file = std::fs::File::open(&path)?;
        let reader = BufReader::new(file);

        let mut header = None;
        let mut messages = Vec::new();
        let mut todos = Vec::new();
        let mut suggestions = Vec::new();
        for line in reader.lines() {
            let Ok(line) = line else { continue };
            if line.trim().is_empty() {
                continue;
            }
            // A torn final line is expected after a crash; skip anything unparsable.
            match serde_json::from_str::<Entry>(&line) {
                Ok(Entry::Header(value)) => header = Some(value),
                Ok(Entry::Message { message }) => messages.push(message),
                Ok(Entry::Todos { todos: latest }) => todos = latest,
                Ok(Entry::Suggestions { suggestions: latest }) => suggestions = latest,
                Ok(Entry::Compact { summary }) => {
                    if !summary.trim().is_empty() {
                        messages.clear();
                        messages.push(crate::compact::summary_message(&summary));
                    }
                }
                Err(_) => continue,
            }
        }

        let header = header.ok_or_else(|| {
            crate::error::AppError::config(format!("session '{id}' has no valid header"))
        })?;

        Ok(Self {
            header,
            messages,
            todos,
            suggestions,
            path,
        })
    }

    /// Record the latest todo list. The ledger keeps earlier lists; replay
    /// takes the last one.
    pub fn append_todos(&mut self, todos: &[TodoItem]) -> crate::error::Result<()> {
        let line = serde_json::to_string(&Entry::Todos {
            todos: todos.to_vec(),
        })?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{line}")?;
        self.todos = todos.to_vec();
        Ok(())
    }

    /// Record the latest follow-up suggestions. Replay takes the last entry.
    pub fn append_suggestions(
        &mut self,
        suggestions: &[Suggestion],
    ) -> crate::error::Result<()> {
        let line = serde_json::to_string(&Entry::Suggestions {
            suggestions: suggestions.to_vec(),
        })?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{line}")?;
        self.suggestions = suggestions.to_vec();
        Ok(())
    }

    /// Append a message to the session ledger. Does not push into `messages`.
    pub fn append(&mut self, message: &Message) -> crate::error::Result<()> {
        let line = serde_json::to_string(&Entry::Message {
            message: message.clone(),
        })?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{line}")?;
        Ok(())
    }

    /// Append a compaction marker and replace the in-memory history with the
    /// summary. The ledger keeps every earlier line; replay stops at the marker.
    pub fn append_compact(&mut self, summary: &str) -> crate::error::Result<()> {
        let line = serde_json::to_string(&Entry::Compact {
            summary: summary.to_string(),
        })?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{line}")?;
        self.messages.clear();
        self.messages.push(crate::compact::summary_message(summary));
        Ok(())
    }

    pub fn list() -> crate::error::Result<Vec<SessionHeader>> {
        let dir = crate::config::sessions_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut headers = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("jsonl") {
                continue;
            }
            if let Some(header) = read_header(&path) {
                headers.push(header);
            }
        }
        headers.sort_by_key(|header| std::cmp::Reverse(header.created_at));
        Ok(headers)
    }

    pub fn latest_for_cwd(cwd: &Path) -> crate::error::Result<Option<String>> {
        let target = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        for header in Self::list()? {
            let session_cwd = Path::new(&header.cwd);
            let session_cwd = session_cwd
                .canonicalize()
                .unwrap_or_else(|_| session_cwd.to_path_buf());
            if session_cwd == target {
                return Ok(Some(header.id));
            }
        }
        Ok(None)
    }

    pub fn id(&self) -> &str {
        &self.header.id
    }

    /// First user message, trimmed to one short line.
    pub fn title(&self) -> String {
        for message in &self.messages {
            if crate::compact::is_summary_message(message) {
                continue;
            }
            if let Message::User { content, .. } = message {
                let first_line = content.lines().next().unwrap_or_default().trim();
                if !first_line.is_empty() {
                    return first_line.chars().take(60).collect();
                }
            }
        }
        if self.messages.iter().any(crate::compact::is_summary_message) {
            return "(compacted session)".to_string();
        }
        "(empty session)".to_string()
    }
}

fn find_session_file(id: &str) -> crate::error::Result<PathBuf> {
    let dir = crate::config::sessions_dir();
    let exact = dir.join(format!("{id}.jsonl"));
    if exact.exists() {
        return Ok(exact);
    }

    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(id) && name.ends_with(".jsonl") {
                return Ok(entry.path());
            }
        }
    }

    Err(crate::error::AppError::config(format!(
        "session '{id}' not found in {}",
        dir.display()
    )))
}

fn read_header(path: &Path) -> Option<SessionHeader> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    match serde_json::from_str::<Entry>(&line) {
        Ok(Entry::Header(header)) => Some(header),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
