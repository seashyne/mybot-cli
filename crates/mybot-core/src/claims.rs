//! File ownership for concurrent agents.
//!
//! A [`Shared`] registry is created once per process (it lives on the team and
//! on the sub-agent runtime). Every agent gets a [`FileGuard`] that carries its
//! identity, so the tools can:
//!
//! - refuse to write a file another agent currently owns (`claim`),
//! - refuse to overwrite a file that changed after this agent last read it
//!   (`note_read` + `check_unchanged`), and
//! - name the last writer in the error message (`note_write`).
//!
//! Claims are released when the owner's turn ends, so a crashed or finished
//! agent cannot lock a file forever.
//!
//! A [`Shared`] built with [`Shared::at`] also mirrors claims into
//! `$MYBOT_HOME/claims/<repo>/`, so a second mybot window in the same
//! repository sees the same locks. That mirror is best effort: a claim still
//! works in-process when the directory cannot be written.

pub(crate) mod disk;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use tokio::sync::Mutex;

/// Bound the "who wrote this last" map so a long session cannot grow forever.
const MAX_WRITERS: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    mtime: Option<SystemTime>,
    len: u64,
}

#[derive(Default)]
struct Inner {
    /// Normalized path → owner that is currently editing it.
    claims: HashMap<PathBuf, String>,
    /// Normalized path → the last agent that wrote it.
    writers: HashMap<PathBuf, String>,
    /// (normalized path, owner) → the file state that owner last read.
    stamps: HashMap<(PathBuf, String), Stamp>,
}

/// Process-wide registry shared by the lead, teammates, and sub-agents.
pub struct Shared {
    inner: Mutex<Inner>,
    /// Optional directory mirroring claims for other mybot processes.
    dir: Option<PathBuf>,
    pid: u32,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner::default()),
            dir: None,
            pid: std::process::id(),
        })
    }

    /// A registry whose claims are also visible to other mybot processes
    /// working in `cwd`. Falls back to in-process only if the mirror directory
    /// cannot be created.
    pub fn at(cwd: &Path) -> Arc<Self> {
        let project = project_root(cwd);
        let dir = crate::config::paths::data_dir()
            .join("claims")
            .join(disk::slot(&project));
        if disk::ensure_dir(&dir).is_err() {
            return Self::new();
        }
        Arc::new(Self {
            inner: Mutex::new(Inner::default()),
            dir: Some(dir),
            pid: std::process::id(),
        })
    }

    /// Registry mirrored into an explicit directory (used by tests).
    pub fn at_dir(dir: PathBuf) -> Arc<Self> {
        let _ = disk::ensure_dir(&dir);
        Arc::new(Self {
            inner: Mutex::new(Inner::default()),
            dir: Some(dir),
            pid: std::process::id(),
        })
    }

    /// Directory mirroring claims, when this registry is disk-backed.
    pub fn mirror_dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Current claims as `(path, owner)` pairs, sorted for stable rendering.
    pub async fn claims(&self) -> Vec<(String, String)> {
        let inner = self.inner.lock().await;
        let mut out: Vec<(String, String)> = inner
            .claims
            .iter()
            .map(|(path, owner)| (path.display().to_string(), owner.clone()))
            .collect();
        if let Some(dir) = &self.dir {
            let known: Vec<PathBuf> = inner.claims.keys().cloned().collect();
            for record in disk::scan(dir) {
                let path = PathBuf::from(&record.path);
                if known.contains(&path) {
                    continue;
                }
                out.push((record.path, record.owner));
            }
        }
        out.sort();
        out
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            dir: None,
            pid: std::process::id(),
        }
    }
}

/// Repository root for a project, so two windows started in different
/// subdirectories still share one claim bucket.
fn project_root(cwd: &Path) -> PathBuf {
    if let Ok(output) = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output()
        && output.status.success()
    {
        let top = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !top.is_empty() {
            return PathBuf::from(top);
        }
    }
    cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf())
}

/// One agent's view of the shared registry.
pub struct FileGuard {
    identity: String,
    shared: Arc<Shared>,
    /// Set only for background teammates, whose shell calls are restricted.
    bash: std::sync::OnceLock<Arc<crate::bash_guard::BashPolicy>>,
}

impl FileGuard {
    pub fn new(shared: Arc<Shared>, identity: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            identity: identity.into(),
            shared,
            bash: std::sync::OnceLock::new(),
        })
    }

    pub fn identity(&self) -> &str {
        &self.identity
    }

    /// Attach the bash side-effect policy used by this teammate.
    pub fn set_bash_policy(&self, policy: Arc<crate::bash_guard::BashPolicy>) {
        let _ = self.bash.set(policy);
    }

    pub fn bash_policy(&self) -> Option<&Arc<crate::bash_guard::BashPolicy>> {
        self.bash.get()
    }

    /// Take ownership of a file, or fail with the current owner's name.
    pub async fn claim(&self, path: &Path) -> Result<(), String> {
        let key = key(path);
        let mut inner = self.shared.inner.lock().await;
        if let Some(owner) = inner.claims.get(&key)
            && owner != &self.identity
        {
            return Err(format!(
                "{} is being edited by @{owner}; wait for its report or pick another file",
                path.display()
            ));
        }
        if let Some(dir) = &self.shared.dir {
            disk::claim(dir, &key, &self.identity, self.shared.pid)?;
        }
        inner.claims.insert(key, self.identity.clone());
        Ok(())
    }

    /// Drop every claim held by this agent (called when its turn ends).
    pub async fn release(&self) {
        let mut inner = self.shared.inner.lock().await;
        inner.claims.retain(|_, owner| owner != &self.identity);
        if let Some(dir) = &self.shared.dir {
            disk::release(dir, &self.identity, self.shared.pid);
        }
    }

    /// Remember the state this agent just read, so an overwrite can detect a
    /// change made by somebody else in between.
    pub async fn note_read(&self, path: &Path) {
        let stamp = stamp_of(path);
        let mut inner = self.shared.inner.lock().await;
        inner
            .stamps
            .insert((key(path), self.identity.clone()), stamp);
    }

    /// Fail when the file changed since this agent read it.
    pub async fn check_unchanged(&self, path: &Path) -> Result<(), String> {
        let key = key(path);
        let inner = self.shared.inner.lock().await;
        let Some(expected) = inner.stamps.get(&(key.clone(), self.identity.clone())) else {
            return Ok(());
        };
        if stamp_of(path) == *expected {
            return Ok(());
        }
        let who = inner
            .writers
            .get(&key)
            .filter(|owner| *owner != &self.identity)
            .map(|owner| format!(" (last edited by @{owner})"))
            .or_else(|| {
                let dir = self.shared.dir.as_ref()?;
                let owner = disk::owner_of(dir, &key, self.shared.pid)?;
                Some(format!(" (last edited by @{owner} in another session)"))
            })
            .unwrap_or_default();
        Err(format!(
            "{} changed on disk since you read it{who}; read it again before overwriting",
            path.display()
        ))
    }

    /// Record a successful write: this agent now owns the file and its stamp.
    pub async fn note_write(&self, path: &Path) {
        let key = key(path);
        let stamp = stamp_of(path);
        let mut inner = self.shared.inner.lock().await;
        if inner.writers.len() >= MAX_WRITERS {
            inner.writers.clear();
        }
        inner.writers.insert(key.clone(), self.identity.clone());
        inner
            .stamps
            .insert((key.clone(), self.identity.clone()), stamp);
        inner.claims.insert(key.clone(), self.identity.clone());
        if let Some(dir) = &self.shared.dir {
            disk::replace(
                dir,
                &key,
                &disk::Record {
                    path: key.display().to_string(),
                    owner: self.identity.clone(),
                    pid: self.shared.pid,
                    at: disk::now_secs(),
                },
            );
        }
    }

    /// Current claims as `(path, owner)` pairs, sorted for stable rendering.
    pub async fn claims(&self) -> Vec<(String, String)> {
        self.shared.claims().await
    }

    pub async fn last_writer(&self, path: &Path) -> Option<String> {
        let inner = self.shared.inner.lock().await;
        inner.writers.get(&key(path)).cloned()
    }
}

/// Canonical form of a path, even before the file exists.
fn key(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(name);
    }
    path.to_path_buf()
}

fn stamp_of(path: &Path) -> Stamp {
    match std::fs::metadata(path) {
        Ok(meta) => Stamp {
            mtime: meta.modified().ok(),
            len: meta.len(),
        },
        Err(_) => Stamp {
            mtime: None,
            len: 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn another_owner_cannot_claim_a_held_file() {
        let shared = Shared::new();
        let alice = FileGuard::new(shared.clone(), "alice");
        let bob = FileGuard::new(shared, "bob");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.rs");

        alice.claim(&file).await.unwrap();
        let error = bob.claim(&file).await.unwrap_err();
        assert!(error.contains("@alice"), "got {error}");

        alice.release().await;
        bob.claim(&file).await.unwrap();
    }

    #[tokio::test]
    async fn release_only_drops_the_callers_claims() {
        let shared = Shared::new();
        let alice = FileGuard::new(shared.clone(), "alice");
        let bob = FileGuard::new(shared, "bob");
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.rs");
        let b = dir.path().join("b.rs");

        alice.claim(&a).await.unwrap();
        bob.claim(&b).await.unwrap();
        alice.release().await;

        let claims = alice.claims().await;
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].1, "bob");
    }

    #[tokio::test]
    async fn detects_a_change_made_after_the_read() {
        let shared = Shared::new();
        let alice = FileGuard::new(shared.clone(), "alice");
        let bob = FileGuard::new(shared, "bob");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.rs");
        std::fs::write(&file, "v1").unwrap();

        alice.note_read(&file).await;
        alice.check_unchanged(&file).await.unwrap();

        std::fs::write(&file, "v2 changed by bob").unwrap();
        bob.note_write(&file).await;

        let error = alice.check_unchanged(&file).await.unwrap_err();
        assert!(error.contains("@bob"), "got {error}");
    }

    #[tokio::test]
    async fn no_stamp_means_no_check() {
        let shared = Shared::new();
        let guard = FileGuard::new(shared, "alice");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("new.rs");
        guard.check_unchanged(&file).await.unwrap();
    }

    #[tokio::test]
    async fn a_write_refreshes_the_stamp() {
        let shared = Shared::new();
        let guard = FileGuard::new(shared, "alice");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.rs");
        std::fs::write(&file, "v1").unwrap();

        guard.note_read(&file).await;
        std::fs::write(&file, "v2").unwrap();
        guard.note_write(&file).await;
        guard.check_unchanged(&file).await.unwrap();
        assert_eq!(guard.last_writer(&file).await.as_deref(), Some("alice"));
    }
}
