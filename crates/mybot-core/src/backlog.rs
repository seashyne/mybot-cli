//! Durable project backlog.
//!
//! Every project keeps `tasks.json` next to its memory files under
//! `~/.mybot/memory/<project>-<hash>/`. Unlike the per-session todo list, this
//! backlog survives new sessions: the open items are injected into the system
//! prompt, and the agent can change them with the `backlog` tool.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::memory::MemoryStore;

const FILE: &str = "tasks.json";
const MAX_ITEMS: usize = 500;
const MAX_CONTENT_CHARS: usize = 500;
const MAX_PROMPT_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacklogItem {
    pub id: String,
    pub content: String,
    pub status: String,
    pub priority: String,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct BacklogFile {
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    items: Vec<BacklogItem>,
}

#[derive(Debug, Clone)]
pub struct BacklogStore {
    pub root: PathBuf,
    pub items: Vec<BacklogItem>,
    next_id: u64,
}

impl BacklogStore {
    /// Backlog directory for a working directory (shared with project memory).
    pub fn root_for(cwd: &Path) -> PathBuf {
        MemoryStore::root_for(cwd)
    }

    pub fn load(cwd: &Path) -> Self {
        Self::load_from(Self::root_for(cwd))
    }

    pub fn load_from(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let path = root.join(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self {
                root,
                items: Vec::new(),
                next_id: 1,
            };
        };
        let file = serde_json::from_str::<BacklogFile>(&text).unwrap_or_default();
        let next_id = file.next_id.max(next_free_id(&file.items)).max(1);
        Self {
            root,
            items: file.items,
            next_id,
        }
    }

    pub fn path(&self) -> PathBuf {
        self.root.join(FILE)
    }

    pub fn save(&self) -> crate::error::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let file = BacklogFile {
            next_id: self.next_id,
            items: self.items.clone(),
        };
        let text = serde_json::to_string_pretty(&file)?;
        std::fs::write(self.path(), format!("{text}\n"))?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&BacklogItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn open_items(&self) -> impl Iterator<Item = &BacklogItem> {
        self.items.iter().filter(|item| item.status != "completed")
    }

    pub fn open_count(&self) -> usize {
        self.open_items().count()
    }

    pub fn add(&mut self, content: &str, priority: &str) -> Result<BacklogItem, String> {
        let content = content.trim();
        if content.is_empty() {
            return Err("task content is empty".into());
        }
        if self.items.len() >= MAX_ITEMS {
            return Err(format!("the backlog already has {MAX_ITEMS} items"));
        }
        let now = Utc::now();
        let item = BacklogItem {
            id: format!("b{}", self.next_id),
            content: cap_chars(content, MAX_CONTENT_CHARS),
            status: "pending".into(),
            priority: normalize_priority(priority),
            created_at: Some(now),
            updated_at: Some(now),
        };
        self.next_id += 1;
        self.items.push(item.clone());
        Ok(item)
    }

    pub fn update(
        &mut self,
        id: &str,
        status: Option<&str>,
        content: Option<&str>,
        priority: Option<&str>,
    ) -> Result<BacklogItem, String> {
        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| format!("unknown task '{id}'"))?;
        if let Some(status) = status {
            let status =
                normalize_status(status).ok_or_else(|| format!("invalid status '{status}'"))?;
            item.status = status.to_string();
        }
        if let Some(content) = content
            && !content.trim().is_empty()
        {
            item.content = cap_chars(content.trim(), MAX_CONTENT_CHARS);
        }
        if let Some(priority) = priority {
            item.priority = normalize_priority(priority);
        }
        item.updated_at = Some(Utc::now());
        Ok(item.clone())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != before
    }

    /// Drop completed items; returns how many were removed.
    pub fn clear_completed(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|item| item.status != "completed");
        before - self.items.len()
    }

    /// Human-readable list used by the `/tasks` command and the `backlog` tool.
    pub fn render(&self, include_completed: bool) -> String {
        let items: Vec<&BacklogItem> = self
            .items
            .iter()
            .filter(|item| include_completed || item.status != "completed")
            .collect();
        if items.is_empty() {
            return if include_completed {
                "the project backlog is empty".to_string()
            } else {
                "no open project tasks".to_string()
            };
        }
        let mut text = format!(
            "project backlog · {} open · {} total\n",
            self.open_count(),
            self.items.len()
        );
        for item in items {
            let marker = match item.status.as_str() {
                "completed" => "x",
                "in_progress" => "~",
                _ => " ",
            };
            text.push_str(&format!(
                "[{marker}] {:<4} {:<12} {:<6} {}\n",
                item.id, item.status, item.priority, item.content
            ));
        }
        text.push_str(&format!("file: {}", self.path().display()));
        text
    }

    /// System-prompt section. Returns `None` when nothing is open.
    pub fn prompt_block(&self) -> Option<String> {
        let open: Vec<&BacklogItem> = self.open_items().collect();
        if open.is_empty() {
            return None;
        }
        let mut block = String::from(
            "<backlog>\nProject tasks carried across sessions. Keep them current with the `backlog` tool: add new work, set a status, or remove stale items.\n",
        );
        for item in open {
            block.push_str(&format!(
                "- [{}] {} ({}) {}\n",
                item.id, item.status, item.priority, item.content
            ));
        }
        block.push_str("</backlog>");
        Some(cap_bytes(block, MAX_PROMPT_BYTES))
    }
}

pub fn normalize_status(value: &str) -> Option<&'static str> {
    match value
        .trim()
        .to_ascii_lowercase()
        .replace(['-', ' '], "_")
        .as_str()
    {
        "completed" | "done" | "complete" => Some("completed"),
        "in_progress" | "doing" | "active" | "started" => Some("in_progress"),
        "pending" | "todo" | "open" | "reopen" => Some("pending"),
        _ => None,
    }
}

pub fn normalize_priority(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "high" | "urgent" | "p0" => "high".into(),
        "low" | "later" | "p3" => "low".into(),
        _ => "medium".into(),
    }
}

fn next_free_id(items: &[BacklogItem]) -> u64 {
    items
        .iter()
        .filter_map(|item| item.id.strip_prefix('b'))
        .filter_map(|suffix| suffix.parse::<u64>().ok())
        .max()
        .map(|max| max + 1)
        .unwrap_or(1)
}

fn cap_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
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
    text.push_str("\n[backlog truncated]");
    text
}

#[cfg(test)]
mod tests;
