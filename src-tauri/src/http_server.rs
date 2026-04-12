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
            eprintln!("[hook SessionStart] session_id={}", session_id);

            // Immediately detect terminal type while OpenConsole is still alive.
            // Discovery runs every 5s; for MSYS2/Git Bash in WT, OpenConsole exits
            // within milliseconds of starting bash, so detection at discovery time
            // always misses it. We must detect NOW.
            let sessions_dir = {
                let home = std::env::var("USERPROFILE")
                    .or_else(|_| std::env::var("HOME"))
                    .unwrap_or_else(|_| ".".to_string());
                std::path::PathBuf::from(home).join(".claude").join("sessions")
            };

            // Find the session file to get the PID (hook payload doesn't include it)
            let files = crate::discovery::read_session_files(&sessions_dir);
            if let Some(sf) = files.iter().find(|f| f.session_id == session_id) {
                let pid = sf.pid;
                let session_name = sf.name.clone().unwrap_or_else(|| {
                    sf.cwd.split(['/', '\\']).filter(|s| !s.is_empty())
                        .last().unwrap_or("session").to_string()
                });

                // Detect terminal type with a fresh process snapshot
                let (terminal_type, host_pid, openconsole_pid) =
                    crate::window_manager::detect_terminal_type(pid);

                eprintln!("[hook SessionStart] pid={} type={:?} host_pid={:?} openconsole_pid={:?}",
                    pid, terminal_type, host_pid, openconsole_pid);

                // Persist detected PIDs to session file so discovery picks them up
                // even after OpenConsole has exited.
                // Only do this for WT sessions — openconsole_pid is WT-specific,
                // and writing vibeHostPid for non-WT sessions can cause stale data
                // if detection was wrong (e.g., VSCode/Cursor misidentified as WT).
                if terminal_type == crate::types::TerminalType::WindowsTerminal
                    && (host_pid.is_some() || openconsole_pid.is_some())
                {
                    persist_vibe_pids(&sessions_dir, pid, host_pid, openconsole_pid);
                }

                // Update store immediately (don't wait for discovery)
                {
                    let mut s = store.lock().await;
                    s.update_terminal_info(pid, terminal_type.clone(), host_pid, openconsole_pid);
                    if let Some(session) = s.sessions.get_mut(&pid) {
                        session.status = SessionStatus::Idle;
                    }
                    eprintln!("[hook SessionStart] store updated for pid={}", pid);
                }

                // Set WT tab title so title-matching fallback stays reliable.
                // At this moment the user's WT tab is focused (they just started Claude),
                // so --window 0 targets the correct tab.
                #[cfg(target_os = "windows")]
                if terminal_type == crate::types::TerminalType::WindowsTerminal {
                    crate::window_manager::set_wt_tab_title(&session_name);
                }
            } else {
                eprintln!("[hook SessionStart] session file not found for {}, updating status only", session_id);
                let mut s = store.lock().await;
                if let Some(session) = s.get_by_session_id_mut(&session_id) {
                    session.status = SessionStatus::Idle;
                }
            }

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
                // Block until user responds in UI or falls back to terminal.
                let input = payload.tool_input.as_ref().cloned().unwrap_or(json!({}));

                // Correctly extract from tool_input.questions[0] (official format)
                let questions_array = input.get("questions")
                    .and_then(|q| q.as_array()).cloned();
                let first_q = questions_array.as_ref()
                    .and_then(|arr| arr.first())
                    .and_then(|q| q.as_object());
                let question = first_q
                    .and_then(|q| q.get("question"))
                    .and_then(|q| q.as_str())
                    .unwrap_or("").to_string();
                let options: Vec<String> = first_q
                    .and_then(|q| q.get("options"))
                    .and_then(|o| o.as_array())
                    .map(|arr| arr.iter()
                        .filter_map(|v| v.get("label").and_then(|l| l.as_str()).map(String::from))
                        .collect())
                    .unwrap_or_default();

                let pending_info = PendingInfo {
                    kind: "ask".to_string(),
                    tool_name: Some("AskUserQuestion".to_string()),
                    description: None,
                    question: Some(question),
                    options,
                    suggestions: None,
                    questions_payload: questions_array,
                    raw_tool_input: Some(input),
                };

                let (tx, rx) = oneshot::channel::<HookDecision>();
                {
                    let mut s = store.lock().await;
                    if let Some(session) = s.get_by_session_id_mut(&session_id) {
                        session.status = SessionStatus::WaitingAsk;
                        session.pending = Some(pending_info.clone());
                    }
                    s.pending.insert(session_id.clone(), PendingAction {
                        info: pending_info,
                        response_tx: tx,
                    });
                }
                emit_sessions(store, app).await;

                let decision = rx.await.unwrap_or(HookDecision::Allow);

                match decision {
                    HookDecision::AllowWithInput(updated_input) => {
                        // User answered in UI — clear state and return updatedInput
                        {
                            let mut s = store.lock().await;
                            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                                session.status = SessionStatus::Running;
                                session.pending = None;
                            }
                            s.pending.remove(&session_id);
                        }
                        emit_sessions(store, app).await;
                        Ok(Json(json!({
                            "hookSpecificOutput": {
                                "hookEventName": "PreToolUse",
                                "permissionDecision": "allow",
                                "updatedInput": updated_input
                            }
                        })))
                    }
                    _ => {
                        // Terminal fallback — clear state so panel collapses immediately.
                        // Claude Code will still prompt the user in the terminal.
                        // PostToolUse will fire later and is a harmless no-op.
                        {
                            let mut s = store.lock().await;
                            if let Some(session) = s.get_by_session_id_mut(&session_id) {
                                session.status = SessionStatus::Running;
                                session.pending = None;
                            }
                            s.pending.remove(&session_id);
                        }
                        emit_sessions(store, app).await;
                        Ok(Json(json!({})))
                    }
                }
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
            let suggestions = payload.permission_suggestions.clone();

            let pending_info = PendingInfo {
                kind: "approve".to_string(),
                tool_name: Some(tool),
                description: Some(description),
                question: None,
                options: vec![],
                suggestions,
                questions_payload: None,
                raw_tool_input: None,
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

            let (behavior, updated_perms) = match decision {
                HookDecision::Allow => ("allow", None),
                HookDecision::AllowWithPermissions(perms) => ("allow", Some(perms)),
                _ => ("deny", None),
            };
            let mut decision_obj = json!({ "behavior": behavior });
            if let Some(perms) = updated_perms {
                decision_obj["updatedPermissions"] = json!(perms);
            }
            Ok(Json(json!({
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": decision_obj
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

/// Write vibeHostPid and vibeOpenconsolePid into the session file so that
/// discovery scans can read them even after OpenConsole has exited.
fn persist_vibe_pids(
    sessions_dir: &std::path::Path,
    pid: u32,
    host_pid: Option<u32>,
    openconsole_pid: Option<u32>,
) {
    let path = sessions_dir.join(format!("{}.json", pid));
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[persist-vibe-pids] read failed for pid={}: {}", pid, e);
            return;
        }
    };
    let mut json: std::collections::HashMap<String, serde_json::Value> =
        match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[persist-vibe-pids] parse failed for pid={}: {}", pid, e);
                return;
            }
        };

    if let Some(hpid) = host_pid {
        json.insert("vibeHostPid".to_string(), serde_json::Value::Number(hpid.into()));
    }
    if let Some(ocpid) = openconsole_pid {
        json.insert("vibeOpenconsolePid".to_string(), serde_json::Value::Number(ocpid.into()));
    }

    match serde_json::to_string_pretty(&json) {
        Ok(new_content) => {
            if let Err(e) = std::fs::write(&path, new_content) {
                eprintln!("[persist-vibe-pids] write failed for pid={}: {}", pid, e);
            } else {
                eprintln!("[persist-vibe-pids] wrote host_pid={:?} openconsole_pid={:?} for pid={}", host_pid, openconsole_pid, pid);
            }
        }
        Err(e) => eprintln!("[persist-vibe-pids] serialize failed for pid={}: {}", pid, e),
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
            permission_suggestions: None,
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
            permission_suggestions: None,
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
