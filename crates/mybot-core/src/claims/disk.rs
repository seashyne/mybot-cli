//! Claim records on disk so two mybot processes in the same repository can see
//! each other's edits.
//!
//! One small JSON file per claimed path. The file is created with
//! `create_new`, so two processes racing for the same path cannot both win.
//! A record is stale when its process is gone or when it is older than
//! [`MAX_AGE`], which covers pid reuse and platforms that cannot tell.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Backstop for records whose pid still looks alive but which were abandoned.
const MAX_AGE: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub path: String,
    pub owner: String,
    pub pid: u32,
    /// Unix seconds when the claim was written or refreshed.
    pub at: u64,
}

pub fn ensure_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

/// Stable file name for a canonical path (FNV-1a over its bytes).
pub fn slot(path: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub fn read(dir: &Path, key: &Path) -> Option<Record> {
    let text = std::fs::read_to_string(dir.join(format!("{}.json", slot(key)))).ok()?;
    serde_json::from_str(&text).ok()
}

/// Create the record if nobody holds it. `Ok(false)` means another record
/// already exists and the caller must inspect it.
pub fn write_new(dir: &Path, key: &Path, record: &Record) -> std::io::Result<bool> {
    ensure_dir(dir)?;
    let path = dir.join(format!("{}.json", slot(key)));
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    use std::io::Write;
    file.write_all(serde_json::to_string(record).unwrap_or_default().as_bytes())?;
    Ok(true)
}

/// Overwrite an existing record (refresh, or a write by its new owner).
pub fn replace(dir: &Path, key: &Path, record: &Record) {
    let path = dir.join(format!("{}.json", slot(key)));
    let _ = ensure_dir(dir);
    let _ = std::fs::write(path, serde_json::to_string(record).unwrap_or_default());
}

pub fn remove(dir: &Path, key: &Path) {
    let _ = std::fs::remove_file(dir.join(format!("{}.json", slot(key))));
}

/// Every readable, non-stale record in the directory. Stale files are deleted
/// while scanning.
pub fn scan(dir: &Path) -> Vec<Record> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let Some(record) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Record>(&text).ok())
        else {
            continue;
        };
        if is_stale(&record) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        out.push(record);
    }
    out
}

/// Drop every record held by one (owner, pid) pair.
pub fn release(dir: &Path, owner: &str, pid: u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(record) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Record>(&text).ok())
        else {
            continue;
        };
        if record.owner == owner && record.pid == pid {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Try to take a claim, or explain who holds it.
pub fn claim(dir: &Path, key: &Path, owner: &str, pid: u32) -> Result<(), String> {
    for _ in 0..2 {
        let record = Record {
            path: key.display().to_string(),
            owner: owner.to_string(),
            pid,
            at: now_secs(),
        };
        match write_new(dir, key, &record) {
            Ok(true) => return Ok(()),
            Ok(false) => match read(dir, key) {
                Some(existing) if existing.owner == owner && existing.pid == pid => {
                    replace(dir, key, &record);
                    return Ok(());
                }
                Some(existing) if is_stale(&existing) => remove(dir, key),
                Some(existing) => {
                    let holder = if existing.pid == pid {
                        format!("@{} in another session", existing.owner)
                    } else {
                        format!("@{} (pid {})", existing.owner, existing.pid)
                    };
                    return Err(format!(
                        "{} is being edited by {holder}; wait for it to finish or pick another file",
                        key.display()
                    ));
                }
                None => continue,
            },
            Err(error) => {
                return Err(format!(
                    "cannot record a claim for {}: {error}",
                    key.display()
                ));
            }
        }
    }
    Err(format!(
        "{} is being edited by another agent",
        key.display()
    ))
}

/// Owner recorded on disk for a path, ignoring our own process.
pub fn owner_of(dir: &Path, key: &Path, pid: u32) -> Option<String> {
    read(dir, key)
        .filter(|record| record.pid != pid)
        .map(|record| record.owner)
}

pub fn is_stale(record: &Record) -> bool {
    !pid_alive(record.pid) || now_secs().saturating_sub(record.at) > MAX_AGE.as_secs()
}

/// Is the process that owns a record still running?
///
/// On Unix we ask the kernel with `kill(pid, 0)`, which works on Linux, macOS,
/// and the BSDs alike. `EPERM` means the process exists but belongs to another
/// user, so it still counts as alive. On Windows we open the process and read
/// its exit code, which still works while a parent keeps the handle open after
/// `wait()`. Elsewhere we cannot tell, so we assume the process is alive and
/// rely on the age backstop instead.
pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
        if result == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        windows_pid_alive(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

#[cfg(windows)]
fn windows_pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: `OpenProcess` returns a handle we own and close exactly once;
    // `GetExitCodeProcess` only writes to a local while that handle is open.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        ok != 0 && code as i32 == STILL_ACTIVE
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claims::{FileGuard, Shared};

    #[tokio::test]
    async fn another_registry_sees_a_disk_claim() {
        let dir = tempfile::tempdir().unwrap();
        let claims = dir.path().join("claims");
        let file = dir.path().join("a.rs");
        let alice = FileGuard::new(Shared::at_dir(claims.clone()), "lead");
        let bob = FileGuard::new(Shared::at_dir(claims.clone()), "reviewer");

        alice.claim(&file).await.unwrap();
        let error = bob.claim(&file).await.unwrap_err();
        assert!(error.contains("another session"), "got {error}");

        alice.release().await;
        bob.claim(&file).await.unwrap();
    }

    #[tokio::test]
    async fn release_removes_the_disk_record() {
        let dir = tempfile::tempdir().unwrap();
        let claims = dir.path().join("claims");
        let file = dir.path().join("a.rs");
        let guard = FileGuard::new(Shared::at_dir(claims.clone()), "lead");

        guard.claim(&file).await.unwrap();
        assert_eq!(scan(&claims).len(), 1);
        guard.release().await;
        assert!(scan(&claims).is_empty());
    }

    #[tokio::test]
    async fn a_dead_pid_is_treated_as_stale() {
        let dir = tempfile::tempdir().unwrap();
        let claims = dir.path().join("claims");
        let file = dir.path().join("a.rs");
        let dead = Record {
            path: file.display().to_string(),
            owner: "ghost".into(),
            pid: 0,
            at: now_secs(),
        };
        write_new(&claims, &file, &dead).unwrap();

        let guard = FileGuard::new(Shared::at_dir(claims.clone()), "lead");
        guard.claim(&file).await.unwrap();
        assert_eq!(guard.claims().await.len(), 1);
    }

    #[tokio::test]
    async fn claims_report_owners_from_other_processes() {
        let dir = tempfile::tempdir().unwrap();
        let claims = dir.path().join("claims");
        let file = dir.path().join("a.rs");
        let record = Record {
            path: file.display().to_string(),
            owner: "reviewer".into(),
            pid: std::process::id(),
            at: now_secs(),
        };
        write_new(&claims, &file, &record).unwrap();

        let guard = FileGuard::new(Shared::at_dir(claims), "lead");
        let claims = guard.claims().await;
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].1, "reviewer");
    }

    #[test]
    fn pid_liveness_follows_the_kernel() {
        // This process is obviously running.
        assert!(pid_alive(std::process::id()));
        // A process that already exited is not, on every platform we support.
        let mut child = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) { vec!["/C", "exit"] } else { Vec::new() })
            .spawn()
            .unwrap();
        child.wait().unwrap();
        assert!(
            !pid_alive(child.id()),
            "a finished process was reported as alive"
        );
    }
}
