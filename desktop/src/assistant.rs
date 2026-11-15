//! 電腦助理：「電腦，…」這類要求交給一個獨立的 claude -p，在家目錄用指令操作電腦。從 assistant.py 移植。

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(300);

pub fn system_prompt() -> &'static str {
    if cfg!(windows) {
        "你是使用者 Windows 電腦上的語音助理。用 PowerShell 指令和 start 完成要求。做完只回一句繁體中文短句，像系統提示，例如「已開啟 Spotify。」「音量已調到 30%。」，不加客套。"
    } else {
        "你是使用者 Mac 上的語音助理。用 shell 指令、open、osascript 完成要求。做完只回一句繁體中文短句，像系統提示，例如「已開啟 Spotify。」「音量已調到 30%。」，不加客套。"
    }
}

pub fn no_window(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// 跑完回傳要念的那句話。
pub fn run(request: &str) -> String {
    let Some(argv) = crate::claude_cli::argv() else { return "找不到 claude 指令。".into() };
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..])
        .args(["-p", request, "--append-system-prompt", system_prompt(), "--output-format", "text"])
        .current_dir(crate::paths::home())
        .env("VOICE_CODER_ASSISTANT", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match no_window(&mut c).spawn() {
        Ok(ch) => ch,
        Err(_) => return "找不到 claude 指令。".into(),
    };
    let read = |r: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut r) = r {
                let _ = r.read_to_string(&mut s);
            }
            s
        })
    };
    let out_t = read(child.stdout.take().map(|x| Box::new(x) as _));
    let err_t = read(child.stderr.take().map(|x| Box::new(x) as _));
    let start = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if start.elapsed() > TIMEOUT => {
                let _ = child.kill();
                return "執行逾時。".into();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return "執行失敗。".into(),
        }
    };
    let stdout = out_t.join().unwrap_or_default().trim().to_string();
    if !ok || stdout.is_empty() {
        let err = err_t.join().unwrap_or_default().trim().to_string();
        println!("助理失敗：{}", crate::util::chars(&err, 300));
        return "執行失敗。".into();
    }
    crate::util::chars(stdout.lines().last().unwrap_or(""), 200)
}
