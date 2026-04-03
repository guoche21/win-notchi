use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, oneshot};

use crate::types::{HookDecision, PendingInfo, SessionState, SessionStatus};

/// A pending blocking hook waiting for user response.
pub struct PendingAction {
    pub info: PendingInfo,
    pub response_tx: oneshot::Sender<HookDecision>,
}

/// Central session state, shared between HTTP server, discovery, and commands.
pub struct SessionStore {
    pub sessions: HashMap<String, SessionState>,
    pub pending: HashMap<String, PendingAction>,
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

    /// Upsert session from discovery scan. Preserves existing status/pending if already tracked.
    pub fn upsert_from_file(&mut self, session_id: &str, pid: u32, cwd: &str, started_at: u64) {
        let name = cwd.split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .last()
            .unwrap_or("unknown")
            .to_string();
        let entry = self.sessions.entry(session_id.to_string()).or_insert_with(|| SessionState {
            session_id: session_id.to_string(),
            pid,
            cwd: cwd.to_string(),
            name: name.clone(),
            status: SessionStatus::Idle,
            current_tool: None,
            elapsed_secs: 0,
            started_at,
            pending: None,
        });
        // Update fields that may have changed
        entry.pid = pid;
        entry.cwd = cwd.to_string();
        entry.name = name;
        entry.started_at = started_at;
    }

    /// Update elapsed time for all running sessions.
    pub fn tick_elapsed(&mut self, now_ms: u64) {
        for s in self.sessions.values_mut() {
            s.elapsed_secs = (now_ms.saturating_sub(s.started_at)) / 1000;
        }
    }

    /// Remove sessions not in the given set of pids.
    pub fn prune_by_pids(&mut self, alive_pids: &[u32]) {
        self.sessions.retain(|_, s| alive_pids.contains(&s.pid));
        // Collect surviving session IDs first to avoid borrow conflict
        let surviving: std::collections::HashSet<String> =
            self.sessions.keys().cloned().collect();
        self.pending.retain(|id, _| surviving.contains(id));
    }

    /// Snapshot all sessions for sending to frontend (no pending actions, those are in self.pending).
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
        store.upsert_from_file("s1", 100, r"C:\proj\my-app", 1706000000000);
        assert!(store.sessions.contains_key("s1"));
        let s = &store.sessions["s1"];
        assert_eq!(s.name, "my-app");
        assert_eq!(s.status, SessionStatus::Idle);
    }

    #[test]
    fn upsert_preserves_status_on_second_call() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\my-app", 1706000000000);
        store.sessions.get_mut("s1").unwrap().status = SessionStatus::Running;
        store.upsert_from_file("s1", 100, r"C:\proj\my-app", 1706000000000);
        assert_eq!(store.sessions["s1"].status, SessionStatus::Running);
    }

    #[test]
    fn prune_removes_dead_sessions() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\a", 0);
        store.upsert_from_file("s2", 200, r"C:\proj\b", 0);
        store.prune_by_pids(&[100]);
        assert!(store.sessions.contains_key("s1"));
        assert!(!store.sessions.contains_key("s2"));
    }

    #[test]
    fn snapshot_returns_all_sessions() {
        let mut store = SessionStore::new();
        store.upsert_from_file("s1", 100, r"C:\proj\a", 0);
        store.upsert_from_file("s2", 200, r"C:\proj\b", 0);
        let snap = store.snapshot();
        assert_eq!(snap.len(), 2);
    }
}
