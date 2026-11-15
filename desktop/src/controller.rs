//! 中控：語音模式開關、把聽到的話送去對的地方、念 Claude 的回覆、等我回答批准和選擇題。從 controller.py 移植，流程一樣。
//! 耳朵、嘴巴、手、大腦都從外面傳進來，測試時換成假的。

use crate::answers::{approval, choice, describe_permission, Approval};
use crate::automation::{describe, Automation};
use crate::brain::BrainApi;
use crate::commands::{parse, strip_wake, Cmd};
use crate::ears::{Ears, Listener};
use crate::history::History;
use crate::mouth::MouthApi;
use crate::speakable::to_speech;
use crate::util::{chars, now};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

const ANSWER_TIMEOUT: f64 = 100.0;
const NUMS: [&str; 10] = ["一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];

/// 正在等我回答的問題。
pub struct Pending {
    pub kind: String,
    pub prompt: String,
    pub options: Vec<String>,
    answer: Mutex<Option<Option<String>>>,
    cv: Condvar,
}

impl Pending {
    fn new(kind: &str, prompt: &str, options: Vec<String>) -> Arc<Self> {
        Arc::new(Pending { kind: kind.into(), prompt: prompt.into(), options, answer: Mutex::new(None), cv: Condvar::new() })
    }
    fn set(&self, text: Option<String>) {
        *self.answer.lock().unwrap() = Some(text);
        self.cv.notify_all();
    }
    /// 等答案；超時回 None。
    fn wait(&self, secs: f64) -> Option<Option<String>> {
        let g = self.answer.lock().unwrap();
        let (g, _) = self.cv.wait_timeout_while(g, Duration::from_secs_f64(secs), |a| a.is_none()).unwrap();
        g.clone()
    }
}

#[derive(Default)]
pub struct State {
    pub voice_on: bool,
    pub speaking: bool,
    pub pending: Option<Arc<Pending>>,
    pub last_tty: Option<String>,
    pub target: String,
    pub sent_at: f64,
    pub wake: bool,
    pub active_session: Option<String>,
    pub brain_on: bool,
    pub summarize: bool,
    pub last_reply: String,
    pub thinking_brain: bool,
    pub barge_in: bool,
    pub sessions: HashMap<String, (String, f64)>,
    pub last_route: String,
    pub heard: String,
    pub saying: String,
    pub thinking: bool,
    pub warning: String,
    pub hold_mode: bool,
    pub ready: bool,
}

pub struct Controller {
    pub st: Mutex<State>,
    speech: (Mutex<VecDeque<String>>, Condvar),
    ask_lock: Mutex<()>,
    pub ears: Option<Arc<Ears>>,
    pub mouth: Arc<dyn MouthApi>,
    pub hands: Arc<dyn Automation>,
    pub listener: OnceLock<Arc<Listener>>,
    pub brain: OnceLock<Arc<dyn BrainApi>>,
    pub history: Option<History>,
    pub use_screen: bool,
    pub project_roots: Vec<PathBuf>,
    pub app_dirs: Vec<PathBuf>,
    pub assistant: Box<dyn Fn(&str) -> String + Send + Sync>,
}

fn plain(s: &str) -> String {
    to_speech(s).replace('\n', "，")
}

fn base(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn decision(d: Value) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": d}})
}

impl Controller {
    pub fn new(ears: Option<Arc<Ears>>, mouth: Arc<dyn MouthApi>, hands: Arc<dyn Automation>) -> Arc<Self> {
        let c = Arc::new(Controller {
            st: Mutex::new(State { target: "app".into(), brain_on: true, summarize: true, barge_in: true, ready: true, ..Default::default() }),
            speech: (Mutex::new(VecDeque::new()), Condvar::new()),
            ask_lock: Mutex::new(()),
            ears,
            mouth,
            hands,
            listener: OnceLock::new(),
            brain: OnceLock::new(),
            history: None,
            use_screen: false,
            project_roots: crate::projects::roots(),
            app_dirs: crate::apps::default_dirs(),
            assistant: Box::new(crate::assistant::run),
        });
        c
    }

    /// 開始念東西的背景執行緒（建好、設定完再叫）。
    pub fn start_speaker(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || me.speaker());
    }

    fn spawn(self: &Arc<Self>, f: impl FnOnce(Arc<Self>) + Send + 'static) {
        let me = self.clone();
        std::thread::spawn(move || f(me));
    }

    fn listener(&self) -> Option<&Arc<Listener>> {
        self.listener.get()
    }

    fn brain(&self) -> Option<&Arc<dyn BrainApi>> {
        self.brain.get()
    }

    // ---- 開關 ----

    /// 點光球、按快捷鍵都走這裡；打開時回「在。」
    pub fn toggle(self: &Arc<Self>) {
        let on = !self.st.lock().unwrap().voice_on;
        self.set_voice(on);
        if self.st.lock().unwrap().voice_on {
            self.say("在。");
        }
    }

    pub fn set_voice(self: &Arc<Self>, on: bool) {
        let (wake, pending) = {
            let mut s = self.st.lock().unwrap();
            if s.voice_on == on {
                return;
            }
            s.voice_on = on;
            (s.wake, s.pending.clone())
        };
        println!("語音模式：{}", if on { "開" } else { "關" });
        if let Some(l) = self.listener() {
            l.waiting_wake.store(!on, Ordering::Relaxed);
        }
        if on {
            self.mouth.beep("on");
            if let Some(l) = self.listener() {
                l.paused.store(false, Ordering::Relaxed);
                l.start();
            }
        } else {
            if let Some(l) = self.listener() {
                if !wake {
                    l.stop();
                }
            }
            self.stop_speaking();
            if let Some(p) = pending {
                p.set(None);
            }
            self.mouth.beep("off");
            if let Some(l) = self.listener() {
                if wake {
                    l.paused.store(false, Ordering::Relaxed);
                }
            }
        }
    }

    // ---- 快捷鍵 ----

    pub fn set_hold_mode(&self, on: bool) {
        self.st.lock().unwrap().hold_mode = on;
        if let Some(l) = self.listener() {
            l.gated.store(on, Ordering::Relaxed);
        }
    }

    pub fn hotkey_press(self: &Arc<Self>) {
        let (hold, voice_on) = {
            let s = self.st.lock().unwrap();
            (s.hold_mode, s.voice_on)
        };
        if !hold {
            return self.spawn(|c| c.toggle());
        }
        self.stop_speaking();
        if !voice_on {
            self.set_voice(true);
        }
        if let Some(l) = self.listener() {
            l.paused.store(false, Ordering::Relaxed);
            l.hold(true);
        }
    }

    pub fn hotkey_release(&self) {
        if self.st.lock().unwrap().hold_mode {
            if let Some(l) = self.listener() {
                l.hold(false);
            }
        }
    }

    pub fn stop_speaking(&self) {
        self.clear_speech();
        self.mouth.stop();
    }

    // ---- 念 ----

    pub fn say(&self, text: &str) {
        if !text.trim().is_empty() {
            self.log("念", text);
            self.speech.0.lock().unwrap().push_back(text.to_string());
            self.speech.1.notify_all();
        }
    }

    fn log(&self, who: &str, text: &str) {
        if let Some(h) = &self.history {
            h.add(who, text);
        }
    }

    fn clear_speech(&self) {
        self.speech.0.lock().unwrap().clear();
    }

    fn speech_empty(&self) -> bool {
        self.speech.0.lock().unwrap().is_empty()
    }

    fn speaker(self: Arc<Self>) {
        loop {
            let text = {
                let mut q = self.speech.0.lock().unwrap();
                loop {
                    if let Some(t) = q.pop_front() {
                        break t;
                    }
                    q = self.speech.1.wait(q).unwrap();
                }
            };
            let (voice_on, barge) = {
                let s = self.st.lock().unwrap();
                (s.voice_on, s.barge_in)
            };
            if !voice_on {
                continue;
            }
            {
                let mut s = self.st.lock().unwrap();
                s.speaking = true;
                s.saying = text.clone();
            }
            if let Some(l) = self.listener() {
                if barge && voice_on {
                    l.speaking.store(true, Ordering::Relaxed);
                } else {
                    l.paused.store(true, Ordering::Relaxed);
                }
            }
            self.mouth.say(&text);
            self.st.lock().unwrap().saying.clear();
            if self.speech_empty() {
                std::thread::sleep(Duration::from_millis(300)); // 喇叭的尾音不要被麥克風收進去
                let (voice_on, wake) = {
                    let mut s = self.st.lock().unwrap();
                    s.speaking = false;
                    (s.voice_on, s.wake)
                };
                if let Some(l) = self.listener() {
                    l.speaking.store(false, Ordering::Relaxed);
                    if voice_on || wake {
                        l.paused.store(false, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    /// 念到一半你開口了：停下來，聽你講。
    pub fn on_barge(&self) {
        self.log("插話", "停下朗讀");
        self.stop_speaking();
    }

    pub fn wait_quiet(&self, timeout: f64) {
        let end = Instant::now() + Duration::from_secs_f64(timeout);
        while (self.st.lock().unwrap().speaking || !self.speech_empty()) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    // ---- 聽 ----

    pub fn set_wake(self: &Arc<Self>, on: bool) {
        let voice_on = {
            let mut s = self.st.lock().unwrap();
            s.wake = on;
            s.voice_on
        };
        if let Some(l) = self.listener() {
            l.waiting_wake.store(!voice_on, Ordering::Relaxed);
            if on {
                l.paused.store(false, Ordering::Relaxed);
                l.start();
            } else if !voice_on {
                l.stop();
            }
        }
    }

    pub fn on_utterance(self: &Arc<Self>, audio: &[f32]) {
        let (voice_on, wake) = {
            let s = self.st.lock().unwrap();
            (s.voice_on, s.wake)
        };
        if !voice_on && !wake {
            return;
        }
        let Some(ears) = self.ears.clone() else { return };
        let t0 = Instant::now();
        let mut text = ears.hear(audio, !voice_on);
        println!("轉文字 {:.2} 秒", t0.elapsed().as_secs_f64());
        if text.is_empty() {
            return;
        }
        let (mut woke, mut rest) = strip_wake(&text);
        if !voice_on {
            if !woke {
                println!("沒叫名字，不理：{text}");
                return;
            }
            println!("喚醒：{text}");
            self.set_voice(true);
            if rest.chars().count() < 2 {
                self.say("在。");
                return;
            }
            text = ears.hear(audio, false); // 名字後面還有話：用一般模型重聽，中文才準
            (woke, rest) = strip_wake(&text);
        }
        println!("聽到：{text}");
        if woke && rest.is_empty() {
            return;
        }
        self.on_text(if woke { &rest } else { &text });
    }

    pub fn on_text(self: &Arc<Self>, text: &str) {
        let (pending, brain_go) = {
            let mut s = self.st.lock().unwrap();
            s.heard = text.to_string();
            (s.pending.clone(), s.brain_on || s.target == "chat")
        };
        self.log("你", text);
        if let Some(p) = pending {
            p.set(Some(text.to_string()));
            return;
        }
        let cmd = parse(text);
        let text = text.to_string();
        if self.brain().is_some() && brain_go {
            return self.spawn(move |c| c.ask_brain(&text, cmd));
        }
        if let Some(cmd) = cmd {
            return self.spawn(move |c| c.command(cmd));
        }
        self.send(&text);
    }

    fn send(self: &Arc<Self>, text: &str) {
        let (target, tty) = {
            let s = self.st.lock().unwrap();
            (if s.target == "chat" { "app".to_string() } else { s.target.clone() }, s.last_tty.clone())
        };
        if self.hands.send_text(text, tty.as_deref(), &target) {
            println!("已送出：{text}");
            self.spawn(|c| c.mouth.beep("sent"));
            let mut s = self.st.lock().unwrap();
            s.sent_at = now();
            s.thinking = true;
        } else {
            self.mouth.beep("error");
            self.say("送出失敗。");
        }
    }

    // ---- voice-coder 自己的指令 ----

    fn context(&self) -> String {
        let (target, thinking, last_reply, last_route) = {
            let s = self.st.lock().unwrap();
            (s.target.clone(), s.thinking, s.last_reply.clone(), s.last_route.clone())
        };
        let place = match target.as_str() {
            "terminal" => "終端機",
            "chat" => "只跟你聊天",
            _ => "Claude App",
        };
        let reply = chars(&last_reply, 300);
        let mut ctx = format!(
            "目前狀態：講的話送到{place}；Claude Code {}；Claude 上一次回覆：{}",
            if thinking { "正在做事" } else { "待命" },
            if reply.is_empty() { "無" } else { &reply }
        );
        let folder = self.current_folder();
        if !folder.is_empty() {
            ctx += &format!("；目前專案資料夾：{folder}");
        }
        if self.use_screen {
            let seen = describe(&self.hands.snapshot());
            if !seen.is_empty() {
                ctx += &format!("\n螢幕上：{seen}");
            }
        }
        let who = match last_route.as_str() {
            "send" => "Claude Code",
            "reply" => "跟你聊天",
            "computer" => "操作電腦",
            _ => "無",
        };
        ctx += &format!("；上一句的對象：{who}");
        if target == "chat" {
            ctx += "\n現在是聊天模式：一般對話用 reply 自然地回答（最多兩句、口語），只有使用者明確要 Claude Code 寫程式時才用 send。";
        }
        ctx
    }

    fn ask_brain(self: &Arc<Self>, text: &str, cmd: Option<Cmd>) {
        self.st.lock().unwrap().thinking_brain = true;
        let ctx = self.context();
        let d = self.brain().and_then(|b| b.decide(text, &ctx));
        self.st.lock().unwrap().thinking_brain = false;
        match d {
            None => match cmd {
                Some(c) => self.command(c),
                None => self.send(text),
            },
            Some(d) => self.act(&d, text),
        }
    }

    fn act(self: &Arc<Self>, d: &Map<String, Value>, heard: &str) {
        let s = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let (a, name, say) = (s("action"), s("name").trim().to_string(), s("say"));
        let detail: Vec<String> = d.iter().filter(|(k, _)| *k != "say").map(|(_, v)| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).collect();
        self.log("大腦判斷", &detail.join(" "));
        if ["send", "reply", "computer"].contains(&a.as_str()) {
            self.st.lock().unwrap().last_route = a.clone();
        }
        let text_or = |h: &str| if s("text").is_empty() { h.to_string() } else { s("text") };
        match a.as_str() {
            "send" => return self.send(&text_or(heard)),
            "open_project" => return self.command(Cmd::Open(if name.is_empty() { heard.to_string() } else { name })),
            "new_project" => return self.command(Cmd::New(name)),
            "open_app" => {
                if let Some(app) = crate::apps::find(&name, &self.app_dirs) {
                    if self.hands.open_app(&app) {
                        return self.say(&format!("已開啟 {}。", app.0));
                    }
                }
                return self.run_assistant(heard);
            }
            "computer" => {
                self.say("處理中。");
                return self.run_assistant(&text_or(heard));
            }
            "stop" => return self.stop_speaking(),
            "interrupt" => {
                let target = self.st.lock().unwrap().target.clone();
                self.hands.interrupt(&target);
                self.st.lock().unwrap().thinking = false;
                return self.say("已中斷。");
            }
            "off" => return self.set_voice(false),
            "remember" if !s("text").is_empty() => {
                if let Some(b) = self.brain() {
                    b.remember(&s("text"));
                }
                return self.say(if say.is_empty() { "已記住。" } else { &say });
            }
            "forget" if !s("text").is_empty() => {
                let gone = self.brain().map(|b| b.forget(&s("text"))).unwrap_or_default();
                return self.say(if !say.is_empty() { &say } else if gone.is_empty() { "沒有這條記憶。" } else { "已忘記。" });
            }
            "new_chat" => {
                if let Some(b) = self.brain() {
                    b.new_chat();
                }
                self.st.lock().unwrap().last_route.clear();
                return self.say(if say.is_empty() { "已開新對話。" } else { &say });
            }
            _ => {}
        }
        if !say.is_empty() {
            self.say(&say);
        }
    }

    fn command(self: &Arc<Self>, cmd: Cmd) {
        let target = self.st.lock().unwrap().target.clone();
        match cmd {
            Cmd::Off => self.set_voice(false),
            Cmd::New(arg) => {
                let path = crate::projects::create(&arg, &self.project_roots);
                self.hands.open_project(&path, &target, false);
                self.say(&format!("已建立 {}。", plain(&base(&path))));
            }
            Cmd::Open(arg) => self.open(arg, &target, false),
            Cmd::OpenMaybe(arg) => self.open(arg, &target, true),
            Cmd::Pc(arg) => self.run_assistant(&arg),
        }
    }

    fn open(self: &Arc<Self>, arg: String, target: &str, strict: bool) {
        let path = crate::projects::find(&arg, &self.project_roots, strict);
        let app = if path.is_none() { crate::apps::find(&arg, &self.app_dirs) } else { None };
        if let Some(path) = path {
            self.hands.open_project(&path, target, true);
            self.say(&format!("已開啟 {}。", plain(&base(&path))));
        } else if app.as_ref().map_or(false, |a| self.hands.open_app(a)) {
            self.say(&format!("已開啟 {}。", app.unwrap().0));
        } else if !strict {
            self.say(&format!("找不到專案 {arg}。"));
        } else {
            let heard = self.st.lock().unwrap().heard.clone();
            self.run_assistant(&heard); // 不是專案也不是 App，交給電腦助理
        }
    }

    fn run_assistant(&self, request: &str) {
        self.st.lock().unwrap().thinking = true;
        let reply = (self.assistant)(request);
        self.st.lock().unwrap().thinking = false;
        self.say(&reply);
    }

    // ---- hook 進來的事 ----

    pub fn note_activity(&self, payload: &Value) {
        if let (Some(sid), Some(cwd)) = (payload["session_id"].as_str(), payload["cwd"].as_str()) {
            self.st.lock().unwrap().sessions.insert(sid.into(), (cwd.into(), now()));
        }
    }

    pub fn current_folder(&self) -> String {
        let s = self.st.lock().unwrap();
        if let Some(a) = &s.active_session {
            if let Some((f, _)) = s.sessions.get(a) {
                return f.clone();
            }
        }
        s.sessions.values().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|v| v.0.clone()).unwrap_or_default()
    }

    /// 是不是我用語音在講的那個對話。剛送出話、還在等回覆時，第一個回來的對話就記成「我的」。
    fn mine(&self, payload: &Value) -> bool {
        let sid = payload["session_id"].as_str().filter(|s| !s.is_empty());
        let mut s = self.st.lock().unwrap();
        if s.thinking {
            if let Some(sid) = sid {
                s.active_session = Some(sid.into());
            }
        }
        sid.is_none() || sid.map(String::from) == s.active_session
    }

    pub fn handle_stop(self: &Arc<Self>, payload: &Value) -> Value {
        if !self.mine(payload) {
            println!("別的對話回完，不念");
            return json!({});
        }
        let reply = payload["last_assistant_message"].as_str().unwrap_or("").to_string();
        let (voice_on, sum) = {
            let mut s = self.st.lock().unwrap();
            if let Some(t) = payload["tty"].as_str() {
                s.last_tty = Some(t.into());
            }
            s.thinking = false;
            s.last_reply = reply.clone();
            (s.voice_on, s.brain_on && s.summarize)
        };
        self.log("Claude 回覆", &chars(&reply, 500));
        if voice_on {
            if self.brain().is_some() && sum {
                self.spawn(move |c| {
                    let s = c.brain().and_then(|b| b.summarize(&reply)).unwrap_or_else(|| to_speech(&reply));
                    c.say(&s);
                });
            } else {
                self.say(&to_speech(&reply));
            }
        }
        json!({})
    }

    /// 回 hook 要印出的 JSON；空的代表不回答，讓 Claude Code 照常跳出畫面。
    pub fn handle_permission(self: &Arc<Self>, payload: &Value) -> Value {
        if !self.st.lock().unwrap().voice_on || !self.mine(payload) {
            return json!({});
        }
        {
            let mut s = self.st.lock().unwrap();
            if let Some(t) = payload["tty"].as_str() {
                s.last_tty = Some(t.into());
            }
            s.thinking = false;
        }
        let tool = payload["tool_name"].as_str().unwrap_or("");
        let input = if payload["tool_input"].is_object() { payload["tool_input"].clone() } else { json!({}) };
        let _g = self.ask_lock.lock().unwrap();
        if tool == "AskUserQuestion" {
            return self.ask_questions(&input);
        }
        self.ask_approval(tool, &input)
    }

    fn wait_answer(&self, kind: &str, prompt: &str, options: Vec<String>) -> Option<String> {
        let p = Pending::new(kind, prompt, options);
        self.st.lock().unwrap().pending = Some(p.clone());
        self.say(prompt);
        self.wait_quiet(60.0);
        let ans = p.wait(ANSWER_TIMEOUT);
        let voice_on = {
            let mut s = self.st.lock().unwrap();
            s.pending = None;
            s.voice_on
        };
        if !voice_on {
            return None;
        }
        ans.flatten()
    }

    fn ask_approval(&self, tool: &str, input: &Value) -> Value {
        let mut prompt = describe_permission(tool, input);
        for _ in 0..3 {
            let Some(text) = self.wait_answer("approval", &prompt, vec!["好".into(), "不要".into()]) else {
                self.give_back();
                return json!({});
            };
            match approval(&text) {
                Some(Approval::Allow) => {
                    self.say("已允許。");
                    return decision(json!({"behavior": "allow"}));
                }
                Some(Approval::Deny) => {
                    self.say("已拒絕。");
                    return decision(json!({"behavior": "deny", "message": format!("使用者用講的拒絕了：{text}")}));
                }
                None => prompt = "請說好或不要。".into(),
            }
        }
        self.give_back();
        json!({})
    }

    fn ask_questions(&self, input: &Value) -> Value {
        let mut answers = Map::new();
        for q in input["questions"].as_array().cloned().unwrap_or_default() {
            let labels: Vec<String> = q["options"].as_array().cloned().unwrap_or_default().iter().map(|o| o["label"].as_str().unwrap_or("").to_string()).collect();
            let listing = labels
                .iter()
                .enumerate()
                .map(|(i, l)| format!("{}，{}", if i < 10 { NUMS[i].to_string() } else { (i + 1).to_string() }, plain(l)))
                .collect::<Vec<_>>()
                .join("；");
            let multi = q["multiSelect"].as_bool().unwrap_or(false);
            let question = q["question"].as_str().unwrap_or("").to_string();
            let more = if multi { "，可複選" } else { "" };
            let Some(text) = self.wait_answer("choice", &format!("{}{more}。{listing}。", plain(&question)), labels.clone()) else {
                self.give_back();
                return json!({});
            };
            let a = choice(&text, &labels, multi);
            self.say(&format!("已選 {}。", plain(&a)));
            answers.insert(question, Value::String(a));
        }
        let mut updated = input.as_object().cloned().unwrap_or_default();
        updated.insert("answers".into(), Value::Object(answers));
        decision(json!({"behavior": "allow", "updatedInput": updated}))
    }

    fn give_back(&self) {
        if self.st.lock().unwrap().voice_on {
            self.say("改由畫面確認。");
        }
    }

    /// 狀態：光球、hook、選單都看這個。
    pub fn status(&self) -> Value {
        let s = self.st.lock().unwrap();
        let p = s.pending.clone();
        let talking = self.listener().map_or(false, |l| l.talking());
        let state = if !s.ready {
            "warming"
        } else if !s.voice_on {
            "off"
        } else if p.is_some() {
            "asking"
        } else if s.speaking {
            "speaking"
        } else if talking {
            "hearing"
        } else if s.thinking || s.thinking_brain {
            "thinking"
        } else {
            "listening"
        };
        json!({
            "voice_on": s.voice_on, "state": state, "speaking": s.speaking, "pending": p.is_some(),
            "question": p.as_ref().map(|p| p.prompt.clone()).unwrap_or_default(),
            "options": p.as_ref().map(|p| p.options.clone()).unwrap_or_default(),
            "heard": s.heard, "saying": s.saying, "warning": s.warning,
            "mic_level": self.listener().map_or(0.0, |l| l.level.get()),
            "tts_level": self.mouth.level(),
        })
    }

    pub fn state_name(&self) -> String {
        self.status()["state"].as_str().unwrap_or("off").to_string()
    }
}

