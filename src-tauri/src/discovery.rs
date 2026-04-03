use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::time::{interval, Duration, MissedTickBehavior};
use tauri::{AppHandle, Emitter};

use crate::store::SharedStore;
use crate::types::SessionFile;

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
        // Only include interactive sessions
        if sf.kind == "interactive" {
            result.push(sf);
        }
    }
    result
}

/// Background task: scan session files every 5 seconds, update store, emit event.
pub async fn run_discovery(store: SharedStore, app: AppHandle) {
    let mut ticker = interval(Duration::from_secs(5));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let sessions_dir = claude_sessions_dir();

    loop {
        ticker.tick().await;

        let files = read_session_files(&sessions_dir);
        let alive_pids: Vec<u32> = files.iter().map(|f| f.pid).collect();
        let now = now_ms();

        let sessions = {
            let mut s = store.lock().await;
            for sf in &files {
                s.upsert_from_file(&sf.session_id, sf.pid, &sf.cwd, sf.started_at);
            }
            s.prune_by_pids(&alive_pids);
            s.tick_elapsed(now);
            s.snapshot()
        };
        let _ = app.emit("sessions-updated", &sessions);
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
            "kind": "interactive"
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
