use std::sync::Arc;

use tokio::sync::Mutex;

use mybot_core::agent::{Agent, AgentOptions};
use mybot_core::backlog::BacklogStore;
use mybot_core::error::Result;
use mybot_core::memory::MemoryStore;
use mybot_core::permissions::{PermissionEngine, Prompter};
use mybot_core::prompt::{self, PromptOptions};
use mybot_core::providers::{self, Provider};
use mybot_core::session::Session;
use mybot_core::skills::SkillSet;
use mybot_core::subagents::{AgentRuntime, AgentSet, AgentTool};
use mybot_core::tools::ToolRegistry;

use crate::prompter::HttpPrompter;
use crate::state::{AppState, Choice, SessionSlot};

/// Builds a session and its agent. `id` resumes an existing session; `None`
/// starts a new one. `model` overrides the launch default for a new session.
pub async fn open_slot(
    state: &AppState,
    id: Option<&str>,
    model: Option<&str>,
) -> Result<SessionSlot> {
    let cwd = state.cwd.clone();
    let config = &state.config;
    let resolved = config.resolve(model.or(state.model.as_deref()))?;
    let provider: Arc<dyn Provider> = Arc::from(providers::build(&resolved)?);

    let skills = Arc::new(SkillSet::discover(&cwd));
    let (global_memory, memory) = MemoryStore::prompt_blocks(&cwd);
    let backlog = BacklogStore::load(&cwd);
    let scripts = mybot_core::scripts::ScriptSet::discover(&cwd);
    let agents = Arc::new(AgentSet::discover(&cwd));
    let mut append = Vec::new();
    if let Some(providers_block) = prompt::providers_prompt_block(config) {
        append.push(providers_block);
    }
    let system = prompt::build(&PromptOptions {
        cwd: cwd.clone(),
        system_override: None,
        append,
        skills: skills.prompt_block(),
        memory,
        global_memory,
        scripts: scripts.prompt_block(),
        backlog: backlog.prompt_block(),
        agents: agents.prompt_block(),
    });

    let mut registry = ToolRegistry::with_skills(skills.clone());
    for tool in state.mcp.tools() {
        registry.register(tool);
    }

    let session = match id {
        Some(id) => Session::open(id)?,
        None => Session::create(&cwd, &resolved.name, &resolved.model)?,
    };
    let session_id = session.id().to_string();
    let messages = session.messages.clone();
    let initial_todos = session.todos.clone();
    let initial_suggestions = session.suggestions.clone();
    let session = Arc::new(Mutex::new(session));

    let permissions = Arc::new(PermissionEngine::with_sandbox(
        state.permission,
        config.permissions.sandbox,
        cwd.clone(),
        config.permissions.rules.clone(),
    ));
    let prompter = Arc::new(HttpPrompter::new(state.approvals.clone()));
    let retry = providers::RetryPolicy::from_resolved(&resolved);

    let files = mybot_core::claims::Shared::at(&cwd);
    let runtime = Arc::new(AgentRuntime {
        provider: provider.clone(),
        config: Some(Arc::new(std::sync::RwLock::new(config.clone()))),
        permissions: permissions.clone(),
        prompter: prompter.clone() as Arc<dyn Prompter>,
        base_system: system.clone(),
        cwd: cwd.clone(),
        max_tokens: resolved.max_tokens,
        temperature: resolved.temperature,
        thinking_budget: resolved.thinking_budget,
        retry,
        skills: skills.clone(),
        mcp: Some(state.mcp.clone()),
        agents,
        files: files.clone(),
    });
    registry.register(Arc::new(AgentTool::new(runtime)));

    let mut agent = Agent::new(AgentOptions {
        provider,
        tools: Arc::new(registry),
        permissions,
        prompter: prompter.clone() as Arc<dyn Prompter>,
        system,
        cwd,
        max_tokens: resolved.max_tokens,
        temperature: resolved.temperature,
        thinking_budget: resolved.thinking_budget,
        max_steps: None,
        session: Some(session),
        messages,
        initial_todos,
        initial_suggestions,
        retry,
    });
    agent.set_file_claims(mybot_core::claims::FileGuard::new(files, "lead"));

    Ok(SessionSlot {
        id: session_id,
        choice: Mutex::new(Choice {
            provider: resolved.name.clone(),
            model: resolved.model.clone(),
        }),
        agent: Mutex::new(agent),
        prompter,
    })
}
