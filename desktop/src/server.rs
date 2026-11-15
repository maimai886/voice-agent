//! 本機 HTTP：Claude Code 的 hook（舊版的 hooks/hook.py，不用改）用它找到 voice-agent。只開在 127.0.0.1。
//! 路徑和回傳格式跟舊版 server.py 一樣。網頁送來的請求（有 Origin）一律拒絕，避免別的網站叫它打字。

use crate::controller::Controller;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::Arc;

pub fn port() -> u16 {
    std::env::var("VOICE_CODER_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8770)
}

/// 外殼提供的功能：結束程式、設定視窗讀狀態、設定視窗按下某個選項。
#[derive(Clone)]
pub struct Shell {
    pub quit: Arc<dyn Fn() + Send + Sync>,
    pub settings: Arc<dyn Fn() -> Value + Send + Sync>,
    pub act: Arc<dyn Fn(String) + Send + Sync>,
}

pub fn allowed(host: Option<&str>, origin: Option<&str>, port: u16) -> bool {
    if origin.is_some() {
        return false;
    }
    match host {
        None => true,
        Some(h) => h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"),
    }
}

pub fn handle(ctl: &Arc<Controller>, method: &str, path: &str, body: &str, shell: &Shell) -> (u16, Value) {
    let payload: Value = serde_json::from_str(if body.is_empty() { "{}" } else { body }).unwrap_or(json!({}));
    match (method, path) {
        ("GET", "/status") => (200, ctl.status()),
        ("POST", "/stop") => {
            let m: String = payload["last_assistant_message"].as_str().unwrap_or("").chars().take(40).collect();
            println!("Claude 回完：{}", m.replace('\n', " "));
            (200, ctl.handle_stop(&payload))
        }
        ("POST", "/activity") => {
            ctl.note_activity(&payload);
            (200, json!({}))
        }
        ("POST", "/permission") => {
            println!("Claude 要批准：{}", payload["tool_name"]);
            (200, ctl.handle_permission(&payload))
        }
        ("POST", "/say") => {
            ctl.say(payload["text"].as_str().unwrap_or(""));
            (200, json!({}))
        }
        ("POST", "/hear") => {
            ctl.on_text(payload["text"].as_str().unwrap_or(""));
            (200, json!({}))
        }
        ("POST", "/toggle") => {
            let c = ctl.clone();
            std::thread::spawn(move || c.toggle());
            (200, json!({}))
        }
        ("POST", "/stop_speaking") => {
            ctl.stop_speaking();
            (200, json!({}))
        }
        ("GET", "/settings") => (200, (shell.settings)()),
        ("POST", "/settings") => {
            // 設定視窗：和右鍵選單用同一組代號，例如 "target:app"、"wake"、"hotkey:2"
            let id = payload["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() {
                return (400, json!({"error": "沒有 id"}));
            }
            (shell.act)(id);
            (200, json!({}))
        }
        ("POST", "/quit") => {
            let q = shell.quit.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(200));
                q();
            });
            (200, json!({}))
        }
        ("POST", "/voice") => {
            ctl.set_voice(payload["on"].as_bool().unwrap_or(false));
            (200, json!({"voice_on": ctl.st.lock().unwrap().voice_on}))
        }
        _ => (404, json!({"error": "not found"})),
    }
}

pub fn serve(ctl: Arc<Controller>, port: u16, shell: Shell) -> Result<(), String> {
    let srv = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        for mut req in srv.incoming_requests() {
            let ctl = ctl.clone();
            let shell = shell.clone();
            std::thread::spawn(move || {
                let header = |name: &'static str| req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string());
                let (host, origin) = (header("Host"), header("Origin"));
                let (code, out) = if !allowed(host.as_deref(), origin.as_deref(), port) {
                    (403, json!({"error": "forbidden"}))
                } else {
                    let mut body = String::new();
                    let _ = req.as_reader().take(1 << 20).read_to_string(&mut body);
                    let method = req.method().as_str().to_uppercase();
                    let path = req.url().split('?').next().unwrap_or("").to_string();
                    handle(&ctl, &method, &path, &body, &shell)
                };
                let resp = tiny_http::Response::from_string(out.to_string())
                    .with_status_code(code)
                    .with_header("Content-Type: application/json".parse::<tiny_http::Header>().unwrap());
                let _ = req.respond(resp);
            });
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::automation::{Automation, Rect, Screen, Snapshot};
    use crate::mouth::MouthApi;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    struct Quiet;
    impl MouthApi for Quiet {
        fn say(&self, _: &str) {}
        fn stop(&self) {}
        fn beep(&self, _: &str) {}
        fn level(&self) -> f32 { 0.0 }
        fn voice(&self) -> String { "zf_xiaoxiao".into() }
        fn set_voice(&self, _: &str) {}
    }
    struct NoHands;
    impl Automation for NoHands {
        fn send_text(&self, _: &str, _: Option<&str>, _: &str) -> bool { false }
        fn interrupt(&self, _: &str) -> bool { false }
        fn snapshot(&self) -> Snapshot { Snapshot::default() }
        fn app_rects(&self, _: &str) -> (Option<Rect>, Option<Rect>) { (None, None) }
        fn mouse(&self) -> (f64, f64) { (0.0, 0.0) }
        fn screens(&self) -> Vec<Screen> { vec![] }
        fn open_project(&self, _: &Path, _: &str, _: bool) {}
        fn open_app(&self, _: &(String, PathBuf)) -> bool { false }
        fn accessibility_ok(&self, _: bool) -> bool { true }
        fn open_path(&self, _: &Path, _: bool) {}
        fn open_privacy_settings(&self) {}
    }

    #[test]
    fn settings_protocol_and_hook_status() {
        let ctl = Controller::new(None, Arc::new(Quiet), Arc::new(NoHands));
        let got = Arc::new(Mutex::new(vec![]));
        let g = got.clone();
        let shell = Shell {
            quit: Arc::new(|| {}),
            settings: Arc::new(|| json!({"target": "app", "hotkey": "fn"})),
            act: Arc::new(move |id| g.lock().unwrap().push(id)),
        };
        assert_eq!(handle(&ctl, "GET", "/settings", "", &shell).1["hotkey"], "fn");
        assert_eq!(handle(&ctl, "POST", "/settings", r#"{"id": "target:terminal"}"#, &shell).0, 200);
        assert_eq!(handle(&ctl, "POST", "/settings", "{}", &shell).0, 400);
        assert_eq!(*got.lock().unwrap(), vec!["target:terminal"]);
        // hook 用到的 /status 一定要有 voice_on
        let st = handle(&ctl, "GET", "/status", "", &shell).1;
        assert_eq!(st["voice_on"], false);
        assert_eq!(st["state"], "off");
        assert_eq!(handle(&ctl, "POST", "/permission", r#"{"tool_name": "Bash"}"#, &shell).1, json!({}));
        assert_eq!(handle(&ctl, "GET", "/nope", "", &shell).0, 404);
    }

    #[test]
    fn only_local_non_browser_requests() {
        assert!(allowed(Some("127.0.0.1:8770"), None, 8770));
        assert!(allowed(None, None, 8770));
        assert!(!allowed(Some("127.0.0.1:8770"), Some("https://evil.example"), 8770));
        assert!(!allowed(Some("evil.example:8770"), None, 8770));
    }
}
