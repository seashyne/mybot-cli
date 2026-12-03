//! In-session team: a shared task board, a message bus, and background
//! teammates that run their own agent loop with the same tools and provider.

mod runner;
mod store;
mod tools;
mod worktree;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod tests;

pub use store::{FileClaim, Member, MemberStatus, TeamMessage, TeamSnapshot, TeamTask};
pub use tools::register_lead;
pub use worktree::WorktreeHandle;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

use crate::agent::AgentEvent;
use crate::bash_guard::BashLease;
use crate::claims::{FileGuard, Shared};
use crate::subagents::AgentRuntime;

pub struct Team {
    tasks: Mutex<Vec<TeamTask>>,
    members: Mutex<Vec<Member>>,
    lead_inbox: Mutex<Vec<TeamMessage>>,
    member_inboxes: Mutex<HashMap<String, Vec<TeamMessage>>>,
    next_task: AtomicU64,
    events: mpsc::Sender<AgentEvent>,
    cancel: CancellationToken,
    pub runtime: Arc<AgentRuntime>,
    /// File claims and read stamps shared by the lead, teammates, and sub-agents.
    pub files: Arc<Shared>,
    /// Serialises non-read-only shell commands across teammates.
    pub bash: Arc<BashLease>,
    /// Worktrees left behind by teammates that still need review and a merge.
    worktrees: Mutex<HashMap<String, WorktreeHandle>>,
}

impl Team {
    pub fn new(runtime: Arc<AgentRuntime>, events: mpsc::Sender<AgentEvent>) -> Self {
        let files = runtime.files.clone();
        let bash = match files.mirror_dir() {
            Some(dir) => BashLease::at(dir),
            None => BashLease::new(),
        };
        Self {
            tasks: Mutex::new(Vec::new()),
            members: Mutex::new(Vec::new()),
            lead_inbox: Mutex::new(Vec::new()),
            member_inboxes: Mutex::new(HashMap::new()),
            next_task: AtomicU64::new(1),
            events,
            cancel: CancellationToken::new(),
            runtime,
            files,
            bash,
            worktrees: Mutex::new(HashMap::new()),
        }
    }

    /// Remember a worktree so the lead can merge it after reviewing the report.
    pub async fn remember_worktree(&self, name: &str, handle: WorktreeHandle) {
        self.worktrees.lock().await.insert(name.to_string(), handle);
    }

    pub async fn worktree(&self, name: &str) -> Option<WorktreeHandle> {
        self.worktrees.lock().await.get(name).cloned()
    }

    pub async fn forget_worktree(&self, name: &str) {
        self.worktrees.lock().await.remove(name);
    }

    /// Names of teammates whose worktrees are still waiting for a merge.
    pub async fn pending_worktrees(&self) -> Vec<String> {
        let mut names: Vec<String> = self.worktrees.lock().await.keys().cloned().collect();
        names.sort();
        names
    }

    /// A guard bound to one agent's identity for the shared file registry.
    pub fn file_guard(&self, identity: &str) -> Arc<FileGuard> {
        FileGuard::new(self.files.clone(), identity)
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn cancellation(&self) -> CancellationToken {
        self.cancel.clone()
    }
}

/// Compact rendering used by the `/team` command.
pub fn render_snapshot(snapshot: &TeamSnapshot) -> String {
    let mut text = String::from("team\n");
    if snapshot.tasks.is_empty() {
        text.push_str("  tasks: none\n");
    } else {
        text.push_str(&format!("  tasks ({}):\n", snapshot.tasks.len()));
        for task in &snapshot.tasks {
            let owner = task
                .owner
                .as_deref()
                .map(|owner| format!(" @{owner}"))
                .unwrap_or_default();
            text.push_str(&format!(
                "    [{}] {} — {}{owner}\n",
                task.status, task.id, task.subject
            ));
        }
    }
    if snapshot.members.is_empty() {
        text.push_str("  members: none");
    } else {
        text.push_str(&format!(
            "  members ({}, {} running):\n",
            snapshot.members.len(),
            snapshot.running()
        ));
        for member in &snapshot.members {
            let model_note = member
                .model
                .as_deref()
                .map(|m| format!(" [{m}]"))
                .unwrap_or_default();
            text.push_str(&format!(
                "    {:<14} {:<12} {}{model_note}\n",
                member.name,
                member.role,
                member.status.label()
            ));
        }
        text.truncate(text.trim_end().len());
    }
    if !snapshot.claims.is_empty() {
        text.push_str("\n  editing now:\n");
        for claim in &snapshot.claims {
            text.push_str(&format!("    {} @{}\n", claim.path, claim.owner));
        }
        text.truncate(text.trim_end().len());
    }
    if !snapshot.worktrees.is_empty() {
        text.push_str("\n  awaiting merge:\n");
        for name in &snapshot.worktrees {
            text.push_str(&format!("    {name}\n"));
        }
        text.truncate(text.trim_end().len());
    }
    text
}
