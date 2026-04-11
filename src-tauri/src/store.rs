use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, oneshot};

use crate::types::{HookDecision, PendingInfo, SessionState, SessionStatus};
use crate::window_manager::detect_terminal_type;

/// A pending blocking hook waiting for user response.
pub struct PendingAction {
    pub info: PendingInfo,
    pub response_tx: oneshot::Sender<HookDecision>,
}

/// Central session state, shared between HTTP server, discovery, and commands.
/// Sessions are keyed by PID (not session_id) because PID is the stable OS-level identifier.
/// Session ID can change during resume operations, but PID remains constant.
pub struct SessionStore {
    pub sessions: HashMap<u32, SessionState>,  // Key is PID, not session_id
    pub pending: HashMap<String, PendingAction>,  // Key is session_id (for hook responses)
    pub port: u16,
}

impl SessionStore {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            pending: HashMap::new(),
            port: 9876,
        }
    }

    /// Upsert session from discovery scan. Uses PID as the unique key.
    /// If session_id changed (e.g., during resume), it will be updated.
    /// terminal_type_from_file: TERM_PROGRAM from session file (more reliable than process detection)
    /// name_from_file: name from session file (used for display, e.g., after /rename)
    /// host_pid_from_file / openconsole_pid_from_file: persisted by VibeIsland at SessionStart time
    ///   (captured while OpenConsole was alive; preferred over late-detected values)
    pub fn upsert_from_file(&mut self, session_id: &str, pid: u32, cwd: &str, started_at: u64, terminal_type_from_file: Option<&str>, name_from_file: Option<&str>, host_pid_from_file: Option<u32>, openconsole_pid_from_file: Option<u32>) {
        use crate::types::TerminalType;

        // Use name from file if available (e.g., after /rename), otherwise derive from cwd
        let name = name_from_file
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                cwd.split(['/', '\\'])
                    .filter(|s| !s.is_empty())
                    .last()
                    .unwrap_or("unknown")
                    .to_string()
            });

        // Run process detection for terminal type + live host_pid/openconsole_pid
        let (detected_type, detected_host_pid, detected_openconsole_pid) = detect_terminal_type(pid);

        // For WindowsTerminal: prefer file-stored PIDs (captured at SessionStart while OpenConsole
        // was alive) because OpenConsole may have already exited by discovery scan time.
        // For other terminals (VSCode/Cursor/etc.): prefer live detection — code.exe/cursor.exe
        // persists for the session lifetime, so live detection is reliable. File-stored PIDs may
        // be stale (e.g., from a previous wrong WT detection for the same session).
        // terminal_type is determined below, so we defer the host_pid decision after that block.
        // (Using a closure to avoid computing terminal_type twice.)

        // Determine terminal type: prefer session file value, fallback to process detection
        let terminal_type = if let Some(tt) = terminal_type_from_file {
            let tt_lower = tt.to_lowercase();
            if tt_lower.contains("vscode") {
                eprintln!("[upsert] Using terminal_type from file: VSCode");
                TerminalType::VSCode
            } else if tt_lower.contains("cursor") {
                eprintln!("[upsert] Using terminal_type from file: Cursor");
                TerminalType::Cursor
            } else if tt_lower.contains("wt") || tt_lower.contains("windows_terminal") {
                eprintln!("[upsert] Using terminal_type from file: WindowsTerminal");
                TerminalType::WindowsTerminal
            } else {
                eprintln!("[upsert] Unknown terminal_type from file: '{}', falling back to detection", tt);
                detected_type
            }
        } else {
            eprintln!("[upsert] No terminal_type in file, using process detection");
            detected_type
        };

        // Now decide host_pid / openconsole_pid based on terminal type.
        // WT only: file-stored PIDs take precedence (OpenConsole may have already exited).
        // Non-WT: live detection takes precedence (process persists; file may be stale/wrong).
        let (host_pid, openconsole_pid) = if terminal_type == TerminalType::WindowsTerminal {
            (host_pid_from_file.or(detected_host_pid), openconsole_pid_from_file.or(detected_openconsole_pid))
        } else {
            (detected_host_pid.or(host_pid_from_file), None)
        };

        // Use PID as the key - this ensures the same process is tracked even if session_id changes
        let entry = self.sessions.entry(pid).or_insert_with(|| SessionState {
            session_id: session_id.to_string(),
            pid,
            cwd: cwd.to_string(),
            name: name.clone(),
            tab_title: None,
            terminal_type: terminal_type.clone(),
            host_pid,
            openconsole_pid,
            status: SessionStatus::Idle,
            current_tool: None,
            elapsed_secs: 0,
            started_at,
            pending: None,
        });

        // Update fields that may have changed
        entry.session_id = session_id.to_string();  // Session ID may change during resume
        entry.cwd = cwd.to_string();
        entry.name = name;
        entry.started_at = started_at;
        // Upgrade terminal info if we previously had no useful data but now do
        // (e.g., file-stored vibe_* PIDs arrive via discovery after SessionStart persisted them)
        if (entry.terminal_type == TerminalType::Other || entry.host_pid.is_none())
            && (host_pid.is_some() || terminal_type != TerminalType::Other)
        {
            entry.terminal_type = terminal_type;
            entry.host_pid = host_pid;
            entry.openconsole_pid = entry.openconsole_pid.or(openconsole_pid);
        }
    }

    /// Update terminal detection info for a session (called from SessionStart hook).
    /// Always overwrites existing values — hook-time detection is most reliable
    /// because OpenConsole is guaranteed to still be alive.
    pub fn update_terminal_info(&mut self, pid: u32, terminal_type: crate::types::TerminalType, host_pid: Option<u32>, openconsole_pid: Option<u32>) {
        if let Some(session) = self.sessions.get_mut(&pid) {
            session.terminal_type = terminal_type;
            session.host_pid = host_pid;
            session.openconsole_pid = openconsole_pid;
        }
    }

    /// Get a session by its session_id (for hook event handling).
    pub fn get_by_session_id(&self, session_id: &str) -> Option<&SessionState> {
        self.sessions.values().find(|s| s.session_id == session_id)
    }

    /// Get a mutable session by its session_id.
    pub fn get_by_session_id_mut(&mut self, session_id: &str) -> Option<&mut SessionState> {
        self.sessions.values_mut().find(|s| s.session_id == session_id)
    }

    /// Update elapsed time for all running sessions.
    pub fn tick_elapsed(&mut self, now_ms: u64) {
        for s in self.sessions.values_mut() {
            s.elapsed_secs = (now_ms.saturating_sub(s.started_at)) / 1000;
        }
    }

    /// Remove sessions whose PID is not in the given set.
    pub fn prune_by_pids(&mut self, alive_pids: &[u32]) {
        self.sessions.retain(|pid, _| alive_pids.contains(pid));
        // Also clean up pending actions for removed sessions
        let surviving_session_ids: std::collections::HashSet<String> =
            self.sessions.values().map(|s| s.session_id.clone()).collect();
        self.pending.retain(|id, _| surviving_session_ids.contains(id));
    }

    /// Snapshot all sessions for sending to frontend.
    pub fn snapshot(&self) -> Vec<SessionState> {
        self.sessions.values().cloned().collect()
    }
}

pub type SharedStore = Arc<Mutex<SessionStore>>;

pub fn new_shared_store() -> SharedStore {
    Arc::new(Mutex::new(SessionStore::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_creates_new_session() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\my-app", 1706000000000, None, None, None, None);
        assert!(store.sessions.contains_key(&100));  // Key is PID
        let s = &store.sessions[&100];
        assert_eq!(s.name, "my-app");
        assert_eq!(s.status, SessionStatus::Idle);
        assert_eq!(s.session_id, "s1");
    }

    #[test]
    fn upsert_uses_name_from_file() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\my-app", 1706000000000, None, Some("renamed-session"), None, None);
        let s = &store.sessions[&100];
        assert_eq!(s.name, "renamed-session");
    }

    #[test]
    fn upsert_preserves_status_on_second_call() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\my-app", 1706000000000, None, None, None, None);
        store.sessions.get_mut(&100).unwrap().status = SessionStatus::Running;
        store.upsert_from_file("s1", 100, r"C:\proj\my-app", 1706000000000, None, None, None, None);
        assert_eq!(store.sessions[&100].status, SessionStatus::Running);
    }

    #[test]
    fn upsert_updates_session_id_when_changed() {
        let mut store = SessionStore::new();
        // First: session with id "old-id" and pid 100
        store.upsert_from_file("old-id", 100, r"C:\proj\my-app", 1706000000000, None, None, None, None);
        assert_eq!(store.sessions[&100].session_id, "old-id");

        // Then: same pid but new session_id (happens during resume)
        store.upsert_from_file("new-id", 100, r"C:\proj\my-app", 1706000000000, None, None, None, None);
        assert_eq!(store.sessions[&100].session_id, "new-id");
        // Should still be only 1 session
        assert_eq!(store.sessions.len(), 1);
    }

    #[test]
    fn get_by_session_id_works() {
        let mut store = SessionStore::new();
        store.upsert_from_file("abc-123", 100, r"C:\proj\a", 0, None, None, None, None);
        store.upsert_from_file("def-456", 200, r"C:\proj\b", 0, None, None, None, None);

        let s = store.get_by_session_id("abc-123");
        assert!(s.is_some());
        assert_eq!(s.unwrap().pid, 100);

        assert!(store.get_by_session_id("non-existent").is_none());
    }

    #[test]
    fn prune_removes_dead_sessions() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\a", 0, None, None, None, None);
        store.upsert_from_file("s2", 200, r"C:\proj\b", 0, None, None, None, None);
        store.prune_by_pids(&[100]);
        assert!(store.sessions.contains_key(&100));
        assert!(!store.sessions.contains_key(&200));
    }

    #[test]
    fn snapshot_returns_all_sessions() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\a", 0, None, None, None, None);
        store.upsert_from_file("s2", 200, r"C:\proj\b", 0, None, None, None, None);
        let snap = store.snapshot();
        assert_eq!(snap.len(), 2);
    }
}
