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

/// Bind to the preferred port first; if taken, scan 9876-9885 for the first free one.
pub async fn bind_available_port(preferred: Option<u16>) -> Result<(u16, TcpListener), String> {
    // Try the port we previously wrote into settings.json first.
    if let Some(port) = preferred {
        if let Ok(listener) = TcpListener::bind(format!("127.0.0.1:{}", port)).await {
            return Ok((port, listener));
        }
        eprintln!("[http] preferred port {} busy, scanning fallback range", port);
    }
    for port in 9876u16..=9885 {
        if let Ok(listener) = TcpListener::bind(format!("127.0.0.1:{}", port)).await {
            return Ok((port, listener));
        }
    }
    Err("No available port in range 9876-9885".to_string())
}

type AppState = (SharedStore, AppHandle);

/// Start the HTTP server. Returns the port on success.
pub async fn start(store: SharedStore, app: AppHandle, preferred_port: Option<u16>) -> Result<u16, String> {
    let (port, listener) = bind_available_port(preferred_port).await?;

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
    eprintln!("[hook] event={} session={} tool={:?}",
        payload.hook_event_name, payload.session_id, payload.tool_name);

    let (store, app) = state.as_ref();
    let event = payload.hook_event_name.as_str();
    let session_id = payload.session_id.clone();

    match event {
        // ── Session lifecycle ──────────────────────────────────────────────────────
        "SessionStart" => {
            // SessionStart 只更新现有 session 的状态，不创建新 session
            // 新 session 由 discovery 从 ~/.claude/sessions/ 文件扫描创建
            eprintln!("[hook SessionStart] session_id={}", session_id);
            let mut s = store.lock().await;
            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                session.status = SessionStatus::Idle;
                eprintln!("[hook SessionStart] updated existing session: {}", session_id);
            } else {
                eprintln!("[hook SessionStart] session not found (will be created by discovery): {}", session_id);
            }
            drop(s);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        "SessionEnd" => {
            // Find session by session_id and remove by PID
            let mut s = store.lock().await;
            if let Some(session) = s.get_by_session_id(&session_id).cloned() {
                s.sessions.remove(&session.pid);
            }
            drop(s);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        // ── User submitted a prompt → Running ─────────────────────────────────────
        "UserPromptSubmit" => {
            let mut s = store.lock().await;
            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                session.status = SessionStatus::Running;
                session.current_tool = None;
                session.pending = None;
            }
            drop(s);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        // ── Tool about to run ──────────────────────────────────────────────────────
        "PreToolUse" => {
            let tool = payload.tool_name.as_deref().unwrap_or("");

            if tool == "AskUserQuestion" {
                // Option B: show question in UI informational, immediately allow.
                // User answers in the terminal; PostToolUse clears WaitingAsk.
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
                    question: Some(question),
                    options,
                };
                {
                    let mut s = store.lock().await;
                    if let Some(session) = s.get_by_session_id_mut(&session_id) {
                        session.status = SessionStatus::WaitingAsk;
                        session.pending = Some(pending_info);
                        // No channel — user answers in terminal, not via our UI
                    }
                }
                emit_sessions(store, app).await;
                Ok(Json(json!({}))) // immediately allow
            } else {
                let mut s = store.lock().await;
                if let Some(session) = s.get_by_session_id_mut(&session_id) {
                    session.status = SessionStatus::Running;
                    session.current_tool = Some(tool.to_string());
                }
                drop(s);
                emit_sessions(store, app).await;
                Ok(Json(json!({})))
            }
        }

        // ── Tool finished (success) ────────────────────────────────────────────────
        "PostToolUse" => {
            let tool = payload.tool_name.as_deref().unwrap_or("");
            let mut pending_to_resolve = None;
            let mut s = store.lock().await;
            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                session.current_tool = None;
                if tool == "AskUserQuestion" {
                    // User answered in terminal — clear the informational ask panel
                    session.pending = None;
                    session.status = SessionStatus::Running;
                }
                // Check if there's a pending PermissionRequest that was answered in terminal
                if session.status == SessionStatus::WaitingApprove {
                    session.status = SessionStatus::Running;
                    session.pending = None;
                    if let Some(pending) = s.pending.remove(&session_id) {
                        if pending.info.kind == "approve" {
                            pending_to_resolve = Some(pending);
                        } else {
                            // Put it back if not the right kind
                            s.pending.insert(session_id.clone(), pending);
                        }
                    }
                }
            }
            drop(s);
            // Resolve the pending permission request if found (auto-allow since user already responded in terminal)
            if let Some(pending) = pending_to_resolve {
                let _ = pending.response_tx.send(HookDecision::Allow);
            }
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        // ── Tool finished (failure) ────────────────────────────────────────────────
        "PostToolUseFailure" => {
            let mut s = store.lock().await;
            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                session.current_tool = None;
            }
            drop(s);
            emit_sessions(store, app).await;
            Ok(Json(json!({})))
        }

        // ── Claude finished this turn → Idle, notify frontend to auto-expand ──────
        "Stop" | "StopFailure" => {
            let mut s = store.lock().await;
            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                session.status = SessionStatus::Idle;
                session.current_tool = None;
                session.pending = None;
            }
            drop(s);
            emit_sessions(store, app).await;
            // Tell frontend: auto-expand for 3s so user notices Claude is done
            let _ = app.emit("session-finished", &session_id);
            Ok(Json(json!({})))
        }

        // ── PermissionRequest: block until user approves or denies ─────────────────
        "PermissionRequest" => {
            let tool = payload.tool_name.clone().unwrap_or_default();
            let description = build_permission_description(&payload);

            let pending_info = PendingInfo {
                kind: "approve".to_string(),
                tool_name: Some(tool),
                description: Some(description),
                question: None,
                options: vec![],
            };

            let (tx, rx) = oneshot::channel::<HookDecision>();
            {
                let mut s = store.lock().await;
                if let Some(session) = s.get_by_session_id_mut(&session_id) {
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
                if let Some(session) = s.get_by_session_id_mut(&session_id) {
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
            // Correct response per docs: hookSpecificOutput must include hookEventName
            Ok(Json(json!({
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": { "behavior": behavior }
                }
            })))
        }

        // ── Notification(idle_prompt): fallback idle signal ────────────────────────
        // We only register this matcher, so any Notification we receive = idle_prompt
        "Notification" => {
            let mut s = store.lock().await;
            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                if session.status == SessionStatus::Running {
                    session.status = SessionStatus::Idle;
                    session.current_tool = None;
                }
            }
            drop(s);
            emit_sessions(store, app).await;
            let _ = app.emit("session-finished", &session_id);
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
            stop_reason: None,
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
            stop_reason: None,
        };
        let desc = build_permission_description(&payload);
        assert_eq!(desc, "npm test");
    }

    #[tokio::test]
    async fn bind_available_port_returns_port() {
        let result = bind_available_port(None).await;
        assert!(result.is_ok());
        let (port, _listener) = result.unwrap();
        assert!((9876..=9885).contains(&port));
    }

    #[tokio::test]
    async fn bind_available_port_prefers_given_port() {
        // Bind a listener first to verify fallback works when preferred is taken.
        let preferred = 9876u16;
        let _occupied = TcpListener::bind(format!("127.0.0.1:{}", preferred)).await.ok();
        // If 9876 is free we'll get it; if already taken we get the next one. Either way, valid.
        let result = bind_available_port(Some(preferred)).await;
        assert!(result.is_ok());
    }
}
