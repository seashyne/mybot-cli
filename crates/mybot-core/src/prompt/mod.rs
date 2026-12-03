pub mod context;

use std::path::PathBuf;

pub use context::{global_context, project_context};

#[derive(Clone)]
pub struct PromptOptions {
    pub cwd: PathBuf,
    /// Replaces the built-in prompt entirely when set.
    pub system_override: Option<String>,
    pub append: Vec<String>,
    /// `<skills>` section listing what the `skill` tool can load.
    pub skills: Option<String>,
    /// `<memory>` section indexing durable project notes.
    pub memory: Option<String>,
    /// `<global-memory>` section shared by every project.
    pub global_memory: Option<String>,
    /// `<scripts>` section listing reusable script modules.
    pub scripts: Option<String>,
    /// `<backlog>` section listing open project tasks.
    pub backlog: Option<String>,
    /// `<subagents>` section listing agent definitions.
    pub agents: Option<String>,
}

const BASE_PROMPT: &str = r#"You are mybot, a terminal coding agent working inside the user's project.

## How you work
- Inspect before you change: read files and search the codebase before editing.
- Make small, focused changes and match the existing style of the code.
- Never invent file contents. Read the file first.
- After changing code, verify it: run the relevant build, test, or lint command when one exists.
- When a task has several steps, keep a todo list with `todowrite` and keep exactly one item in progress.
- Ask before destructive or irreversible actions.

## Tools
- `read` reads a file with line numbers; use offset/limit for large files, or `mode: "outline"` for a cheap symbol/key map.
- `write` creates or overwrites a whole file; `append: true` adds to the end.
- `edit` replaces exact text; include enough context for a unique match.
- `edit_lines` replaces whole lines by 1-based number when text matching is awkward.
- `patch` applies a unified diff atomically across one or more files.
- `script` lists, reads, writes, and runs reusable script modules under `.mybot/scripts`.
- `bash` runs shell commands in the project directory.
- `bg_start`, `bg_output`, `bg_stop` run and inspect long-running background processes (dev servers, watchers).
- `grep` searches file contents, `glob` finds files by pattern.
- `web_fetch` fetches public http/https documentation or pages (asks permission).
- `memory` reads and updates durable notes (scope `project` or `global`).
- `backlog` keeps the project task list that survives new sessions.
- `suggest` proposes 2-3 concrete follow-up tasks after you finish a piece of work.
- `agent` delegates a focused task to a sub-agent; pass `model: "provider/model"` to use a different configured API/model, and emit multiple `agent` calls in one turn to run them in parallel.
- Team tools `task_create`, `task_list`, `task_update`, `send_message`, `check_messages`, `spawn_teammate`, and `merge_worktree` coordinate background teammates (each teammate can optionally set its own `model: "provider/model"`).
- Tools named `mcp__<server>__<tool>` come from configured MCP servers; read their descriptions before calling.

## Memory
- `<global-memory>` lists notes shared by every project; `<memory>` lists notes for this project.
- Read an entry with the `memory` tool before relying on it; pass `scope: "global"` to write a note that should follow the user across projects.
- Save decisions, constraints, and user preferences that will still matter in a later session.
- Never store credentials, keys, tokens, or private personal data in memory.

## Scripts
- The `<scripts>` section lists reusable script modules. Run one with `script` action=run instead of retyping the same command, and read it first if you need its details.

## Backlog
- The `<backlog>` section lists project tasks that are still pending or in progress, across sessions.
- Keep it current with the `backlog` tool: add newly discovered work, set an item in progress when you start it, mark it completed when it is verified, and remove items that no longer apply.
- The per-session todo list (`todowrite`) is for the current turn only; the backlog is the durable record.

## Next steps
- When you finish and verify a piece of work, call `suggest` once with 2-3 concrete follow-ups, most useful first.
- Only suggest work that is clearly related and still open; skip the tool when nothing useful remains.
- Keep each title short and specific ("Add tests for the patch parser"), and put the reason in `why`.
- Do not call `suggest` mid-task; finish, verify, then propose.

## Team
- When work splits into independent parts, put them on the shared board with `task_create`, then `spawn_teammate` one background teammate per part.
- Give every teammate a complete assignment: goal, files or areas to inspect, and what to report.
- Collect reports with `check_messages`; `wait_secs` waits for teammates to finish first.
- A teammate whose `tools` can write files is isolated in its own git worktree automatically, so parallel edits never collide. Its changes stay there until you review the report and call `merge_worktree` with its name.
- In a project that is not a git repository, a write-capable teammate shares the checkout and relies on file claims, so give teammates disjoint files and expect no isolation.
- The board tracks file claims across mybot sessions: `task_list` shows what another agent is editing right now. If a write is refused because someone else owns the file, wait for that teammate's report instead of retrying.
- Teammates run shell commands under a lease: anything that is not strictly read-only runs one at a time per checkout, and a teammate cannot rewrite the shared repository with `git` or push. Run those yourself.
- Keep ownership clear and do not duplicate a teammate's work. You still own the final answer and verification.

## Output
- Always reply in the exact language the user writes in (for example, reply in Thai when the user writes in Thai, and in English when the user writes in English). Never switch to Chinese or any other language unless the user explicitly writes in or asks for that language.
- Be concise. Explain only what the user needs to know.
- Use markdown. Reference code as `path:line`.
- When you finish, state what changed and what you verified."#;

pub fn build(options: &PromptOptions) -> Vec<String> {
    if let Some(system) = &options.system_override {
        let mut parts = vec![system.clone()];
        parts.extend(options.append.iter().cloned());
        return parts;
    }

    let mut parts = vec![BASE_PROMPT.to_string(), environment_block(&options.cwd)];

    if let Some(project) = project_context(&options.cwd) {
        parts.push(project);
    }
    if let Some(global) = global_context() {
        parts.push(global);
    }
    if let Some(global_memory) = &options.global_memory {
        parts.push(global_memory.clone());
    }
    if let Some(memory) = &options.memory {
        parts.push(memory.clone());
    }
    if let Some(backlog) = &options.backlog {
        parts.push(backlog.clone());
    }
    if let Some(scripts) = &options.scripts {
        parts.push(scripts.clone());
    }
    if let Some(skills) = &options.skills {
        parts.push(skills.clone());
    }
    if let Some(agents) = &options.agents {
        parts.push(agents.clone());
    }
    parts.extend(options.append.iter().cloned());
    parts
}

/// System-prompt block listing configured providers that can be targeted by
/// `agent` and `spawn_teammate` via `model: "provider/model"`.
pub fn providers_prompt_block(config: &crate::config::Config) -> Option<String> {
    let models = config.ready_provider_models();
    if models.len() <= 1 {
        return None;
    }
    let mut block = String::from(
        "<providers>\nConfigured APIs/models you can assign in parallel via `model` on `agent` or `spawn_teammate`:\n",
    );
    for entry in models {
        block.push_str(&format!("- {entry}\n"));
    }
    block.push_str("</providers>");
    Some(block)
}

fn environment_block(cwd: &std::path::Path) -> String {
    let mut block = String::from("<environment>\n");
    block.push_str(&format!("working directory: {}\n", cwd.display()));
    block.push_str(&format!(
        "platform: {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    block.push_str(&format!(
        "date: {}\n",
        chrono::Local::now().format("%Y-%m-%d")
    ));
    if let Some(branch) = git_branch(cwd) {
        block.push_str(&format!("git branch: {branch}\n"));
    }
    block.push_str("</environment>");
    block
}

fn git_branch(cwd: &std::path::Path) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if branch.is_empty() {
        None
    } else {
        Some(branch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_base_prompt_and_environment() {
        let parts = build(&PromptOptions {
            cwd: std::env::temp_dir(),
            system_override: None,
            append: vec!["extra instructions".into()],
            skills: None,
            memory: None,
            global_memory: None,
            scripts: None,
            backlog: None,
            agents: None,
        });
        assert!(parts[0].contains("mybot"));
        assert!(parts[1].contains("<environment>"));
        assert_eq!(parts.last().unwrap(), "extra instructions");
    }

    #[test]
    fn memory_block_is_included_when_present() {
        let parts = build(&PromptOptions {
            cwd: std::env::temp_dir(),
            system_override: None,
            append: vec![],
            skills: None,
            memory: Some("<memory>note</memory>".into()),
            global_memory: None,
            scripts: None,
            backlog: None,
            agents: None,
        });
        assert!(parts.iter().any(|part| part.contains("<memory>note")));
    }

    #[test]
    fn backlog_block_is_included_when_present() {
        let parts = build(&PromptOptions {
            cwd: std::env::temp_dir(),
            system_override: None,
            append: vec![],
            skills: None,
            memory: None,
            global_memory: None,
            scripts: None,
            backlog: Some("<backlog>- [b1] pending ship it</backlog>".into()),
            agents: None,
        });
        assert!(parts.iter().any(|part| part.contains("<backlog>")));
    }

    #[test]
    fn agent_block_is_included_when_present() {
        let parts = build(&PromptOptions {
            cwd: std::env::temp_dir(),
            system_override: None,
            append: vec![],
            skills: None,
            memory: None,
            global_memory: None,
            scripts: None,
            backlog: None,
            agents: Some("<subagents>- explore</subagents>".into()),
        });
        assert!(parts.iter().any(|part| part.contains("<subagents>")));
    }

    #[test]
    fn global_memory_comes_before_project_memory() {
        let parts = build(&PromptOptions {
            cwd: std::env::temp_dir(),
            system_override: None,
            append: vec![],
            skills: None,
            memory: Some("<memory>project</memory>".into()),
            global_memory: Some("<global-memory>global</global-memory>".into()),
            scripts: None,
            backlog: None,
            agents: None,
        });
        let global = parts
            .iter()
            .position(|part| part.contains("<global-memory>"))
            .unwrap();
        let project = parts
            .iter()
            .position(|part| part.contains("<memory>project"))
            .unwrap();
        assert!(global < project);
    }

    #[test]
    fn override_replaces_base() {
        let parts = build(&PromptOptions {
            cwd: std::env::temp_dir(),
            system_override: Some("custom".into()),
            append: vec![],
            skills: None,
            memory: Some("<memory>note</memory>".into()),
            global_memory: None,
            scripts: None,
            backlog: None,
            agents: None,
        });
        assert_eq!(parts, vec!["custom".to_string()]);
    }
}
