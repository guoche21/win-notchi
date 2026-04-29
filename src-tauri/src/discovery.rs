use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration as StdDuration, Instant, SystemTime, UNIX_EPOCH};
use tokio::time::{interval, Duration, MissedTickBehavior};
use tauri::{AppHandle, Emitter, Manager};

use crate::store::SharedStore;
use crate::types::SessionFile;

/// Read raw JSON from session file to preserve all fields when writing back.
fn read_session_file_raw(path: &std::path::Path) -> Option<(u32, HashMap<String, serde_json::Value>)> {
    let content = std::fs::read_to_string(path).ok()?;
    let json: HashMap<String, serde_json::Value> = serde_json::from_str(&content).ok()?;

    // Extract pid from filename (e.g., "1234.json" -> 1234)
    let pid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.parse::<u32>().ok())?;

    Some((pid, json))
}

/// Write default name to session file if not present.
/// Returns true if written.
fn ensure_session_name(path: &std::path::Path, _session_id: &str, cwd: &str) -> bool {
    let (pid, mut json) = match read_session_file_raw(path) {
        Some(v) => v,
        None => return false,
    };

    // Check if name already exists
    if json.contains_key("name") {
        return false;
    }

    // Generate name: cwd last path segment only
    let default_name = cwd.split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .last()
        .unwrap_or("session")
        .to_string();

    // Update json and write back
    json.insert("name".to_string(), serde_json::Value::String(default_name.clone()));

    match std::fs::write(path, serde_json::to_string_pretty(&json).unwrap_or_default()) {
        Ok(_) => {
            eprintln!("[discovery] Auto-set name for pid={}: '{}'", pid, default_name);
            true
        }
        Err(e) => {
            eprintln!("[discovery] Failed to write name for pid={}: {}", pid, e);
            false
        }
    }
}

fn claude_sessions_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".claude").join("sessions")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Parse all session JSON files in the sessions dir, return parsed SessionFile entries.
pub fn read_session_files(sessions_dir: &std::path::Path) -> Vec<SessionFile> {
    let Ok(entries) = std::fs::read_dir(sessions_dir) else {
        return vec![];
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else { continue };
        let Ok(sf) = serde_json::from_str::<SessionFile>(&content) else { continue };
        // Include all interactive sessions from session files
        if sf.kind == "interactive" {
            eprintln!("[discovery] read file: pid={} session_id={} cwd={} name={:?} terminal_type={:?}",
                sf.pid, sf.session_id, sf.cwd, sf.name, sf.terminal_type);
            result.push(sf);
        }
    }
    result
}

/// Background task: scan session files every 5 seconds, update store, emit event.
/// Also manages auto-hide (3 min no sessions) and auto-show (sessions appear while auto-hidden).
pub async fn run_discovery(store: SharedStore, app: AppHandle, auto_hidden: Arc<AtomicBool>) {
    let mut ticker = interval(Duration::from_secs(5));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let sessions_dir = claude_sessions_dir();
    // Tracks when the session count first dropped to zero.
    // None = sessions exist (or auto-hide already fired).
    let mut no_session_since: Option<Instant> = None;

    loop {
        ticker.tick().await;

        let files = read_session_files(&sessions_dir);
        let alive_pids: Vec<u32> = files.iter().map(|f| f.pid).collect();
        eprintln!("[discovery] scan found {} files, alive_pids={:?}", files.len(), alive_pids);
        let now = now_ms();

        let sessions = {
            let mut s = store.lock().await;
            for sf in &files {
                // Ensure session file has a name (auto-set if missing)
                let file_path = sessions_dir.join(format!("{}.json", sf.pid));
                if sf.name.is_none() {
                    ensure_session_name(&file_path, &sf.session_id, &sf.cwd);
                }

                eprintln!("[discovery] upsert session_id={} pid={} cwd={} vibe_host_pid={:?} vibe_oc_pid={:?}",
                    sf.session_id, sf.pid, sf.cwd, sf.vibe_host_pid, sf.vibe_openconsole_pid);
                // Re-read file to get potentially updated name (e.g., after /rename)
                let current_name = read_session_file_raw(&file_path)
                    .and_then(|(_, json)| json.get("name").cloned())
                    .and_then(|v| v.as_str().map(String::from));
                s.upsert_from_file(&sf.session_id, sf.pid, &sf.cwd, sf.started_at, sf.terminal_type.as_deref(), current_name.as_deref(), sf.vibe_host_pid, sf.vibe_openconsole_pid);

                // Set tab_title using name from session file (for jump functionality)
                // If name was just set above, re-read to get the new value
                let tab_title = sf.name.clone().or_else(|| {
                    // Try to read the name we just wrote
                    read_session_file_raw(&file_path)
                        .and_then(|(_, json)| json.get("name").cloned())
                        .and_then(|v| v.as_str().map(String::from))
                });

                if let Some(name) = tab_title {
                    if let Some(session) = s.sessions.get_mut(&sf.pid) {
                        // Always update tab_title from file (allow name changes)
                        session.tab_title = Some(name.clone());
                    }
                }
            }
            eprintln!("[discovery] before prune: {} sessions, alive_pids={:?}", s.sessions.len(), alive_pids);
            s.prune_by_pids(&alive_pids);
            eprintln!("[discovery] after prune: {} sessions", s.sessions.len());
            s.tick_elapsed(now);
            s.snapshot()
        };
        for s in &sessions {
            eprintln!("[discovery] emit session: id={} pid={} status={:?}", s.session_id, s.pid, s.status);
        }
        let _ = app.emit("sessions-updated", &sessions);

        // --- Auto-hide / auto-show logic ---
        if sessions.is_empty() {
            // Don't restart the countdown if already auto-hidden (window is already invisible).
            if no_session_since.is_none() && !auto_hidden.load(Ordering::Relaxed) {
                no_session_since = Some(Instant::now());
                eprintln!("[discovery] No sessions — 3-minute auto-hide timer started");
            } else if let Some(since) = no_session_since {
                if since.elapsed() >= StdDuration::from_secs(180) {
                    no_session_since = None; // reset so we don't re-fire immediately
                    if let Some(window) = app.get_webview_window("main") {
                        if window.is_visible().unwrap_or(false) {
                            let _ = window.hide();
                            auto_hidden.store(true, Ordering::Relaxed);
                            eprintln!("[discovery] Auto-hidden: no sessions for 3 minutes");
                        }
                    }
                }
            }
        } else {
            // Sessions exist — reset the no-session timer.
            no_session_since = None;
            // If we were auto-hidden, show the window (same as tray "显示/隐藏" on hidden window).
            if auto_hidden.load(Ordering::Relaxed) {
                if let Some(window) = app.get_webview_window("main") {
                    let is_visible = window.is_visible().unwrap_or(false);
                    eprintln!("[discovery] auto-show: is_visible={}", is_visible);
                    auto_hidden.store(false, Ordering::Relaxed);
                    if !window.is_visible().unwrap_or(true) {
                        let r = window.show();
                        eprintln!("[discovery] auto-show: show() result={:?}", r);
                    } else {
                        eprintln!("[discovery] auto-show: skipped (is_visible returned true or err)");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    fn write_session_file(dir: &TempDir, name: &str, content: &str) {
        let path = dir.path().join(name);
        let mut f = std::fs::File::create(path).unwrap();
        write!(f, "{}", content).unwrap();
    }

    #[test]
    fn reads_valid_session_files() {
        let dir = TempDir::new().unwrap();
        write_session_file(&dir, "1234.json", r#"{
            "pid": 1234,
            "sessionId": "abc-123",
            "cwd": "C:\\Users\\test\\proj",
            "startedAt": 1706000000000,
            "kind": "interactive",
            "name": "test-proj"
        }"#);
        let files = read_session_files(dir.path());
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].session_id, "abc-123");
    }


    #[test]
    fn skips_non_interactive_sessions() {
        let dir = TempDir::new().unwrap();
        write_session_file(&dir, "1234.json", r#"{
            "pid": 1234,
            "sessionId": "abc-123",
            "cwd": "C:\\test",
            "startedAt": 0,
            "kind": "api"
        }"#);
        let files = read_session_files(dir.path());
        assert_eq!(files.len(), 0);
    }

    #[test]
    fn skips_non_json_files() {
        let dir = TempDir::new().unwrap();
        write_session_file(&dir, "notes.txt", "hello");
        let files = read_session_files(dir.path());
        assert_eq!(files.len(), 0);
    }

    #[test]
    fn skips_malformed_json() {
        let dir = TempDir::new().unwrap();
        write_session_file(&dir, "bad.json", "not json {{{");
        let files = read_session_files(dir.path());
        assert_eq!(files.len(), 0);
    }

    #[test]
    fn empty_dir_returns_empty() {
        let dir = TempDir::new().unwrap();
        let files = read_session_files(dir.path());
        assert_eq!(files.len(), 0);
    }
}
