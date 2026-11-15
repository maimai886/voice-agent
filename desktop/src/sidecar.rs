//! 啟動還留在 Python 的兩個聲音小服務，原生版結束時一起關：
//! - 動漫女聲引擎：舊版 tts_server.py（.venv-tts，Qwen3-TTS 只有 Python／MLX 版），固定 127.0.0.1:8771
//! - Kokoro：desktop/tts/kokoro_server.py（舊版 .venv），隨機空埠
//! 兩個都用標準輸入當「還活著」的訊號：原生版一結束，管子斷掉，它們自己結束。

use crate::paths;
use std::io::Write;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

static CHILDREN: Mutex<Vec<Child>> = Mutex::new(vec![]);

pub fn venv_python(venv: &str) -> std::path::PathBuf {
    let root = paths::root();
    if cfg!(windows) {
        root.join(venv).join("Scripts").join("python.exe")
    } else {
        root.join(venv).join("bin").join("python")
    }
}

fn log_file(name: &str) -> Stdio {
    let _ = std::fs::create_dir_all(paths::logs());
    match std::fs::OpenOptions::new().create(true).append(true).open(paths::logs().join(name)) {
        Ok(f) => Stdio::from(f),
        Err(_) => Stdio::null(),
    }
}

fn spawn(python: &std::path::Path, args: &[&str], log: &str) -> bool {
    let mut c = Command::new(python);
    c.args(args).current_dir(paths::root()).stdin(Stdio::piped()).stdout(log_file(log)).stderr(log_file(log));
    match crate::assistant::no_window(&mut c).spawn() {
        Ok(ch) => {
            CHILDREN.lock().unwrap().push(ch);
            true
        }
        Err(e) => {
            println!("啟動 {} 失敗：{e}", args.join(" "));
            false
        }
    }
}

pub fn port_alive(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).is_ok()
}

/// 動漫女聲引擎：已經有人開著（例如舊版留著的）就直接用。
pub fn start_qwen() {
    let port: u16 = std::env::var("VOICE_CODER_TTS_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8771);
    if port_alive(port) {
        println!("動漫女聲引擎已經開著，直接用");
        return;
    }
    let py = venv_python(".venv-tts");
    if !py.exists() {
        println!("沒有 .venv-tts，動漫女聲改用 Kokoro");
        return;
    }
    let script = paths::desktop().join("tts").join("run_qwen.py");
    spawn(&py, &[&script.to_string_lossy()], "tts.log");
}

/// Kokoro 小服務，回傳它的埠號。
pub fn start_kokoro() -> Option<u16> {
    let port = TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port();
    let py = venv_python(".venv");
    if !py.exists() {
        println!("沒有 .venv，一般女聲／男聲不能用");
        return None;
    }
    let script = paths::desktop().join("tts").join("kokoro_server.py");
    spawn(&py, &[&script.to_string_lossy(), &port.to_string()], "kokoro.log").then_some(port)
}

/// 關掉自己開的小服務。
pub fn stop_all() {
    for mut c in CHILDREN.lock().unwrap().drain(..) {
        if let Some(mut s) = c.stdin.take() {
            let _ = s.flush();
        }
        let _ = c.kill();
        let _ = c.wait();
    }
}
