//! Shared shell execution used by `bash` and the `script` runner.

use std::time::{Duration, Instant};

use super::truncate::head_tail;
use super::{ToolCtx, ToolOutput};

pub const DEFAULT_TIMEOUT_SECS: u64 = 120;
pub const MAX_TIMEOUT_SECS: u64 = 300;
const PREVIEW_BYTES: usize = 22 * 1024;

/// Run a shell command through the sandbox and return its combined output.
///
/// The command is killed (whole process group) on timeout or cancellation.
pub async fn run_shell(command: &str, ctx: &ToolCtx, timeout: u64) -> ToolOutput {
    let policy = ctx.files.as_ref().and_then(|guard| guard.bash_policy());
    if let Some(policy) = policy
        && let Err(error) = policy.check(command)
    {
        return ToolOutput::error(error);
    }

    let mut cmd = match super::sandbox::build_command(command, &ctx.cwd, ctx.sandbox) {
        Ok(cmd) => cmd,
        Err(error) => return ToolOutput::error(error),
    };
    if let Some(policy) = policy {
        cmd.env("MYBOT_AGENT", &policy.agent)
            .env("TMPDIR", policy.tmpdir());
    }

    // Two teammates must not build, migrate, or bind a port at the same time.
    // Read-only commands skip the lease so they never wait on a long build.
    let _lease = match policy {
        Some(policy) if !crate::permissions::bash_rules::is_read_only(command) => {
            match policy.lease.acquire(&policy.agent, &ctx.cancel).await {
                Ok(guard) => Some(guard),
                Err(error) => return ToolOutput::error(error),
            }
        }
        _ => None,
    };

    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => return ToolOutput::error(format!("cannot spawn shell: {error}")),
    };
    let pid = child.id();

    let mut handle = tokio::spawn(async move { child.wait_with_output().await });
    let started = Instant::now();

    let outcome = tokio::select! {
        _ = ctx.cancel.cancelled() => {
            kill_process_group(pid);
            let _ = tokio::time::timeout(Duration::from_secs(2), &mut handle).await;
            return ToolOutput::error("command cancelled");
        }
        result = tokio::time::timeout(Duration::from_secs(timeout), &mut handle) => result,
    };

    let output = match outcome {
        Err(_elapsed) => {
            kill_process_group(pid);
            let _ = tokio::time::timeout(Duration::from_secs(2), &mut handle).await;
            return ToolOutput::error(format!("command timed out after {timeout}s and was killed"));
        }
        Ok(Err(join_error)) => {
            return ToolOutput::error(format!("command task failed: {join_error}"));
        }
        Ok(Ok(Err(io_error))) => {
            return ToolOutput::error(format!("command failed: {io_error}"));
        }
        Ok(Ok(Ok(output))) => output,
    };

    let elapsed = started.elapsed();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let mut combined = String::new();
    if !stdout.trim_end().is_empty() {
        combined.push_str(stdout.trim_end());
    }
    if !stderr.trim_end().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str("[stderr]\n");
        combined.push_str(stderr.trim_end());
    }
    if combined.is_empty() {
        combined.push_str("(no output)");
    }

    let (mut text, truncated) = head_tail(&combined, PREVIEW_BYTES);
    if truncated && let Ok(mut file) = tempfile::NamedTempFile::new() {
        use std::io::Write;
        if file.write_all(combined.as_bytes()).is_ok()
            && let Ok((_, path)) = file.keep()
        {
            text.push_str(&format!("\n[full output: {}]", path.display()));
        }
    }

    if let Some(code) = output.status.code() {
        if code != 0 {
            text.push_str(&format!("\n[exit code: {code}]"));
        }
    } else {
        text.push_str("\n[killed by signal]");
    }
    if elapsed.as_secs() >= 1 {
        text.push_str(&format!("\n[elapsed: {:.1}s]", elapsed.as_secs_f64()));
    }

    ToolOutput {
        content: text,
        is_error: !output.status.success(),
    }
}

#[cfg(unix)]
pub(crate) fn kill_process_group(pid: Option<u32>) {
    if let Some(pid) = pid {
        // Negative pid targets the whole process group created by process_group(0).
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
}

#[cfg(windows)]
pub(crate) fn kill_process_group(pid: Option<u32>) {
    if let Some(pid) = pid {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn kill_process_group(_pid: Option<u32>) {}
