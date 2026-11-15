//! 操作電腦的部分都在這個介面後面：Mac 用「輔助使用」（AXUIElement），Windows 用 UI Automation。
//! 座標一律左上角為原點：Mac 用點（point），Windows 用實際像素。

use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
pub mod win;

pub type Rect = (f64, f64, f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub frame: Rect,
    pub visible: Rect,
}

#[derive(Default, Debug, Clone, PartialEq)]
pub struct ClaudeInfo {
    pub title: String,
    pub group: String,
    pub running: bool,
    pub said: Vec<String>,
}

#[derive(Default, Debug, Clone)]
pub struct Snapshot {
    pub app: Option<String>,
    pub window: Option<String>,
    pub claude: Option<ClaudeInfo>,
}

pub trait Automation: Send + Sync {
    /// 送一句話加 Enter 到 target（"app" 桌面版、"terminal" 終端機）。失敗回 false。
    fn send_text(&self, text: &str, tty: Option<&str>, target: &str) -> bool;
    /// 叫 Claude Code 停下手上的工作：切過去按 Esc。
    fn interrupt(&self, target: &str) -> bool;
    /// 讀螢幕：最前面的 App、視窗標題、Claude App 目前的對話。
    fn snapshot(&self) -> Snapshot;
    /// (Claude 或終端機的視窗, 輸入框)；光球移動用。
    fn app_rects(&self, target: &str) -> (Option<Rect>, Option<Rect>);
    fn mouse(&self) -> (f64, f64);
    /// 第一個是主螢幕。
    fn screens(&self) -> Vec<Screen>;
    fn open_project(&self, path: &Path, target: &str, resume: bool);
    fn open_app(&self, app: &(String, PathBuf)) -> bool;
    fn accessibility_ok(&self, prompt: bool) -> bool;
    /// 開檔案或資料夾；text=true 用文字編輯器開。
    fn open_path(&self, path: &Path, text: bool);
    /// 打開系統的隱私權設定（Mac：輔助使用；Windows：麥克風）。
    fn open_privacy_settings(&self);
}

pub fn current() -> Box<dyn Automation> {
    #[cfg(target_os = "macos")]
    return Box::new(mac::Mac::new());
    #[cfg(windows)]
    return Box::new(win::Win::new());
    #[cfg(not(any(target_os = "macos", windows)))]
    return Box::new(Nothing);
}

#[cfg(not(any(target_os = "macos", windows)))]
struct Nothing;
#[cfg(not(any(target_os = "macos", windows)))]
impl Automation for Nothing {
    fn send_text(&self, _: &str, _: Option<&str>, _: &str) -> bool { false }
    fn interrupt(&self, _: &str) -> bool { false }
    fn snapshot(&self) -> Snapshot { Snapshot::default() }
    fn app_rects(&self, _: &str) -> (Option<Rect>, Option<Rect>) { (None, None) }
    fn mouse(&self) -> (f64, f64) { (0.0, 0.0) }
    fn screens(&self) -> Vec<Screen> { vec![Screen { frame: (0.0, 0.0, 1920.0, 1080.0), visible: (0.0, 0.0, 1920.0, 1080.0) }] }
    fn open_project(&self, _: &Path, _: &str, _: bool) {}
    fn open_app(&self, _: &(String, PathBuf)) -> bool { false }
    fn accessibility_ok(&self, _: bool) -> bool { true }
    fn open_path(&self, _: &Path, _: bool) {}
    fn open_privacy_settings(&self) {}
}

const SKIP_HEADINGS: [&str; 2] = ["Claude Code", "Navigation"];

/// 從 Claude App 畫面上的文字 [(角色, 文字)] 找出目前對話。角色用 Mac 的名稱（AXButton…），Windows 先換成一樣的名稱。
pub fn parse_claude(items: &[(String, String)]) -> Option<ClaudeInfo> {
    const RENAME: &str = ", rename session";
    let title = items.iter().find(|(_, t)| t.ends_with(RENAME)).map(|(_, t)| t[..t.len() - RENAME.len()].to_string())?;
    let (mut group, mut running) = (String::new(), false);
    for (r, t) in items {
        if r == "AXHeading" && !SKIP_HEADINGS.contains(&t.as_str()) && !t.starts_with("You said") {
            group = t.replace(" Remote Control", "");
        }
        if r == "AXButton" && t.starts_with(&title) && !t.ends_with("rename session") {
            running = t.ends_with("Running");
            break;
        }
    }
    let said: Vec<String> = items.iter().filter(|(r, t)| r == "AXHeading" && t.starts_with("You said: ")).map(|(_, t)| t["You said: ".len()..].to_string()).collect();
    let said = said[said.len().saturating_sub(3)..].to_vec();
    Some(ClaudeInfo { title, group, running, said })
}

/// 給大腦看的一兩行，和舊版 screen.describe 一樣。
pub fn describe(s: &Snapshot) -> String {
    let mut parts = vec![];
    if let Some(app) = &s.app {
        let w = s.window.as_ref().map(|w| format!("（視窗：{w}）")).unwrap_or_default();
        parts.push(format!("最前面的 App：{app}{w}"));
    }
    if let Some(c) = &s.claude {
        let said = if c.said.is_empty() { String::new() } else { format!("；你最近在這個對話說：{}", c.said.join(" / ")) };
        parts.push(format!(
            "Claude App 目前對話：「{}」，分組 {}，{}{}",
            c.title,
            if c.group.is_empty() { "無" } else { &c.group },
            if c.running { "執行中" } else { "待命" },
            said
        ));
    }
    parts.join("；")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn parse_claude_like_old_test() {
        let items = it(&[
            ("AXHeading", "Claude Code"), ("AXHeading", "Navigation"), ("AXHeading", "claude-trader"), ("AXButton", "交易"),
            ("AXHeading", "personal"), ("AXButton", "New session in personal"), ("AXButton", "語音驅動的 Cloud Code 開發 Running"),
            ("AXStaticText", "語音驅動的 Cloud Code 開發"), ("AXButton", "語音驅動的 Cloud Code 開發, rename session"),
            ("AXHeading", "You said: 第一句"), ("AXHeading", "You said: 第二句"), ("AXHeading", "You said: 第三句"),
            ("AXHeading", "You said: 第四句"), ("AXPopUpButton", "Model: Opus 5.5 High"),
        ]);
        let c = parse_claude(&items).unwrap();
        assert_eq!(c.title, "語音驅動的 Cloud Code 開發");
        assert_eq!(c.group, "personal");
        assert!(c.running);
        assert_eq!(c.said, vec!["第二句", "第三句", "第四句"]);
        assert!(parse_claude(&it(&[("AXButton", "x")])).is_none());
        let d = describe(&Snapshot { app: Some("Claude".into()), window: Some("Claude".into()), claude: Some(c) });
        assert!(d.starts_with("最前面的 App：Claude（視窗：Claude）；Claude App 目前對話：「語音驅動的 Cloud Code 開發」，分組 personal，執行中"));
    }
}
