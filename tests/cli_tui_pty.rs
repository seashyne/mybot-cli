#![cfg(all(unix, feature = "tui"))]

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use axum::Router;
use axum::response::IntoResponse;
use axum::routing::post;

const SSE_BODY: &str = concat!(
    "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello from PTY mock\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":5}}\n\n",
    "data: [DONE]\n\n",
);

async fn chat_handler() -> impl IntoResponse {
    ([("content-type", "text/event-stream")], SSE_BODY.to_string())
}

async fn start_mock_server() -> String {
    let app = Router::new().route("/v1/chat/completions", post(chat_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{address}/v1")
}

/// Turn 1 asks for `suggest`, turn 2 answers with plain text.
async fn start_suggest_server() -> String {
    let turns = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let handler = move || {
        let turns = turns.clone();
        async move {
            let mut turn = turns.lock().unwrap();
            *turn += 1;
            let (delta, finish) = if *turn == 1 {
                let arguments = serde_json::json!({
                    "items": [
                        {"title": "Add parser tests", "why": "no coverage", "priority": "high"},
                        {"title": "Document the tool", "priority": "low"}
                    ]
                });
                let delta = serde_json::json!({"tool_calls": [{
                    "index": 0, "id": "call_suggest", "type": "function",
                    "function": {"name": "suggest", "arguments": arguments.to_string()}
                }]});
                (delta, "tool_calls")
            } else {
                (serde_json::json!({"content": "Feature done."}), "stop")
            };
            let chunk = serde_json::json!({
                "id": "chatcmpl-s",
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]
            });
            ([("content-type", "text/event-stream")], format!("data: {chunk}\n\ndata: [DONE]\n\n"))
        }
    };
    let app = Router::new().route("/v1/chat/completions", post(handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{address}/v1")
}

fn find_file(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.file_name().and_then(|value| value.to_str()) == Some(name) {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find_file(&path, name)
        {
            return Some(found);
        }
    }
    None
}

struct Pty {
    master: std::fs::File,
    child: Child,
}

impl Pty {
    fn spawn(bin: &std::path::Path, home: &std::path::Path, cwd: &std::path::Path) -> Self {
        let mut master_fd: libc::c_int = -1;
        let mut slave_fd: libc::c_int = -1;
        let ws = libc::winsize {
            ws_row: 30,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        #[cfg(target_os = "macos")]
        let ws_ptr = std::ptr::from_ref(&ws).cast_mut();
        #[cfg(not(target_os = "macos"))]
        let ws_ptr = std::ptr::from_ref(&ws);
        let rc = unsafe {
            libc::openpty(
                &mut master_fd,
                &mut slave_fd,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                ws_ptr,
            )
        };
        assert_eq!(rc, 0, "openpty failed");

        let master = unsafe { OwnedFd::from_raw_fd(master_fd) };
        let slave = unsafe { OwnedFd::from_raw_fd(slave_fd) };
        let slave_raw = slave.as_raw_fd();

        // Set non-blocking mode on master so reads can poll with timeout.
        let flags = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_GETFL) };
        unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) };

        let stdin_fd = slave.try_clone().unwrap();
        let stdout_fd = slave.try_clone().unwrap();
        let stderr_fd = slave.try_clone().unwrap();

        let mut cmd = Command::new(bin);
        cmd.current_dir(cwd)
            .env("MYBOT_HOME", home)
            .env("TERM", "xterm-256color")
            .env_remove("OPENAI_API_KEY")
            .env_remove("ANTHROPIC_API_KEY")
            .stdin(Stdio::from(stdin_fd))
            .stdout(Stdio::from(stdout_fd))
            .stderr(Stdio::from(stderr_fd));

        unsafe {
            cmd.pre_exec(move || {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(slave_raw, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }

        let child = cmd.spawn().expect("spawn mybot in PTY");
        eprintln!("[pty] spawned mybot in pid {}", child.id());
        drop(slave);

        Self {
            master: std::fs::File::from(master),
            child,
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        self.master.write_all(bytes).unwrap();
        self.master.flush().unwrap();
    }

    fn wait_for(&mut self, needle: &str, buf: &mut String, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 4096];
        while Instant::now() < deadline {
            match self.master.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buf.push_str(&String::from_utf8_lossy(&chunk[..n]));
                    if strip_ansi(buf).contains(needle) {
                        return true;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
        strip_ansi(buf).contains(needle)
    }

    fn wait_exit(&mut self, buf: &mut String, timeout: Duration) -> std::process::ExitStatus {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 4096];
        while Instant::now() < deadline {
            while let Ok(n) = self.master.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.push_str(&String::from_utf8_lossy(&chunk[..n]));
            }
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("timed out waiting for mybot PTY exit:\n{}", strip_ansi(buf));
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        eprintln!("[pty] dropping the pty, killing the child");
        let _ = self.child.kill();
        let _ = self.child.wait();
        eprintln!("[pty] child reaped");
    }
}

/// Prints a heartbeat so a stuck test says where it stopped.
struct Watchdog {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Watchdog {
    fn start(label: &'static str) -> Self {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(5));
                eprintln!("[pty] {label} still running after {:?}", started.elapsed());
            }
        });
        Self { stop }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    let mut final_byte = '\0';
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            final_byte = c;
                            break;
                        }
                    }
                    if matches!(final_byte, 'C' | 'G' | 'H') {
                        out.push(' ');
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.peek() == Some(&'\\')) {
                            if c == '\x1b' {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        out.push(ch);
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn tui_renders_welcome_palette_reply_and_exits_cleanly_in_pty() {
    let base_url = start_mock_server().await;
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let config = format!(
        "default_provider = \"lmstudio\"\n\n[providers.lmstudio]\nkind = \"openai\"\nbase_url = \"{base_url}\"\nmodel = \"mock-gpt\"\nmax_tokens = 256\n"
    );
    std::fs::write(home.path().join("config.toml"), config).unwrap();

    #[allow(deprecated)]
    let bin = assert_cmd::cargo::cargo_bin("mybot");
    eprintln!("[pty] test 1: spawning");
    let mut pty = Pty::spawn(&bin, home.path(), cwd.path());
    let mut screen = String::new();
    let _watchdog = Watchdog::start("test 1");

    assert!(
        pty.wait_for("Ask mybot anything", &mut screen, Duration::from_secs(5)),
        "expected welcome screen in PTY, got:\n{}",
        strip_ansi(&screen)
    );
    eprintln!("[pty] test 1: welcome seen");
    assert!(strip_ansi(&screen).contains("Ready"));

    // Open command palette with `/`, verify commands appear, then dismiss with Esc.
    screen.clear();
    pty.send(b"/");
    assert!(
        pty.wait_for("Tab complete", &mut screen, Duration::from_secs(3)),
        "expected command palette in PTY, got:\n{}",
        strip_ansi(&screen)
    );
    assert!(strip_ansi(&screen).contains("/key"));
    pty.send(b"\x1b");
    std::thread::sleep(Duration::from_millis(80));

    // Send a prompt and confirm streamed reply appears.
    pty.send(b"hi\r");
    assert!(
        pty.wait_for("Hello from PTY mock", &mut screen, Duration::from_secs(5)),
        "expected streamed assistant reply, got:\n{}",
        strip_ansi(&screen)
    );
    eprintln!("[pty] test 1: reply seen");

    // Exit cleanly via `/quit`.
    pty.send(b"/quit\r");
    let status = pty.wait_exit(&mut screen, Duration::from_secs(5));
    eprintln!("[pty] test 1: exited");
    assert!(status.success(), "expected clean exit, got {status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn tui_shows_suggestions_and_next_adds_them_to_the_backlog() {
    let base_url = start_suggest_server().await;
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let config = format!(
        "default_provider = \"lmstudio\"\n\n[providers.lmstudio]\nkind = \"openai\"\nbase_url = \"{base_url}\"\nmodel = \"mock-gpt\"\nmax_tokens = 256\n"
    );
    std::fs::write(home.path().join("config.toml"), config).unwrap();

    #[allow(deprecated)]
    let bin = assert_cmd::cargo::cargo_bin("mybot");
    eprintln!("[pty] test 2: spawning");
    let mut pty = Pty::spawn(&bin, home.path(), cwd.path());
    let mut screen = String::new();
    let _watchdog = Watchdog::start("test 2");

    assert!(
        pty.wait_for("Ask mybot anything", &mut screen, Duration::from_secs(5)),
        "expected welcome screen in PTY, got:\n{}",
        strip_ansi(&screen)
    );
    eprintln!("[pty] test 2: welcome seen");

    // The model calls `suggest`; the panel must appear above the composer.
    pty.send(b"finish the feature\r");
    assert!(
        pty.wait_for("1. Add parser tests", &mut screen, Duration::from_secs(15)),
        "expected the suggestion item, got:\n{}",
        strip_ansi(&screen)
    );
    assert!(
        pty.wait_for("next · /next all", &mut screen, Duration::from_secs(5)),
        "expected the next panel, got:\n{}",
        strip_ansi(&screen)
    );
    assert!(
        pty.wait_for("Feature done.", &mut screen, Duration::from_secs(5)),
        "expected the final reply, got:\n{}",
        strip_ansi(&screen)
    );
    let text = strip_ansi(&screen);
    assert!(text.contains("no coverage"), "screen:\n{text}");
    assert!(text.contains("2. Document the tool"), "screen:\n{text}");

    // `/next` lists what was proposed.
    screen.clear();
    pty.send(b"/next\r");
    assert!(
        pty.wait_for(
            "next steps · /next all adds every item",
            &mut screen,
            Duration::from_secs(3)
        ),
        "expected /next listing, got:\n{}",
        strip_ansi(&screen)
    );

    // `/next all` moves both items into the durable backlog.
    screen.clear();
    pty.send(b"/next all\r");
    assert!(
        pty.wait_for("added 2 task(s) to the backlog", &mut screen, Duration::from_secs(3)),
        "expected the add confirmation, got:\n{}",
        strip_ansi(&screen)
    );

    // The list is cleared, so a second `/next` has nothing to show.
    screen.clear();
    pty.send(b"/next\r");
    assert!(
        pty.wait_for("no next-step suggestions", &mut screen, Duration::from_secs(3)),
        "expected an empty list, got:\n{}",
        strip_ansi(&screen)
    );

    // `/tasks` shows both items, and the file is on disk.
    screen.clear();
    pty.send(b"/tasks\r");
    assert!(
        pty.wait_for("project backlog", &mut screen, Duration::from_secs(3)),
        "expected the backlog listing, got:\n{}",
        strip_ansi(&screen)
    );
    let text = strip_ansi(&screen);
    assert!(text.contains("Add parser tests"), "screen:\n{text}");
    assert!(text.contains("Document the tool"), "screen:\n{text}");

    let tasks = find_file(home.path(), "tasks.json").expect("tasks.json was not written");
    let stored = std::fs::read_to_string(tasks).unwrap();
    assert!(stored.contains("Add parser tests"), "tasks.json:\n{stored}");
    assert!(stored.contains("Document the tool"), "tasks.json:\n{stored}");

    pty.send(b"/quit\r");
    let status = pty.wait_exit(&mut screen, Duration::from_secs(5));
    assert!(status.success(), "expected clean exit, got {status}");
}
