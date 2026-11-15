//! Claude Code 的 hook（voice-agent --hook）。做的事和舊版 hooks/hook.py 一樣：
//! 把 Stop（回完）和 PermissionRequest（要批准、選擇題）交給背景的 voice-agent。
//! Mac 照用舊版的 hook.py（~/.claude/settings.json 不用改）；Windows 用這個，因為 hook.py 找終端機分頁要用 ps，Windows 沒有。
//! 背景程式沒開或語音模式關著就馬上結束、不印東西，Claude Code 照常運作。

use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;

fn post(base: &str, path: &str, payload: &Value, timeout: f64) -> Option<Value> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs_f64(timeout))).build().into();
    let t = agent.post(&format!("{base}{path}")).header("Content-Type", "application/json").send(payload.to_string().as_bytes()).ok()?.into_body().read_to_string().ok()?;
    serde_json::from_str(if t.is_empty() { "{}" } else { &t }).ok()
}

/// claude 所在的終端機：Mac 是 /dev/ttysXXX；Windows 是裝著主控台的視窗（hwnd:數字）。
pub fn find_tty() -> Option<String> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::GetConsoleWindow;
        use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOTOWNER};
        let h = GetConsoleWindow();
        if h.0.is_null() {
            return None;
        }
        // Windows Terminal 的主控台視窗是隱藏的，它的擁有者才是看得到的終端機視窗
        let owner = GetAncestor(h, GA_ROOTOWNER);
        let w = if owner.0.is_null() { h } else { owner };
        return Some(format!("hwnd:{}", w.0 as isize));
    }
    #[cfg(not(windows))]
    {
        let mut pid = std::os::unix::process::parent_id();
        for _ in 0..6 {
            let out = std::process::Command::new("ps").args(["-o", "tty=,ppid=", "-p", &pid.to_string()]).output().ok()?;
            let s = String::from_utf8_lossy(&out.stdout).to_string();
            let parts: Vec<&str> = s.split_whitespace().collect();
            if parts.len() < 2 {
                return None;
            }
            if parts[0] != "??" && parts[0] != "-" {
                return Some(format!("/dev/{}", parts[0]));
            }
            pid = parts[1].parse().ok()?;
        }
        None
    }
}

/// 處理一次 hook：讀標準輸入的 JSON，需要的話印出要給 Claude Code 的答案。
pub fn run() {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let Ok(data) = serde_json::from_str::<Value>(&input) else { return };
    let port = std::env::var("VOICE_CODER_PORT").unwrap_or_else(|_| "8770".into());
    let base = format!("http://127.0.0.1:{port}");
    if let Some(out) = handle(&data, &base, find_tty, std::env::var_os("VOICE_CODER_ASSISTANT").is_some()) {
        println!("{out}");
    }
}

pub fn handle(data: &Value, base: &str, tty: impl Fn() -> Option<String>, assistant: bool) -> Option<Value> {
    let event = data["hook_event_name"].as_str().unwrap_or("");
    if assistant && (event == "Stop" || event == "UserPromptSubmit") {
        return None; // 大腦和電腦助理自己的 claude：不回報
    }
    if event == "Stop" || event == "UserPromptSubmit" {
        post(base, "/activity", &json!({"session_id": data["session_id"], "cwd": data["cwd"], "event": event}), 0.3);
    }
    let (path, wait) = match event {
        "Stop" => ("/stop", 2.0),
        "PermissionRequest" => ("/permission", 115.0),
        _ => return None,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_millis(500))).build().into();
    let status: Value = serde_json::from_str(&agent.get(&format!("{base}/status")).call().ok()?.into_body().read_to_string().ok()?).ok()?;
    if status["voice_on"] != true {
        return None;
    }
    let mut payload = json!({});
    for k in ["tool_name", "tool_input", "last_assistant_message", "cwd", "session_id"] {
        payload[k] = data[k].clone();
    }
    payload["tty"] = tty().map(Value::String).unwrap_or(Value::Null);
    let out = post(base, path, &payload, wait)?;
    (out.as_object().map_or(false, |o| !o.is_empty())).then_some(out)
}

/// voice-agent --install-hooks：把這個程式登記成 Claude Code 的 hook（先備份 settings.json）。Windows 用。
pub fn install() -> Result<String, String> {
    let path = crate::paths::home().join(".claude").join("settings.json");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
    let cmd = format!("\"{exe}\" --hook");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".into());
    let backup = path.with_extension(format!("json.bak-voice-agent-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    if path.exists() {
        std::fs::copy(&path, &backup).map_err(|e| e.to_string())?;
    }
    let mut s: Value = serde_json::from_str(&text).map_err(|e| format!("settings.json 不是正確的 JSON：{e}"))?;
    let new = add_hooks(&mut s, &cmd);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, serde_json::to_string_pretty(&new).unwrap()).map_err(|e| e.to_string())?;
    Ok(format!("hook 已加進 {}（備份：{}）", path.display(), backup.display()))
}

/// 拿掉舊的 voice-coder／voice-agent hook，再加上新的。
pub fn add_hooks(s: &mut Value, cmd: &str) -> Value {
    if !s.is_object() {
        *s = json!({});
    }
    if !s["hooks"].is_object() {
        s["hooks"] = json!({});
    }
    for (event, timeout) in [("Stop", 5), ("PermissionRequest", 120), ("UserPromptSubmit", 3)] {
        let groups: Vec<Value> = s["hooks"][event]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|g| {
                !g["hooks"].as_array().map_or(false, |hs| {
                    hs.iter().any(|h| {
                        let c = h["command"].as_str().unwrap_or("");
                        c.contains("voice-coder/hooks/hook.py") || c.contains("--hook")
                    })
                })
            })
            .collect();
        let mut groups = groups;
        let hook = json!({"type": "command", "command": cmd, "timeout": timeout});
        groups.push(if event == "PermissionRequest" { json!({"matcher": "", "hooks": [hook]}) } else { json!({"hooks": [hook]}) });
        s["hooks"][event] = Value::Array(groups);
    }
    s.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_like_install_sh() {
        let mut s = json!({"model": "opus", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "\"/x/voice-coder/.venv/bin/python\" \"/x/voice-coder/hooks/hook.py\""}]}, {"hooks": [{"type": "command", "command": "other"}]}]}});
        let out = add_hooks(&mut s, "\"C:/vc/voice-agent.exe\" --hook");
        assert_eq!(out["model"], "opus");
        let stop = out["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "other");
        assert_eq!(stop[1]["hooks"][0]["command"], "\"C:/vc/voice-agent.exe\" --hook");
        assert_eq!(out["hooks"]["PermissionRequest"][0]["matcher"], "");
        assert_eq!(out["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"], 120);
        // 再裝一次不會重複
        let out2 = add_hooks(&mut out.clone(), "\"C:/vc/voice-agent.exe\" --hook");
        assert_eq!(out2["hooks"]["Stop"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn hook_quiet_when_nothing_running() {
        // 埠號 9 沒人聽：馬上結束、不回答
        let d = json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash"});
        assert!(handle(&d, "http://127.0.0.1:9", || None, false).is_none());
        let d = json!({"hook_event_name": "Stop"});
        assert!(handle(&d, "http://127.0.0.1:9", || None, true).is_none());
    }
}
