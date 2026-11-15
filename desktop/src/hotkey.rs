//! 全域快捷鍵。設定檔格式和舊版一樣：{"key": Mac 鍵盤代碼, "mods": 修飾鍵旗標, "modifier_only": 只按一個修飾鍵}。
//! 一般組合鍵用 global-hotkey（Mac 的 RegisterEventHotKey、Windows 的 RegisterHotKey）；
//! 只按一個修飾鍵（例如 fn、右 Option）和「錄新的快捷鍵」global-hotkey 做不到，改用系統的按鍵監聽：
//! Mac 用 NSEvent 全域監聽（要輔助使用權限，跟舊版一樣），Windows 用低階鍵盤鉤子。

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

pub const CTRL: u64 = 1 << 18;
pub const OPT: u64 = 1 << 19;
pub const CMD: u64 = 1 << 20;
pub const SHIFT: u64 = 1 << 17;
pub const MODS: u64 = CTRL | OPT | CMD | SHIFT;

/// (Mac 鍵盤代碼, global-hotkey 的鍵, 名稱, Windows 虛擬鍵碼)
const KEYS: &[(u64, Code, &str, u32)] = &[
    (0, Code::KeyA, "A", 0x41), (11, Code::KeyB, "B", 0x42), (8, Code::KeyC, "C", 0x43), (2, Code::KeyD, "D", 0x44),
    (14, Code::KeyE, "E", 0x45), (3, Code::KeyF, "F", 0x46), (5, Code::KeyG, "G", 0x47), (4, Code::KeyH, "H", 0x48),
    (34, Code::KeyI, "I", 0x49), (38, Code::KeyJ, "J", 0x4A), (40, Code::KeyK, "K", 0x4B), (37, Code::KeyL, "L", 0x4C),
    (46, Code::KeyM, "M", 0x4D), (45, Code::KeyN, "N", 0x4E), (31, Code::KeyO, "O", 0x4F), (35, Code::KeyP, "P", 0x50),
    (12, Code::KeyQ, "Q", 0x51), (15, Code::KeyR, "R", 0x52), (1, Code::KeyS, "S", 0x53), (17, Code::KeyT, "T", 0x54),
    (32, Code::KeyU, "U", 0x55), (9, Code::KeyV, "V", 0x56), (13, Code::KeyW, "W", 0x57), (7, Code::KeyX, "X", 0x58),
    (16, Code::KeyY, "Y", 0x59), (6, Code::KeyZ, "Z", 0x5A),
    (29, Code::Digit0, "0", 0x30), (18, Code::Digit1, "1", 0x31), (19, Code::Digit2, "2", 0x32), (20, Code::Digit3, "3", 0x33),
    (21, Code::Digit4, "4", 0x34), (23, Code::Digit5, "5", 0x35), (22, Code::Digit6, "6", 0x36), (26, Code::Digit7, "7", 0x37),
    (28, Code::Digit8, "8", 0x38), (25, Code::Digit9, "9", 0x39),
    (49, Code::Space, "Space", 0x20), (36, Code::Enter, "Return", 0x0D), (53, Code::Escape, "Esc", 0x1B), (48, Code::Tab, "Tab", 0x09),
    (122, Code::F1, "F1", 0x70), (120, Code::F2, "F2", 0x71), (99, Code::F3, "F3", 0x72), (118, Code::F4, "F4", 0x73),
    (96, Code::F5, "F5", 0x74), (97, Code::F6, "F6", 0x75), (98, Code::F7, "F7", 0x76), (100, Code::F8, "F8", 0x77),
    (101, Code::F9, "F9", 0x78), (109, Code::F10, "F10", 0x79), (103, Code::F11, "F11", 0x7A), (111, Code::F12, "F12", 0x7B),
];

/// 只按一個修飾鍵：(Mac 鍵盤代碼, 名稱, Mac 旗標, Windows 虛擬鍵碼；0 代表 Windows 沒有)
pub const MODIFIER_KEYS: &[(u64, &str, u64, u32)] = &[
    (61, "右 Option", OPT, 0xA5), (58, "左 Option", OPT, 0xA4), (62, "右 Control", CTRL, 0xA3), (54, "右 Command", CMD, 0x5C),
    (60, "右 Shift", SHIFT, 0xA1), (63, "fn", 1 << 23, 0),
];

pub fn presets() -> Vec<Value> {
    let mut v = vec![json!({"key": 9, "mods": CTRL | OPT}), json!({"key": 49, "mods": OPT}), json!({"key": 96, "mods": 0}), json!({"key": 61, "mods": 0, "modifier_only": true})];
    if cfg!(windows) {
        v[1] = json!({"key": 49, "mods": CTRL | OPT});
    }
    v
}

pub fn modifier_only(hk: &Value) -> bool {
    hk["modifier_only"].as_bool().unwrap_or(false)
}

pub fn describe(hk: &Value) -> String {
    let key = hk["key"].as_u64().unwrap_or(0);
    if modifier_only(hk) {
        let name = MODIFIER_KEYS.iter().find(|m| m.0 == key).map_or("修飾鍵", |m| m.1);
        return if cfg!(windows) { name.replace("Option", "Alt").replace("Command", "Win") } else { name.to_string() };
    }
    let m = hk["mods"].as_u64().unwrap_or(0);
    let name = KEYS.iter().find(|k| k.0 == key).map(|k| k.2.to_string()).unwrap_or_else(|| format!("鍵{key}"));
    if cfg!(windows) {
        let mut parts: Vec<&str> = [(CTRL, "Ctrl"), (OPT, "Alt"), (SHIFT, "Shift"), (CMD, "Win")].iter().filter(|(f, _)| m & f != 0).map(|(_, s)| *s).collect();
        parts.push(&name);
        return parts.join("+");
    }
    let prefix: String = [(CTRL, "⌃"), (OPT, "⌥"), (SHIFT, "⇧"), (CMD, "⌘")].iter().filter(|(f, _)| m & f != 0).map(|(_, s)| *s).collect();
    prefix + &name
}

pub fn stop_label() -> &'static str {
    if cfg!(windows) { "Ctrl+Alt+S" } else { "⌃⌥S" }
}

fn mods_of(m: u64) -> Modifiers {
    let mut out = Modifiers::empty();
    if m & CTRL != 0 { out |= Modifiers::CONTROL }
    if m & OPT != 0 { out |= Modifiers::ALT }
    if m & SHIFT != 0 { out |= Modifiers::SHIFT }
    if m & CMD != 0 { out |= Modifiers::META }
    out
}

/// 設定檔的快捷鍵轉成 global-hotkey 的；只按修飾鍵的回 None。
pub fn to_hotkey(hk: &Value) -> Option<HotKey> {
    if modifier_only(hk) {
        return None;
    }
    let key = hk["key"].as_u64()?;
    let code = KEYS.iter().find(|k| k.0 == key)?.1;
    let m = hk["mods"].as_u64().unwrap_or(0);
    Some(HotKey::new((m != 0).then(|| mods_of(m)), code))
}

pub fn mac_key_from_vk(vk: u32) -> Option<u64> {
    KEYS.iter().find(|k| k.3 == vk).map(|k| k.0).or_else(|| MODIFIER_KEYS.iter().find(|m| m.3 == vk && vk != 0).map(|m| m.0))
}

#[derive(Debug, PartialEq, Clone)]
pub enum Action {
    Press,
    Release,
    StopSpeaking,
    Recorded(Value),
}

/// 系統按鍵監聽送來的事件，換成動作。Mac 和 Windows 共用這段判斷。
pub struct Watcher {
    pub hotkey: Value,
    pub recording: bool,
    down: bool,
}

pub enum KeyEvent {
    /// 一般鍵按下：(Mac 鍵盤代碼, 修飾鍵旗標)
    Down(u64, u64),
    /// 修飾鍵狀態改變：(Mac 鍵盤代碼, 這個鍵現在有沒有按著)
    Modifier(u64, bool),
}

impl Watcher {
    pub fn new(hotkey: Value) -> Self {
        Watcher { hotkey, recording: false, down: false }
    }

    pub fn on_event(&mut self, e: KeyEvent) -> Option<Action> {
        if self.recording {
            let cfg = match e {
                KeyEvent::Down(key, flags) if !MODIFIER_KEYS.iter().any(|m| m.0 == key) => json!({"key": key, "mods": flags & MODS}),
                KeyEvent::Modifier(key, true) if MODIFIER_KEYS.iter().any(|m| m.0 == key) => json!({"key": key, "mods": 0, "modifier_only": true}),
                _ => return None,
            };
            self.recording = false;
            self.hotkey = cfg.clone();
            return Some(Action::Recorded(cfg));
        }
        if !modifier_only(&self.hotkey) {
            return None; // 一般組合鍵交給 global-hotkey
        }
        let want = self.hotkey["key"].as_u64().unwrap_or(0);
        if let KeyEvent::Modifier(key, pressed) = e {
            if key == want {
                if pressed && !self.down {
                    self.down = true;
                    return Some(Action::Press);
                }
                if !pressed && self.down {
                    self.down = false;
                    return Some(Action::Release);
                }
            }
        }
        None
    }
}

/// 管理兩種快捷鍵。要在主執行緒建立和修改。
pub struct Hotkeys {
    manager: Option<GlobalHotKeyManager>,
    combo: Option<HotKey>,
    stop: HotKey,
    pub watcher: Arc<Mutex<Watcher>>,
    on_action: Arc<dyn Fn(Action) + Send + Sync>,
    monitor_on: bool,
}

impl Hotkeys {
    /// monitor：要不要開系統按鍵監聽（Mac 要輔助使用權限；沒權限就不開，免得系統一直問）。
    pub fn new(cfg: &Value, on_action: Arc<dyn Fn(Action) + Send + Sync>, monitor: bool) -> Self {
        let manager = GlobalHotKeyManager::new().map_err(|e| println!("快捷鍵無法使用：{e}")).ok();
        let stop = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyS);
        if let Some(m) = &manager {
            if let Err(e) = m.register(stop) {
                println!("停止朗讀快捷鍵註冊失敗：{e}");
            }
        }
        let watcher = Arc::new(Mutex::new(Watcher::new(cfg.clone())));
        let mut me = Hotkeys { manager, combo: None, stop, watcher: watcher.clone(), on_action: on_action.clone(), monitor_on: false };
        me.set(cfg);
        let stop_id = stop.id();
        let me_combo = Arc::new(Mutex::new(me.combo.map(|h| h.id())));
        COMBO_ID.lock().unwrap().replace(me_combo.clone());
        let act = on_action.clone();
        let on_action2 = on_action.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.id == stop_id {
                if e.state == HotKeyState::Pressed {
                    act(Action::StopSpeaking);
                }
                return;
            }
            let combo = COMBO_ID.lock().unwrap().as_ref().and_then(|c| *c.lock().unwrap());
            if Some(e.id) == combo {
                act(if e.state == HotKeyState::Pressed { Action::Press } else { Action::Release });
            }
        }));
        let _ = (on_action2, watcher);
        if monitor {
            me.enable_monitor();
        } else {
            println!("沒有輔助使用權限：fn 這類單鍵快捷鍵和錄新快捷鍵先不能用，一般組合鍵照常");
        }
        me
    }

    /// 打開系統按鍵監聽（主執行緒）。拿到輔助使用權限之後呼叫，不用重開程式。
    pub fn enable_monitor(&mut self) {
        if self.monitor_on {
            return;
        }
        self.monitor_on = true;
        native::start(self.watcher.clone(), self.on_action.clone());
    }

    /// 換快捷鍵。
    pub fn set(&mut self, cfg: &Value) {
        if let (Some(m), Some(old)) = (&self.manager, self.combo.take()) {
            let _ = m.unregister(old);
        }
        self.watcher.lock().unwrap().hotkey = cfg.clone();
        if let Some(hk) = to_hotkey(cfg) {
            if let Some(m) = &self.manager {
                match m.register(hk) {
                    Ok(()) => self.combo = Some(hk),
                    Err(e) => println!("快捷鍵 {} 註冊失敗：{e}", describe(cfg)),
                }
            }
        }
        if let Some(c) = COMBO_ID.lock().unwrap().as_ref() {
            *c.lock().unwrap() = self.combo.map(|h| h.id());
        }
        let _ = self.stop;
    }

    pub fn record(&self) {
        self.watcher.lock().unwrap().recording = true;
    }
}

static COMBO_ID: Mutex<Option<Arc<Mutex<Option<u32>>>>> = Mutex::new(None);

#[cfg(target_os = "macos")]
mod native {
    use super::{Action, KeyEvent, Watcher, MODIFIER_KEYS};
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::ptr::NonNull;
    use std::sync::{Arc, Mutex};

    const KEY_DOWN: u64 = 1 << 10;
    const FLAGS: u64 = 1 << 12;

    /// NSEvent 全域監聽（主執行緒呼叫）。
    pub fn start(watcher: Arc<Mutex<Watcher>>, on_action: Arc<dyn Fn(Action) + Send + Sync>) {
        let block = RcBlock::new(move |e: NonNull<AnyObject>| {
            let e = e.as_ptr();
            let (kind, key, flags): (usize, u16, usize) = unsafe { (msg_send![e, r#type], msg_send![e, keyCode], msg_send![e, modifierFlags]) };
            let (key, flags) = (key as u64, flags as u64);
            let ev = match kind {
                10 => KeyEvent::Down(key, flags),
                12 => match MODIFIER_KEYS.iter().find(|m| m.0 == key) {
                    Some(m) => KeyEvent::Modifier(key, flags & m.2 != 0),
                    None => return,
                },
                _ => return,
            };
            let a = watcher.lock().unwrap().on_event(ev);
            if let Some(a) = a {
                on_action(a);
            }
        });
        unsafe {
            let monitor: *mut AnyObject = msg_send![class!(NSEvent), addGlobalMonitorForEventsMatchingMask: KEY_DOWN | FLAGS, handler: &*block];
            if monitor.is_null() {
                println!("按鍵監聽沒開成（可能還沒有輔助使用權限）");
            } else {
                let _: *mut AnyObject = msg_send![monitor, retain];
            }
        }
        std::mem::forget(block);
    }
}

#[cfg(windows)]
mod native {
    use super::{mac_key_from_vk, Action, KeyEvent, Watcher, CMD, CTRL, MODIFIER_KEYS, OPT, SHIFT};
    use std::sync::{Arc, Mutex, OnceLock};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, SetWindowsHookExW, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    struct Ctx {
        watcher: Arc<Mutex<Watcher>>,
        on_action: Arc<dyn Fn(Action) + Send + Sync>,
    }
    static CTX: OnceLock<Ctx> = OnceLock::new();

    fn held(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    fn mods() -> u64 {
        let mut m = 0;
        if held(0x11) { m |= CTRL }
        if held(0x12) { m |= OPT }
        if held(0x10) { m |= SHIFT }
        if held(0x5B) || held(0x5C) { m |= CMD }
        m
    }

    unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            if let Some(ctx) = CTX.get() {
                let k = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                let msg = wparam.0 as u32;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if let Some(key) = mac_key_from_vk(k.vkCode) {
                    let ev = if MODIFIER_KEYS.iter().any(|m| m.0 == key) {
                        (down || up).then(|| KeyEvent::Modifier(key, down))
                    } else {
                        down.then(|| KeyEvent::Down(key, mods()))
                    };
                    if let Some(ev) = ev {
                        let a = ctx.watcher.lock().unwrap().on_event(ev);
                        if let Some(a) = a {
                            let f = ctx.on_action.clone();
                            std::thread::spawn(move || f(a));
                        }
                    }
                }
            }
        }
        CallNextHookEx(Some(HHOOK::default()), code, wparam, lparam)
    }

    /// 低階鍵盤鉤子，自己一條執行緒跑訊息迴圈。
    pub fn start(watcher: Arc<Mutex<Watcher>>, on_action: Arc<dyn Fn(Action) + Send + Sync>) {
        let _ = CTX.set(Ctx { watcher, on_action });
        std::thread::spawn(|| unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), None, 0);
            if hook.is_err() {
                println!("鍵盤鉤子開不了");
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        });
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod native {
    pub fn start(_: std::sync::Arc<std::sync::Mutex<super::Watcher>>, _: std::sync::Arc<dyn Fn(super::Action) + Send + Sync>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_like_old_app() {
        if cfg!(target_os = "macos") {
            assert_eq!(describe(&json!({"key": 9, "mods": CTRL | OPT})), "⌃⌥V");
            assert_eq!(describe(&json!({"key": 49, "mods": OPT})), "⌥Space");
            assert_eq!(describe(&json!({"key": 61, "mods": 0, "modifier_only": true})), "右 Option");
            assert_eq!(describe(&json!({"key": 63, "mods": 0, "modifier_only": true})), "fn");
            assert_eq!(describe(&json!({"key": 96, "mods": 0})), "F5");
        }
    }

    #[test]
    fn combo_maps_to_global_hotkey() {
        let hk = to_hotkey(&json!({"key": 9, "mods": CTRL | OPT})).unwrap();
        assert_eq!(hk, HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyV));
        assert!(to_hotkey(&json!({"key": 63, "mods": 0, "modifier_only": true})).is_none());
        assert_eq!(mac_key_from_vk(0x56), Some(9));
        assert_eq!(mac_key_from_vk(0xA5), Some(61));
    }

    #[test]
    fn modifier_only_press_release_and_record() {
        let mut w = Watcher::new(json!({"key": 63, "mods": 0, "modifier_only": true}));
        assert_eq!(w.on_event(KeyEvent::Modifier(63, true)), Some(Action::Press));
        assert_eq!(w.on_event(KeyEvent::Modifier(63, true)), None);
        assert_eq!(w.on_event(KeyEvent::Modifier(63, false)), Some(Action::Release));
        assert_eq!(w.on_event(KeyEvent::Modifier(61, true)), None);
        w.recording = true;
        assert_eq!(w.on_event(KeyEvent::Down(96, 0)), Some(Action::Recorded(json!({"key": 96, "mods": 0}))));
        w.recording = true;
        assert_eq!(w.on_event(KeyEvent::Modifier(61, true)), Some(Action::Recorded(json!({"key": 61, "mods": 0, "modifier_only": true}))));
    }
}
