//! 大腦的長期記憶，存成 markdown，格式和舊版 memory.py 一樣（同一個 brain_memory.md 兩邊都能讀）。

use std::path::PathBuf;
use std::sync::Mutex;

const NOTES: &str = "## 記住的事";
const SUMMARY: &str = "## 最近對話摘要";

pub struct Memory {
    pub path: PathBuf,
    inner: Mutex<(Vec<String>, String)>,
}

impl Memory {
    pub fn new(path: PathBuf) -> Self {
        let m = Memory { path, inner: Mutex::new((vec![], String::new())) };
        m.load();
        m
    }

    fn load(&self) {
        let Ok(text) = std::fs::read_to_string(&self.path) else { return };
        let mut g = self.inner.lock().unwrap();
        if !text.contains(NOTES) && !text.contains(SUMMARY) {
            g.1 = text.trim().to_string();
            return;
        }
        let notes = if text.contains(NOTES) {
            let after = text.splitn(2, NOTES).nth(1).unwrap_or("");
            after.splitn(2, SUMMARY).next().unwrap_or("").to_string()
        } else {
            String::new()
        };
        g.0 = notes
            .lines()
            .filter(|l| l.trim().starts_with('-'))
            .map(|l| l.trim_start().trim_start_matches('-').trim().to_string())
            .collect();
        g.1 = text.splitn(2, SUMMARY).nth(1).map(|s| s.trim().to_string()).unwrap_or_default();
    }

    fn save(&self, g: &(Vec<String>, String)) {
        let mut lines = vec!["# voice-coder 大腦的記憶".to_string(), String::new(), NOTES.to_string(), String::new()];
        lines.extend(g.0.iter().map(|n| format!("- {n}")));
        lines.extend([String::new(), SUMMARY.to_string(), String::new(), g.1.clone(), String::new()]);
        let _ = std::fs::write(&self.path, lines.join("\n"));
    }

    pub fn notes(&self) -> Vec<String> {
        self.inner.lock().unwrap().0.clone()
    }

    pub fn summary(&self) -> String {
        self.inner.lock().unwrap().1.clone()
    }

    pub fn remember(&self, note: &str) {
        let note = note.trim();
        let mut g = self.inner.lock().unwrap();
        if !note.is_empty() && !g.0.iter().any(|n| n == note) {
            g.0.push(note.to_string());
            self.save(&g);
        }
    }

    /// 刪掉包含 keyword 的記住的事，回傳刪了哪些。
    pub fn forget(&self, keyword: &str) -> Vec<String> {
        let mut g = self.inner.lock().unwrap();
        let gone: Vec<String> = g.0.iter().filter(|n| !keyword.is_empty() && n.contains(keyword)).cloned().collect();
        g.0.retain(|n| !gone.contains(n));
        self.save(&g);
        gone
    }

    pub fn set_summary(&self, s: &str) {
        let mut g = self.inner.lock().unwrap();
        g.1 = s.trim().to_string();
        self.save(&g);
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        *g = (vec![], String::new());
        self.save(&g);
    }

    pub fn as_prompt(&self) -> String {
        let g = self.inner.lock().unwrap();
        let mut parts = vec![];
        if !g.0.is_empty() {
            parts.push(format!("使用者要你記住的事：\n{}", g.0.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n")));
        }
        if !g.1.is_empty() {
            parts.push(format!("之前對話的摘要：{}", g.1));
        }
        parts.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_same_format_as_python() {
        let dir = std::env::temp_dir().join(format!("vc-mem-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("m.md");
        let m = Memory::new(p.clone());
        m.remember("我叫阿明");
        m.remember("用 pnpm");
        m.set_summary("在做 haretabi");
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(text, "# voice-coder 大腦的記憶\n\n## 記住的事\n\n- 我叫阿明\n- 用 pnpm\n\n## 最近對話摘要\n\n在做 haretabi\n");
        let m2 = Memory::new(p.clone());
        assert_eq!(m2.notes(), vec!["我叫阿明", "用 pnpm"]);
        assert_eq!(m2.forget("pnpm"), vec!["用 pnpm"]);
        assert!(m2.as_prompt().contains("- 我叫阿明"));
        std::fs::write(&p, "舊版只有摘要").unwrap();
        assert_eq!(Memory::new(p).summary(), "舊版只有摘要");
    }
}
