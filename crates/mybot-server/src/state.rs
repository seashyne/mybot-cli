use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use mybot_core::agent::Agent;
use mybot_core::config::{Config, PermissionMode};
use mybot_core::error::Result;
use mybot_core::mcp::McpManager;

use crate::prompter::{HttpPrompter, Pending};

/// The provider/model a session is currently talking to. It can change between
/// turns through `POST /api/sessions/{id}/model`.
pub struct Choice {
    pub provider: String,
    pub model: String,
}

/// One session, loaded on first use and kept for the life of the process so
/// conversation state survives between HTTP turns.
pub struct SessionSlot {
    pub id: String,
    pub choice: Mutex<Choice>,
    pub agent: Mutex<Agent>,
    pub prompter: Arc<HttpPrompter>,
}

pub struct TurnEntry {
    pub session: String,
    pub cancel: CancellationToken,
}

pub struct AppState {
    pub token: String,
    pub cwd: PathBuf,
    pub config: Config,
    pub permission: PermissionMode,
    pub model: Option<String>,
    pub mcp: Arc<McpManager>,
    pub sessions: Mutex<HashMap<String, Arc<SessionSlot>>>,
    pub turns: Mutex<HashMap<String, TurnEntry>>,
    pub approvals: Pending,
}

impl AppState {
    pub async fn new(
        cwd: PathBuf,
        model: Option<String>,
        permission: Option<PermissionMode>,
    ) -> Result<Arc<Self>> {
        Self::new_with_token(cwd, model, permission, None).await
    }

    /// Build the state with a caller-supplied token, so a remote client can
    /// keep the same credential across launches instead of copying a fresh one.
    pub async fn new_with_token(
        cwd: PathBuf,
        model: Option<String>,
        permission: Option<PermissionMode>,
        token: Option<String>,
    ) -> Result<Arc<Self>> {
        let config = Config::load()?;
        let permission = permission.unwrap_or(config.permissions.mode);
        let mcp = Arc::new(McpManager::start(&cwd).await);
        let token = token
            .filter(|token| !token.trim().is_empty())
            .unwrap_or_else(generate_token);
        Ok(Arc::new(Self {
            token,
            cwd,
            config,
            permission,
            model,
            mcp,
            sessions: Mutex::new(HashMap::new()),
            turns: Mutex::new(HashMap::new()),
            approvals: Arc::new(Mutex::new(HashMap::new())),
        }))
    }

    pub async fn slot(&self, id: &str) -> Result<Arc<SessionSlot>> {
        if let Some(slot) = self.sessions.lock().await.get(id) {
            return Ok(slot.clone());
        }
        let slot = crate::runtime::open_slot(self, Some(id), None).await?;
        let slot = Arc::new(slot);
        self.sessions
            .lock()
            .await
            .insert(slot.id.clone(), slot.clone());
        Ok(slot)
    }

    /// Start a new session, optionally pinned to `provider/model`.
    pub async fn create_session(&self, model: Option<&str>) -> Result<Arc<SessionSlot>> {
        let slot = Arc::new(crate::runtime::open_slot(self, None, model).await?);
        self.sessions
            .lock()
            .await
            .insert(slot.id.clone(), slot.clone());
        Ok(slot)
    }
}

fn generate_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
