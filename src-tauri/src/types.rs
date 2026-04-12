use serde::{Deserialize, Serialize};

/// Terminal type where the session is running.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum TerminalType {
    WindowsTerminal,
    VSCode,
    Cursor,
    GitBash,    // mintty.exe (Git Bash / MSYS2)
    Standalone, // standalone pwsh / cmd via conhost
    Other,
}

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
    pub question: Option<String>,  // for Ask (first question text, for simple display)
    pub options: Vec<String>,      // for Ask (first question option labels, for simple display)
    /// Raw permission_suggestions from Claude Code (PermissionRequest only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestions: Option<Vec<serde_json::Value>>,
    /// Raw tool_input.questions array (AskUserQuestion only) for interactive rendering.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions_payload: Option<Vec<serde_json::Value>>,
    /// Original tool_input for reconstructing updatedInput response (not sent to frontend).
    #[serde(skip)]
    pub raw_tool_input: Option<serde_json::Value>,
}

/// Full session state, serialized to frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub session_id: String,
    pub pid: u32,
    pub cwd: String,
    pub name: String,          // last path component of cwd
    pub tab_title: Option<String>, // WT tab title set at SessionStart (used for jump)
    pub terminal_type: TerminalType, // Source terminal (WT, VSCode, etc.)
    pub host_pid: Option<u32>, // PID of the host process (code.exe / wt.exe / mintty.exe)
    pub openconsole_pid: Option<u32>, // PID of OpenConsole.exe bridge (WT only, for tab index lookup)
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
    pub name: Option<String>, // Session name (may differ from cwd-derived name)
    pub terminal_type: Option<String>, // TERM_PROGRAM from hook (vscode, wt, etc.)
    // Fields written by VibeIsland at SessionStart time (camelCase for JSON)
    #[serde(default, rename = "vibeHostPid")]
    pub vibe_host_pid: Option<u32>,
    #[serde(default, rename = "vibeOpenconsolePid")]
    pub vibe_openconsole_pid: Option<u32>,
}

/// Hook payload from Claude Code HTTP POST.
/// Claude Code sends snake_case field names — no rename needed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookPayload {
    pub session_id: String,
    pub hook_event_name: String,
    pub cwd: Option<String>,
    pub tool_name: Option<String>,
    pub tool_input: Option<serde_json::Value>,
    pub tool_response: Option<serde_json::Value>,
    /// Present on Stop / StopFailure
    pub stop_reason: Option<String>,
    /// Present on PermissionRequest — suggested permission changes for the user to pick.
    pub permission_suggestions: Option<Vec<serde_json::Value>>,
}

/// What the user decided for a blocking hook.
#[derive(Debug, Clone)]
pub enum HookDecision {
    Allow,
    Deny,
    /// Allow and echo back selected permission_suggestions as updatedPermissions.
    AllowWithPermissions(Vec<serde_json::Value>),
    /// Allow and return a modified tool_input (for AskUserQuestion answers).
    AllowWithInput(serde_json::Value),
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
            "session_id": "s1",
            "hook_event_name": "SessionStart",
            "cwd": "C:\\test"
        }"#;
        let p: HookPayload = serde_json::from_str(raw).unwrap();
        assert_eq!(p.hook_event_name, "SessionStart");
        assert!(p.tool_name.is_none());
    }
}
