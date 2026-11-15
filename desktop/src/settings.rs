//! 使用者設定，和舊版 settings.json 同一個格式（同一個檔案，切回舊版設定還在）。

use serde_json::{json, Map, Value};
use std::path::Path;

/// target：講的話送到 app、terminal 或 chat；follow：光球跟著動作移動；voice：聲音；wake：叫「Claude」喚醒；
/// brain：大腦開關；brain_model：haiku 或 sonnet；summarize：回完念重點；hotkey：快捷鍵；hold：按住說話；
/// barge：念的時候可以插話；fast_asr：快速辨識
pub fn defaults() -> Map<String, Value> {
    let hotkey = if cfg!(windows) { json!({"key": 9, "mods": (1 << 18) | (1 << 19)}) } else { json!({"key": 9, "mods": (1 << 18) | (1 << 19)}) };
    let voice = if cfg!(windows) { "zf_xiaoxiao" } else { "qwen:E" };
    let v = json!({"target": "app", "follow": true, "voice": voice, "wake": true, "brain": true, "brain_model": "haiku",
                   "summarize": true, "hotkey": hotkey, "hold": false, "barge": true, "fast_asr": true});
    v.as_object().unwrap().clone()
}

pub fn load(path: &Path) -> Map<String, Value> {
    let mut out = defaults();
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(&text) {
            for (k, v) in m {
                out.insert(k, v);
            }
        }
    }
    out
}

pub fn save(path: &Path, values: &Map<String, Value>) {
    if let Ok(text) = serde_json::to_string_pretty(values) {
        let _ = std::fs::write(path, text);
    }
}

pub fn get_bool(m: &Map<String, Value>, k: &str) -> bool {
    m.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
}

pub fn get_str(m: &Map<String, Value>, k: &str) -> String {
    m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_file_and_keeps_format() {
        let p = std::env::temp_dir().join(format!("vc-set-{}.json", std::process::id()));
        std::fs::write(&p, r#"{"target": "terminal", "hotkey": {"key": 63, "mods": 0, "modifier_only": true}}"#).unwrap();
        let m = load(&p);
        assert_eq!(get_str(&m, "target"), "terminal");
        assert!(get_bool(&m, "follow"));
        assert_eq!(m["hotkey"]["key"], 63);
        save(&p, &m);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.starts_with("{\n  \"target\": \"terminal\",\n  \"follow\": true,"));
    }
}
