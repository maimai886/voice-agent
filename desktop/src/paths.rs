//! 檔案位置：舊版的資料（記憶、對話紀錄、設定、聲音樣本）和新版共用，放在 voice-coder 資料夾。

use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
}

/// voice-coder 資料夾。VOICE_CODER_HOME 優先，不然用編譯時 desktop/ 的上一層。
pub fn root() -> PathBuf {
    if let Some(p) = std::env::var_os("VOICE_CODER_HOME") {
        return PathBuf::from(p);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

pub fn desktop() -> PathBuf {
    root().join("desktop")
}

pub fn models() -> PathBuf {
    std::env::var_os("VOICE_CODER_MODELS").map(PathBuf::from).unwrap_or_else(|| desktop().join("models"))
}

pub fn logs() -> PathBuf {
    std::env::var_os("VOICE_CODER_LOGS").map(PathBuf::from).unwrap_or_else(|| root().join("logs"))
}

pub fn settings_file() -> PathBuf {
    std::env::var_os("VOICE_CODER_SETTINGS").map(PathBuf::from).unwrap_or_else(|| root().join("settings.json"))
}

pub fn memory_file() -> PathBuf {
    std::env::var_os("VOICE_CODER_MEMORY").map(PathBuf::from).unwrap_or_else(|| root().join("brain_memory.md"))
}

pub fn history_dir() -> PathBuf {
    std::env::var_os("VOICE_CODER_HISTORY_DIR").map(PathBuf::from).unwrap_or_else(|| logs().join("對話紀錄"))
}
