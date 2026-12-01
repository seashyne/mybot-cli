use std::time::Duration;

use axum::Router;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde_json::json;

use mybot_core::config::PermissionMode;

const TOKEN: &str = "fixed-token-for-tests";

async fn models_handler() -> impl IntoResponse {
    (
        [("content-type", "application/json")],
        r#"{"object":"list","data":[{"id":"slow-model","object":"model","owned_by":"local"}]}"#,
    )
}

/// Sends one delta immediately, then holds the connection open so the turn
/// stays in flight until it is cancelled.
async fn slow_chat_handler() -> impl IntoResponse {
    let stream = futures_util::stream::unfold(0u8, |step| async move {
        if step == 0 {
            let chunk = concat!(
                "data: {\"id\":\"1\",\"choices\":[{\"index\":0,",
                "\"delta\":{\"content\":\"waiting\"},\"finish_reason\":null}]}\n\n"
            );
            Some((Ok::<_, std::convert::Infallible>(chunk.to_string()), 1u8))
        } else {
            tokio::time::sleep(Duration::from_secs(30)).await;
            None
        }
    });
    (
        [("content-type", "text/event-stream")],
        axum::body::Body::from_stream(stream),
    )
}

async fn start_mock_provider() -> String {
    let app = Router::new()
        .route("/v1/models", get(models_handler))
        .route("/v1/chat/completions", post(slow_chat_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{address}/v1")
}

fn write_config(home: &std::path::Path, base_url: &str) {
    let config = format!(
        "default_provider = \"local\"\n\n[providers.local]\nkind = \"openai\"\nbase_url = \"{base_url}\"\nmodel = \"slow-model\"\nmax_tokens = 64\n"
    );
    std::fs::write(home.join("config.toml"), config).unwrap();
}

#[tokio::test]
async fn serves_a_fixed_token_and_cancels_by_session() {
    let home = tempfile::tempdir().unwrap();
    // `Config::load` reads $MYBOT_HOME; this test file owns the process.
    unsafe {
        std::env::set_var("MYBOT_HOME", home.path());
    }
    let base_url = start_mock_provider().await;
    write_config(home.path(), &base_url);

    let cwd = std::env::current_dir().unwrap();
    let state = mybot_server::AppState::new_with_token(
        cwd,
        None,
        Some(PermissionMode::Full),
        Some(TOKEN.to_string()),
    )
    .await
    .unwrap();
    assert_eq!(state.token, TOKEN);
    let app = mybot_server::router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();

    let generated = client
        .get(format!("{base}/api/meta"))
        .bearer_auth("some-other-token")
        .send()
        .await
        .unwrap();
    assert_eq!(generated.status(), 401);

    let meta = client
        .get(format!("{base}/api/meta"))
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(meta.status(), 200);

    let created = client
        .post(format!("{base}/api/sessions"))
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 200);
    let body: serde_json::Value = created.json().await.unwrap();
    let id = body["id"].as_str().unwrap().to_string();

    let turn = tokio::time::timeout(
        Duration::from_secs(10),
        client
            .post(format!("{base}/api/sessions/{id}/turn"))
            .bearer_auth(TOKEN)
            .json(&json!({"input": "hi"}))
            .send(),
    )
    .await
    .expect("turn headers arrive while the provider is still waiting")
    .unwrap();
    assert_eq!(turn.status(), 200);

    let cancelled = client
        .post(format!("{base}/api/sessions/{id}/cancel"))
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(cancelled.status(), 200);
    let body: serde_json::Value = cancelled.json().await.unwrap();
    assert_eq!(body["cancelled"], true);
    assert_eq!(body["session"], id);

    let stream = tokio::time::timeout(Duration::from_secs(10), turn.text())
        .await
        .expect("the stream ends after a cancel")
        .unwrap();
    assert!(stream.contains("aborted"), "stream: {stream}");

    let unknown = client
        .post(format!("{base}/api/sessions/no-such-session/cancel"))
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);
}
