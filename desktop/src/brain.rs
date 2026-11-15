//! 大腦：一個常駐的 Claude（claude -p 串流模式），判斷每句話要做什麼。從 brain.py 移植，提示詞一字不改。
//! 對話太長時自己整理成摘要、重開一個新的；長期記憶存在 brain_memory.md（和舊版同一個檔）。

use crate::memory::Memory;
use fancy_regex::Regex;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const SYSTEM: &str = include_str!("prompts/brain_system.txt");
const TIMEOUT: f64 = 8.0;
const MAX_TURNS: u32 = 40;
pub const ACTIONS: [&str; 12] =
    ["send", "open_project", "new_project", "open_app", "computer", "off", "reply", "stop", "interrupt", "remember", "forget", "new_chat"];

static JSON_OBJ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{[^{}]*\}").unwrap());

/// 從大腦的回覆挑出最後一個看得懂的 JSON（它偶爾先回一個再更正）；都不對回 None。
pub fn parse_decision(text: &str) -> Option<Map<String, Value>> {
    let mut found = None;
    for m in JSON_OBJ.find_iter(text).flatten() {
        if let Ok(Value::Object(d)) = serde_json::from_str::<Value>(m.as_str()) {
            if d.get("action").and_then(|a| a.as_str()).map_or(false, |a| ACTIONS.contains(&a)) {
                found = Some(d);
            }
        }
    }
    found
}

pub fn system_for_platform() -> String {
    if cfg!(windows) {
        SYSTEM.replace("在 Mac 前", "在 Windows 電腦前").replace("要操作 Mac", "要操作電腦")
    } else {
        SYSTEM.to_string()
    }
}

/// 中控用到的大腦功能；測試時換成假的。
pub trait BrainApi: Send + Sync {
    fn decide(&self, heard: &str, context: &str) -> Option<Map<String, Value>>;
    fn summarize(&self, reply: &str) -> Option<String>;
    fn remember(&self, note: &str);
    fn forget(&self, keyword: &str) -> Vec<String>;
    fn new_chat(&self);
    fn compact_now(&self);
    fn clear_memory(&self);
    fn set_model(&self, model: &str);
    fn model(&self) -> String;
    fn notes_count(&self) -> usize;
    fn memory_path(&self) -> std::path::PathBuf;
    fn warm_up(&self);
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Option<String>>,
}

struct State {
    proc: Option<Proc>,
    turns: u32,
}

pub struct Brain {
    projects_fn: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    state: Mutex<State>,
    pub memory: Memory,
    model: Mutex<String>,
}

impl Brain {
    pub fn new(projects_fn: Box<dyn Fn() -> Vec<String> + Send + Sync>) -> Arc<Self> {
        let model = std::env::var("VOICE_CODER_BRAIN_MODEL").unwrap_or_else(|_| "haiku".into());
        Arc::new(Brain { projects_fn, state: Mutex::new(State { proc: None, turns: 0 }), memory: Memory::new(crate::paths::memory_file()), model: Mutex::new(model) })
    }

    fn start(&self, st: &mut State) -> bool {
        let mut system = format!("{}\n專案清單：{}", system_for_platform(), (self.projects_fn)().join("、"));
        let mem = self.memory.as_prompt();
        if !mem.is_empty() {
            system += &format!("\n\n{mem}");
        }
        let Some(argv) = crate::claude_cli::argv() else {
            println!("大腦啟動失敗：找不到 claude 指令");
            return false;
        };
        let model = self.model.lock().unwrap().clone();
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..])
            .args(["-p", "--model", &model, "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--tools", "",
                   "--system-prompt", &system, "--setting-sources", "", "--no-session-persistence"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .current_dir(crate::paths::home())
            .env("VOICE_CODER_ASSISTANT", "1");
        let mut child = match crate::assistant::no_window(&mut c).spawn() {
            Ok(ch) => ch,
            Err(e) => {
                println!("大腦啟動失敗：{e}");
                return false;
            }
        };
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(ev) = serde_json::from_str::<Value>(&line) else { continue };
                if ev.get("type").and_then(|t| t.as_str()) == Some("assistant") {
                    let text: String = ev["message"]["content"]
                        .as_array()
                        .map(|blocks| {
                            blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("")
                        })
                        .unwrap_or_default();
                    if !text.is_empty() && tx.send(Some(text)).is_err() {
                        return;
                    }
                }
            }
            let _ = tx.send(None);
        });
        st.proc = Some(Proc { child, stdin, rx });
        st.turns = 0;
        true
    }

    fn ask(&self, st: &mut State, text: &str, timeout: f64) -> Option<String> {
        let alive = st.proc.as_mut().map_or(false, |p| matches!(p.child.try_wait(), Ok(None)));
        if !alive && !self.start(st) {
            return None;
        }
        let p = st.proc.as_mut()?;
        while p.rx.try_recv().is_ok() {} // 丟掉上一句逾時後才到的回覆
        let msg = json!({"type": "user", "message": {"role": "user", "content": text}});
        if writeln!(p.stdin, "{msg}").and_then(|_| p.stdin.flush()).is_err() {
            return None;
        }
        st.turns += 1;
        match p.rx.recv_timeout(Duration::from_secs_f64(timeout)) {
            Ok(v) => v,
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    fn compact(&self, st: &mut State) {
        let s = self.ask(st, "把到目前為止的對話整理成 5 行以內的摘要：使用者在做哪個專案、做到哪、偏好。只回摘要，不要 JSON。", 20.0);
        if let Some(s) = s {
            self.memory.set_summary(&crate::util::chars(&s, 800));
        }
        Self::close(st);
    }

    fn close(st: &mut State) {
        if let Some(mut p) = st.proc.take() {
            drop(p.stdin);
            let _ = p.child.kill();
            let _ = p.child.wait();
        }
    }
}

impl BrainApi for Arc<Brain> {
    fn decide(&self, heard: &str, context: &str) -> Option<Map<String, Value>> {
        let mut st = self.state.lock().unwrap();
        let t = Instant::now();
        let q = if context.is_empty() { format!("使用者說：{heard}") } else { format!("{context}\n使用者說：{heard}") };
        let reply = self.ask(&mut st, &q, TIMEOUT);
        let d = reply.as_deref().and_then(parse_decision);
        println!("大腦 {:.1} 秒：{:?}", t.elapsed().as_secs_f64(), reply);
        if st.turns >= MAX_TURNS {
            let me = self.clone();
            std::thread::spawn(move || {
                let mut st = me.state.lock().unwrap();
                me.compact(&mut st);
            });
        }
        d
    }

    fn summarize(&self, reply: &str) -> Option<String> {
        if reply.chars().count() < 60 {
            return None;
        }
        let mut st = self.state.lock().unwrap();
        let t = Instant::now();
        let s = self.ask(
            &mut st,
            &format!("Claude Code 剛回覆了下面這段。用繁體中文整理成最多兩句、像系統提示的重點念給使用者聽（做了什麼、結果、需不需要使用者決定），不要念程式碼和路徑。只回那兩句，不要 JSON。\n\n{}", crate::util::chars(reply, 6000)),
            15.0,
        );
        println!("大腦整理重點 {:.1} 秒：{:?}", t.elapsed().as_secs_f64(), s);
        s.filter(|s| !s.trim_start().starts_with('{')).map(|s| s.trim().to_string())
    }

    fn remember(&self, note: &str) {
        self.memory.remember(note);
        Brain::close(&mut self.state.lock().unwrap());
    }

    fn forget(&self, keyword: &str) -> Vec<String> {
        let gone = self.memory.forget(keyword);
        Brain::close(&mut self.state.lock().unwrap());
        gone
    }

    fn new_chat(&self) {
        let mut st = self.state.lock().unwrap();
        if st.proc.is_some() && st.turns > 0 {
            self.compact(&mut st);
        }
        Brain::close(&mut st);
    }

    fn compact_now(&self) {
        let mut st = self.state.lock().unwrap();
        if st.proc.is_some() && st.turns > 0 {
            self.compact(&mut st);
        }
    }

    fn clear_memory(&self) {
        let mut st = self.state.lock().unwrap();
        self.memory.clear();
        Brain::close(&mut st);
    }

    fn set_model(&self, model: &str) {
        let mut st = self.state.lock().unwrap();
        *self.model.lock().unwrap() = model.to_string();
        Brain::close(&mut st);
    }

    fn model(&self) -> String {
        self.model.lock().unwrap().clone()
    }

    fn notes_count(&self) -> usize {
        self.memory.notes().len()
    }

    fn memory_path(&self) -> std::path::PathBuf {
        self.memory.path.clone()
    }

    fn warm_up(&self) {
        let mut st = self.state.lock().unwrap();
        self.ask(&mut st, "（啟動測試，回 {\"action\": \"reply\", \"say\": \"在。\"}）", 30.0);
    }
}

impl Drop for Brain {
    fn drop(&mut self) {
        if let Ok(mut st) = self.state.lock() {
            Brain::close(&mut st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_picks_last_valid() {
        let d = parse_decision(r#"{"action": "send", "text": "a"} 更正：{"action": "reply", "say": "在。"}"#).unwrap();
        assert_eq!(d["action"], "reply");
        assert!(parse_decision(r#"{"action": "dance"}"#).is_none());
        assert!(parse_decision("沒有 JSON").is_none());
    }

    #[test]
    fn prompt_is_same_as_python() {
        assert!(SYSTEM.starts_with("你是 voice-coder 的大腦。"));
        assert!(SYSTEM.contains("\"new_chat\"：要你開新對話"));
    }
}
