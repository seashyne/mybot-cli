//! Shell side-effect policy for background teammates.
//!
//! Teammates run unsupervised in the same checkout, so their `bash` calls are
//! tightened in three ways:
//!
//! - a shell lease serialises commands that are not strictly read-only, so two
//!   teammates never build, migrate, or bind a port at the same time. The lease
//!   is mirrored to a file next to the file claims, so a second mybot process
//!   in the same repository waits too.
//! - `git` calls that rewrite the checkout are refused in a shared tree, and
//!   `git push` is refused everywhere; the lead does those.
//! - each teammate gets its own `TMPDIR` and `MYBOT_AGENT`, so temporary files
//!   and child tools do not collide.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::permissions::bash_rules;

/// Longest wait for another teammate's command (a command itself may run 300 s).
const WAIT: Duration = Duration::from_secs(330);
/// A lock whose process is gone, or that is older than this, is abandoned.
const STALE: Duration = Duration::from_secs(20 * 60);
const POLL: Duration = Duration::from_millis(200);

/// Per-teammate bash rules.
pub struct BashPolicy {
    pub agent: String,
    /// True when the teammate works in its own git worktree.
    pub isolated: bool,
    pub lease: Arc<BashLease>,
}

impl BashPolicy {
    /// Refuse commands that would rewrite shared repository state.
    pub fn check(&self, command: &str) -> Result<(), String> {
        let Some(git) = bash_rules::mutating_git(command) else {
            return Ok(());
        };
        if git.subcommand == "push" {
            return Err(format!(
                "@{} cannot run `{}`: pushing is the lead's call. Report the commit or branch instead.",
                self.agent, git.segment
            ));
        }
        if !self.isolated {
            return Err(format!(
                "@{} cannot run `{}` in the shared checkout: it would rewrite the lead's repository state. Ask the lead to run it, or give the teammate a git worktree.",
                self.agent, git.segment
            ));
        }
        Ok(())
    }

    /// A per-teammate temporary directory, created on demand.
    pub fn tmpdir(&self) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mybot-{}-{}", std::process::id(), self.agent));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }
}

/// Serialises non-read-only shell commands across teammates and mybot processes.
pub struct BashLease {
    gate: Arc<Mutex<()>>,
    holder: StdMutex<Option<String>>,
    file: Option<PathBuf>,
    pid: u32,
}

pub struct BashLeaseGuard {
    _gate: tokio::sync::OwnedMutexGuard<()>,
    lease: Arc<BashLease>,
    owner: String,
    file: Option<PathBuf>,
}

impl BashLease {
    /// In-process lease only (used when the registry has no mirror directory).
    pub fn new() -> Arc<Self> {
        Self::with_file(None)
    }

    /// Lease mirrored into `dir/bash.lock` so other mybot processes wait too.
    pub fn at(dir: &Path) -> Arc<Self> {
        let _ = std::fs::create_dir_all(dir);
        Self::with_file(Some(dir.join("bash.lock")))
    }

    fn with_file(file: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            gate: Arc::new(Mutex::new(())),
            holder: StdMutex::new(None),
            file,
            pid: std::process::id(),
        })
    }

    pub async fn acquire(
        self: &Arc<Self>,
        owner: &str,
        cancel: &CancellationToken,
    ) -> Result<BashLeaseGuard, String> {
        self.acquire_with(owner, WAIT, cancel).await
    }

    async fn acquire_with(
        self: &Arc<Self>,
        owner: &str,
        wait: Duration,
        cancel: &CancellationToken,
    ) -> Result<BashLeaseGuard, String> {
        let gate = tokio::select! {
            _ = cancel.cancelled() => return Err("command cancelled".to_string()),
            result = tokio::time::timeout(wait, self.gate.clone().lock_owned()) => {
                match result {
                    Ok(gate) => gate,
                    Err(_) => return Err(self.busy_message(owner)),
                }
            }
        };
        let deadline = Instant::now() + wait;
        if let Some(file) = &self.file
            && let Err(error) = self.lock_file(file, owner, deadline, cancel).await
        {
            return Err(error);
        }
        if let Ok(mut holder) = self.holder.lock() {
            *holder = Some(owner.to_string());
        }
        Ok(BashLeaseGuard {
            _gate: gate,
            lease: self.clone(),
            owner: owner.to_string(),
            file: self.file.clone(),
        })
    }

    fn busy_message(&self, owner: &str) -> String {
        let holder = self
            .holder
            .lock()
            .ok()
            .and_then(|value| value.clone())
            .filter(|value| value != owner);
        match holder {
            Some(holder) => format!(
                "@{holder} is still running a command in this checkout; try again after its report"
            ),
            None => "another agent is still running a command in this checkout; try again shortly"
                .to_string(),
        }
    }

    async fn lock_file(
        &self,
        file: &Path,
        owner: &str,
        deadline: Instant,
        cancel: &CancellationToken,
    ) -> Result<(), String> {
        loop {
            if cancel.is_cancelled() {
                return Err("command cancelled".to_string());
            }
            match try_create(file, owner, self.pid) {
                Ok(true) => return Ok(()),
                Ok(false) => match read_record(file) {
                    Some(record) if record.pid == self.pid && record.owner == owner => {
                        touch(file, owner, self.pid);
                        return Ok(());
                    }
                    Some(record) if stale(&record) => {
                        let _ = std::fs::remove_file(file);
                        continue;
                    }
                    Some(record) => {
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "@{} is running a command in this checkout (pid {}); try again after its report",
                                record.owner, record.pid
                            ));
                        }
                    }
                    None => continue,
                },
                Err(error) => return Err(format!("cannot take the shell lock: {error}")),
            }
            tokio::select! {
                _ = cancel.cancelled() => return Err("command cancelled".to_string()),
                _ = tokio::time::sleep(POLL) => {}
            }
        }
    }
}

impl std::fmt::Debug for BashLeaseGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BashLeaseGuard({})", self.owner)
    }
}

impl Drop for BashLeaseGuard {
    fn drop(&mut self) {
        if let Some(file) = &self.file
            && let Some(record) = read_record(file)
            && record.pid == self.lease.pid
            && record.owner == self.owner
        {
            let _ = std::fs::remove_file(file);
        }
        if let Ok(mut holder) = self.lease.holder.lock() {
            *holder = None;
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Record {
    owner: String,
    pid: u32,
    at: u64,
}

fn try_create(file: &Path, owner: &str, pid: u32) -> std::io::Result<bool> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let record = Record {
        owner: owner.to_string(),
        pid,
        at: now(),
    };
    let mut handle = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
    {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    use std::io::Write;
    handle.write_all(serde_json::to_string(&record).unwrap_or_default().as_bytes())?;
    Ok(true)
}

fn touch(file: &Path, owner: &str, pid: u32) {
    let record = Record {
        owner: owner.to_string(),
        pid,
        at: now(),
    };
    let _ = std::fs::write(file, serde_json::to_string(&record).unwrap_or_default());
}

fn read_record(file: &Path) -> Option<Record> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
}

fn stale(record: &Record) -> bool {
    !crate::claims::disk::pid_alive(record.pid) || now().saturating_sub(record.at) > STALE.as_secs()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(agent: &str, isolated: bool) -> BashPolicy {
        BashPolicy {
            agent: agent.to_string(),
            isolated,
            lease: BashLease::new(),
        }
    }

    #[test]
    fn shared_checkout_refuses_git_writes() {
        let policy = policy("parser", false);
        let error = policy.check("cargo test && git reset --hard").unwrap_err();
        assert!(error.contains("git reset --hard"), "got {error}");
        policy.check("cargo test").unwrap();
        policy.check("git status").unwrap();
    }

    #[test]
    fn an_isolated_worktree_may_write_but_not_push() {
        let policy = policy("parser", true);
        policy.check("git commit -am x").unwrap();
        let error = policy.check("git push origin HEAD").unwrap_err();
        assert!(error.contains("pushing is the lead"), "got {error}");
    }

    #[tokio::test]
    async fn one_teammate_waits_for_another() {
        let lease = BashLease::new();
        let cancel = CancellationToken::new();
        let held = lease.acquire_with("alice", WAIT, &cancel).await.unwrap();

        let error = lease
            .acquire_with("bob", Duration::from_millis(50), &cancel)
            .await
            .unwrap_err();
        assert!(error.contains("@alice"), "got {error}");

        drop(held);
        lease.acquire_with("bob", WAIT, &cancel).await.unwrap();
    }

    #[tokio::test]
    async fn the_disk_lock_is_visible_to_another_lease() {
        let dir = tempfile::tempdir().unwrap();
        let first = BashLease::at(dir.path());
        let second = BashLease::at(dir.path());
        let cancel = CancellationToken::new();

        let held = first.acquire_with("alice", WAIT, &cancel).await.unwrap();
        let error = second
            .acquire_with("bob", Duration::from_millis(50), &cancel)
            .await
            .unwrap_err();
        assert!(error.contains("@alice"), "got {error}");

        drop(held);
        second.acquire_with("bob", WAIT, &cancel).await.unwrap();
    }

    #[tokio::test]
    async fn a_lock_left_by_a_dead_process_is_reclaimed() {
        let dir = tempfile::tempdir().unwrap();
        let lease = BashLease::at(dir.path());
        let cancel = CancellationToken::new();

        // A lock file whose owner is gone must not block the next command.
        let mut child = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) {
                vec!["/C", "exit"]
            } else {
                Vec::new()
            })
            .spawn()
            .unwrap();
        child.wait().unwrap();
        let file = dir.path().join("bash.lock");
        std::fs::write(
            &file,
            serde_json::to_string(&Record {
                owner: "ghost".into(),
                pid: child.id(),
                at: now(),
            })
            .unwrap(),
        )
        .unwrap();

        let started = std::time::Instant::now();
        lease.acquire_with("bob", WAIT, &cancel).await.unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "a dead lock was waited on for {:?}",
            started.elapsed()
        );
    }
}
