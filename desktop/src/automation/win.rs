//! Windows：用 UI Automation 找 Claude App 的輸入框、讀畫面上的文字；用 SendInput（enigo）貼上、按 Enter。
//! 還沒在真的 Windows 上跑過。
//! 為什麼用 Rust 的 uiautomation 套件：和 Mac 版放在同一個介面後面、同一個程式裡，不用另外裝 Python 套件。

use super::{Automation, Rect, Screen, Snapshot};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use uiautomation::types::ControlType;
use uiautomation::{UIAutomation, UIElement};
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOWNORMAL,
};

const CLAUDE_EXE: &str = "claude.exe";
const ELECTRON_CLASS: &str = "Chrome_WidgetWin_1";
const TERMINAL_CLASSES: [&str; 2] = ["CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass"];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn title_of(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// 視窗所屬程式的執行檔名稱（小寫）。
fn exe_of(h: HWND) -> String {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if !ok {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
    }
}

/// 由上到下所有看得到的最上層視窗。
fn top_windows() -> Vec<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<HWND>);
        if IsWindowVisible(h).as_bool() {
            v.push(h);
        }
        BOOL(1)
    }
    let mut v: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Claude 桌面版的視窗：Electron 視窗、程式是 claude.exe、有標題。（Claude Code 的 claude.exe 是主控台程式，不會有這種視窗）
pub fn is_claude_window(class: &str, exe: &str, title: &str) -> bool {
    class == ELECTRON_CLASS && exe == CLAUDE_EXE && !title.is_empty()
}

/// 跑 claude 的終端機：Windows Terminal 或傳統主控台，標題有 claude（Claude Code 會把標題改成目前的工作）。
pub fn is_claude_terminal(class: &str, title: &str) -> bool {
    TERMINAL_CLASSES.contains(&class) && (title.to_lowercase().contains("claude") || title.starts_with('✳'))
}

fn find_claude() -> Option<HWND> {
    top_windows().into_iter().find(|&h| is_claude_window(&class_of(h), &exe_of(h), &title_of(h)))
}

/// hook 回報的 tty 是「hwnd:數字」；有就用那個視窗，不然找最上面一個跑 claude 的終端機。
fn find_terminal(tty: Option<&str>) -> Option<HWND> {
    if let Some(n) = tty.and_then(|t| t.strip_prefix("hwnd:")).and_then(|n| n.parse::<isize>().ok()) {
        let h = HWND(n as *mut _);
        if unsafe { IsWindow(Some(h)).as_bool() } {
            return Some(h);
        }
    }
    top_windows().into_iter().find(|&h| is_claude_terminal(&class_of(h), &title_of(h)))
}

fn rect_of(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok()? };
    Some((r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64))
}

fn keys(combo: &[enigo::Key]) {
    use enigo::{Direction, Enigo, Keyboard, Settings};
    let Ok(mut e) = Enigo::new(&Settings::default()) else { return };
    for k in combo {
        let _ = e.key(*k, Direction::Press);
    }
    for k in combo.iter().rev() {
        let _ = e.key(*k, Direction::Release);
    }
    std::thread::sleep(Duration::from_millis(20));
}

/// 叫到最前面。Windows 不讓背景程式隨便搶焦點，先按一下 Alt 才會成功。
fn activate(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        keys(&[enigo::Key::Alt]);
        let _ = SetForegroundWindow(h);
    }
    std::thread::sleep(Duration::from_millis(250));
}

fn walk(auto: &UIAutomation, root: &UIElement, limit: usize, mut visit: impl FnMut(&UIElement) -> bool) {
    let Ok(walker) = auto.get_control_view_walker() else { return };
    let mut stack = vec![root.clone()];
    let mut n = 0;
    while let Some(el) = stack.pop() {
        n += 1;
        if n > limit || visit(&el) {
            return;
        }
        let mut kids = vec![];
        let mut c = walker.get_first_child(&el).ok();
        while let Some(k) = c {
            c = walker.get_next_sibling(&k).ok();
            kids.push(k);
        }
        kids.reverse();
        stack.extend(kids);
    }
}

/// 在 Claude 視窗裡找輸入框（名稱是 Prompt 的編輯區）。Chromium 被問過一次才會建好整棵樹，所以多試幾次。
fn find_prompt(auto: &UIAutomation, h: HWND) -> Option<UIElement> {
    let root = auto.element_from_handle(h.into()).ok()?;
    for _ in 0..10 {
        let mut found = None;
        walk(auto, &root, 4000, |el| {
            let ok = el.get_name().map_or(false, |n| n == "Prompt")
                && matches!(el.get_control_type(), Ok(ControlType::Edit) | Ok(ControlType::Document) | Ok(ControlType::Group) | Ok(ControlType::Custom));
            if ok {
                found = Some(el.clone());
            }
            ok
        });
        if found.is_some() {
            return found;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    None
}

/// UI Automation 的角色換成 Mac 的名稱，才能共用 parse_claude。
pub fn role_name(ct: ControlType, localized: &str) -> Option<&'static str> {
    let l = localized.to_lowercase();
    if l == "heading" || l == "標題" || l == "标题" {
        return Some("AXHeading");
    }
    match ct {
        ControlType::Text => Some("AXStaticText"),
        ControlType::Button => Some("AXButton"),
        ControlType::ComboBox | ControlType::MenuItem | ControlType::SplitButton => Some("AXPopUpButton"),
        _ => None,
    }
}

fn paste_and_enter(text: &str) {
    let clip = uiautomation::clipboards::Clipboard::new().ok();
    let old = clip.as_ref().and_then(|c| c.get_text().ok());
    if let Some(c) = &clip {
        let _ = c.set_text(text);
    }
    drop(clip);
    keys(&[enigo::Key::Control, enigo::Key::Unicode('v')]);
    std::thread::sleep(Duration::from_millis(200));
    keys(&[enigo::Key::Return]);
    std::thread::sleep(Duration::from_millis(300));
    if let (Some(old), Ok(c)) = (old, uiautomation::clipboards::Clipboard::new()) {
        let _ = c.set_text(&old);
    }
}

fn shell_open(target: &str, args: Option<&str>) -> bool {
    let (op, t) = (wide("open"), wide(target));
    let a = args.map(wide);
    let r = unsafe {
        ShellExecuteW(None, PCWSTR(op.as_ptr()), PCWSTR(t.as_ptr()), a.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())), PCWSTR::null(), SW_SHOWNORMAL)
    };
    r.0 as isize > 32
}

pub struct Win {
    prompt_rect: Mutex<Option<Rect>>,
}

impl Win {
    pub fn new() -> Self {
        Win { prompt_rect: Mutex::new(None) }
    }
}

impl Automation for Win {
    fn send_text(&self, text: &str, tty: Option<&str>, target: &str) -> bool {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if target == "terminal" {
            let Some(h) = find_terminal(tty) else {
                println!("送不進終端機：找不到跑 claude 的視窗");
                return false;
            };
            activate(h);
            paste_and_enter(&text);
            return true;
        }
        let Some(h) = find_claude() else {
            println!("送不進 Claude：Claude App 沒開");
            return false;
        };
        activate(h);
        let Ok(auto) = UIAutomation::new() else { return false };
        let Some(p) = find_prompt(&auto, h) else {
            println!("送不進 Claude：找不到輸入框");
            return false;
        };
        let _ = p.set_focus();
        std::thread::sleep(Duration::from_millis(100));
        paste_and_enter(&text);
        true
    }

    fn interrupt(&self, target: &str) -> bool {
        let h = if target == "terminal" { find_terminal(None) } else { find_claude() };
        let Some(h) = h else { return false };
        activate(h);
        keys(&[enigo::Key::Escape]);
        true
    }

    fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot::default();
        let front = unsafe { GetForegroundWindow() };
        if front.0.is_null() {
            return out;
        }
        out.app = Some(exe_of(front).trim_end_matches(".exe").to_string()).filter(|s| !s.is_empty());
        out.window = Some(title_of(front)).filter(|t| !t.is_empty());
        if let (Some(h), Ok(auto)) = (find_claude(), UIAutomation::new()) {
            if let Ok(root) = auto.element_from_handle(h.into()) {
                let mut items = vec![];
                walk(&auto, &root, 3000, |el| {
                    if let (Ok(ct), Ok(name)) = (el.get_control_type(), el.get_name()) {
                        let loc = el.get_localized_control_type().unwrap_or_default();
                        if let Some(role) = role_name(ct, &loc) {
                            let t = name.split_whitespace().collect::<Vec<_>>().join(" ");
                            if !t.is_empty() {
                                items.push((role.to_string(), t));
                            }
                        }
                    }
                    items.len() >= 600
                });
                out.claude = super::parse_claude(&items);
            }
        }
        out
    }

    fn app_rects(&self, target: &str) -> (Option<Rect>, Option<Rect>) {
        if target == "terminal" {
            let Some(wr) = find_terminal(None).and_then(rect_of) else { return (None, None) };
            let (x, y, w, h) = wr;
            return (Some(wr), Some((x, y + h - 40.0, w, 40.0)));
        }
        let Some(h) = find_claude() else { return (None, None) };
        let wr = rect_of(h);
        let mut cache = self.prompt_rect.lock().unwrap();
        if cache.is_none() {
            if let Ok(auto) = UIAutomation::new() {
                *cache = find_prompt(&auto, h).and_then(|p| p.get_bounding_rectangle().ok()).map(|r| {
                    (r.get_left() as f64, r.get_top() as f64, r.get_width() as f64, r.get_height() as f64)
                });
            }
        }
        (wr, *cache)
    }

    fn mouse(&self) -> (f64, f64) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x as f64, p.y as f64)
    }

    fn screens(&self) -> Vec<Screen> {
        unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
            let v = &mut *(l.0 as *mut Vec<(bool, Screen)>);
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(m, &mut info).as_bool() {
                let r = |r: RECT| (r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64);
                v.push((info.dwFlags & 1 != 0, Screen { frame: r(info.rcMonitor), visible: r(info.rcWork) }));
            }
            BOOL(1)
        }
        let mut v: Vec<(bool, Screen)> = vec![];
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
        }
        v.sort_by_key(|(primary, _)| !*primary);
        v.into_iter().map(|(_, s)| s).collect()
    }

    fn open_project(&self, path: &Path, target: &str, resume: bool) {
        let cmd = if resume { "claude --continue || claude" } else { "claude" };
        if target == "terminal" {
            // 資料夾用參數傳，不經過 cmd.exe 解讀
            let wt = Command::new("wt.exe").arg("-d").arg(path).args(["cmd", "/k", cmd]).spawn();
            if wt.is_err() {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("cmd.exe").args(["/k", cmd]).current_dir(path).creation_flags(0x10).spawn();
            }
        } else {
            let p = path.to_string_lossy().replace('\\', "/");
            shell_open(&format!("claude://code/new?folder={}&source=services", crate::util::url_quote(&p)), None);
        }
    }

    fn open_app(&self, app: &(String, PathBuf)) -> bool {
        shell_open(&app.1.to_string_lossy(), None)
    }

    fn accessibility_ok(&self, _: bool) -> bool {
        true // Windows 的 UI Automation 不用另外開權限
    }

    fn open_path(&self, path: &Path, text: bool) {
        if text {
            let _ = Command::new("notepad.exe").arg(path).spawn();
        } else {
            shell_open(&path.to_string_lossy(), None);
        }
    }

    fn open_privacy_settings(&self) {
        shell_open("ms-settings:privacy-microphone", None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_matching() {
        assert!(is_claude_window("Chrome_WidgetWin_1", "claude.exe", "Claude"));
        assert!(!is_claude_window("Chrome_WidgetWin_1", "chrome.exe", "Claude"));
        assert!(!is_claude_window("ConsoleWindowClass", "claude.exe", "claude"));
        assert!(is_claude_terminal("CASCADIA_HOSTING_WINDOW_CLASS", "✳ 修登入頁"));
        assert!(is_claude_terminal("ConsoleWindowClass", "Claude Code"));
        assert!(!is_claude_terminal("CASCADIA_HOSTING_WINDOW_CLASS", "PowerShell"));
        assert_eq!(role_name(ControlType::Text, "heading"), Some("AXHeading"));
        assert_eq!(role_name(ControlType::Text, "文字"), Some("AXStaticText"));
        assert_eq!(role_name(ControlType::Button, "按鈕"), Some("AXButton"));
    }
}
