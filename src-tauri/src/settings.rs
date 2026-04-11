use std::path::PathBuf;
use serde_json::{json, Value};

fn claude_settings_path() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".claude").join("settings.json")
}

/// Build the hook rule object for a given event, port, and optional matcher.
/// Claude Code hook format: each array item is a rule with a nested "hooks" array.
fn hook_entry(url: &str, matcher: Option<&str>) -> Value {
    let mut rule = json!({
        "hooks": [{ "type": "http", "url": url, "timeout": 120 }]
    });
    if let Some(m) = matcher {
        rule["matcher"] = json!(m);
    }
    rule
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

    // (event, matcher) — None means no matcher (fire for all)
    let events: &[(&str, Option<&str>)] = &[
        ("SessionStart",        None),
        ("SessionEnd",          None),
        ("UserPromptSubmit",    None),
        ("PreToolUse",          None),
        ("PostToolUse",         None),
        ("PostToolUseFailure",  None),
        ("Stop",                None),
        ("StopFailure",         None),
        ("PermissionRequest",   None),
        ("Notification",        Some("idle_prompt")),
    ];

    for (event, matcher) in events {
        let entry = hooks.entry(*event).or_insert_with(|| json!([]));
        if !entry.is_array() {
            *entry = json!([]);
        }
        let arr = entry.as_array_mut().expect("entry is always an array here");

        // Our entry is present if an existing rule has our URL AND the same matcher.
        let already_present = arr.iter().any(|rule| {
            let url_ok = rule.get("hooks")
                .and_then(|h| h.as_array())
                .map_or(false, |actions| {
                    actions.iter().any(|a| {
                        a.get("url").and_then(|u| u.as_str()) == Some(url.as_str())
                    })
                });
            let matcher_ok = match matcher {
                None    => rule.get("matcher").is_none(),
                Some(m) => rule.get("matcher").and_then(|v| v.as_str()) == Some(*m),
            };
            url_ok && matcher_ok
        });

        if !already_present {
            arr.push(hook_entry(&url, *matcher));
        }
    }
}

/// Read the port we previously wrote into settings.json.
/// Scans all hook arrays for our `http://localhost:{port}/hooks` pattern.
pub fn read_configured_port() -> Option<u16> {
    let path = claude_settings_path();
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    let settings: Value = serde_json::from_str(&content).ok()?;

    let hooks_obj = settings.get("hooks")?.as_object()?;
    for arr in hooks_obj.values() {
        if let Some(entries) = arr.as_array() {
            for rule in entries {
                if let Some(actions) = rule.get("hooks").and_then(|h| h.as_array()) {
                    for action in actions {
                        if let Some(url) = action.get("url").and_then(|u| u.as_str()) {
                            if let Some(rest) = url.strip_prefix("http://localhost:") {
                                if let Some(port_str) = rest.strip_suffix("/hooks") {
                                    if let Ok(port) = port_str.parse::<u16>() {
                                        return Some(port);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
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

/// Check if a URL belongs to VibeIsland (http://localhost:{port}/hooks).
fn is_vibe_hook_url(url: &str) -> bool {
    if let Some(rest) = url.strip_prefix("http://localhost:") {
        if let Some(port_str) = rest.strip_suffix("/hooks") {
            return port_str.parse::<u16>().is_ok();
        }
    }
    false
}

/// Remove all VibeIsland hook entries from settings.json.
/// Matches any localhost port so stale entries from old ports are also cleaned up.
pub fn remove_hooks() -> Result<(), String> {
    let path = claude_settings_path();
    if !path.exists() {
        return Ok(());
    }
    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("read: {e}"))?;
    let mut settings: Value = serde_json::from_str(&content)
        .map_err(|e| format!("parse: {e}"))?;

    let mut changed = false;
    if let Some(hooks) = settings.get_mut("hooks").and_then(|h| h.as_object_mut()) {
        for arr in hooks.values_mut() {
            if let Some(entries) = arr.as_array_mut() {
                let before = entries.len();
                entries.retain(|rule| {
                    !rule.get("hooks")
                        .and_then(|h| h.as_array())
                        .map_or(false, |actions| {
                            actions.iter().any(|a| {
                                a.get("url")
                                    .and_then(|u| u.as_str())
                                    .map_or(false, is_vibe_hook_url)
                            })
                        })
                });
                if entries.len() != before {
                    changed = true;
                }
            }
        }
    }

    if !changed {
        return Ok(());
    }

    let json_str = serde_json::to_string_pretty(&settings)
        .map_err(|e| format!("serialize: {e}"))?;
    std::fs::write(&path, json_str)
        .map_err(|e| format!("write: {e}"))?;
    eprintln!("[settings] Removed VibeIsland hooks from settings.json");
    Ok(())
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
                entries.retain(|rule| {
                    // Remove rules whose nested hooks array contains our old URL
                    !rule.get("hooks")
                        .and_then(|h| h.as_array())
                        .map_or(false, |actions| {
                            actions.iter().any(|a| {
                                a.get("url").and_then(|u| u.as_str()) == Some(old_url.as_str())
                            })
                        })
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
        // All 10 events registered
        assert_eq!(hooks.len(), 10);
        assert!(hooks.contains_key("Stop"));
        assert!(hooks.contains_key("PermissionRequest"));
        assert!(hooks.contains_key("Notification"));
        // Stop has no matcher
        let stop = hooks["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 1);
        assert_eq!(stop[0]["hooks"][0]["url"].as_str().unwrap(), "http://localhost:9876/hooks");
        assert!(stop[0].get("matcher").is_none());
        // Notification has idle_prompt matcher
        let notif = hooks["Notification"].as_array().unwrap();
        assert_eq!(notif.len(), 1);
        assert_eq!(notif[0]["matcher"].as_str().unwrap(), "idle_prompt");
        assert_eq!(notif[0]["hooks"][0]["url"].as_str().unwrap(), "http://localhost:9876/hooks");
    }

    #[test]
    fn merge_hooks_does_not_duplicate() {
        let mut settings = json!({});
        merge_hooks(&mut settings, 9876);
        merge_hooks(&mut settings, 9876); // second call
        // Each event still has exactly one of our entries
        let stop = settings["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 1);
        let notif = settings["hooks"]["Notification"].as_array().unwrap();
        assert_eq!(notif.len(), 1);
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
        // Our entry has the nested hooks format
        let our_url = stop_entries[1]["hooks"][0]["url"].as_str().unwrap();
        assert_eq!(our_url, "http://localhost:9876/hooks");
    }

    #[test]
    fn merge_hooks_preserves_other_settings() {
        let mut settings = json!({ "model": "claude-opus", "theme": "dark" });
        merge_hooks(&mut settings, 9876);
        assert_eq!(settings["model"].as_str().unwrap(), "claude-opus");
        assert_eq!(settings["theme"].as_str().unwrap(), "dark");
    }

    #[test]
    fn remove_hooks_clears_vibe_entries() {
        // Start with our hooks written, plus an unrelated hook
        let mut settings = json!({
            "hooks": {
                "Stop": [{ "type": "command", "command": "notify.exe" }]
            }
        });
        merge_hooks(&mut settings, 9876);
        // Confirm our entry is there
        let stop = settings["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);

        // Now simulate remove_hooks inline (can't call the file-based fn in unit test)
        if let Some(hooks) = settings.get_mut("hooks").and_then(|h| h.as_object_mut()) {
            for arr in hooks.values_mut() {
                if let Some(entries) = arr.as_array_mut() {
                    entries.retain(|rule| {
                        !rule.get("hooks")
                            .and_then(|h| h.as_array())
                            .map_or(false, |actions| {
                                actions.iter().any(|a| {
                                    a.get("url")
                                        .and_then(|u| u.as_str())
                                        .map_or(false, is_vibe_hook_url)
                                })
                            })
                    });
                }
            }
        }

        // Our entry is gone, unrelated entry preserved
        let stop = settings["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 1);
        assert_eq!(stop[0]["type"].as_str().unwrap(), "command");
        // Other events (e.g., SessionStart) had only our entry — now empty
        let session_start = settings["hooks"]["SessionStart"].as_array().unwrap();
        assert_eq!(session_start.len(), 0);
    }

    #[test]
    fn is_vibe_hook_url_matches_correctly() {
        assert!(is_vibe_hook_url("http://localhost:9876/hooks"));
        assert!(is_vibe_hook_url("http://localhost:9885/hooks"));
        assert!(!is_vibe_hook_url("http://localhost:9876/other"));
        assert!(!is_vibe_hook_url("https://localhost:9876/hooks"));
        assert!(!is_vibe_hook_url("http://example.com:9876/hooks"));
        assert!(!is_vibe_hook_url("http://localhost:notaport/hooks"));
    }
}
