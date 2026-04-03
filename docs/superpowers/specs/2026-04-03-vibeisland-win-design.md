# VibeIsland for Windows — Design Spec

**Date:** 2026-04-03
**Status:** Approved

---

## Overview

A Windows 10/11 floating bar app that monitors and controls Claude Code agent sessions, replicating the core functionality of VibeIsland (a macOS Dynamic Island app). Since Windows has no hardware notch, a software floating pill is rendered at the top-center of the screen.

---

## Features

### Monitor
Display all active Claude Code sessions in real time. Each session shows:
- Session name (derived from `cwd` or session metadata)
- Current status: Running / Idle / Waiting
- Active tool or elapsed time
- Color-coded status dot (green = running, yellow = approve needed, purple = ask needed, gray = idle)

### Approve
When Claude Code fires a `PermissionRequest` hook event, the affected session row expands inline to show:
- Tool name (e.g., Edit, Bash, Write)
- Target file/command and a short description of the change
- **Deny** and **Allow** buttons

Clicking a button sends the decision back via the HTTP hook response. Claude Code blocks until the response is received (timeout: 120s).

### Ask
When Claude Code calls the `AskUserQuestion` tool, the `PreToolUse` hook fires (matcher: `AskUserQuestion`) with the question text and options in the payload. The affected session row expands inline to show:
- The question text
- Clickable option buttons

Clicking an option sends the answer back via the HTTP hook response body. The exact response field format (`hookSpecificOutput.answer` or similar) is to be verified against Claude Code's actual `AskUserQuestion` hook protocol during implementation. The hook timeout is 120s — if not answered in time, Claude Code falls back to terminal input.

### Jump
Clicking the **Jump →** button on any session row brings the corresponding terminal window to the foreground. Supported terminals:
- **Windows Terminal** (`WindowsTerminal.exe`) — matched by process name + `cwd`
- **VS Code Terminal** (`Code.exe`) — matched by process name + `cwd`

Implementation: enumerate top-level windows via Win32 `EnumWindows`, match by process name and working directory, then call `SetForegroundWindow` + `ShowWindow(SW_RESTORE)`.

---

## UI Design

### Collapsed State
A small pill (28px tall, ~160px wide) anchored to the top-center of the primary screen. Contains status dots (one per session with pending actions) and a session count. Always-on-top, non-activating (`WS_EX_NOACTIVATE | WS_EX_TOPMOST`).

### Expanded State
Triggered by mouse hover or click. The pill grows into a vertical session list panel. Each session occupies one row. Sessions with pending Approve or Ask actions render their inline interaction block directly below the session row — no second click required.

Panel is dismissed by moving the mouse away (with a short delay) or clicking outside.

### Visual Style
- Dark background: `rgba(10, 10, 28, 0.98)` with backdrop blur
- Border: `1px solid rgba(100, 200, 255, 0.15)`
- Border radius: 14px
- Status colors: green `#4ade80`, yellow `#fbbf24`, purple `#a78bfa`, cyan `#22d3ee`, gray `#5a6688`
- Font: system monospace for session names, sans-serif for labels
- Approve accent: amber `#fbbf24`; Ask accent: purple `#a78bfa`

---

## Architecture

### Tech Stack
- **Framework:** Tauri 2.x
- **Backend:** Rust (window management, HTTP server, session discovery, settings patching)
- **Frontend:** React + TypeScript (UI rendering inside Tauri WebView2)
- **IPC between Rust and React:** Tauri `invoke` + `emit` events

### IPC with Claude Code: HTTP Hooks

The Rust backend starts a local HTTP server on `127.0.0.1:9876` at app launch.

Claude Code is configured (via `~/.claude/settings.json`) to POST hook events to this server:

```json
{
  "hooks": {
    "SessionStart":       [{ "type": "http", "url": "http://localhost:9876/hooks", "timeout": 5 }],
    "SessionEnd":         [{ "type": "http", "url": "http://localhost:9876/hooks", "timeout": 5 }],
    "PreToolUse":         [{ "type": "http", "url": "http://localhost:9876/hooks", "timeout": 120 }],
    "PostToolUse":        [{ "type": "http", "url": "http://localhost:9876/hooks", "timeout": 5 }],
    "Stop":               [{ "type": "http", "url": "http://localhost:9876/hooks", "timeout": 5 }],
    "PermissionRequest":  [{ "type": "http", "url": "http://localhost:9876/hooks", "timeout": 120 }],
    "Notification":       [{ "type": "http", "url": "http://localhost:9876/hooks", "timeout": 30 }]
  }
}
```

The app writes these hooks into settings.json on first launch (merging with existing hooks, not replacing them).

### Hook Response Protocol

| Event | Blocking | Response |
|---|---|---|
| `PermissionRequest` | Yes | `{ "hookSpecificOutput": { "decision": { "behavior": "allow" } } }` or `"deny"` |
| `Notification` (ask) | Yes | `{ "hookSpecificOutput": { "decision": { "behavior": "allow", "answer": "<option text>" } } }` |
| `SessionStart/End`, `PreToolUse`, `PostToolUse`, `Stop` | No | `{}` (empty 200 OK) |

### Session Discovery

On startup and periodically (every 5s), scan `%USERPROFILE%\.claude\sessions\*.json`. Each file contains `{ pid, sessionId, cwd, startedAt, kind }`. Combine with live hook events to build session state:

```
SessionState {
  session_id: String,
  pid: u32,
  cwd: String,
  name: String,          // last path segment of cwd
  status: Running | Idle | WaitingApprove | WaitingAsk,
  current_tool: Option<String>,
  elapsed_secs: u64,
  pending: Option<PendingAction>,
}
```

`PendingAction` holds the raw hook payload and a one-shot channel for the response (used by the HTTP server to block until user clicks).

### Window Management (Jump)

Rust calls Win32 APIs via the `windows` crate:
1. `EnumWindows` to list all top-level windows
2. `GetWindowThreadProcessId` → `OpenProcess` → `QueryFullProcessImageName` to get the executable path
3. Match against `WindowsTerminal.exe` and `Code.exe`
4. For matching processes, check if any child window title or process environment contains the session `cwd`
5. `SetForegroundWindow` + `ShowWindow(SW_RESTORE)` to focus

---

## Data Flow

```
Claude Code session
  │  fires hook event (HTTP POST to :9876)
  ▼
Rust HTTP server
  │  parses payload, updates SessionStore
  │  emits Tauri event to frontend
  ▼
React frontend
  │  renders updated session list
  │  user clicks Allow/Deny/Option
  │  calls Tauri invoke("respond_to_hook", { session_id, decision })
  ▼
Rust resolves one-shot channel
  │  HTTP response returned to Claude Code
  ▼
Claude Code continues
```

---

## Settings Auto-Setup

On first launch, the app:
1. Reads `%USERPROFILE%\.claude\settings.json`
2. Merges the required hook entries (does not overwrite unrelated settings)
3. Writes the file back
4. Shows a one-time notification: "Hooks configured. Restart Claude Code sessions to activate."

Existing hooks (e.g., BurntToast notifications for `Stop` and `Notification`) are preserved alongside the new HTTP hooks — Claude Code runs all matchers for an event.

---

## Error Handling

- **App not running when hook fires:** Claude Code receives a connection refused error. Non-blocking hooks fail silently; blocking hooks (`PermissionRequest`) fall back to Claude Code's default terminal prompt after timeout.
- **Port 9876 in use:** Try ports 9877–9885 sequentially, write the chosen port into settings.json.
- **Session file missing:** Remove the session from state; do not crash.
- **Jump target not found:** Show a brief toast "Terminal window not found" in the panel.

---

## Out of Scope (v1)

- Support for AI tools other than Claude Code
- Sound effects
- Auto-update mechanism
- Tray icon
- Multi-monitor spanning
- Session history / logs
