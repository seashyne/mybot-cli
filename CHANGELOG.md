# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.9.2] - 2026-12-04

### Changed

- **npm releases use trusted publishing** — the release workflow no longer
  reads an `NPM_TOKEN` secret. It exchanges a GitHub OIDC token for a
  short-lived npm credential, so no long-lived token has to live in the
  repository, and the npm package is published straight from the tagged
  commit.

## [0.9.1] - 2026-12-04

Cross-platform correctness: no more lost appends, no more stale locks holding a
repository hostage, and a CI run that finishes instead of hanging.

### Fixed

- **`write` with `append` lost bytes** — `tokio::fs::File` only copies the
  content into an internal buffer and writes it from a background task, so the
  tool could report "Appended N bytes" while the file still held the old
  content (and the bytes were lost if the process exited right after). The
  append path now flushes before it reports success.
- **The PTY test no longer hangs or fails on macOS** — the terminal draws panels
  with cursor moves, so the raw stream can split a long sentence and the old
  assertions ("added 2 task(s) to the backlog") matched only by luck. The test
  now matches short fragments and proves the content through the backlog file.
  Tearing the PTY down no longer waits forever for the killed child, so a
  failed test can never block the whole CI run.
- **Stale locks are released on macOS and Windows too** — the file claims and
  the shell lease decide whether the owning process is still alive by asking
  the kernel (`kill(pid, 0)`) instead of looking for `/proc/<pid>`. macOS has no
  `/proc`, so an abandoned claim used to look alive and block the next agent
  until the 12 hour backstop expired. Windows now reads the process exit code
  instead of assuming every pid is alive, which fixes the same hang there.
- **CI on Windows** — the teammate merge test no longer expects LF bytes on a
  CRLF checkout (the test repository pins `core.autocrlf=false`), and the
  explicit-model spawn test no longer depends on the runner speed: the closed
  provider port fails without retries, so the teammate reports back
  immediately instead of waiting for a backoff.
- **CI never hangs forever** — the test job has a 30 minute timeout, each test
  group runs as its own step, and the tests run with `RUST_BACKTRACE=1`, so a
  stuck test fails the job with a usable log.

## [0.9.0] - 2026-12-03

Precise multi-file editing, agent-suggested next steps, and a team that runs in
parallel without trampling files, git state, or a shared build.

### Added

- **Teammate shell side effects are bounded** — a non-read-only `bash`/`script`
  command takes a per-checkout lease (in-process and mirrored to
  `$MYBOT_HOME/claims/<repo>/bash.lock`), so two teammates never build, migrate,
  or bind a port at once; read-only commands skip the wait. Teammates cannot
  rewrite the shared checkout with `git` (`reset`, `commit`, `checkout`,
  `clean`, `rebase`, …) and cannot `git push`; each gets its own `TMPDIR` and
  `MYBOT_AGENT`. `bg_start` gets the same `git` guard.
- **Team handoff that survives separate windows** — file claims are mirrored to
  `$MYBOT_HOME/claims/<repo>/`, so a second mybot process in the same repository
  sees the same locks (pid liveness plus a 12 h backstop clear abandoned ones).
  `merge_worktree` commits a teammate's worktree and merges it into the current
  branch with `git merge --no-ff`, aborting cleanly on conflict and keeping the
  worktree; `/team` lists teammates awaiting a merge. Outside a git repository
  write-capable teammates now share the checkout with claims instead of failing.
- **Precise edits and patches** — `edit_lines` replaces whole line ranges
  (1-based, bottom-up, optional `expectedText` guard, CRLF-safe), and `patch`
  applies multi-file unified diffs all-or-nothing after validating every hunk.
  Both refuse paths outside the working directory and keep `/undo` snapshots.
- **Script modules** — reusable scripts live in
  `~/.mybot/scripts/<name>/` or `<project>/.mybot/scripts/<name>/` with a
  `SCRIPT.md` and an entry file. The `script` tool lists, reads, writes, and runs
  them through the same sandbox, timeout, and output caps as `bash`; modules are
  listed in the system prompt and `script run` always asks for permission.
- **Global memory** — `~/.mybot/memory/global` is shared by every project,
  injected as `<global-memory>` before the project block, and managed with
  `memory scope="global"`, `/remember --global`, `/memory --global`, or
  `mybot memory --global`. Global writes require permission.
- **Token-efficient reads and safe writes** — `read` gains `mode: "outline"`
  (symbols for Rust/JS/TS/Python/Go, headings, JSON/TOML/YAML keys, CSV columns)
  and refuses files over 8 MiB; `write` gains `append`; all file writes now go
  through a temp-file + rename helper so a crash never leaves a partial file.
- **Tunnel reconnect in the Android client** — the SSH forwarder now notices a
  dropped link (thread exit, or unanswered keep-alives) and redials with a
  1 s → 16 s backoff, showing `reconnecting (attempt N)…` in the chat header and
  a Reconnect button once the five attempts are spent.
- **Android client** — `apps/android` is a Compose app that talks to
  `mybot serve` over an sshj local port forward (or directly), streams turns,
  answers approvals, switches models, shows session todos, and runs a turn in a
  foreground service so the stream survives a locked screen. Unit tests cover
  the SSE assembler, diff parser, tunnel validation, and turn reducer.
- **A stable token for `mybot serve`** — `--token` (or `MYBOT_TOKEN`) keeps the
  same bearer token across launches so a remote client can store it once.
  `--no-print-token` keeps it out of shared logs.
- **Cancel by session** — `POST /api/sessions/{id}/cancel` stops the turn that is
  running for a session, for clients that never see the internal turn id.
- **Suggested next steps** — the `suggest` tool lets the agent propose 2–3
  follow-up tasks once it finishes and verifies work. Suggestions stream to the
  TUI and desktop app as a `suggestions` event, are stored in the session ledger
  as a `suggestions` entry so `/resume` restores them, and appear in a `next`
  panel. `/next all` (or `/next <n>`) moves them into the durable backlog, and
  `POST /api/backlog` does the same for the desktop app. The agent sees a
  `<suggestions>` system section so it does not repeat itself.
- **Parallel edits cannot collide** — `spawn_teammate` now forces `isolate` for
  any teammate whose `tools` can write (including the default full registry),
  so each writer runs in its own detached git worktree; outside a git repository
  the teammate shares the checkout and relies on file claims. In the shared
  checkout the lead, sub-agents, and non-isolated teammates share a file-claim
  registry: writing a file another agent owns is refused with its name,
  overwriting a file that changed after the last read fails with the last
  writer's name, and claims are released at turn end. `/team` and `task_list`
  list the files currently being edited.

## [0.8.2] - 2026-12-01

Tenth release: session todos and the project backlog survive restarts, so a
resumed session continues from where it left off.

### Added

- **Session todos survive a resume** — every `todowrite` call is appended to the
  session ledger as a `todos` entry. `mybot -c`, `/resume <id>`, the desktop app
  and `GET /api/sessions/{id}` restore the list, the TUI shows it in the todo
  panel, and the agent gets a `<todos>` system section so it continues from the
  in-progress item. The section stays current after later `todowrite` calls.
- **Project backlog across sessions** — open tasks live in
  `~/.mybot/memory/<project>-<hash>/tasks.json`, are injected into the system
  prompt as `<backlog>`, and can be changed by the agent with the `backlog` tool
  or by the user with `/tasks` (`add`, `start`, `done`, `reopen`, `rm`, `clear`).
  The welcome screen and a startup notice show how many tasks are open.

## [0.8.1] - 2026-11-29

Ninth release: the desktop app can switch provider/model mid-conversation and
renders diffs for `edit` and `write` tool calls.

### Added

- **Provider/model switching in the desktop app** — `GET /api/models` lists every
  provider in `config.toml` with the models the picker offers, and
  `POST /api/sessions/{id}/model` swaps the provider of a live session while
  keeping its history (`409` while a turn is running). `POST /api/sessions`
  now accepts `{"model": "provider/model"}` to pin a new session. The desktop
  header shows the active model and opens a searchable menu to change it.
- **Diff view in the desktop app** — `tool_call` events now carry a `diff`
  preview for `edit`/`write`, so frontends can show the change without re-reading
  a file that was already modified. The desktop renders it with added/removed
  colors, a `+N −M` badge on the collapsed tool card, and the same view inside
  permission prompts; stored `edit` calls rebuild their diff from the recorded
  arguments.

## [0.8.0] - 2026-11-29

Eighth release: the codebase becomes a Cargo workspace, the agent gains a local
HTTP + SSE server, and a Tauri desktop shell runs that server in-process.

### Added

- **`mybot serve`** — binds loopback on `--port 8787` by default (`--host` to
  change the address), prints a random per-launch bearer token, and accepts it
  as `Authorization: Bearer <token>`, `x-mybot-token`, or `?token=` on every
  route except `/health`. Routes: `GET /api/meta`, `GET|POST /api/sessions`,
  `GET /api/sessions/{id}`, `POST /api/sessions/{id}/turn` (SSE),
  `POST /api/turns/{id}/cancel`, and `POST /api/approvals/{id}`. Approval
  requests arrive inside the turn stream and wait up to five minutes for the
  matching POST before denying; dropping the stream cancels the turn.
- **Desktop shell (`apps/desktop`)** — Tauri 2 + React + Vite app that embeds
  `mybot-server` in-process on an ephemeral loopback port, so the bundle carries
  no sidecar binary and needs no Node at runtime. Ships a session sidebar, a
  transcript with tool cards and token usage, an approval bar, and a composer.
  `npm run tauri build` produces a `.deb`; AppImage stays disabled because
  `linuxdeploy-plugin-gtk` fails on Ubuntu 26.10.

### Changed

- **Cargo workspace** — the root package `mybot` (`src/cli.rs`,
  `src/commands/`, `src/headless/`, `src/update/`) now sits beside
  `crates/mybot-protocol`, `crates/mybot-core`, `crates/mybot-tui`, and
  `crates/mybot-server`. The TUI is behind the default `tui` feature, and
  `mybot-core` never depends on a frontend, so a new shell reuses the agent loop
  without pulling in `ratatui`.
- `mybot-server` is a non-optional dependency of the root package, so headless
  builds also carry `axum`.
- The 400-line rule and `tests/structure.rs` now cover `crates/`, and the README
  documents the workspace layout and the `mybot-protocol` → `mybot-core` →
  `{mybot-tui, mybot}` dependency direction.
- The desktop app lives in its own Cargo workspace (`apps/desktop/src-tauri`),
  excluded from the root workspace.

## [0.7.0] - 2026-11-27

Seventh release: production agent harness upgrades — Anthropic prompt caching,
auto-compaction, lifecycle hooks, background processes, teammate git worktrees,
and network-isolated strict sandboxing.

### Added

- **Prompt caching & auto-compaction** — adds Anthropic ephemeral `cache_control` breakpoints and auto-compacts at 82% context;
  caches system prompts, tool schemas, and conversation prefixes while counting
  `cache_read_input_tokens` and `cache_creation_input_tokens` accurately.
- **Lifecycle hooks (`hooks.toml`)** — run `pre_tool_use`, `post_tool_use`, and `stop` shell hooks from `~/.mybot/hooks.toml` or `.mybot/hooks.toml`;
  non-zero `pre_tool_use` exits block risky calls and `post_tool_use` stdout/stderr
  feeds formatter/linter diagnostics directly back to the model.
- **Background processes & teammate worktrees** — manage dev servers via `bg_start`/`bg_output`/`bg_stop` and isolate teammates with `git worktree`;
  `spawn_teammate` accepts `isolate: true` for detached worktree execution and
  reports uncommitted diffs back to the lead.
- **Strict sandbox network isolation** — `/sandbox strict` now adds `--unshare-net`
  on Linux `bwrap` and `(deny network*)` on macOS `sandbox-exec`.

## [0.6.0] - 2026-11-23

Sixth release: interactive custom provider/key setup, `/test` & `/diff`
workflows, local GGUF tool-call resiliency, and Thai / RGB TUI polish.

### Added

- **Custom endpoint form & `/key`** — configure any URL, model, or API key via `/model`, `/custom`, or `/key`;
  lists all 14 preset providers in the picker, opens a 3-field inline form for
  custom endpoints or missing keys, and supports `api_key_command` for password
  managers.
- **Project `/test`, `/diff`, `/copy` & `/find`** — run sandboxed test suites with `/test` and inspect Git status with `/diff`;
  copy the last reply or fenced code block via `/copy` (`Ctrl+Y`) and search
  transcript history with `/find`.
- **Local model & Thai TUI polish** — auto-parse XML `<tool_call>` / `<think>` blocks and strip `read` line numbers in `edit`;
  adds `read` directory listing fallback, auto-probes `/v1/models` on startup,
  and enforces replying in the user's language.
- **Cross-platform CI & Windows `install.ps1`** — added GitHub Actions CI matrix
  (Linux, macOS, Windows), PowerShell one-line installer `install.ps1`, and
  Unix PTY end-to-end TUI tests.

### Fixed

- Unified the TUI color palette to Truecolor RGB, widened the welcome card,
  removed the duplicate status row, and normalized Thai Sara Am (`U+0E33`) and
  zero-width combining marks so terminal columns and cursor positions stay
  aligned in KDE Konsole.
- Allowed toolchain caches (`~/.cargo/registry`, `~/.cargo/git`, `~/.cache`,
  `~/.npm`) inside the OS sandbox while keeping `~/.mybot` masked by `tmpfs`
  even when launched from `$HOME`.

## [0.5.0] - 2026-11-22

Fifth release: OS bash sandbox, diff previews, `/undo`, `web_fetch`, image
attachments, and native Windows builds.

### Added

- **OS-level bash sandbox** — isolate `bash` via `bwrap` / `sandbox-exec` (`/sandbox`);
  keeps the filesystem read-only outside the workspace and `/tmp` and hides
  `~/.mybot` API keys in `auto` (default) and `strict` modes.
- **Multimodal image attachments** — attach or paste images with `/image` or `Ctrl+V`;
  supports PNG/JPEG/WebP/GIF, `Alt+V`, and drag-and-drop paths for both
  Anthropic and OpenAI-compatible models.
- **Diff previews & `/undo` checkpoints** — review color diffs and revert edits with `/undo`;
  permission prompts for `edit` and `write` render unified diffs, and `/undo`
  (`/rewind`) restores all file mutations from the previous turn.
- **`web_fetch` tool** — built-in public HTTP/HTTPS fetcher with HTML stripping
  and SSRF blocking for localhost, private, link-local, and CGNAT addresses.
- **Tool output expansion & cumulative tokens** — press `Ctrl+O` to toggle
  tool outputs in the transcript, and inspect cumulative session token totals
  in `/status`.
- **Native Windows (`x86_64-pc-windows-msvc`)** — added CI release binary/zip
  packaging, self-update support, npm wrapper resolution, PowerShell fallback,
  and `taskkill` process-tree cleanup.

### Security

- `config.toml` is now written with `0600` file permissions (`0700` parent
  directory on creation) on Unix.
- The npm `postinstall` script now verifies `sha256sums.txt` before finalizing
  the installed binary.

## [0.4.0] - 2026-11-22

Fourth release: welcome card, status bar cues, `@` mentions, and `/effort`.

### Added

- **`@` file & plugin mentions** — typing `@` in the composer opens an
  autocomplete popup for workspace files, plugins, and skills.
- **`/effort [off|low|medium|high]`** — switches reasoning effort at runtime,
  persists it to `config.toml`, and sends `reasoning_effort` on OpenAI-compatible
  requests.
- **`/changelog`** — displays release notes directly inside the TUI, with the
  latest highlights surfaced on the welcome card.
- **Model context windows** — added known context window sizes and expanded
  MiniMax catalog entries (`MiniMax-M2.5`, `MiniMax-M2.1`, `M3.1-Flash`).

### Changed

- **Welcome card & composer** — centered banner, rounded welcome card with
  `Ready` badge, tips, and What's new highlights, plus a hint bar, prompt
  gutter, and placeholder inside the composer.
- **Status bar** — now shows shortened working directory, risk-colored
  permission badge (`full access` in red), active effort level, and context
  usage percentage.

### Fixed

- Anthropic `message_delta` events without `input_tokens` no longer overwrite
  the session's input token count back to zero.

## [0.3.0] - 2026-11-22

Third release: a command palette, session resume, live model lists, and
runtime permission switching.

### Added

- **Command palette** — typing `/` in the composer opens a searchable list of
  every slash command with its usage and description. Matching covers names,
  aliases, and descriptions; `Tab` completes, `Enter` runs, and `Esc` closes.
  Commands that need an idle session are marked while a turn is running.
- **`/resume <id>`** — loads a previous session into the current window,
  replaying the last 20 messages as transcript entries without tool payloads.
  The id prefix from `/sessions` is enough.
- **Runtime permission switching** — `/permissions [ask|auto|full]` reports the
  current mode and switches it for the process, including sub-agents and
  teammates that share the engine, then persists it to `config.toml`.
- **`/tools`** — lists every registered tool with its execution mode and
  description, including MCP tools.
- **`/retry`** — sends the previous prompt again after a failed turn.
- **Live model lists** — the `/model` picker queries each configured provider
  (`/v1/models` or the Anthropic equivalent) in the background, merges the
  results above the curated catalog, and marks models the account cannot use.
  The picker gained a search field; typing an unknown id and pressing `Enter`
  still uses it verbatim.

### Changed

- Slash commands now come from one catalog (`src/tui/commands.rs`) that drives
  dispatch, `/help`, and the palette, so a command cannot exist in one place
  and be missing from another. The dispatcher was split into
  `slash/session.rs`, `slash/settings.rs`, and `slash/view.rs`.
- The model picker's `custom` row was replaced by the search field: any text
  that does not match a model is used as a model id.

### Fixed

- Model and completion URLs now recognise API roots other than `/v1`
  (`/v4`, `/openai`, `/v1beta/openai`), so Gemini and Z.ai style base URLs no
  longer end up with a duplicated segment.

## [0.2.0] - 2026-11-22

Second release: MCP servers, project memory, sub-agents, teams, syntax
highlighting, and self-update.

### Added

- **Version reporting** — `mybot --version` now includes the git commit, and
  `mybot version [--json]` prints the target triple, build profile, binary
  path, and config directory. The TUI welcome screen and `/status` show the
  version, and `/version` prints the full report.
- **Self-update** — `mybot update` resolves the latest GitHub release (or
  `--tag <tag>`), downloads the `mybot-<target>` asset and `sha256sums.txt`,
  verifies the checksum, probes the new binary with `--version`, and replaces
  the current executable atomically. `--check` only reports whether an update
  exists; `--force` reinstalls the same version. npm-managed binaries are
  refused unless forced, and insecure download URLs are rejected.
- **Release artifacts** — tagged builds publish raw binaries and `.tar.gz`
  archives for Linux and macOS on x86_64 and arm64, plus `sha256sums.txt` that
  `mybot update` verifies before installing.
- **MCP servers** — connect to Model Context Protocol servers over stdio or
  streamable HTTP. Configuration is merged from `~/.mybot/mcp.toml` and
  `<project>/.mybot/mcp.toml` (project entries win), and every remote tool is
  exposed as `mcp__<server>__<tool>`. Added `mybot mcp list`, `mybot mcp test
  <name>`, and the `/mcp` command. A server that fails to start is reported as
  a warning instead of aborting the session.
- **Project memory** — durable markdown notes per project under
  `~/.mybot/memory/<project>-<hash>/`, with a generated `MEMORY.md` index
  injected into the system prompt (capped at 8 KB). Added the `memory` tool
  (`list`, `read`, `write`, `delete`), `mybot memory list|show|delete|path`,
  `/memory`, and `/remember`.
- **Sub-agents** — markdown agent definitions in `~/.mybot/agents/*.md` or
  `<project>/.mybot/agents/*.md`, with an optional tool subset. The model
  delegates through the `agent` tool; each sub-agent has its own context and a
  24-turn cap. Added `/agents`.
- **Teams** — a shared task board, inboxes, and background teammates that run
  their own agent loop with the same provider and permission engine. Added
  `task_create`, `task_list`, `task_update`, `send_message`, `check_messages`,
  and `spawn_teammate`; teammates update the board and report to the lead. The
  TUI shows live teammate status in a `team` panel, and `/team` prints the full
  board.
- **Syntax highlighting** — fenced code blocks in the TUI are highlighted with
  syntect using the base16-ocean.dark theme.
- **Permission rules for MCP tools** — `mcp__*` calls can be allowed with a
  persisted tool-level rule; `memory` and the team tools are auto-allowed in
  `auto` mode.

### Changed

- `build.rs` records the git commit, commit date, and target triple at build
  time so version output identifies the exact binary, and re-runs when git refs
  move so the embedded commit never goes stale.
- The `Tool` trait now returns dynamic `&str` names and descriptions so MCP
  tools can be registered at runtime.
- The TUI and headless runner now share the same MCP, sub-agent, and memory
  wiring, and both consume the same `AgentEvent` stream; the TUI additionally
  handles the new `AgentEvent::Team` snapshot.
- Oversized modules were split into directories (`commands/`, `mcp/`,
  `providers/*/`, `agent/runner/`, `tui/app/`, `tui/render/`, `tui/setup/`,
  `team/tools/`), and `tests/structure.rs` now fails if any file in `src/`,
  `tests/`, or `benches/` exceeds 400 lines.
- The system prompt gained `Memory` and `Team` sections and documents the new
  tools.
- README, the Thai manual, and the docs index describe MCP, memory, sub-agents,
  teams, and the line limit.

### Fixed

- The release workflow requested the retired `macos-13` runner labels, so both
  macOS jobs stayed queued and no release was published. Builds now use
  `macos-15-intel` for x86_64 and `macos-15` for arm64, and the `publish` job
  creates the GitHub release with the checksums.

## [0.1.0] - 2026-11-22

First tagged release.

### Added

- Interactive TUI (ratatui) and headless `mybot exec` with `text`, `json`, and
  `stream-json` output.
- Anthropic Messages and OpenAI-compatible streaming providers, with provider
  presets, runtime model switching, retries, and first-run setup.
- Tools `read`, `write`, `edit`, `bash`, `grep`, `glob`, `todowrite`, and
  `skill`; permission modes `ask`, `auto`, and `full` with persisted rules.
- JSONL session ledgers, `--continue`/`--session`, and `/compact`.
- Skills and plugins, project context loading, an installer script, an npm
  package, and a documentation site.

[Unreleased]: https://github.com/seashyne/mybot-cli/compare/v0.9.2...HEAD
[0.9.2]: https://github.com/seashyne/mybot-cli/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/seashyne/mybot-cli/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/seashyne/mybot-cli/compare/v0.8.2...v0.9.0
[0.8.2]: https://github.com/seashyne/mybot-cli/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/seashyne/mybot-cli/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/seashyne/mybot-cli/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/seashyne/mybot-cli/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/seashyne/mybot-cli/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/seashyne/mybot-cli/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/seashyne/mybot-cli/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/seashyne/mybot-cli/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/seashyne/mybot-cli/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/seashyne/mybot-cli/releases/tag/v0.1.0
