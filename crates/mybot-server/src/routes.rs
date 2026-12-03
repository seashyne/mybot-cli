use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use mybot_core::agent::AgentEvent;
use mybot_core::error::AppError;
use mybot_core::permissions::Decision;
use mybot_core::session::Session;

use crate::state::{AppState, TurnEntry};
use crate::wire::ServerEvent;

pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: message.into(),
        }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn conflict(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: message.into(),
        }
    }
}

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        let status = match error.exit_code() {
            2 | 3 => StatusCode::BAD_REQUEST,
            130 => StatusCode::CONFLICT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": self.message}))).into_response()
    }
}

pub async fn health() -> Json<Value> {
    Json(json!({"ok": true, "name": "mybot", "version": mybot_core::version::VERSION}))
}

pub async fn meta(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({
        "cwd": state.cwd,
        "model": state.model,
        "permission": state.permission.label(),
        "sessions": state.sessions.lock().await.len(),
    }))
}

pub async fn list_sessions() -> Result<Json<Value>, ApiError> {
    let headers = Session::list()?;
    Ok(Json(json!({ "sessions": headers })))
}

pub async fn list_models(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(crate::models::list(&state.config))
}

#[derive(Deserialize, Default)]
pub struct CreateSession {
    #[serde(default)]
    pub model: Option<String>,
}

pub async fn create_session(
    State(state): State<Arc<AppState>>,
    body: Option<Json<CreateSession>>,
) -> Result<Json<Value>, ApiError> {
    let model = body.and_then(|Json(body)| body.model);
    let slot = state.create_session(model.as_deref()).await?;
    let choice = slot.choice.lock().await;
    Ok(Json(json!({
        "id": slot.id,
        "provider": choice.provider,
        "model": choice.model,
    })))
}

#[derive(Deserialize)]
pub struct ModelRequest {
    /// `provider/model`, or a bare model id for the current provider.
    pub model: String,
}

/// Switch the provider and model of a loaded session without losing history.
pub async fn set_model(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<ModelRequest>,
) -> Result<Json<Value>, ApiError> {
    if body.model.trim().is_empty() {
        return Err(ApiError::bad_request("model is required"));
    }
    let slot = state.slot(&id).await?;
    let running = state
        .turns
        .lock()
        .await
        .values()
        .any(|turn| turn.session == slot.id);
    if running {
        return Err(ApiError::conflict(
            "a turn is running; cancel it before switching models",
        ));
    }
    let resolved = state.config.resolve(Some(body.model.trim()))?;
    let provider: Arc<dyn mybot_core::providers::Provider> =
        Arc::from(mybot_core::providers::build(&resolved).map_err(AppError::from)?);
    let swap = mybot_core::agent::ProviderSwap {
        provider,
        max_tokens: resolved.max_tokens,
        temperature: resolved.temperature,
        thinking_budget: resolved.thinking_budget,
        retry: mybot_core::providers::RetryPolicy::from_resolved(&resolved),
    };
    slot.agent.lock().await.set_provider(swap);
    {
        let mut choice = slot.choice.lock().await;
        choice.provider = resolved.name.clone();
        choice.model = resolved.model.clone();
    }
    Ok(Json(json!({
        "provider": resolved.name,
        "model": resolved.model,
    })))
}

pub async fn get_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if let Some(slot) = state.sessions.lock().await.get(&id) {
        let agent = slot.agent.lock().await;
        let choice = slot.choice.lock().await;
        let todos = agent.todos();
        let todos = todos.lock().await.clone();
        let suggestions = agent.suggestions();
        let suggestions = suggestions.lock().await.clone();
        return Ok(Json(json!({
            "id": slot.id,
            "provider": choice.provider,
            "model": choice.model,
            "messages": agent.messages(),
            "todos": todos,
            "suggestions": suggestions,
        })));
    }
    let session = Session::open(&id).map_err(|_| ApiError::not_found(format!("no session {id}")))?;
    Ok(Json(json!({
        "id": session.id(),
        "provider": session.header.provider,
        "model": session.header.model,
        "messages": session.messages,
        "todos": session.todos,
        "suggestions": session.suggestions,
    })))
}

#[derive(Deserialize)]
pub struct BacklogItemRequest {
    pub content: String,
    #[serde(default)]
    pub priority: Option<String>,
}

#[derive(Deserialize)]
pub struct BacklogRequest {
    /// When present, the session's live suggestions are cleared after the add.
    #[serde(default)]
    pub session: Option<String>,
    pub items: Vec<BacklogItemRequest>,
}

/// Add suggested tasks to the durable project backlog.
pub async fn add_backlog(
    State(state): State<Arc<AppState>>,
    Json(body): Json<BacklogRequest>,
) -> Result<Json<Value>, ApiError> {
    if body.items.is_empty() {
        return Err(ApiError::bad_request("items is required"));
    }
    let mut store = mybot_core::backlog::BacklogStore::load(&state.cwd);
    let mut added = Vec::new();
    for item in &body.items {
        let priority = item.priority.as_deref().unwrap_or("medium");
        match store.add(&item.content, priority) {
            Ok(entry) => added.push(entry),
            Err(error) => return Err(ApiError::bad_request(error)),
        }
    }
    store.save().map_err(ApiError::from)?;

    if let Some(id) = &body.session {
        let slot = state.sessions.lock().await.get(id).cloned();
        if let Some(slot) = slot {
            slot.agent.lock().await.set_suggestions(Vec::new()).await;
        }
    }
    Ok(Json(json!({ "items": added })))
}

#[derive(Deserialize)]
pub struct TurnRequest {
    pub input: String,
    #[serde(default)]
    pub images: Option<Vec<mybot_protocol::ImageAttachment>>,
}

pub async fn start_turn(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<TurnRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    if body.input.trim().is_empty() {
        return Err(ApiError::bad_request("input is required"));
    }
    let slot = state.slot(&id).await?;
    let turn_id = Uuid::new_v4().to_string();
    let cancel = CancellationToken::new();
    state.turns.lock().await.insert(
        turn_id.clone(),
        TurnEntry {
            session: slot.id.clone(),
            cancel: cancel.clone(),
        },
    );

    let (tx, rx) = mpsc::channel::<ServerEvent>(256);
    slot.prompter.bind(tx.clone()).await;

    let task_slot = slot.clone();
    let task_state = state.clone();
    let task_tx = tx.clone();
    let task_cancel = cancel.clone();
    let task_turn = turn_id.clone();
    let input = body.input;
    let images = body.images.unwrap_or_default();
    tokio::spawn(async move {
        // The agent speaks `AgentEvent`; the stream speaks `ServerEvent`, which
        // also carries approvals. One forwarder bridges the two.
        let (agent_tx, mut agent_rx) = mpsc::channel::<AgentEvent>(256);
        let forward = {
            let tx = task_tx.clone();
            tokio::spawn(async move {
                while let Some(event) = agent_rx.recv().await {
                    if tx.send(ServerEvent::Agent(event)).await.is_err() {
                        break;
                    }
                }
            })
        };
        let outcome = {
            let mut agent = task_slot.agent.lock().await;
            agent
                .run_turn_with_images(&input, images, &agent_tx, &task_cancel)
                .await
        };
        drop(agent_tx);
        let _ = forward.await;
        if let Err(error) = outcome {
            let _ = task_tx.send(ServerEvent::Failed(error.to_string())).await;
        }
        task_slot.prompter.unbind().await;
        drop(task_tx);
        task_state.turns.lock().await.remove(&task_turn);
    });
    drop(tx);

    let guard = CancelOnDrop(cancel);
    let stream = futures_util::stream::unfold((rx, guard), |(mut rx, guard)| async move {
        let event = rx.recv().await?;
        let data = event.to_json().to_string();
        Some((
            Ok::<_, Infallible>(Event::default().event("mybot").data(data)),
            (rx, guard),
        ))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

pub async fn cancel_turn(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let turns = state.turns.lock().await;
    let Some(turn) = turns.get(&id) else {
        return Err(ApiError::not_found(format!("no turn {id}")));
    };
    turn.cancel.cancel();
    Ok(Json(json!({"cancelled": true, "session": turn.session})))
}

/// Cancel whatever turn is running for a session. The turn id is never sent to
/// clients, so this is the only usable stop for a remote UI.
pub async fn cancel_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let turns = state.turns.lock().await;
    let Some(turn) = turns.values().find(|turn| turn.session == id) else {
        return Err(ApiError::not_found(format!(
            "no running turn for session {id}"
        )));
    };
    turn.cancel.cancel();
    Ok(Json(json!({"cancelled": true, "session": turn.session})))
}

#[derive(Deserialize)]
pub struct ApprovalRequest {
    pub decision: String,
}

pub async fn approve(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<ApprovalRequest>,
) -> Result<Json<Value>, ApiError> {
    let decision = match body.decision.as_str() {
        "allow_once" | "allow-once" | "allow" => Decision::AllowOnce,
        "allow_always" | "allow-always" => Decision::AllowAlways,
        "deny" => Decision::Deny,
        other => return Err(ApiError::bad_request(format!("unknown decision {other}"))),
    };
    let reply = state.approvals.lock().await.remove(&id);
    let Some(reply) = reply else {
        return Err(ApiError::not_found(format!("no pending approval {id}")));
    };
    reply
        .send(decision)
        .map_err(|_| ApiError::not_found("approval is no longer waiting"))?;
    Ok(Json(json!({"ok": true})))
}

/// Cancels the running turn when the client drops the event stream.
struct CancelOnDrop(CancellationToken);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
