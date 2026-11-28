#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Manager, State};
use tower_http::cors::{Any, CorsLayer};

struct Backend {
    port: u16,
    token: String,
    cwd: String,
}

#[derive(serde::Serialize)]
struct Bootstrap {
    port: u16,
    token: String,
    cwd: String,
}

#[tauri::command]
fn bootstrap(backend: State<'_, Backend>) -> Bootstrap {
    Bootstrap {
        port: backend.port,
        token: backend.token.clone(),
        cwd: backend.cwd.clone(),
    }
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
            let (state, port, listener) = tauri::async_runtime::block_on({
                let cwd = cwd.clone();
                async move {
                    let state = mybot_server::AppState::new(cwd, None, None)
                        .await
                        .map_err(|error| error.to_string())?;
                    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                        .await
                        .map_err(|error| error.to_string())?;
                    let port = listener
                        .local_addr()
                        .map_err(|error| error.to_string())?
                        .port();
                    Ok::<_, String>((state, port, listener))
                }
            })?;

            let token = state.token.clone();
            app.manage(Backend {
                port,
                token,
                cwd: cwd.display().to_string(),
            });

            // The webview runs on tauri://localhost, so the loopback API needs
            // CORS. The bearer token remains the actual guard.
            let router = mybot_server::router(state).layer(
                CorsLayer::new()
                    .allow_origin(Any)
                    .allow_methods(Any)
                    .allow_headers(Any),
            );
            tauri::async_runtime::spawn(async move {
                if let Err(error) = axum::serve(listener, router).await {
                    eprintln!("mybot backend stopped: {error}");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![bootstrap])
        .run(tauri::generate_context!())
        .expect("error while running mybot");
}
