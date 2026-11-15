//! 光球的右鍵選單（系統原生選單，muda）。項目和舊版 menu.py 一樣；設定存回 settings.json。

use crate::controller::Controller;
use crate::hotkey::{describe, presets, stop_label};
use crate::mouth::VOICES;
use crate::settings::{get_bool, get_str, save};
use muda::{CheckMenuItem, ContextMenu, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

const STATE_NAMES: &[(&str, &str)] = &[
    ("warming", "載入中"), ("off", "待命"), ("listening", "聆聽中"), ("hearing", "收音中"), ("thinking", "處理中"),
    ("speaking", "朗讀中"), ("asking", "等你回答"), ("loading", "連線中"),
];
const TARGET_NAMES: &[(&str, &str)] = &[("app", "傳送到 Claude App"), ("terminal", "傳送到終端機"), ("chat", "只跟大腦聊")];

fn lookup(t: &[(&str, &str)], k: &str) -> String {
    t.iter().find(|(a, _)| *a == k).map(|(_, b)| b.to_string()).unwrap_or_default()
}

/// 選單按下去之後，要主執行緒做的事。
pub enum ShellAction {
    None,
    SetHotkey(Value),
    RecordHotkey,
    ConfirmClearMemory,
    Quit,
    OpenSettings,
}

pub struct OrbMenu {
    pub ctl: Arc<Controller>,
    pub prefs: Mutex<Map<String, Value>>,
    pub path: std::path::PathBuf,
    pub follow: Arc<std::sync::atomic::AtomicBool>,
}

fn item(id: &str, text: &str, enabled: bool) -> Box<dyn IsMenuItem> {
    Box::new(MenuItem::with_id(id, text, enabled, None))
}

fn check(id: &str, text: &str, checked: bool, enabled: bool) -> Box<dyn IsMenuItem> {
    Box::new(CheckMenuItem::with_id(id, text, enabled, checked, None))
}

fn sep() -> Box<dyn IsMenuItem> {
    Box::new(PredefinedMenuItem::separator())
}

fn header(v: &mut Vec<Box<dyn IsMenuItem>>, title: &str) {
    v.push(sep());
    v.push(item(&format!("header:{title}"), title, false));
}

fn sub(text: &str, items: Vec<Box<dyn IsMenuItem>>) -> Box<dyn IsMenuItem> {
    let refs: Vec<&dyn IsMenuItem> = items.iter().map(|b| b.as_ref()).collect();
    Box::new(Submenu::with_items(text, true, &refs).unwrap())
}

impl OrbMenu {
    pub fn save(&self) {
        save(&self.path, &self.prefs.lock().unwrap());
    }

    /// 照目前狀態建一個新選單。
    pub fn build(&self) -> Menu {
        let c = &self.ctl;
        let prefs = self.prefs.lock().unwrap().clone();
        let st = c.status();
        let state = st["state"].as_str().unwrap_or("off").to_string();
        let (voice_on, speaking, target, warning, wake, barge, brain_on, summarize, pending) = {
            let s = c.st.lock().unwrap();
            (s.voice_on, s.speaking, s.target.clone(), s.warning.clone(), s.wake, s.barge_in, s.brain_on, s.summarize, s.pending.clone())
        };
        let hk = describe(&prefs["hotkey"]);
        let mut v: Vec<Box<dyn IsMenuItem>> = vec![];
        v.push(item("status", &format!("{}　·　{}", lookup(STATE_NAMES, &state), lookup(TARGET_NAMES, &target)), false));
        if !warning.is_empty() {
            v.push(item("access", &format!("⚠︎ {warning}"), true));
        }
        v.push(sep());
        v.push(item("toggle", &if voice_on { format!("結束對話　{hk}") } else { format!("開始對話　{hk}") }, true));
        v.push(item("stop", &format!("停止朗讀　{}", stop_label()), speaking));
        if let Some(p) = pending.filter(|p| !p.options.is_empty()) {
            header(&mut v, &p.prompt);
            for opt in &p.options {
                v.push(item(&format!("answer:{opt}"), &format!("👉 {opt}"), true));
            }
        }
        header(&mut v, "傳送到");
        v.push(check("target:app", "Claude App", target == "app", true));
        v.push(check("target:terminal", "終端機", target == "terminal", true));
        v.push(check("target:chat", "只跟大腦聊", target == "chat", true));
        header(&mut v, "語音");
        v.push(check("wake", "喚醒詞「Claude」", wake, true));
        v.push(check("barge", "允許插話打斷", barge, true));
        v.push(check("fast_asr", "快速辨識", get_bool(&prefs, "fast_asr"), true));
        let mut hks: Vec<Box<dyn IsMenuItem>> = vec![];
        let ps = presets();
        for (i, p) in ps.iter().enumerate() {
            hks.push(check(&format!("hotkey:{i}"), &describe(p), *p == prefs["hotkey"], true));
        }
        let custom = !ps.contains(&prefs["hotkey"]);
        hks.push(check("hotkey:record", &if custom { format!("自訂：{hk}") } else { "自訂…".into() }, custom, true));
        hks.push(sep());
        hks.push(check("hold", "按住說話", get_bool(&prefs, "hold"), true));
        v.push(sub(&format!("快捷鍵　{hk}"), hks));
        let voice = c.mouth.voice();
        let voices: Vec<Box<dyn IsMenuItem>> =
            available_voices().iter().map(|(id, label)| check(&format!("voice:{id}"), label, voice == *id, true)).collect();
        let current = VOICES.iter().find(|(id, _)| *id == voice).map(|v| v.1).unwrap_or("");
        v.push(sub(&format!("聲音　{current}"), voices));
        if let Some(b) = c.brain.get() {
            header(&mut v, "大腦");
            v.push(check("brain", "智慧判斷", brain_on, true));
            v.push(check("summarize", "回覆只念重點", summarize, brain_on));
            let model = b.model();
            let models: Vec<Box<dyn IsMenuItem>> = [("haiku", "Haiku　快"), ("sonnet", "Sonnet　聰明")]
                .iter()
                .map(|(id, label)| check(&format!("brain_model:{id}"), label, model == *id, true))
                .collect();
            let mut cap = model.clone();
            if let Some(f) = cap.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            v.push(sub(&format!("模型　{cap}"), models));
            let has_history = c.history.is_some();
            v.push(sub(
                "記憶",
                vec![
                    item("mem:open", &format!("查看記憶（{} 件）", b.notes_count()), true),
                    item("mem:today", "今天的對話", has_history),
                    item("mem:folder", "所有對話紀錄", has_history),
                    sep(),
                    item("mem:compact", "整理記憶", true),
                    item("mem:new", "開新對話", true),
                    item("mem:clear", "清除記憶…", true),
                ],
            ));
        }
        header(&mut v, "光球");
        v.push(check("follow", "跟著動作移動", self.follow.load(Ordering::Relaxed), true));
        v.push(sep());
        v.push(item("settings", "設定…", true));
        v.push(item("quit", "結束 voice-agent", true));
        let refs: Vec<&dyn IsMenuItem> = v.iter().map(|b| b.as_ref()).collect();
        Menu::with_items(&refs).unwrap()
    }

    fn say_bg(&self, text: &str) {
        let m = self.ctl.mouth.clone();
        let t = text.to_string();
        std::thread::spawn(move || m.say(&t));
    }

    /// 選單項目被按下（舊版 on_menu）。
    pub fn on_menu(&self, key: &str) -> ShellAction {
        let c = &self.ctl;
        let set = |k: &str, v: Value| {
            self.prefs.lock().unwrap().insert(k.into(), v);
            self.save();
        };
        if key == "toggle" {
            let c = c.clone();
            std::thread::spawn(move || c.toggle());
        } else if key == "stop" {
            c.stop_speaking();
        } else if let Some(a) = key.strip_prefix("answer:") {
            c.on_text(a);
        } else if let Some(t) = key.strip_prefix("target:") {
            c.st.lock().unwrap().target = t.into();
            set("target", t.into());
        } else if key == "follow" {
            let f = !self.follow.load(Ordering::Relaxed);
            self.follow.store(f, Ordering::Relaxed);
            set("follow", f.into());
        } else if key == "access" {
            c.hands.open_privacy_settings();
        } else if key == "hotkey:record" {
            self.say_bg("請按新的快捷鍵。");
            return ShellAction::RecordHotkey;
        } else if let Some(i) = key.strip_prefix("hotkey:").and_then(|i| i.parse::<usize>().ok()) {
            let hk = presets()[i].clone();
            set("hotkey", hk.clone());
            return ShellAction::SetHotkey(hk);
        } else if key == "hold" {
            let h = !get_bool(&self.prefs.lock().unwrap(), "hold");
            c.set_hold_mode(h);
            set("hold", h.into());
        } else if key == "brain" || key == "summarize" {
            let v = {
                let mut s = c.st.lock().unwrap();
                if key == "brain" {
                    s.brain_on = !s.brain_on;
                    s.brain_on
                } else {
                    s.summarize = !s.summarize;
                    s.summarize
                }
            };
            set(key, v.into());
        } else if let Some(m) = key.strip_prefix("brain_model:") {
            if let Some(b) = c.brain.get() {
                b.set_model(m);
                set("brain_model", b.model().into());
            }
        } else if let Some(what) = key.strip_prefix("mem:") {
            return self.memory(what);
        } else if key == "fast_asr" {
            let f = !get_bool(&self.prefs.lock().unwrap(), "fast_asr");
            crate::ears::FAST.store(f, Ordering::Relaxed);
            set("fast_asr", f.into());
        } else if key == "barge" {
            let b = {
                let mut s = c.st.lock().unwrap();
                s.barge_in = !s.barge_in;
                s.barge_in
            };
            set("barge", b.into());
        } else if key == "wake" {
            let w = !c.st.lock().unwrap().wake;
            c.set_wake(w);
            set("wake", w.into());
        } else if let Some(v) = key.strip_prefix("voice:") {
            c.mouth.set_voice(v);
            set("voice", v.into());
            self.say_bg("聲音已切換。");
        } else if key == "quit" {
            return ShellAction::Quit;
        } else if key == "settings" {
            return ShellAction::OpenSettings;
        }
        ShellAction::None
    }

    fn memory(&self, what: &str) -> ShellAction {
        let c = &self.ctl;
        let Some(b) = c.brain.get().cloned() else { return ShellAction::None };
        match what {
            "open" => {
                if !b.memory_path().exists() {
                    b.clear_memory(); // 建一個空的範本讓你直接改
                }
                c.hands.open_path(&b.memory_path(), true);
            }
            "today" => {
                if let Some(h) = &c.history {
                    if !h.today_path().exists() {
                        h.add("紀錄", "今天的對話從這裡開始");
                    }
                    c.hands.open_path(&h.today_path(), true);
                }
            }
            "folder" => {
                if let Some(h) = &c.history {
                    let _ = std::fs::create_dir_all(&h.folder);
                    c.hands.open_path(&h.folder, false);
                }
            }
            "compact" => {
                let m = c.mouth.clone();
                std::thread::spawn(move || {
                    b.compact_now();
                    m.say("已整理記憶。");
                });
            }
            "new" => {
                let m = c.mouth.clone();
                std::thread::spawn(move || {
                    b.new_chat();
                    m.say("已開新對話。");
                });
            }
            "clear" => return ShellAction::ConfirmClearMemory,
            _ => {}
        }
        ShellAction::None
    }

    pub fn clear_memory_confirmed(&self) {
        if let Some(b) = self.ctl.brain.get() {
            b.clear_memory();
            self.say_bg("已清除記憶。");
        }
    }

    pub fn hotkey_recorded(&self, cfg: Value) {
        self.prefs.lock().unwrap().insert("hotkey".into(), cfg.clone());
        self.save();
        self.say_bg(&format!("快捷鍵已設定為 {}。", describe(&cfg)));
    }

    /// 設定視窗要顯示的東西。
    pub fn snapshot(&self) -> Value {
        let c = &self.ctl;
        let prefs = self.prefs.lock().unwrap().clone();
        let st = c.status();
        let s = c.st.lock().unwrap();
        let ps = presets();
        let hk_index = ps.iter().position(|p| *p == prefs["hotkey"]).map(|i| i as i64).unwrap_or(-1);
        let brain = c.brain.get();
        json!({
            "state": lookup(STATE_NAMES, st["state"].as_str().unwrap_or("off")),
            "voice_on": s.voice_on, "warning": s.warning,
            "target": s.target, "wake": s.wake, "barge": s.barge_in, "fast_asr": get_bool(&prefs, "fast_asr"),
            "hotkey": describe(&prefs["hotkey"]), "hotkey_index": hk_index,
            "hotkey_presets": ps.iter().map(describe).collect::<Vec<_>>(),
            "hold": get_bool(&prefs, "hold"), "stop_key": stop_label(),
            "voice": c.mouth.voice(),
            "voices": available_voices().iter().map(|(id, label)| json!({"id": id, "label": label})).collect::<Vec<_>>(),
            "brain": s.brain_on, "summarize": s.summarize, "has_brain": brain.is_some(),
            "brain_model": brain.map(|b| b.model()).unwrap_or_default(),
            "memory_count": brain.map(|b| b.notes_count()).unwrap_or(0),
            "follow": self.follow.load(Ordering::Relaxed),
        })
    }

    pub fn hotkey(&self) -> Value {
        self.prefs.lock().unwrap()["hotkey"].clone()
    }

    pub fn target(&self) -> String {
        get_str(&self.prefs.lock().unwrap(), "target")
    }
}

/// Windows 沒有動漫女聲引擎（Qwen3-TTS 只能在 Apple 晶片跑），只列 Kokoro 的聲音。
pub fn available_voices() -> Vec<(&'static str, &'static str)> {
    VOICES.iter().filter(|(id, _)| cfg!(target_os = "macos") || !id.starts_with("qwen:")).cloned().collect()
}

/// 跳出選單（主執行緒）。
pub fn popup(menu: &Menu, window: &winit::window::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(h) = window.window_handle() else { return };
    match h.as_raw() {
        #[cfg(target_os = "macos")]
        RawWindowHandle::AppKit(a) => unsafe {
            menu.show_context_menu_for_nsview(a.ns_view.as_ptr() as *const _, None);
        },
        #[cfg(windows)]
        RawWindowHandle::Win32(w) => unsafe {
            menu.show_context_menu_for_hwnd(w.hwnd.get(), None);
        },
        _ => {}
    }
}
