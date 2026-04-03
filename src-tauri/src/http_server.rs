use axum::{
    Router,
    extract::State,
    http::StatusCode,
    response::Json,
    routing::post,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tauri::{AppHandle, Emitter};

use crate::store::SharedStore;
use crate::types::{HookDecision, HookPayload, PendingInfo, SessionStatus};
use crate::store::PendingAction;

/// Try binding to ports 9876..9885, return the port and TcpListener.
pub async fn bind_available_port() -> Result<(u16, TcpListener), String> {
    for port in 9876u16..=9885 {
        if let Ok(listener) = TcpListener::bind(format!("127.0.0.1:{}", port)).await {
            return Ok((port, listener));
        }
    }
    Err("No available port in range 9876-9885".to_string())
}

type AppState = (SharedStore, AppHandle);

/// Start the HTTP server. Returns the port on success.
pub async fn start(store: SharedStore, app: AppHandle) -> Result<u16, String> {
    let (port, listener) = bind_available_port().await?;

    // Store the port
    store.lock().await.port = port;

    let state = Arc::new((store, app));
    let router = Router::new()
        .route("/hooks", post(handle_hook))
        .with_state(state);

    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    Ok(port)
}

async fn handle_hook(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<HookPayload>,
) -> Result<Json<Value>, StatusCode> {
    let (store, app) = state.as_ref();
    let event = payload.hook_event_name.as_str();
    let session_id = payload.session_id.clone();

    match event {
        "SessionStart" => {
            let cwd = payload.cwd.clone().unwrap_or_default();
            let mut s = store.lock().await;
            // Will be properly populated by discovery; just mark alive
            s.upsert_from_file(&session_id, 0, &cwd, now_ms());
            drop(s);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        "SessionEnd" => {
            store.lock().await.sessions.remove(&session_id);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        "PreToolUse" => {
            let tool = payload.tool_name.as_deref().unwrap_or("");

            if tool == "AskUserQuestion" {
                // Extract question and options from tool_input
                let input = payload.tool_input.as_ref().cloned().unwrap_or(json!({}));
                let question = input.get("question")
                    .and_then(|q| q.as_str())
                    .unwrap_or("").to_string();
                let options: Vec<String> = input.get("options")
                    .and_then(|o| o.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();

                let pending_info = PendingInfo {
                    kind: "ask".to_string(),
                    tool_name: Some("AskUserQuestion".to_string()),
                    description: None,
                    question: Some(question.clone()),
                    options,
                };

                let (tx, rx) = oneshot::channel::<HookDecision>();
                {
                    let mut s = store.lock().await;
                    if let Some(session) = s.sessions.get_mut(&session_id) {
                        session.status = SessionStatus::WaitingAsk;
                        session.pending = Some(pending_info.clone());
                    }
                    s.pending.insert(session_id.clone(), PendingAction {
                        info: pending_info,
                        response_tx: tx,
                    });
                }
                emit_sessions(store, app).await;

                // Block waiting for user response
                let decision = rx.await.unwrap_or(HookDecision::Allow);
                let answer = match decision {
                    HookDecision::Answer(a) => a,
                    _ => String::new(),
                };

                // Clear pending
                {
                    let mut s = store.lock().await;
                    if let Some(session) = s.sessions.get_mut(&session_id) {
                        session.status = SessionStatus::Running;
                        session.pending = None;
                    }
                    s.pending.remove(&session_id);
                }
                emit_sessions(store, app).await;

                Ok(Json(json!({
                    "hookSpecificOutput": { "answer": answer }
                })))
            } else {
                // Non-Ask PreToolUse: update current tool, emit
                let mut s = store.lock().await;
                if let Some(session) = s.sessions.get_mut(&session_id) {
                    session.status = SessionStatus::Running;
                    session.current_tool = Some(tool.to_string());
                }
                drop(s);
                emit_sessions(store, app).await;
                Ok(Json(json!({})))
            }
        }

        "PostToolUse" => {
            let mut s = store.lock().await;
            if let Some(session) = s.sessions.get_mut(&session_id) {
                session.current_tool = None;
            }
            drop(s);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        "Stop" => {
            let mut s = store.lock().await;
            if let Some(session) = s.sessions.get_mut(&session_id) {
                session.status = SessionStatus::Idle;
                session.current_tool = None;
            }
            drop(s);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        "PermissionRequest" => {
            let tool = payload.tool_name.clone().unwrap_or_default();
            // Build description from tool_input
            let description = build_permission_description(&payload);

            let pending_info = PendingInfo {
                kind: "approve".to_string(),
                tool_name: Some(tool.clone()),
                description: Some(description),
                question: None,
                options: vec![],
            };

            let (tx, rx) = oneshot::channel::<HookDecision>();
            {
                let mut s = store.lock().await;
                if let Some(session) = s.sessions.get_mut(&session_id) {
                    session.status = SessionStatus::WaitingApprove;
                    session.pending = Some(pending_info.clone());
                }
                s.pending.insert(session_id.clone(), PendingAction {
                    info: pending_info,
                    response_tx: tx,
                });
            }
            emit_sessions(store, app).await;

            let decision = rx.await.unwrap_or(HookDecision::Deny);

            {
                let mut s = store.lock().await;
                if let Some(session) = s.sessions.get_mut(&session_id) {
                    session.status = SessionStatus::Running;
                    session.pending = None;
                }
                s.pending.remove(&session_id);
            }
            emit_sessions(store, app).await;

            let behavior = match decision {
                HookDecision::Allow => "allow",
                _ => "deny",
            };
            Ok(Json(json!({
                "hookSpecificOutput": {
                    "permissionDecision": { "behavior": behavior }
                }
            })))
        }

        "Notification" => {
            Ok(Json(json!({})))
        }

        _ => Ok(Json(json!({}))),
    }
}

fn build_permission_description(payload: &HookPayload) -> String {
    let input = match &payload.tool_input {
        Some(v) => v.clone(),
        None => return String::new(),
    };
    let tool = payload.tool_name.as_deref().unwrap_or("");
    match tool {
        "Edit" | "Write" => {
            let file = input.get("file_path").and_then(|v| v.as_str()).unwrap_or("");
            let desc = input.get("description").and_then(|v| v.as_str()).unwrap_or("");
            if desc.is_empty() { file.to_string() } else { format!("{}: {}", file, desc) }
        }
        "Bash" => {
            input.get("command").and_then(|v| v.as_str()).unwrap_or("").to_string()
        }
        _ => serde_json::to_string(&input).unwrap_or_default(),
    }
}

async fn emit_sessions(store: &SharedStore, app: &AppHandle) {
    let sessions = store.lock().await.snapshot();
    let _ = app.emit("sessions-updated", &sessions);
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::HookPayload;

    #[test]
    fn build_permission_description_edit() {
        let payload = HookPayload {
            session_id: "s1".to_string(),
            hook_event_name: "PermissionRequest".to_string(),
            cwd: None,
            tool_name: Some("Edit".to_string()),
            tool_input: Some(json!({ "file_path": "src/main.rs" })),
            tool_response: None,
        };
        let desc = build_permission_description(&payload);
        assert_eq!(desc, "src/main.rs");
    }

    #[test]
    fn build_permission_description_bash() {
        let payload = HookPayload {
            session_id: "s1".to_string(),
            hook_event_name: "PermissionRequest".to_string(),
            cwd: None,
            tool_name: Some("Bash".to_string()),
            tool_input: Some(json!({ "command": "npm test" })),
            tool_response: None,
        };
        let desc = build_permission_description(&payload);
        assert_eq!(desc, "npm test");
    }

    #[tokio::test]
    async fn bind_available_port_returns_port() {
        let result = bind_available_port().await;
        assert!(result.is_ok());
        let (port, _listener) = result.unwrap();
        assert!((9876..=9885).contains(&port));
    }
}
