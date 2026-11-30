use axum::Router;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde_json::json;

use mybot_core::config::PermissionMode;
use mybot_core::tools::TodoItem;

const SSE_BODY: &str = concat!(
    "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello from local model\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":4}}\n\n",
    "data: [DONE]\n\n",
);

async fn models_handler() -> impl IntoResponse {
    (
        [("content-type", "application/json")],
        r#"{"object":"list","data":[{"id":"local-model","object":"model","owned_by":"local"}]}"#,
    )
}

async fn chat_handler() -> impl IntoResponse {
    (
        [("content-type", "text/event-stream")],
        SSE_BODY.to_string(),
    )
}

async fn start_mock_provider() -> String {
    let app = Router::new()
        .route("/v1/models", get(models_handler))
        .route("/v1/chat/completions", post(chat_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{address}/v1")
}

fn write_config(home: &std::path::Path, base_url: &str) {
    let config = format!(
        "default_provider = \"local\"\n\n[providers.local]\nkind = \"openai\"\nbase_url = \"{base_url}\"\nmodel = \"local-model\"\nmax_tokens = 256\n"
    );
    std::fs::write(home.join("config.toml"), config).unwrap();
}

async fn start_server(home: &std::path::Path) -> (String, String) {
    let cwd = std::env::current_dir().unwrap();
    let state = mybot_server::AppState::new(cwd, None, Some(PermissionMode::Full))
        .await
        .unwrap();
    let token = state.token.clone();
    let app = mybot_server::router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let _ = home;
    (format!("http://{address}"), token)
}

#[tokio::test]
async fn streams_a_turn_over_sse() {
    let home = tempfile::tempdir().unwrap();
    // `Config::load` reads $MYBOT_HOME; this test owns the process.
    unsafe {
        std::env::set_var("MYBOT_HOME", home.path());
    }
    let base_url = start_mock_provider().await;
    write_config(home.path(), &base_url);
    let (base, token) = start_server(home.path()).await;
    let client = reqwest::Client::new();

    let unauthorized = client.get(format!("{base}/api/meta")).send().await.unwrap();
    assert_eq!(unauthorized.status(), 401);

    let health = client.get(format!("{base}/health")).send().await.unwrap();
    assert_eq!(health.status(), 200);

    let created = client
        .post(format!("{base}/api/sessions"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 200);
    let body: serde_json::Value = created.json().await.unwrap();
    let id = body["id"].as_str().unwrap().to_string();

    let turn = client
        .post(format!("{base}/api/sessions/{id}/turn"))
        .bearer_auth(&token)
        .json(&json!({"input": "hi"}))
        .send()
        .await
        .unwrap();
    assert_eq!(turn.status(), 200);
    let stream = turn.text().await.unwrap();
    assert!(stream.contains("text_delta"), "stream: {stream}");
    assert!(stream.contains("Hello from local model"), "stream: {stream}");
    assert!(stream.contains("\"done\""), "stream: {stream}");

    let stored = client
        .get(format!("{base}/api/sessions/{id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(stored.status(), 200);
    let body: serde_json::Value = stored.json().await.unwrap();
    let messages = body["messages"].as_array().unwrap();
    assert!(messages.len() >= 2, "messages: {messages:?}");

    let listed = client
        .get(format!("{base}/api/sessions"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let body: serde_json::Value = listed.json().await.unwrap();
    assert_eq!(body["sessions"].as_array().unwrap().len(), 1);

    // The model catalogue lists configured providers so a frontend can offer
    // a switcher without reading config.toml.
    let models = client
        .get(format!("{base}/api/models"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(models.status(), 200);
    let body: serde_json::Value = models.json().await.unwrap();
    let providers = body["providers"].as_array().unwrap();
    let local = providers
        .iter()
        .find(|entry| entry["name"] == "local")
        .expect("local provider is listed");
    assert_eq!(local["ready"], true);
    assert_eq!(local["configured_model"], "local-model");
    let names: Vec<&str> = local["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    assert!(names.contains(&"local-model"), "models: {names:?}");

    // Switching models keeps the conversation and updates the reported model.
    let switched = client
        .post(format!("{base}/api/sessions/{id}/model"))
        .bearer_auth(&token)
        .json(&json!({"model": "local/local-model"}))
        .send()
        .await
        .unwrap();
    assert_eq!(switched.status(), 200);
    let body: serde_json::Value = switched.json().await.unwrap();
    assert_eq!(body["provider"], "local");
    assert_eq!(body["model"], "local-model");

    let unknown = client
        .post(format!("{base}/api/sessions/{id}/model"))
        .bearer_auth(&token)
        .json(&json!({"model": "nope/whatever"}))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 400);

    let stored = client
        .get(format!("{base}/api/sessions/{id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let body: serde_json::Value = stored.json().await.unwrap();
    assert_eq!(body["model"], "local-model");
    assert!(body["messages"].as_array().unwrap().len() >= 2);
    assert!(body["todos"].as_array().unwrap().is_empty());

    // A new session can be pinned to a provider/model from the start.
    let created = client
        .post(format!("{base}/api/sessions"))
        .bearer_auth(&token)
        .json(&json!({"model": "local/local-model"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 200);
    let body: serde_json::Value = created.json().await.unwrap();
    assert_eq!(body["provider"], "local");
    assert_eq!(body["model"], "local-model");

    // A session that is not loaded in the server still replays its todos.
    let cwd = std::env::current_dir().unwrap();
    let mut extra = mybot_core::session::Session::create(&cwd, "local", "local-model").unwrap();
    extra
        .append_todos(&[
            TodoItem {
                content: "finish the parser".into(),
                status: "in_progress".into(),
                priority: "high".into(),
            },
            TodoItem {
                content: "write docs".into(),
                status: "pending".into(),
                priority: "low".into(),
            },
        ])
        .unwrap();
    let extra_id = extra.id().to_string();

    let stored = client
        .get(format!("{base}/api/sessions/{extra_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(stored.status(), 200);
    let body: serde_json::Value = stored.json().await.unwrap();
    let todos = body["todos"].as_array().unwrap();
    assert_eq!(todos.len(), 2);
    assert_eq!(todos[0]["content"], "finish the parser");
    assert_eq!(todos[0]["status"], "in_progress");
}
