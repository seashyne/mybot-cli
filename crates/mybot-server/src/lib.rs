//! Local HTTP/SSE frontend for the mybot agent.
//!
//! The server binds loopback only, requires a per-launch bearer token, and
//! streams one turn as Server-Sent Events. Approvals are delivered inside the
//! same stream and answered out of band with `POST /api/approvals/{id}`.

mod models;
mod prompter;
mod routes;
mod runtime;
mod state;
mod wire;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::json;

use mybot_core::config::PermissionMode;
use mybot_core::error::{AppError, Result};

pub use state::AppState;

pub struct ServeOptions {
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub permission: Option<PermissionMode>,
    pub host: String,
    pub port: u16,
    /// Keep a stable token across launches; generated per launch when absent.
    pub token: Option<String>,
    /// Print the token on startup; disable when the log is shared.
    pub print_token: bool,
}

pub async fn serve(options: ServeOptions) -> Result<()> {
    let cwd = options
        .cwd
        .canonicalize()
        .unwrap_or_else(|_| options.cwd.clone());
    let state =
        AppState::new_with_token(cwd, options.model, options.permission, options.token).await?;
    let app = router(state.clone());

    let address: SocketAddr = format!("{}:{}", options.host, options.port)
        .parse()
        .map_err(|error| AppError::usage(format!("invalid bind address: {error}")))?;
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|error| AppError::runtime(format!("cannot bind {address}: {error}")))?;

    println!("mybot serve listening on http://{address}");
    if !address.ip().is_loopback() {
        println!("warning: bound to a non-loopback address; the token is the only guard");
    }
    if options.print_token {
        println!("token: {}", state.token);
    }

    axum::serve(listener, app)
        .await
        .map_err(|error| AppError::runtime(format!("server stopped: {error}")))
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(routes::health))
        .route("/api/meta", get(routes::meta))
        .route("/api/models", get(routes::list_models))
        .route(
            "/api/sessions",
            get(routes::list_sessions).post(routes::create_session),
        )
        .route("/api/sessions/{id}", get(routes::get_session))
        .route("/api/sessions/{id}/model", post(routes::set_model))
        .route("/api/sessions/{id}/turn", post(routes::start_turn))
        .route("/api/sessions/{id}/cancel", post(routes::cancel_session))
        .route("/api/turns/{id}/cancel", post(routes::cancel_turn))
        .route("/api/approvals/{id}", post(routes::approve))
        .route("/api/backlog", post(routes::add_backlog))
        .layer(middleware::from_fn_with_state(state.clone(), require_token))
        .with_state(state)
}

async fn require_token(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    if request.uri().path() == "/health" || authorized(&state.token, &request) {
        return next.run(request).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({"error": "missing or invalid token"})),
    )
        .into_response()
}

fn authorized(token: &str, request: &Request) -> bool {
    if let Some(value) = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    {
        let value = value.strip_prefix("Bearer ").unwrap_or(value);
        if value == token {
            return true;
        }
    }
    if let Some(value) = request
        .headers()
        .get("x-mybot-token")
        .and_then(|value| value.to_str().ok())
        && value == token
    {
        return true;
    }
    // EventSource cannot set headers, so a query token is also accepted.
    request.uri().query().is_some_and(|query| {
        query
            .split('&')
            .any(|pair| pair.strip_prefix("token=") == Some(token))
    })
}
