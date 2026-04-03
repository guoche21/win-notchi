# VibeIsland Windows Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a Windows 10/11 floating pill app that monitors, approves, answers, and jumps to Claude Code agent sessions via Tauri 2 + React.

**Architecture:** A Tauri 2 app with a Rust backend that runs a local HTTP server (port 9876) receiving Claude Code hook events, manages session state in an `Arc<Mutex<SessionStore>>`, and exposes Tauri commands to the React frontend. The window is a transparent, always-on-top, non-activating overlay anchored to the top-center of the primary screen. It dynamically resizes between collapsed (pill) and expanded (panel) states.

**Tech Stack:** Tauri 2.x, Rust (axum, tokio, serde_json, windows crate), React 18 + TypeScript, Vite

---

## File Map

| File | Responsibility |
|---|---|
| `src-tauri/src/types.rs` | `SessionState`, `SessionStatus`, `PendingInfo`, `HookPayload`, `HookDecision` |
| `src-tauri/src/store.rs` | `SessionStore`, `SharedStore`, pending action one-shot channels |
| `src-tauri/src/discovery.rs` | Periodic scan of `~/.claude/sessions/*.json`, prune dead sessions |
| `src-tauri/src/settings.rs` | Read/merge/write `~/.claude/settings.json` to inject HTTP hooks |
| `src-tauri/src/http_server.rs` | axum HTTP server, parse hook payloads, block on `PermissionRequest`/`PreToolUse` (AskUserQuestion) |
| `src-tauri/src/window_manager.rs` | Win32 `EnumWindows` + `SetForegroundWindow` for Jump |
| `src-tauri/src/commands.rs` | Tauri `invoke` commands: `respond_to_hook`, `jump_to_session`, `resize_window`, `get_sessions` |
| `src-tauri/src/main.rs` | App entry point, wires state/server/discovery/window setup |
| `src-tauri/tauri.conf.json` | Window config: transparent, no decorations, always-on-top, skip taskbar |
| `src-tauri/capabilities/default.json` | Tauri 2 capability permissions |
| `src/types.ts` | TypeScript mirrors of Rust types |
| `src/hooks/useSessions.ts` | Subscribe to `sessions-updated` events, expose sessions + invoke helpers |
| `src/components/Pill.tsx` | Collapsed pill: status dots + session count |
| `src/components/SessionPanel.tsx` | Expanded panel: vertical session list |
| `src/components/SessionRow.tsx` | One session row with optional inline Approve/Ask block |
| `src/components/ApproveBlock.tsx` | PermissionRequest UI: tool name, description, Deny/Allow buttons |
| `src/components/AskBlock.tsx` | AskUserQuestion UI: question text + clickable option buttons |
| `src/App.tsx` | Root: manages expanded/collapsed state, handles hover, triggers resize |
| `src/index.css` | Global dark theme, component styles |

---

## Task 1: Scaffold Tauri + React project

**Files:**
- Create: `src-tauri/` (entire Tauri project)
- Create: `src/` (React frontend)
- Create: `package.json`, `vite.config.ts`, `tsconfig.json`, `index.html`

- [ ] **Step 1: Verify prerequisites**

```bash
rustc --version        # need 1.77+
cargo --version
node --version         # need 18+
npm --version
cargo install tauri-cli --version "^2"
```

Expected: all commands print version numbers. If `tauri-cli` is missing, install takes ~5 min.

- [ ] **Step 2: Scaffold the project**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
npm create tauri-app@latest . -- --template react-ts --manager npm --force
```

When prompted, choose defaults. This creates `src-tauri/`, `src/`, `index.html`, `package.json`, `vite.config.ts`, `tsconfig.json`.

- [ ] **Step 3: Install frontend dependencies**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
npm install
```

Expected: `node_modules/` created, no errors.

- [ ] **Step 4: Verify scaffold builds**

```bash
cargo tauri dev --no-watch 2>&1 | head -50
```

Expected: Rust compiles, a small window opens. Close it. If it fails, check `src-tauri/Cargo.toml` has `tauri = { version = "2", ... }`.

- [ ] **Step 5: Commit scaffold**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add -A
git commit -m "chore: scaffold Tauri 2 + React TS project"
```

---

## Task 2: Core Rust types

**Files:**
- Create: `src-tauri/src/types.rs`
- Modify: `src-tauri/src/main.rs` (add `mod types;`)

- [ ] **Step 1: Write types with tests**

Create `src-tauri/src/types.rs`:

```rust
use serde::{Deserialize, Serialize};

/// Status of a Claude Code session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SessionStatus {
    Running,
    Idle,
    WaitingApprove,
    WaitingAsk,
}

/// Info about the pending action (serialized and sent to frontend).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingInfo {
    pub kind: String,              // "approve" or "ask"
    pub tool_name: Option<String>, // e.g., "Edit", "Bash"
    pub description: Option<String>, // human-readable summary
    pub question: Option<String>,  // for Ask
    pub options: Vec<String>,      // for Ask
}

/// Full session state, serialized to frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub session_id: String,
    pub pid: u32,
    pub cwd: String,
    pub name: String,          // last path component of cwd
    pub status: SessionStatus,
    pub current_tool: Option<String>,
    pub elapsed_secs: u64,
    pub started_at: u64,       // Unix ms
    pub pending: Option<PendingInfo>,
}

/// Raw session file from ~/.claude/sessions/<pid>.json
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionFile {
    pub pid: u32,
    pub session_id: String,
    pub cwd: String,
    pub started_at: u64,
    pub kind: String,
}

/// Hook payload from Claude Code HTTP POST.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookPayload {
    pub session_id: String,
    pub hook_event_name: String,
    pub cwd: Option<String>,
    pub tool_name: Option<String>,
    pub tool_input: Option<serde_json::Value>,
    pub tool_response: Option<serde_json::Value>,
}

/// What the user decided for a blocking hook.
#[derive(Debug, Clone)]
pub enum HookDecision {
    Allow,
    Deny,
    Answer(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_status_serializes_as_string() {
        let json = serde_json::to_string(&SessionStatus::Running).unwrap();
        assert_eq!(json, r#""Running""#);
        let json = serde_json::to_string(&SessionStatus::WaitingApprove).unwrap();
        assert_eq!(json, r#""WaitingApprove""#);
    }

    #[test]
    fn session_file_deserializes_camel_case() {
        let raw = r#"{
            "pid": 1234,
            "sessionId": "abc-123",
            "cwd": "C:\\Users\\test\\project",
            "startedAt": 1706000000000,
            "kind": "interactive"
        }"#;
        let sf: SessionFile = serde_json::from_str(raw).unwrap();
        assert_eq!(sf.session_id, "abc-123");
        assert_eq!(sf.pid, 1234);
    }

    #[test]
    fn session_name_from_cwd() {
        let cwd = r"C:\Users\admin\workspace\my-project";
        let name = cwd.split(['/', '\\']).filter(|s| !s.is_empty()).last().unwrap_or("unknown");
        assert_eq!(name, "my-project");
    }

    #[test]
    fn hook_payload_optional_fields() {
        let raw = r#"{
            "sessionId": "s1",
            "hookEventName": "SessionStart",
            "cwd": "C:\\test"
        }"#;
        let p: HookPayload = serde_json::from_str(raw).unwrap();
        assert_eq!(p.hook_event_name, "SessionStart");
        assert!(p.tool_name.is_none());
    }
}
```

- [ ] **Step 2: Add module to main.rs**

In `src-tauri/src/main.rs`, add at the top (before `fn main()`):

```rust
mod types;
```

- [ ] **Step 3: Run tests**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland/src-tauri
cargo test types
```

Expected:
```
test types::tests::session_status_serializes_as_string ... ok
test types::tests::session_file_deserializes_camel_case ... ok
test types::tests::session_name_from_cwd ... ok
test types::tests::hook_payload_optional_fields ... ok
test result: ok. 4 passed
```

- [ ] **Step 4: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/src/types.rs src-tauri/src/main.rs
git commit -m "feat: add core Rust types for session state and hook payloads"
```

---

## Task 3: Session store

**Files:**
- Create: `src-tauri/src/store.rs`
- Modify: `src-tauri/src/main.rs` (add `mod store;`, register `SharedStore`)

- [ ] **Step 1: Write store with tests**

Create `src-tauri/src/store.rs`:

```rust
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
        let name = cwd.split(['/', '\\']).filter(|s| !s.is_empty())
            .last().unwrap_or("unknown").to_string();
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
```

- [ ] **Step 2: Add module + state to main.rs**

In `src-tauri/src/main.rs`:

```rust
mod types;
mod store;

use store::new_shared_store;

fn main() {
    let store = new_shared_store();

    tauri::Builder::default()
        .manage(store)
        // ... rest of setup
        .run(tauri::generate_context!())
        .expect("error running tauri application");
}
```

- [ ] **Step 3: Run tests**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland/src-tauri
cargo test store
```

Expected: `4 passed`.

- [ ] **Step 4: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/src/store.rs src-tauri/src/main.rs
git commit -m "feat: add SessionStore with upsert, prune, tick"
```

---

## Task 4: Session discovery

**Files:**
- Create: `src-tauri/src/discovery.rs`
- Modify: `src-tauri/src/main.rs` (add `mod discovery;`, spawn discovery task)

- [ ] **Step 1: Write discovery with tests**

Create `src-tauri/src/discovery.rs`:

```rust
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::time::{interval, Duration};
use tauri::AppHandle;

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

/// Parse all session JSON files in the sessions dir, return (session_file, pid).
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
    let sessions_dir = claude_sessions_dir();

    loop {
        ticker.tick().await;

        let files = read_session_files(&sessions_dir);
        let alive_pids: Vec<u32> = files.iter().map(|f| f.pid).collect();
        let now = now_ms();

        {
            let mut s = store.lock().await;
            for sf in &files {
                s.upsert_from_file(&sf.session_id, sf.pid, &sf.cwd, sf.started_at);
            }
            s.prune_by_pids(&alive_pids);
            s.tick_elapsed(now);
        }

        let sessions = store.lock().await.snapshot();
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
```

- [ ] **Step 2: Add `tempfile` dev dependency**

In `src-tauri/Cargo.toml`, under `[dev-dependencies]`:

```toml
[dev-dependencies]
tempfile = "3"
```

- [ ] **Step 3: Add module to main.rs**

```rust
mod types;
mod store;
mod discovery;
```

- [ ] **Step 4: Run tests**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland/src-tauri
cargo test discovery
```

Expected: `5 passed`.

- [ ] **Step 5: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/src/discovery.rs src-tauri/src/main.rs src-tauri/Cargo.toml
git commit -m "feat: add session discovery — scan ~/.claude/sessions/*.json every 5s"
```

---

## Task 5: Settings auto-setup

**Files:**
- Create: `src-tauri/src/settings.rs`
- Modify: `src-tauri/src/main.rs` (add `mod settings;`)

- [ ] **Step 1: Write settings module with tests**

Create `src-tauri/src/settings.rs`:

```rust
use std::path::PathBuf;
use serde_json::{json, Value};

fn claude_settings_path() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".claude").join("settings.json")
}

/// Build the hook entry object for a given event and port.
fn hook_entry(url: &str) -> Value {
    json!({ "type": "http", "url": url, "timeout": 120 })
}

/// Merge required hooks into a settings JSON value.
/// Does not overwrite existing hooks for each event — appends our entry if not already present.
pub fn merge_hooks(settings: &mut Value, port: u16) {
    let url = format!("http://localhost:{}/hooks", port);

    if settings.get("hooks").is_none() {
        settings["hooks"] = json!({});
    }
    let hooks = settings["hooks"].as_object_mut().unwrap();

    let events = [
        "SessionStart", "SessionEnd", "PreToolUse", "PostToolUse",
        "Stop", "PermissionRequest", "Notification",
    ];

    for event in &events {
        let entry = hooks.entry(*event).or_insert_with(|| json!([]));
        let arr = entry.as_array_mut().unwrap();
        // Only add if our URL isn't already in the list
        let already_present = arr.iter().any(|e| {
            e.get("url").and_then(|u| u.as_str()) == Some(url.as_str())
        });
        if !already_present {
            arr.push(hook_entry(&url));
        }
    }
}

/// Read, merge, and write settings.json. Returns Ok(true) if changes were written.
pub fn setup_hooks(port: u16) -> Result<bool, String> {
    let path = claude_settings_path();

    let mut settings: Value = if path.exists() {
        let content = std::fs::read_to_string(&path)
            .map_err(|e| format!("read settings: {e}"))?;
        serde_json::from_str(&content)
            .map_err(|e| format!("parse settings: {e}"))?
    } else {
        json!({})
    };

    let before = settings.clone();
    merge_hooks(&mut settings, port);

    if settings == before {
        return Ok(false); // no changes needed
    }

    let json_str = serde_json::to_string_pretty(&settings)
        .map_err(|e| format!("serialize: {e}"))?;
    std::fs::write(&path, json_str)
        .map_err(|e| format!("write settings: {e}"))?;

    Ok(true)
}

/// Update the hook URLs in settings.json when the port changes.
/// Removes old URLs matching the old port, adds new ones.
pub fn update_hook_port(old_port: u16, new_port: u16) -> Result<(), String> {
    let path = claude_settings_path();
    if !path.exists() {
        return Ok(());
    }
    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("read: {e}"))?;
    let mut settings: Value = serde_json::from_str(&content)
        .map_err(|e| format!("parse: {e}"))?;

    let old_url = format!("http://localhost:{}/hooks", old_port);
    if let Some(hooks) = settings.get_mut("hooks").and_then(|h| h.as_object_mut()) {
        for arr in hooks.values_mut() {
            if let Some(entries) = arr.as_array_mut() {
                entries.retain(|e| {
                    e.get("url").and_then(|u| u.as_str()) != Some(old_url.as_str())
                });
            }
        }
    }
    merge_hooks(&mut settings, new_port);

    let json_str = serde_json::to_string_pretty(&settings)
        .map_err(|e| format!("serialize: {e}"))?;
    std::fs::write(&path, json_str)
        .map_err(|e| format!("write: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_hooks_adds_to_empty_settings() {
        let mut settings = json!({});
        merge_hooks(&mut settings, 9876);
        let hooks = settings["hooks"].as_object().unwrap();
        assert!(hooks.contains_key("PermissionRequest"));
        assert!(hooks.contains_key("SessionStart"));
        assert_eq!(hooks.len(), 7);
        let entries = hooks["PermissionRequest"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0]["url"].as_str().unwrap(),
            "http://localhost:9876/hooks"
        );
    }

    #[test]
    fn merge_hooks_does_not_duplicate() {
        let mut settings = json!({});
        merge_hooks(&mut settings, 9876);
        merge_hooks(&mut settings, 9876); // second call
        let entries = settings["hooks"]["SessionStart"].as_array().unwrap();
        assert_eq!(entries.len(), 1); // still just one
    }

    #[test]
    fn merge_hooks_preserves_existing_hooks() {
        let mut settings = json!({
            "hooks": {
                "Stop": [{ "type": "command", "command": "notify.exe" }]
            }
        });
        merge_hooks(&mut settings, 9876);
        let stop_entries = settings["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop_entries.len(), 2); // original + ours
        assert_eq!(stop_entries[0]["type"].as_str().unwrap(), "command");
        assert_eq!(stop_entries[1]["url"].as_str().unwrap(), "http://localhost:9876/hooks");
    }

    #[test]
    fn merge_hooks_preserves_other_settings() {
        let mut settings = json!({ "model": "claude-opus", "theme": "dark" });
        merge_hooks(&mut settings, 9876);
        assert_eq!(settings["model"].as_str().unwrap(), "claude-opus");
        assert_eq!(settings["theme"].as_str().unwrap(), "dark");
    }
}
```

- [ ] **Step 2: Add module to main.rs**

```rust
mod settings;
```

- [ ] **Step 3: Run tests**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland/src-tauri
cargo test settings
```

Expected: `4 passed`.

- [ ] **Step 4: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/src/settings.rs src-tauri/src/main.rs
git commit -m "feat: add settings auto-setup — merge HTTP hooks into ~/.claude/settings.json"
```

---

## Task 6: HTTP hook server

**Files:**
- Create: `src-tauri/src/http_server.rs`
- Modify: `src-tauri/Cargo.toml` (add axum dependency)
- Modify: `src-tauri/src/main.rs` (add `mod http_server;`)

- [ ] **Step 1: Add axum to Cargo.toml**

In `src-tauri/Cargo.toml`, under `[dependencies]`:

```toml
axum = "0.7"
tower = "0.4"
```

Tauri already pulls in `tokio` and `serde_json`. Verify they're present:
```toml
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

- [ ] **Step 2: Write HTTP server**

Create `src-tauri/src/http_server.rs`:

```rust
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
use tauri::AppHandle;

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

                // Return answer — exact field TBD; try hookSpecificOutput.answer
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
```

- [ ] **Step 3: Add module to main.rs**

```rust
mod http_server;
```

- [ ] **Step 4: Run tests**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland/src-tauri
cargo test http_server
```

Expected: `3 passed`.

- [ ] **Step 5: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/src/http_server.rs src-tauri/Cargo.toml src-tauri/src/main.rs
git commit -m "feat: add axum HTTP hook server with PermissionRequest and AskUserQuestion blocking"
```

---

## Task 7: Window manager (Jump)

**Files:**
- Create: `src-tauri/src/window_manager.rs`
- Modify: `src-tauri/Cargo.toml` (add windows crate features)
- Modify: `src-tauri/src/main.rs` (add `mod window_manager;`)

- [ ] **Step 1: Add windows crate to Cargo.toml**

In `src-tauri/Cargo.toml`, add under `[target.'cfg(windows)'.dependencies]`:

```toml
[target.'cfg(windows)'.dependencies]
windows = { version = "0.58", features = [
    "Win32_Foundation",
    "Win32_UI_WindowsAndMessaging",
    "Win32_System_Threading",
    "Win32_System_Diagnostics_ToolHelp",
] }
```

- [ ] **Step 2: Write window_manager.rs**

Create `src-tauri/src/window_manager.rs`:

```rust
/// Jump to the terminal window that hosts the given process (by pid from session file).
/// Strategy: walk up the process ancestor chain until we find a window owned by a known terminal.
#[cfg(target_os = "windows")]
pub fn jump_to_session_window(session_pid: u32) -> Result<(), String> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    // Build a pid -> parent_pid map via snapshot
    let ancestors = get_ancestor_pids(session_pid)?;

    // Find the first ancestor that has a visible top-level window
    for pid in &ancestors {
        if let Some(hwnd) = find_window_for_pid(*pid) {
            unsafe {
                ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            return Ok(());
        }
    }
    Err(format!("No terminal window found for pid {}", session_pid))
}

#[cfg(target_os = "windows")]
fn get_ancestor_pids(start_pid: u32) -> Result<Vec<u32>, String> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::Foundation::INVALID_HANDLE_VALUE;

    let mut pid_to_parent: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|e| format!("CreateToolhelp32Snapshot: {e}"))?;
        if snapshot == INVALID_HANDLE_VALUE {
            return Err("Invalid snapshot handle".to_string());
        }

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                pid_to_parent.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snapshot);
    }

    // Walk ancestor chain (guard against cycles with max depth)
    let mut result = vec![start_pid];
    let mut current = start_pid;
    for _ in 0..20 {
        match pid_to_parent.get(&current) {
            Some(&parent) if parent != 0 && parent != current => {
                result.push(parent);
                current = parent;
            }
            _ => break,
        }
    }
    Ok(result)
}

#[cfg(target_os = "windows")]
fn find_window_for_pid(target_pid: u32) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;

    struct SearchCtx {
        target_pid: u32,
        result: Option<HWND>,
    }

    unsafe extern "system" fn enum_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut SearchCtx);
        let mut window_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut window_pid));

        if window_pid == ctx.target_pid {
            // Only consider visible top-level windows
            let visible = IsWindowVisible(hwnd).as_bool();
            let is_top = GetParent(hwnd).is_err(); // no parent = top-level
            if visible && is_top {
                ctx.result = Some(hwnd);
                return BOOL(0); // stop enumeration
            }
        }
        BOOL(1) // continue
    }

    let mut ctx = SearchCtx { target_pid, result: None };
    unsafe {
        EnumWindows(Some(enum_callback), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.result
}

/// Stub for non-Windows builds (tests).
#[cfg(not(target_os = "windows"))]
pub fn jump_to_session_window(_session_pid: u32) -> Result<(), String> {
    Err("Jump not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "windows")]
    fn get_ancestors_of_current_process() {
        let pid = std::process::id();
        let ancestors = get_ancestor_pids(pid).unwrap();
        // Current process should be the first ancestor
        assert_eq!(ancestors[0], pid);
        // Should have at least parent
        assert!(ancestors.len() >= 2);
    }

    #[test]
    #[cfg(not(target_os = "windows"))]
    fn jump_returns_error_on_non_windows() {
        let result = jump_to_session_window(1234);
        assert!(result.is_err());
    }
}
```

- [ ] **Step 3: Add module to main.rs**

```rust
mod window_manager;
```

- [ ] **Step 4: Run tests**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland/src-tauri
cargo test window_manager
```

Expected: `1 passed`.

- [ ] **Step 5: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/src/window_manager.rs src-tauri/Cargo.toml src-tauri/src/main.rs
git commit -m "feat: add Win32 window manager for Jump — walk ancestor pids, SetForegroundWindow"
```

---

## Task 8: Tauri commands + main.rs wiring

**Files:**
- Create: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/main.rs` (full wiring)

- [ ] **Step 1: Write commands.rs**

Create `src-tauri/src/commands.rs`:

```rust
use tauri::{AppHandle, State, WebviewWindow};
use crate::store::SharedStore;
use crate::types::{HookDecision, SessionState};
use crate::window_manager::jump_to_session_window;

/// Respond to a blocking hook (PermissionRequest or AskUserQuestion).
/// `decision` is "allow", "deny", or an answer string for Ask.
#[tauri::command]
pub async fn respond_to_hook(
    session_id: String,
    decision: String,
    store: State<'_, SharedStore>,
) -> Result<(), String> {
    let mut s = store.lock().await;
    let pending = s.pending.remove(&session_id)
        .ok_or_else(|| format!("No pending action for session {}", session_id))?;

    let d = match decision.as_str() {
        "allow" => HookDecision::Allow,
        "deny" => HookDecision::Deny,
        answer => HookDecision::Answer(answer.to_string()),
    };
    let _ = pending.response_tx.send(d);
    Ok(())
}

/// Focus the terminal window for a session.
#[tauri::command]
pub async fn jump_to_session(
    session_id: String,
    store: State<'_, SharedStore>,
) -> Result<(), String> {
    let pid = {
        let s = store.lock().await;
        s.sessions.get(&session_id)
            .map(|s| s.pid)
            .ok_or_else(|| format!("Session {} not found", session_id))?
    };
    if pid == 0 {
        return Err("Session PID not known yet".to_string());
    }
    jump_to_session_window(pid)
}

/// Resize the floating window (collapse/expand).
#[tauri::command]
pub fn resize_window(window: WebviewWindow, width: u32, height: u32) -> Result<(), String> {
    window.set_size(tauri::PhysicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

/// Get current session snapshot (for initial load).
#[tauri::command]
pub async fn get_sessions(store: State<'_, SharedStore>) -> Result<Vec<SessionState>, String> {
    Ok(store.lock().await.snapshot())
}
```

- [ ] **Step 2: Write main.rs (full)**

Replace `src-tauri/src/main.rs` with:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod types;
mod store;
mod discovery;
mod settings;
mod http_server;
mod window_manager;
mod commands;

use store::new_shared_store;
use tauri::{Manager, WebviewWindow};

fn main() {
    let shared_store = new_shared_store();

    tauri::Builder::default()
        .manage(shared_store.clone())
        .invoke_handler(tauri::generate_handler![
            commands::respond_to_hook,
            commands::jump_to_session,
            commands::resize_window,
            commands::get_sessions,
        ])
        .setup(move |app| {
            let store = app.state::<store::SharedStore>().inner().clone();
            let app_handle = app.handle().clone();

            // Start HTTP server
            let store_http = store.clone();
            let app_http = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                match http_server::start(store_http, app_http.clone()).await {
                    Ok(port) => {
                        log::info!("HTTP hook server on port {}", port);
                        // Setup hooks in settings.json
                        match settings::setup_hooks(port) {
                            Ok(true) => {
                                let _ = app_http.emit("hooks-configured", ());
                                log::info!("Hooks written to settings.json");
                            }
                            Ok(false) => log::info!("Hooks already configured"),
                            Err(e) => log::error!("Failed to write hooks: {}", e),
                        }
                    }
                    Err(e) => log::error!("HTTP server failed: {}", e),
                }
            });

            // Start session discovery
            let store_disc = store.clone();
            let app_disc = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                discovery::run_discovery(store_disc, app_disc).await;
            });

            // Configure the window
            let window = app.get_webview_window("main").unwrap();
            setup_window(&window);

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error running tauri application");
}

fn setup_window(window: &WebviewWindow) {
    // Center at top of primary monitor
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let screen_w = monitor.size().width as i32;
        let win_w = 200i32; // initial collapsed width
        let x = (screen_w - win_w) / 2;
        let _ = window.set_position(tauri::PhysicalPosition::new(x, 0));
    }

    // Set always-on-top, non-activating (Windows only)
    #[cfg(target_os = "windows")]
    set_window_flags(window);

    let _ = window.show();
}

#[cfg(target_os = "windows")]
fn set_window_flags(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;

    if let Ok(hwnd) = window.hwnd() {
        let hwnd = HWND(hwnd.0 as _);
        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex_style
                    | WS_EX_NOACTIVATE.0 as isize
                    | WS_EX_TOOLWINDOW.0 as isize,
            );
        }
    }
}
```

- [ ] **Step 3: Build to verify compilation**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland/src-tauri
cargo build 2>&1 | tail -20
```

Expected: `Compiling vibeisland ...`, ends with `Finished`. Fix any type errors.

- [ ] **Step 4: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/src/commands.rs src-tauri/src/main.rs
git commit -m "feat: wire Tauri commands, HTTP server, discovery, and window setup in main.rs"
```

---

## Task 9: Window configuration (tauri.conf.json + capabilities)

**Files:**
- Modify: `src-tauri/tauri.conf.json`
- Modify: `src-tauri/capabilities/default.json`

- [ ] **Step 1: Update tauri.conf.json**

Replace the `app.windows` section in `src-tauri/tauri.conf.json`:

```json
{
  "productName": "vibeisland",
  "version": "0.1.0",
  "identifier": "com.vibeisland.win",
  "build": {
    "frontendDist": "../dist",
    "devUrl": "http://localhost:1420",
    "beforeDevCommand": "npm run dev",
    "beforeBuildCommand": "npm run build"
  },
  "app": {
    "windows": [
      {
        "label": "main",
        "title": "VibeIsland",
        "width": 200,
        "height": 36,
        "minWidth": 160,
        "minHeight": 36,
        "resizable": false,
        "decorations": false,
        "transparent": true,
        "alwaysOnTop": true,
        "skipTaskbar": true,
        "visible": false,
        "shadow": false,
        "center": false,
        "x": 0,
        "y": 0,
        "focus": false
      }
    ],
    "security": {
      "csp": null
    }
  }
}
```

- [ ] **Step 2: Update capabilities/default.json**

Replace `src-tauri/capabilities/default.json`:

```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "VibeIsland default capabilities",
  "windows": ["main"],
  "permissions": [
    "core:default",
    "core:window:allow-set-size",
    "core:window:allow-set-position",
    "core:window:allow-show",
    "core:window:allow-hide"
  ]
}
```

- [ ] **Step 3: Verify window appears correctly**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
cargo tauri dev
```

Expected: a small transparent window appears at the very top of the screen. Close it.

- [ ] **Step 4: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src-tauri/tauri.conf.json src-tauri/capabilities/default.json
git commit -m "feat: configure transparent always-on-top non-activating window"
```

---

## Task 10: React types + useSessions hook

**Files:**
- Create: `src/types.ts`
- Create: `src/hooks/useSessions.ts`

- [ ] **Step 1: Write types.ts**

Create `src/types.ts`:

```typescript
export type SessionStatus = 'Running' | 'Idle' | 'WaitingApprove' | 'WaitingAsk';

export interface PendingInfo {
  kind: 'approve' | 'ask';
  tool_name: string | null;
  description: string | null;
  question: string | null;
  options: string[];
}

export interface SessionState {
  session_id: string;
  pid: number;
  cwd: string;
  name: string;
  status: SessionStatus;
  current_tool: string | null;
  elapsed_secs: number;
  started_at: number;
  pending: PendingInfo | null;
}
```

- [ ] **Step 2: Write useSessions.ts**

Create `src/hooks/useSessions.ts`:

```typescript
import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import type { SessionState } from '../types';

export function useSessions() {
  const [sessions, setSessions] = useState<SessionState[]>([]);

  useEffect(() => {
    // Load initial sessions
    invoke<SessionState[]>('get_sessions')
      .then(setSessions)
      .catch(console.error);

    // Subscribe to updates
    const unlistenPromise = listen<SessionState[]>('sessions-updated', (event) => {
      setSessions(event.payload);
    });

    return () => {
      unlistenPromise.then(fn => fn());
    };
  }, []);

  const respondToHook = async (session_id: string, decision: string) => {
    await invoke('respond_to_hook', { session_id, decision });
  };

  const jumpToSession = async (session_id: string) => {
    await invoke('jump_to_session', { session_id });
  };

  const resizeWindow = async (width: number, height: number) => {
    await invoke('resize_window', { width, height });
  };

  return { sessions, respondToHook, jumpToSession, resizeWindow };
}
```

- [ ] **Step 3: Verify TypeScript compiles**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
npx tsc --noEmit
```

Expected: no errors.

- [ ] **Step 4: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src/types.ts src/hooks/useSessions.ts
git commit -m "feat: add React types and useSessions hook for Tauri event subscription"
```

---

## Task 11: Pill component

**Files:**
- Create: `src/components/Pill.tsx`
- Modify: `src/index.css` (add pill styles)

- [ ] **Step 1: Write Pill.tsx**

Create `src/components/Pill.tsx`:

```tsx
import type { SessionState } from '../types';

interface PillProps {
  sessions: SessionState[];
  onExpand: () => void;
}

function statusColor(sessions: SessionState[]): string {
  if (sessions.some(s => s.status === 'WaitingApprove')) return '#fbbf24';
  if (sessions.some(s => s.status === 'WaitingAsk')) return '#a78bfa';
  if (sessions.some(s => s.status === 'Running')) return '#4ade80';
  return '#5a6688';
}

export function Pill({ sessions, onExpand }: PillProps) {
  const color = statusColor(sessions);
  const approveCount = sessions.filter(s => s.status === 'WaitingApprove').length;
  const askCount = sessions.filter(s => s.status === 'WaitingAsk').length;
  const urgent = approveCount + askCount;

  return (
    <div className="pill" onMouseEnter={onExpand} onClick={onExpand}>
      <div className="pill-dots">
        {sessions.slice(0, 5).map(s => (
          <span
            key={s.session_id}
            className="status-dot"
            style={{ background: dotColor(s.status) }}
          />
        ))}
        {sessions.length === 0 && (
          <span className="status-dot" style={{ background: '#5a6688' }} />
        )}
      </div>
      <span className="pill-sep" />
      <span className="pill-count" style={{ color }}>
        {sessions.length > 0
          ? `${sessions.length} session${sessions.length > 1 ? 's' : ''}`
          : 'no sessions'}
      </span>
      {urgent > 0 && (
        <span className="pill-urgent">{urgent}</span>
      )}
    </div>
  );
}

function dotColor(status: SessionState['status']): string {
  switch (status) {
    case 'Running': return '#4ade80';
    case 'WaitingApprove': return '#fbbf24';
    case 'WaitingAsk': return '#a78bfa';
    case 'Idle': return '#22d3ee';
    default: return '#5a6688';
  }
}
```

- [ ] **Step 2: Add pill styles to index.css**

Replace `src/index.css` with:

```css
*, *::before, *::after { box-sizing: border-box; margin: 0; padding: 0; }

html, body, #root {
  width: 100%;
  height: 100%;
  background: transparent;
  overflow: hidden;
  font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
  color: #ccd6f6;
  user-select: none;
}

/* ── Pill ── */
.pill {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 28px;
  padding: 0 14px;
  background: rgba(10, 10, 28, 0.96);
  border-radius: 14px;
  border: 1px solid rgba(100, 200, 255, 0.2);
  box-shadow: 0 4px 20px rgba(0, 0, 0, 0.5);
  cursor: pointer;
  white-space: nowrap;
}
.pill:hover { border-color: rgba(100, 200, 255, 0.35); }

.pill-dots { display: flex; gap: 5px; align-items: center; }

.status-dot {
  width: 7px; height: 7px;
  border-radius: 50%;
  flex-shrink: 0;
}
.status-dot[style*="fbbf24"],
.status-dot[style*="a78bfa"] {
  animation: dot-pulse 1.5s ease-in-out infinite;
}
@keyframes dot-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.45; }
}

.pill-sep {
  width: 1px; height: 14px;
  background: rgba(100, 200, 255, 0.15);
}

.pill-count {
  font-size: 10px;
  font-family: monospace;
}

.pill-urgent {
  background: #fbbf24;
  color: #0a0a1c;
  border-radius: 8px;
  font-size: 9px;
  font-weight: 700;
  padding: 1px 5px;
  min-width: 16px;
  text-align: center;
}

/* ── Panel ── */
.panel {
  width: 100%;
  background: rgba(10, 10, 28, 0.98);
  border-radius: 14px;
  border: 1px solid rgba(100, 200, 255, 0.15);
  box-shadow: 0 8px 40px rgba(0, 0, 0, 0.7);
  overflow: hidden;
}

/* ── Session Row ── */
.session-row {
  display: flex;
  flex-direction: column;
  border-bottom: 1px solid rgba(100, 200, 255, 0.06);
}
.session-row:last-child { border-bottom: none; }

.session-row-header {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 14px;
  cursor: pointer;
}
.session-row-header:hover { background: rgba(100, 200, 255, 0.03); }

.session-info { flex: 1; min-width: 0; overflow: hidden; }
.session-name {
  font-size: 11px;
  font-family: monospace;
  color: #ccd6f6;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.session-sub {
  font-size: 9px;
  color: #5a6688;
  margin-top: 2px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.session-sub.warn { color: #fbbf24; font-weight: 600; }
.session-sub.ask { color: #a78bfa; font-weight: 600; }

.jump-btn {
  font-size: 10px;
  color: #5a6688;
  padding: 3px 8px;
  border: 1px solid rgba(100, 200, 255, 0.1);
  border-radius: 4px;
  background: transparent;
  cursor: pointer;
  flex-shrink: 0;
}
.jump-btn:hover { color: #64ffda; border-color: rgba(100, 200, 255, 0.3); }

/* ── Approve Block ── */
.approve-block {
  margin: 0 14px 10px 31px;
  border-left: 2px solid rgba(251, 191, 36, 0.3);
  padding-left: 10px;
}
.approve-content {
  background: rgba(251, 191, 36, 0.04);
  border: 1px solid rgba(251, 191, 36, 0.12);
  border-radius: 6px;
  padding: 8px 10px;
  margin-bottom: 8px;
}
.approve-tool-label { font-size: 9px; color: #5a6688; margin-bottom: 3px; }
.approve-file { font-size: 11px; font-family: monospace; color: #ccd6f6; }
.approve-desc {
  font-size: 10px; color: #8892b0;
  margin-top: 3px; line-height: 1.5;
  word-break: break-all;
}
.approve-actions { display: flex; gap: 6px; }
.btn-deny {
  padding: 4px 16px;
  background: rgba(248, 113, 113, 0.1);
  color: #f87171;
  border: 1px solid rgba(248, 113, 113, 0.25);
  border-radius: 5px; font-size: 10px; cursor: pointer;
}
.btn-deny:hover { background: rgba(248, 113, 113, 0.2); }
.btn-allow {
  padding: 4px 16px;
  background: rgba(74, 222, 128, 0.1);
  color: #4ade80;
  border: 1px solid rgba(74, 222, 128, 0.25);
  border-radius: 5px; font-size: 10px; cursor: pointer;
}
.btn-allow:hover { background: rgba(74, 222, 128, 0.2); }

/* ── Ask Block ── */
.ask-block {
  margin: 0 14px 10px 31px;
  border-left: 2px solid rgba(167, 139, 250, 0.3);
  padding-left: 10px;
}
.ask-question {
  font-size: 11px; color: #ccd6f6;
  margin-bottom: 8px; line-height: 1.5;
}
.ask-options { display: flex; flex-direction: column; gap: 5px; }
.ask-option {
  padding: 6px 10px;
  background: rgba(167, 139, 250, 0.06);
  border: 1px solid rgba(167, 139, 250, 0.15);
  border-radius: 5px;
  font-size: 10px; color: #ccd6f6;
  cursor: pointer; text-align: left;
}
.ask-option:hover { background: rgba(167, 139, 250, 0.14); color: #a78bfa; }

/* ── Toast ── */
.toast {
  position: fixed; bottom: 8px; left: 50%;
  transform: translateX(-50%);
  background: rgba(20, 20, 40, 0.95);
  border: 1px solid rgba(100, 200, 255, 0.2);
  border-radius: 8px;
  padding: 6px 14px;
  font-size: 11px; color: #ccd6f6;
  white-space: nowrap;
  pointer-events: none;
  animation: toast-in 0.2s ease;
}
@keyframes toast-in {
  from { opacity: 0; transform: translateX(-50%) translateY(4px); }
  to   { opacity: 1; transform: translateX(-50%) translateY(0); }
}
```

- [ ] **Step 3: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src/components/Pill.tsx src/index.css
git commit -m "feat: add Pill component and global dark theme CSS"
```

---

## Task 12: ApproveBlock + AskBlock components

**Files:**
- Create: `src/components/ApproveBlock.tsx`
- Create: `src/components/AskBlock.tsx`

- [ ] **Step 1: Write ApproveBlock.tsx**

Create `src/components/ApproveBlock.tsx`:

```tsx
import type { PendingInfo } from '../types';

interface ApproveBlockProps {
  pending: PendingInfo;
  onAllow: () => void;
  onDeny: () => void;
}

export function ApproveBlock({ pending, onAllow, onDeny }: ApproveBlockProps) {
  return (
    <div className="approve-block">
      <div className="approve-content">
        <div className="approve-tool-label">
          Tool: {pending.tool_name ?? 'Unknown'}
        </div>
        {pending.description && (
          <div className="approve-desc">{pending.description}</div>
        )}
      </div>
      <div className="approve-actions">
        <button className="btn-deny" onClick={onDeny}>Deny</button>
        <button className="btn-allow" onClick={onAllow}>Allow</button>
      </div>
    </div>
  );
}
```

- [ ] **Step 2: Write AskBlock.tsx**

Create `src/components/AskBlock.tsx`:

```tsx
import type { PendingInfo } from '../types';

interface AskBlockProps {
  pending: PendingInfo;
  onAnswer: (answer: string) => void;
}

export function AskBlock({ pending, onAnswer }: AskBlockProps) {
  return (
    <div className="ask-block">
      {pending.question && (
        <div className="ask-question">{pending.question}</div>
      )}
      <div className="ask-options">
        {pending.options.map((opt, i) => (
          <button key={i} className="ask-option" onClick={() => onAnswer(opt)}>
            {opt}
          </button>
        ))}
        {pending.options.length === 0 && (
          <button className="ask-option" onClick={() => onAnswer('ok')}>OK</button>
        )}
      </div>
    </div>
  );
}
```

- [ ] **Step 3: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src/components/ApproveBlock.tsx src/components/AskBlock.tsx
git commit -m "feat: add ApproveBlock and AskBlock inline interaction components"
```

---

## Task 13: SessionRow + SessionPanel components

**Files:**
- Create: `src/components/SessionRow.tsx`
- Create: `src/components/SessionPanel.tsx`

- [ ] **Step 1: Write SessionRow.tsx**

Create `src/components/SessionRow.tsx`:

```tsx
import type { SessionState } from '../types';
import { ApproveBlock } from './ApproveBlock';
import { AskBlock } from './AskBlock';

interface SessionRowProps {
  session: SessionState;
  onApprove: (id: string, decision: string) => void;
  onAnswer: (id: string, answer: string) => void;
  onJump: (id: string) => void;
}

function dotColor(status: SessionState['status']): string {
  switch (status) {
    case 'Running': return '#4ade80';
    case 'WaitingApprove': return '#fbbf24';
    case 'WaitingAsk': return '#a78bfa';
    case 'Idle': return '#22d3ee';
    default: return '#5a6688';
  }
}

function statusLabel(session: SessionState): { text: string; className: string } {
  switch (session.status) {
    case 'Running':
      return {
        text: session.current_tool
          ? `${session.current_tool} · ${formatElapsed(session.elapsed_secs)}`
          : `Running · ${formatElapsed(session.elapsed_secs)}`,
        className: '',
      };
    case 'WaitingApprove':
      return { text: '⚡ Permission Request', className: 'warn' };
    case 'WaitingAsk':
      return { text: '? Asking', className: 'ask' };
    case 'Idle':
      return { text: `Idle · ${formatElapsed(session.elapsed_secs)}`, className: '' };
    default:
      return { text: 'Unknown', className: '' };
  }
}

function formatElapsed(secs: number): string {
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}m ${s.toString().padStart(2, '0')}s`;
}

export function SessionRow({ session, onApprove, onAnswer, onJump }: SessionRowProps) {
  const { text, className } = statusLabel(session);
  const color = dotColor(session.status);

  return (
    <div className="session-row">
      <div className="session-row-header">
        <span className="status-dot" style={{ background: color, flexShrink: 0, marginTop: 1 }} />
        <div className="session-info">
          <div className="session-name" title={session.cwd}>
            {session.name} · {session.cwd.split(/[\\/]/).slice(-2, -1)[0] ?? ''}
          </div>
          <div className={`session-sub${className ? ` ${className}` : ''}`}>{text}</div>
        </div>
        <button
          className="jump-btn"
          onClick={(e) => { e.stopPropagation(); onJump(session.session_id); }}
        >
          Jump →
        </button>
      </div>

      {session.status === 'WaitingApprove' && session.pending?.kind === 'approve' && (
        <ApproveBlock
          pending={session.pending}
          onAllow={() => onApprove(session.session_id, 'allow')}
          onDeny={() => onApprove(session.session_id, 'deny')}
        />
      )}

      {session.status === 'WaitingAsk' && session.pending?.kind === 'ask' && (
        <AskBlock
          pending={session.pending}
          onAnswer={(answer) => onAnswer(session.session_id, answer)}
        />
      )}
    </div>
  );
}
```

- [ ] **Step 2: Write SessionPanel.tsx**

Create `src/components/SessionPanel.tsx`:

```tsx
import type { SessionState } from '../types';
import { SessionRow } from './SessionRow';

interface SessionPanelProps {
  sessions: SessionState[];
  onApprove: (id: string, decision: string) => void;
  onAnswer: (id: string, answer: string) => void;
  onJump: (id: string) => void;
}

export function SessionPanel({ sessions, onApprove, onAnswer, onJump }: SessionPanelProps) {
  // Sort: WaitingApprove first, then WaitingAsk, then Running, then Idle
  const sorted = [...sessions].sort((a, b) => {
    const priority = { WaitingApprove: 0, WaitingAsk: 1, Running: 2, Idle: 3 };
    return (priority[a.status] ?? 4) - (priority[b.status] ?? 4);
  });

  if (sorted.length === 0) {
    return (
      <div className="panel" style={{ padding: '12px 14px' }}>
        <div style={{ color: '#5a6688', fontSize: 11, textAlign: 'center' }}>
          No active Claude Code sessions
        </div>
      </div>
    );
  }

  return (
    <div className="panel">
      {sorted.map(session => (
        <SessionRow
          key={session.session_id}
          session={session}
          onApprove={onApprove}
          onAnswer={onAnswer}
          onJump={onJump}
        />
      ))}
    </div>
  );
}
```

- [ ] **Step 3: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src/components/SessionRow.tsx src/components/SessionPanel.tsx
git commit -m "feat: add SessionRow and SessionPanel with inline approve/ask blocks"
```

---

## Task 14: App root — expand/collapse + toast

**Files:**
- Modify: `src/App.tsx`
- Modify: `src/main.tsx`

- [ ] **Step 1: Write App.tsx**

Replace `src/App.tsx`:

```tsx
import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { Pill } from './components/Pill';
import { SessionPanel } from './components/SessionPanel';
import { useSessions } from './hooks/useSessions';

const PILL_W = 200;
const PILL_H = 36;
const PANEL_W = 460;
const ROW_H = 52;  // approx height per session row (no pending)
const APPROVE_H = 110; // extra height for approve block
const ASK_H = 120;    // extra height per ask block

function calcPanelHeight(sessions: ReturnType<typeof useSessions>['sessions']): number {
  let h = 0;
  for (const s of sessions) {
    h += ROW_H;
    if (s.status === 'WaitingApprove') h += APPROVE_H;
    if (s.status === 'WaitingAsk') h += ASK_H + (s.pending?.options.length ?? 0) * 32;
  }
  return Math.max(h, 52); // at least one row height
}

export default function App() {
  const { sessions, respondToHook, jumpToSession, resizeWindow } = useSessions();
  const [expanded, setExpanded] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const collapseTimer = useRef<number | null>(null);

  // Listen for hooks-configured event
  useEffect(() => {
    const unlistenPromise = listen('hooks-configured', () => {
      showToast('Hooks configured. Restart Claude Code sessions.');
    });
    return () => { unlistenPromise.then(fn => fn()); };
  }, []);

  // Auto-expand when there are pending sessions
  useEffect(() => {
    const hasPending = sessions.some(
      s => s.status === 'WaitingApprove' || s.status === 'WaitingAsk'
    );
    if (hasPending && !expanded) {
      expand();
    }
  }, [sessions]);

  const expand = useCallback(() => {
    if (collapseTimer.current) {
      clearTimeout(collapseTimer.current);
      collapseTimer.current = null;
    }
    setExpanded(true);
    const h = calcPanelHeight(sessions);
    resizeWindow(PANEL_W, h).catch(console.error);
  }, [sessions, resizeWindow]);

  const scheduleCollapse = useCallback(() => {
    // Don't collapse if there are pending actions
    const hasPending = sessions.some(
      s => s.status === 'WaitingApprove' || s.status === 'WaitingAsk'
    );
    if (hasPending) return;

    collapseTimer.current = window.setTimeout(() => {
      setExpanded(false);
      resizeWindow(PILL_W, PILL_H).catch(console.error);
    }, 400);
  }, [sessions, resizeWindow]);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 4000);
  };

  const handleApprove = async (session_id: string, decision: string) => {
    await respondToHook(session_id, decision).catch(console.error);
  };

  const handleAnswer = async (session_id: string, answer: string) => {
    await respondToHook(session_id, answer).catch(console.error);
  };

  const handleJump = async (session_id: string) => {
    await jumpToSession(session_id).catch((e) => showToast(`Jump failed: ${e}`));
  };

  return (
    <div
      style={{ width: '100%', height: '100%', display: 'flex', flexDirection: 'column' }}
      onMouseEnter={expand}
      onMouseLeave={scheduleCollapse}
    >
      {!expanded ? (
        <Pill sessions={sessions} onExpand={expand} />
      ) : (
        <SessionPanel
          sessions={sessions}
          onApprove={handleApprove}
          onAnswer={handleAnswer}
          onJump={handleJump}
        />
      )}
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
```

- [ ] **Step 2: Update main.tsx**

Replace `src/main.tsx`:

```tsx
import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import './index.css';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
```

- [ ] **Step 3: Commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add src/App.tsx src/main.tsx
git commit -m "feat: add App root with expand/collapse, toast, and auto-expand on pending sessions"
```

---

## Task 15: Full build + manual integration test

**Files:**
- No new files — this task verifies everything works end-to-end.

- [ ] **Step 1: Build release binary**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
cargo tauri build 2>&1 | tail -30
```

Expected: `Finished` and a `.exe` in `src-tauri/target/release/`. No compile errors.

- [ ] **Step 2: Run dev mode**

```bash
cargo tauri dev
```

Expected:
- A small pill appears at top-center of screen.
- No terminal errors in console.

- [ ] **Step 3: Verify session discovery**

Open a new terminal, start a Claude Code session:
```bash
cd C:/some/project
claude
```

Expected within 5 seconds: pill updates to show the session (green dot, "1 session").

- [ ] **Step 4: Verify expand/collapse**

Hover over pill.
Expected: panel expands with the session row visible and a "Jump →" button.
Move mouse away.
Expected: panel collapses back to pill after ~400ms.

- [ ] **Step 5: Verify hooks were written to settings.json**

```bash
cat C:/Users/Administrator/.claude/settings.json
```

Expected: `"PermissionRequest"`, `"SessionStart"`, etc. entries pointing to `http://localhost:987X/hooks`.

- [ ] **Step 6: Test approve flow**

In the Claude Code session, trigger a permission request (run in default mode so permissions are asked):
```
/mode default
```
Then ask Claude to edit a file. Expected:
- Panel auto-expands.
- Session row shows yellow dot + "⚡ Permission Request".
- ApproveBlock shows tool name + description.
- Clicking **Allow** resumes Claude Code.
- Clicking **Deny** blocks it.

- [ ] **Step 7: Test ask flow**

In Claude Code session, ask Claude a question with options via `AskUserQuestion`. Expected:
- Panel auto-expands.
- Session row shows purple dot + "? Asking".
- AskBlock shows question + option buttons.
- Clicking an option sends the answer back.

- [ ] **Step 8: Test Jump**

Click "Jump →" on an active session.
Expected: the terminal window with that session becomes focused.
If no window found: toast "Jump failed: No terminal window found for pid NNN" appears.

- [ ] **Step 9: Final commit**

```bash
cd C:/Users/Administrator/Desktop/fun/vibeisland
git add -A
git commit -m "chore: complete VibeIsland Windows v1 implementation"
```

---

## Known Implementation Notes

1. **AskUserQuestion response format:** The exact JSON field for passing an answer back via `PreToolUse` hook response (`hookSpecificOutput.answer` vs. another field) must be verified by testing with a live Claude Code session. If the response format doesn't work as specified, check Claude Code's hook documentation or inspect the raw HTTP exchange with a proxy.

2. **Jump to VS Code terminal:** VS Code spawns multiple `Code.exe` processes. The ancestor walk approach will find the main VS Code window, not the terminal pane. For now this is acceptable (focuses VS Code, user can click into the terminal). A future improvement could use VS Code's extension API.

3. **Window resize flickering:** On first expand, there may be a brief visual glitch as the window resizes. This can be mitigated by pre-rendering the panel off-screen and measuring its height before resize.
