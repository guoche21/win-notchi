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

    // Ensure "hooks" is an object, overwriting non-object values (e.g. null, string)
    if !settings.get("hooks").map_or(false, |h| h.is_object()) {
        settings["hooks"] = json!({});
    }
    let hooks = settings["hooks"].as_object_mut().expect("hooks is always an object here");

    let events = [
        "SessionStart", "SessionEnd", "PreToolUse", "PostToolUse",
        "Stop", "PermissionRequest", "Notification",
    ];

    for event in &events {
        let entry = hooks.entry(*event).or_insert_with(|| json!([]));
        // If existing entry is not an array (malformed), replace it with a fresh array
        if !entry.is_array() {
            *entry = json!([]);
        }
        let arr = entry.as_array_mut().expect("entry is always an array here");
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
