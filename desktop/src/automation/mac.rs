//! Mac：用「輔助使用」找 Claude App 的輸入框、貼上送出、讀畫面上的文字、找視窗位置。
//! 從 hands.py、screen.py、motion.py、launcher.py 移植，做法一樣。

use super::{Automation, ClaudeInfo, Rect, Screen, Snapshot};
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSRect, NSString};
use std::ffi::{c_void, CStr};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

pub const CLAUDE_ID: &str = "com.anthropic.claudefordesktop";
pub const TERMINAL_ID: &str = "com.apple.Terminal";
const KEY_V: u16 = 9;
const KEY_RETURN: u16 = 36;
const KEY_ESC: u16 = 53;

type CFTypeRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    w: f64,
    h: f64,
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(el: CFTypeRef, attr: CFTypeRef, out: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(el: CFTypeRef, attr: CFTypeRef, value: CFTypeRef) -> i32;
    fn AXValueGetValue(v: CFTypeRef, kind: u32, out: *mut c_void) -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> bool;
    static kAXTrustedCheckOptionPrompt: CFTypeRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(x: CFTypeRef);
    fn CFRetain(x: CFTypeRef) -> CFTypeRef;
    fn CFGetTypeID(x: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(a: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(a: CFTypeRef, i: isize) -> CFTypeRef;
    fn CFStringCreateWithBytes(alloc: CFTypeRef, bytes: *const u8, len: isize, enc: u32, ext: bool) -> CFTypeRef;
    fn CFStringGetLength(s: CFTypeRef) -> isize;
    fn CFStringGetBytes(s: CFTypeRef, range: CFRange, enc: u32, loss: u8, ext: bool, buf: *mut u8, max: isize, used: *mut isize) -> isize;
    fn CFDictionaryCreate(alloc: CFTypeRef, keys: *const CFTypeRef, values: *const CFTypeRef, n: isize, kcb: *const c_void, vcb: *const c_void) -> CFTypeRef;
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(src: CFTypeRef) -> CFTypeRef;
    fn CGEventGetLocation(e: CFTypeRef) -> CGPoint;
    fn CGEventCreateKeyboardEvent(src: CFTypeRef, key: u16, down: bool) -> CFTypeRef;
    fn CGEventSetFlags(e: CFTypeRef, flags: u64);
    fn CGEventPost(tap: u32, e: CFTypeRef);
}

const UTF8: u32 = 0x0800_0100;

#[repr(C)]
#[derive(Clone, Copy)]
struct CFRange {
    loc: isize,
    len: isize,
}

/// 自己建立（Create／Copy）的 CF 物件，用完自動釋放。
pub struct Cf(CFTypeRef);
impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}
unsafe impl Send for Cf {}
unsafe impl Sync for Cf {}

fn cfstr(s: &str) -> Cf {
    Cf(unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, false) })
}

fn to_string(v: CFTypeRef) -> Option<String> {
    unsafe {
        if v.is_null() || CFGetTypeID(v) != CFStringGetTypeID() {
            return None;
        }
        let n = CFStringGetLength(v);
        let mut used = 0isize;
        CFStringGetBytes(v, CFRange { loc: 0, len: n }, UTF8, 0, false, std::ptr::null_mut(), 0, &mut used);
        let mut buf = vec![0u8; used as usize];
        CFStringGetBytes(v, CFRange { loc: 0, len: n }, UTF8, 0, false, buf.as_mut_ptr(), used, &mut used);
        String::from_utf8(buf).ok()
    }
}

fn ax_get(el: &Cf, attr: &str) -> Option<Cf> {
    let mut out: CFTypeRef = std::ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(el.0, cfstr(attr).0, &mut out) };
    (err == 0 && !out.is_null()).then(|| Cf(out))
}

fn ax_str(el: &Cf, attr: &str) -> Option<String> {
    ax_get(el, attr).and_then(|v| to_string(v.0))
}

fn ax_children(el: &Cf, attr: &str) -> Vec<Cf> {
    let Some(arr) = ax_get(el, attr) else { return vec![] };
    unsafe {
        if CFGetTypeID(arr.0) != CFArrayGetTypeID() {
            return vec![];
        }
        (0..CFArrayGetCount(arr.0)).map(|i| Cf(CFRetain(CFArrayGetValueAtIndex(arr.0, i)))).collect()
    }
}

fn ax_set_true(el: &Cf, attr: &str) {
    unsafe {
        AXUIElementSetAttributeValue(el.0, cfstr(attr).0, kCFBooleanTrue);
    }
}

/// AX 給的位置和大小本來就是左上角原點的點座標。
fn ax_rect(el: &Cf) -> Option<Rect> {
    let pos = ax_get(el, "AXPosition")?;
    let size = ax_get(el, "AXSize")?;
    let (mut p, mut s) = (CGPoint::default(), CGSize::default());
    unsafe {
        if !AXValueGetValue(pos.0, 1, &mut p as *mut _ as *mut c_void) || !AXValueGetValue(size.0, 2, &mut s as *mut _ as *mut c_void) {
            return None;
        }
    }
    Some((p.x, p.y, s.w, s.h))
}

fn ax_app(pid: i32) -> Cf {
    Cf(unsafe { AXUIElementCreateApplication(pid) })
}

fn focused_window(app: &Cf) -> Option<Cf> {
    ax_get(app, "AXFocusedWindow").or_else(|| ax_children(app, "AXWindows").into_iter().next())
}

/// 在 Claude App 最前面的視窗裡找輸入框。Claude App 是 Electron，要先打開 AXManualAccessibility 才看得到裡面。
pub fn find_prompt(pid: i32) -> Option<Cf> {
    let app = ax_app(pid);
    ax_set_true(&app, "AXManualAccessibility");
    if let Some(f) = ax_get(&app, "AXFocusedUIElement") {
        if ax_str(&f, "AXDescription").as_deref() == Some("Prompt") {
            return Some(f);
        }
    }
    for _ in 0..10 {
        let mut stack: Vec<Cf> = focused_window(&app).into_iter().collect();
        while let Some(el) = stack.pop() {
            if ax_str(&el, "AXRole").as_deref() == Some("AXTextArea") && ax_str(&el, "AXDescription").as_deref() == Some("Prompt") {
                return Some(el);
            }
            stack.extend(ax_children(&el, "AXChildren"));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    None
}

const TEXT_ROLES: [&str; 4] = ["AXStaticText", "AXButton", "AXHeading", "AXPopUpButton"];

/// 視窗裡依畫面順序排的 (角色, 文字)。
fn items(win: Cf, limit: usize) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut stack = vec![win];
    while let Some(el) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        if let Some(role) = ax_str(&el, "AXRole") {
            if TEXT_ROLES.contains(&role.as_str()) {
                for attr in ["AXTitle", "AXDescription", "AXValue"] {
                    if let Some(v) = ax_str(&el, attr) {
                        if !v.trim().is_empty() {
                            out.push((role.clone(), v.split_whitespace().collect::<Vec<_>>().join(" ")));
                            break;
                        }
                    }
                }
            }
        }
        let mut kids = ax_children(&el, "AXChildren");
        kids.reverse();
        stack.extend(kids);
    }
    out
}

struct RunningApp {
    pid: i32,
    name: String,
    bundle: String,
}

fn ns_to_string(s: *mut AnyObject) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe {
        let p: *const std::ffi::c_char = msg_send![s, UTF8String];
        if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().to_string() }
    }
}

unsafe fn running_info(app: *mut AnyObject) -> RunningApp {
    let pid: i32 = msg_send![app, processIdentifier];
    let bid: *mut AnyObject = msg_send![app, bundleIdentifier];
    let name: *mut AnyObject = msg_send![app, localizedName];
    RunningApp { pid, name: ns_to_string(name), bundle: ns_to_string(bid) }
}

fn find_running(bundle: &str) -> Option<RunningApp> {
    autoreleasepool(|_| unsafe {
        let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let apps: *mut AnyObject = msg_send![ws, runningApplications];
        let n: usize = msg_send![apps, count];
        for i in 0..n {
            let a: *mut AnyObject = msg_send![apps, objectAtIndex: i];
            let info = running_info(a);
            if info.bundle == bundle {
                return Some(info);
            }
        }
        None
    })
}

fn frontmost() -> Option<RunningApp> {
    autoreleasepool(|_| unsafe {
        let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let a: *mut AnyObject = msg_send![ws, frontmostApplication];
        (!a.is_null()).then(|| running_info(a))
    })
}

/// 只把最前面的視窗叫出來（activateWithOptions: 1 << 1）。
fn activate(bundle: &str) -> bool {
    autoreleasepool(|_| unsafe {
        let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let apps: *mut AnyObject = msg_send![ws, runningApplications];
        let n: usize = msg_send![apps, count];
        for i in 0..n {
            let a: *mut AnyObject = msg_send![apps, objectAtIndex: i];
            if running_info(a).bundle == bundle {
                let _: bool = msg_send![a, activateWithOptions: 2usize];
                return true;
            }
        }
        false
    })
}

fn key(code: u16, cmd: bool) {
    for down in [true, false] {
        unsafe {
            let e = CGEventCreateKeyboardEvent(std::ptr::null(), code, down);
            if cmd {
                CGEventSetFlags(e, 1 << 20);
            }
            CGEventPost(0, e);
            CFRelease(e);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

const PB_TYPE: &str = "public.utf8-plain-text";

fn pasteboard_get() -> Option<String> {
    autoreleasepool(|_| unsafe {
        let pb: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
        let t = NSString::from_str(PB_TYPE);
        let s: *mut AnyObject = msg_send![pb, stringForType: &*t];
        (!s.is_null()).then(|| ns_to_string(s))
    })
}

fn pasteboard_set(text: Option<&str>) {
    autoreleasepool(|_| unsafe {
        let pb: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
        let _: isize = msg_send![pb, clearContents];
        if let Some(text) = text {
            let t = NSString::from_str(PB_TYPE);
            let s = NSString::from_str(text);
            let _: bool = msg_send![pb, setString: &*s, forType: &*t];
        }
    })
}

const TERMINAL_SCRIPT: &str = r#"
on run argv
  set t to item 1 of argv
  set wantTty to item 2 of argv
  tell application "Terminal"
    repeat with w in windows
      repeat with tb in tabs of w
        if tty of tb is wantTty and (processes of tb) contains "claude" then
          do script t in tb
          return "ok"
        end if
      end repeat
    end repeat
    repeat with w in windows
      set tb to selected tab of w
      if (processes of tb) contains "claude" then
        do script t in tb
        return "ok"
      end if
    end repeat
  end tell
  return "none"
end run
"#;

pub struct Mac {
    prompt: Mutex<Option<Cf>>,
}

/// 有沒有輔助使用權限（只檢查，不跳詢問）。沒有就不碰任何 AX 功能，系統才不會一直問。
fn trusted() -> bool {
    unsafe { AXIsProcessTrustedWithOptions(std::ptr::null()) }
}

impl Mac {
    pub fn new() -> Self {
        Mac { prompt: Mutex::new(None) }
    }

    fn send_desktop(&self, text: &str) -> bool {
        if !trusted() {
            println!("送不進 Claude：還沒有輔助使用權限");
            return false;
        }
        let Some(app) = find_running(CLAUDE_ID) else {
            println!("送不進 Claude：Claude App 沒開");
            return false;
        };
        activate(CLAUDE_ID);
        std::thread::sleep(Duration::from_millis(250));
        let Some(prompt) = find_prompt(app.pid) else {
            println!("送不進 Claude：找不到輸入框");
            return false;
        };
        ax_set_true(&prompt, "AXFocused");
        std::thread::sleep(Duration::from_millis(100));
        let old = pasteboard_get();
        pasteboard_set(Some(text));
        key(KEY_V, true);
        std::thread::sleep(Duration::from_millis(200));
        key(KEY_RETURN, false);
        std::thread::sleep(Duration::from_millis(300));
        pasteboard_set(old.as_deref());
        true
    }
}

impl Automation for Mac {
    fn send_text(&self, text: &str, tty: Option<&str>, target: &str) -> bool {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if target == "terminal" {
            let ok = Command::new("osascript")
                .args(["-e", TERMINAL_SCRIPT, &text, tty.unwrap_or("")])
                .output()
                .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "ok")
                .unwrap_or(false);
            if !ok {
                println!("送不進終端機：找不到跑 claude 的分頁");
            }
            return ok;
        }
        self.send_desktop(&text)
    }

    fn interrupt(&self, target: &str) -> bool {
        if !trusted() {
            return false;
        }
        let bundle = if target == "terminal" { TERMINAL_ID } else { CLAUDE_ID };
        if !activate(bundle) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
        key(KEY_ESC, false);
        true
    }

    fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot::default();
        let Some(front) = frontmost() else { return out };
        out.app = Some(front.name.clone());
        if !trusted() {
            return out;
        }
        if let Some(win) = focused_window(&ax_app(front.pid)) {
            out.window = ax_str(&win, "AXTitle").filter(|t| !t.is_empty());
        }
        let claude = if front.bundle == CLAUDE_ID { Some(front) } else { find_running(CLAUDE_ID) };
        if let Some(c) = claude {
            let cax = ax_app(c.pid);
            ax_set_true(&cax, "AXManualAccessibility");
            if let Some(w) = focused_window(&cax) {
                out.claude = super::parse_claude(&items(w, 600));
            }
        }
        out
    }

    fn app_rects(&self, target: &str) -> (Option<Rect>, Option<Rect>) {
        if !trusted() {
            return (None, None);
        }
        let bundle = if target == "terminal" { TERMINAL_ID } else { CLAUDE_ID };
        let Some(app) = find_running(bundle) else { return (None, None) };
        let Some(win) = focused_window(&ax_app(app.pid)) else { return (None, None) };
        let Some(wr) = ax_rect(&win) else { return (None, None) };
        if bundle == TERMINAL_ID {
            let (x, y, w, h) = wr;
            return (Some(wr), Some((x, y + h - 40.0, w, 40.0)));
        }
        let mut cache = self.prompt.lock().unwrap();
        let mut pr = cache.as_ref().and_then(ax_rect);
        if pr.is_none() {
            *cache = find_prompt(app.pid);
            pr = cache.as_ref().and_then(ax_rect);
        }
        (Some(wr), pr)
    }

    fn mouse(&self) -> (f64, f64) {
        unsafe {
            let e = CGEventCreate(std::ptr::null());
            let p = CGEventGetLocation(e);
            CFRelease(e);
            (p.x, p.y)
        }
    }

    fn screens(&self) -> Vec<Screen> {
        autoreleasepool(|_| unsafe {
            let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
            let n: usize = msg_send![screens, count];
            let mut out = vec![];
            let mut top = 0.0;
            for i in 0..n {
                let s: *mut AnyObject = msg_send![screens, objectAtIndex: i];
                let f: NSRect = msg_send![s, frame];
                let v: NSRect = msg_send![s, visibleFrame];
                if i == 0 {
                    top = f.size.height;
                }
                let flip = |r: NSRect| (r.origin.x, top - r.origin.y - r.size.height, r.size.width, r.size.height);
                out.push(Screen { frame: flip(f), visible: flip(v) });
            }
            out
        })
    }

    fn open_project(&self, path: &Path, target: &str, resume: bool) {
        let p = path.to_string_lossy().to_string();
        if target == "terminal" {
            let q = format!("'{}'", p.replace('\'', r"'\''"));
            let cmd = format!("cd {q} && {}", if resume { "(claude --continue || claude)" } else { "claude" });
            let script = "on run argv\n tell application \"Terminal\"\n  activate\n  do script (item 1 of argv)\n end tell\nend run";
            let _ = Command::new("osascript").args(["-e", script, &cmd]).output();
        } else {
            let url = format!("claude://code/new?folder={}&source=services", crate::util::url_quote(&p));
            let _ = Command::new("open").arg(url).output();
        }
    }

    fn open_app(&self, app: &(String, PathBuf)) -> bool {
        Command::new("open").args(["-a", &app.0]).output().map(|o| o.status.success()).unwrap_or(false)
    }

    fn accessibility_ok(&self, prompt: bool) -> bool {
        unsafe {
            let keys = [kAXTrustedCheckOptionPrompt];
            let vals = [if prompt { kCFBooleanTrue } else { std::ptr::null() }];
            if !prompt {
                return AXIsProcessTrustedWithOptions(std::ptr::null());
            }
            let d = Cf(CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                vals.as_ptr(),
                1,
                &kCFTypeDictionaryKeyCallBacks as *const _ as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const _ as *const c_void,
            ));
            AXIsProcessTrustedWithOptions(d.0)
        }
    }

    fn open_path(&self, path: &Path, text: bool) {
        let mut c = Command::new("open");
        if text {
            c.arg("-t");
        }
        let _ = c.arg(path).output();
    }

    fn open_privacy_settings(&self) {
        let _ = Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility").output();
    }
}

#[allow(dead_code)]
pub fn claude_info_for_test() -> Option<ClaudeInfo> {
    let c = find_running(CLAUDE_ID)?;
    let cax = ax_app(c.pid);
    ax_set_true(&cax, "AXManualAccessibility");
    super::parse_claude(&items(focused_window(&cax)?, 600))
}
