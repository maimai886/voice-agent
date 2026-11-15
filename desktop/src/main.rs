//! voice-agent：浮在最上層、會跟著動作移動的光球＋全域快捷鍵＋語音操控 Claude Code。
//! 點光球或按快捷鍵開始／結束語音模式，⌃⌥S 停止念，右鍵開選單。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod answers;
mod apps;
mod assistant;
mod audio;
mod automation;
mod brain;
mod claude_cli;
mod commands;
mod controller;
mod difflib;
mod gpu;
mod ears;
mod history;
mod hook;
mod hotkey;
mod memory;
mod menu;
mod motion;
mod mouth;
mod orb;
mod paths;
mod present;
mod projects;
mod server;
mod settings;
mod sidecar;
mod speakable;
mod util;

use controller::Controller;
use hotkey::{Action, Hotkeys};
use menu::{OrbMenu, ShellAction};
use motion::Mover;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

const SIZE: f64 = 180.0;
const FRAME: Duration = Duration::from_micros(16_667);

enum UserEvent {
    Hotkey(Action),
    /// 設定視窗按了某個選項（和右鍵選單同一組代號）
    Menu(String),
    Quit,
}

struct App {
    proxy: Arc<Mutex<EventLoopProxy<UserEvent>>>,
    ctl: Arc<Controller>,
    menu: Arc<OrbMenu>,
    follow: Arc<AtomicBool>,
    hands: Arc<dyn automation::Automation>,
    window: Option<Arc<Window>>,
    presenter: Option<present::Presenter>,
    gpu: Option<gpu::Gpu>,
    orb: Option<orb::Orb>,
    mover: Option<Arc<Mutex<Mover>>>,
    hotkeys: Option<Hotkeys>,
    tray: Option<tray_icon::TrayIcon>,
    trusted: bool,
    ax_checked: Instant,
    pixels: Vec<u8>,
    start: Instant,
    next: Instant,
    unit: f64,
}

fn quit() -> ! {
    println!("結束 voice-agent");
    sidecar::stop_all();
    // 不跑 C++ 的結束程序：whisper.cpp 的 Metal 在程式結束時會擋下來報錯
    #[cfg(unix)]
    unsafe {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        libc::_exit(0)
    }
    #[cfg(not(unix))]
    std::process::exit(0)
}

fn move_window(window: &Window, o: (f64, f64)) {
    if cfg!(windows) {
        window.set_outer_position(PhysicalPosition::new(o.0.round() as i32, o.1.round() as i32));
    } else {
        window.set_outer_position(LogicalPosition::new(o.0.round(), o.1.round()));
    }
}

impl App {
    fn create(&mut self, el: &ActiveEventLoop) {
        let scale0 = el.primary_monitor().map(|m| m.scale_factor()).unwrap_or(1.0);
        self.unit = if cfg!(windows) { scale0 } else { 1.0 };
        let size = SIZE * self.unit;
        let home = motion::home(size, &self.hands.screens());
        let origin = (home.0 - size / 2.0, home.1 - size / 2.0);
        let pos: winit::dpi::Position = if cfg!(windows) {
            PhysicalPosition::new(origin.0.round() as i32, origin.1.round() as i32).into()
        } else {
            LogicalPosition::new(origin.0.round(), origin.1.round()).into()
        };
        #[allow(unused_mut)]
        let mut attrs = WindowAttributes::default()
            .with_position(pos)
            .with_title("voice-agent")
            .with_inner_size(LogicalSize::new(SIZE, SIZE))
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_active(false)
            .with_visible(true);
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs = attrs.with_has_shadow(false).with_accepts_first_mouse(true);
        }
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_skip_taskbar(true).with_undecorated_shadow(false).with_no_redirection_bitmap(true);
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                println!("開不了視窗：{e}");
                quit();
            }
        };
        let scale = window.scale_factor();
        present::setup_window(&window);
        let mover = Mover::new(self.ctl.clone(), self.hands.clone(), size, self.unit);
        mover.lock().unwrap().follow.store(self.follow.load(Ordering::Relaxed), Ordering::Relaxed);
        self.gpu = if std::env::var_os("VOICE_CODER_CPU_ORB").is_some() { None } else { gpu::Gpu::new(window.clone()) };
        if self.gpu.is_none() {
            println!("光球改用 CPU 畫");
            self.presenter = present::Presenter::new(&window, scale);
        }
        self.orb = Some(orb::Orb::new(SIZE as f32, SIZE as f32, scale as f32, present::reduce_motion(), util::now() as u64));
        println!("光球視窗：大小 {:?}，位置 {:?}，縮放 {scale}，主螢幕右下 {home:?}", window.inner_size(), window.outer_position());
        self.window = Some(window);
        self.mover = Some(mover);
        // 快捷鍵（要在主執行緒建立）
        let proxy = self.proxy.clone();
        let on_action: Arc<dyn Fn(Action) + Send + Sync> = Arc::new(move |a| {
            let _ = proxy.lock().unwrap().send_event(UserEvent::Hotkey(a));
        });
        self.tray = make_tray();
        let monitor = self.hands.accessibility_ok(false);
        self.trusted = monitor;
        self.hotkeys = Some(Hotkeys::new(&self.menu.hotkey(), on_action, monitor));
    }

    fn draw(&mut self) {
        let (Some(window), Some(mover), Some(orb)) = (&self.window, &self.mover, &mut self.orb) else { return };
        let tick = mover.lock().unwrap().tick();
        if std::env::var_os("VOICE_CODER_DEBUG_WIN").is_some() && (self.start.elapsed().as_millis() / 16) % 120 == 0 {
            println!("視窗 {:?} {:?} move={:?}", window.inner_size(), window.outer_position(), tick.move_to);
            #[cfg(target_os = "macos")]
            {
                println!("{}", present::debug_frame(window));
            }
        }
        if let Some(o) = tick.move_to {
            move_window(window, o);
        }
        if let Some(ignore) = tick.ignore_mouse {
            let _ = window.set_cursor_hittest(!ignore);
        }
        let st = self.ctl.status();
        let input = orb::Input {
            state: st["state"].as_str().unwrap_or("off").to_string(),
            mic_level: st["mic_level"].as_f64().unwrap_or(0.0) as f32,
            tts_level: st["tts_level"].as_f64().unwrap_or(0.0) as f32,
            look: tick.look,
            vel: tick.vel,
        };
        let now = self.start.elapsed().as_secs_f64() * 1000.0;
        if let Some(g) = &mut self.gpu {
            orb.step(&input, now);
            g.draw(&orb.prims, orb.keep);
            return;
        }
        orb.frame(&input, now);
        present::pixels(orb, &mut self.pixels);
        let (w, h) = (orb.w, orb.h);
        if let Some(p) = &mut self.presenter {
            p.show(&self.pixels, w, h);
        }
    }

    fn handle_shell(&mut self, a: ShellAction) {
        match a {
            ShellAction::None => {}
            ShellAction::SetHotkey(hk) => {
                if let Some(h) = &mut self.hotkeys {
                    h.set(&hk);
                }
            }
            ShellAction::RecordHotkey => {
                if let Some(h) = &self.hotkeys {
                    h.record();
                }
            }
            ShellAction::ConfirmClearMemory => {
                if present::confirm("清除大腦的全部記憶？", "記住的事和對話摘要都會刪掉，不能復原。對話紀錄檔不會刪。", "清除", "取消") {
                    self.menu.clear_memory_confirmed();
                }
            }
            ShellAction::Quit => quit(),
            ShellAction::OpenSettings => open_settings(),
        }
    }

    fn drain_menu(&mut self) {
        while let Ok(e) = muda::MenuEvent::receiver().try_recv() {
            let a = self.menu.on_menu(e.id().0.as_str());
            if let Some(m) = &self.mover {
                m.lock().unwrap().follow.store(self.follow.load(Ordering::Relaxed), Ordering::Relaxed);
            }
            self.handle_shell(a);
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none() {
            self.create(el);
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let c = self.ctl.clone();
                std::thread::spawn(move || c.toggle());
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                if let Some(w) = &self.window {
                    let m = self.menu.build();
                    menu::popup(&m, w);
                }
                self.drain_menu();
            }
            WindowEvent::CloseRequested => quit(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let (Some(g), Some(w)) = (&mut self.gpu, &self.window) {
                    let s = w.inner_size();
                    g.resize(s.width, s.height, scale_factor as f32);
                }
            }
            WindowEvent::Resized(s) => {
                if let (Some(g), Some(w)) = (&mut self.gpu, &self.window) {
                    g.resize(s.width, s.height, w.scale_factor() as f32);
                }
            }
            _ => {}
        }
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, e: UserEvent) {
        match e {
            UserEvent::Hotkey(a) => match a {
                Action::Press => self.ctl.hotkey_press(),
                Action::Release => self.ctl.hotkey_release(),
                Action::StopSpeaking => self.ctl.stop_speaking(),
                Action::Recorded(cfg) => {
                    if let Some(h) = &mut self.hotkeys {
                        h.set(&cfg);
                    }
                    self.menu.hotkey_recorded(cfg);
                }
            },
            UserEvent::Menu(id) => {
                let a = self.menu.on_menu(&id);
                if let Some(m) = &self.mover {
                    m.lock().unwrap().follow.store(self.follow.load(Ordering::Relaxed), Ordering::Relaxed);
                }
                self.handle_shell(a);
            }
            UserEvent::Quit => quit(),
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.drain_menu();
        // 還沒有輔助使用權限：每 2 秒看一次（不跳詢問），一開就啟用單鍵快捷鍵和自動化，不用重開
        if !self.trusted && self.ax_checked.elapsed() >= Duration::from_secs(2) {
            self.ax_checked = Instant::now();
            if self.hands.accessibility_ok(false) {
                self.trusted = true;
                println!("輔助使用權限已開啟：啟用 fn 這類單鍵快捷鍵、找輸入框、打字、讀螢幕");
                self.ctl.st.lock().unwrap().warning.clear();
                if let Some(h) = &mut self.hotkeys {
                    h.enable_monitor();
                }
            }
        }
        let now = Instant::now();
        if now >= self.next {
            self.draw();
            self.next += FRAME;
            if self.next < now {
                self.next = now + FRAME;
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next));
    }
}

/// 從 .app 啟動時沒有終端機，記錄寫進 logs/native.log。
fn redirect_logs() {
    #[cfg(unix)]
    unsafe {
        let in_bundle = std::env::current_exe().map_or(false, |p| p.to_string_lossy().contains(".app/Contents/MacOS"));
        if in_bundle && libc::isatty(1) == 0 {
            let _ = std::fs::create_dir_all(paths::logs());
            if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(paths::logs().join("native.log")) {
                use std::os::fd::IntoRawFd;
                let fd = f.into_raw_fd();
                libc::dup2(fd, 1);
                libc::dup2(fd, 2);
            }
        }
    }
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::IntoRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Console::{GetConsoleWindow, SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
        if GetConsoleWindow().0.is_null() {
            let _ = std::fs::create_dir_all(paths::logs());
            if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(paths::logs().join("native.log")) {
                let h = HANDLE(f.into_raw_handle());
                let _ = SetStdHandle(STD_OUTPUT_HANDLE, h);
                let _ = SetStdHandle(STD_ERROR_HANDLE, h);
            }
        }
    }
}

fn apply_prefs(ctl: &Arc<Controller>, prefs: &serde_json::Map<String, Value>, follow: &AtomicBool) {
    use settings::{get_bool, get_str};
    ctl.st.lock().unwrap().target = get_str(prefs, "target");
    follow.store(get_bool(prefs, "follow"), Ordering::Relaxed);
    let mut voice = get_str(prefs, "voice");
    if !menu::available_voices().iter().any(|(id, _)| *id == voice) {
        voice = "zf_xiaoxiao".into();
    }
    ctl.mouth.set_voice(&voice);
    {
        let mut s = ctl.st.lock().unwrap();
        s.brain_on = get_bool(prefs, "brain");
        s.summarize = get_bool(prefs, "summarize");
        s.barge_in = get_bool(prefs, "barge");
    }
    ctl.set_hold_mode(get_bool(prefs, "hold"));
    ears::FAST.store(get_bool(prefs, "fast_asr"), Ordering::Relaxed);
    if let Some(b) = ctl.brain.get() {
        b.set_model(&get_str(prefs, "brain_model"));
    }
    ctl.set_wake(get_bool(prefs, "wake"));
}

fn main() {
    // Claude Code 的 hook（Windows 用；Mac 照用舊版 hooks/hook.py）
    if std::env::args().any(|a| a == "--hook") {
        return hook::run();
    }
    // 檢查有沒有輔助使用權限（不跳詢問），結果寫到標準輸出後結束；打包後確認權限還在用
    if std::env::args().any(|a| a == "--ax-check") {
        println!("輔助使用權限：{}", automation::current().accessibility_ok(false));
        return;
    }
    if std::env::args().any(|a| a == "--install-hooks") {
        match hook::install() {
            Ok(m) => println!("{m}"),
            Err(e) => println!("裝 hook 失敗：{e}"),
        }
        return;
    }
    redirect_logs();
    #[cfg(feature = "whisper")]
    if std::env::args().any(|a| a == "--bench-stt") {
        return bench::stt();
    }
    if std::env::args().any(|a| a == "--render-orb") {
        return bench::render_orb();
    }
    if std::env::args().any(|a| a == "--render-gpu") {
        return bench::render_gpu();
    }
    let event_loop = {
        let mut b = EventLoop::<UserEvent>::with_user_event();
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            b.with_activation_policy(ActivationPolicy::Accessory).with_default_menu(false);
        }
        b.build().expect("事件迴圈建立失敗")
    };
    let port = server::port();
    if sidecar::port_alive(port) {
        println!("埠號 {port} 已經有人在用：舊版 voice-coder 或另一個 voice-agent 還開著");
        present::confirm("voice-agent 已經開著", "舊版 voice-coder 或另一個 voice-agent 還在執行（兩個用同一個埠號）。先從它的右鍵選單結束，再開這一個。", "好", "取消");
        std::process::exit(1);
    }

    let hands: Arc<dyn automation::Automation> = Arc::from(automation::current());
    let out = if std::env::var_os("VOICE_CODER_NO_SPEAKER").is_some() {
        None
    } else {
        audio::Output::open().map_err(|e| println!("喇叭開不了：{e}")).ok()
    };
    let mouth = mouth::Mouth::new(out);
    let ears = Arc::new(ears::Ears { stt: std::sync::OnceLock::new() });
    let mut ctl0 = Controller::new(Some(ears.clone()), Arc::new(mouth.clone()), hands.clone());
    {
        let c = Arc::get_mut(&mut ctl0).expect("中控只有一份");
        c.history = Some(history::History::new(paths::history_dir()));
        c.use_screen = true;
    }
    let ctl = ctl0;
    let weak = Arc::downgrade(&ctl);
    let listener = ears::Listener::new(
        Box::new(move |audio| {
            if let Some(c) = weak.upgrade() {
                c.on_utterance(&audio);
            }
        }),
        true,
    );
    let m2 = mouth.clone();
    *listener.echo_fn.lock().unwrap() = Box::new(move || mouth_level(&m2) / 6.0);
    let weak = Arc::downgrade(&ctl);
    *listener.barge_fn.lock().unwrap() = Some(Box::new(move || {
        if let Some(c) = weak.upgrade() {
            c.on_barge();
        }
    }));
    let _ = ctl.listener.set(listener);
    let roots = ctl.project_roots.clone();
    let brain = brain::Brain::new(Box::new(move || projects::list_projects(&roots).into_iter().map(|(n, _)| n).collect()));
    let _ = ctl.brain.set(Arc::new(brain.clone()));
    ctl.st.lock().unwrap().ready = false;
    ctl.start_speaker();

    let prefs = settings::load(&paths::settings_file());
    let follow = Arc::new(AtomicBool::new(true));
    apply_prefs(&ctl, &prefs, &follow);
    let menu = Arc::new(OrbMenu { ctl: ctl.clone(), prefs: Mutex::new(prefs), path: paths::settings_file(), follow: follow.clone() });

    let proxy = Arc::new(Mutex::new(event_loop.create_proxy()));
    let p2 = proxy.clone();
    let p3 = proxy.clone();
    let m2 = menu.clone();
    let shell = server::Shell {
        quit: Arc::new(move || {
            let _ = p2.lock().unwrap().send_event(UserEvent::Quit);
        }),
        settings: Arc::new(move || m2.snapshot()),
        act: Arc::new(move |id| {
            let _ = p3.lock().unwrap().send_event(UserEvent::Menu(id));
        }),
    };
    if let Err(e) = server::serve(ctl.clone(), port, shell) {
        println!("本機 HTTP 開不了：{e}");
        std::process::exit(1);
    }
    // 權限只在老闆自己打開正式的 .app 時問一次；開發時只檢查、不跳詢問
    let trusted = first_run_permissions(&*hands);
    if !trusted {
        println!("還沒有輔助使用權限：找輸入框、打字、讀螢幕、fn 之類的單鍵快捷鍵先不做");
        ctl.st.lock().unwrap().warning = "開啟輔助使用權限".into();
    }

    // 背景：開聲音小服務、載入模型、暖機
    {
        let ctl = ctl.clone();
        let mouth = mouth.clone();
        let ears = ears.clone();
        let brain = brain.clone();
        std::thread::spawn(move || {
            if cfg!(target_os = "macos") {
                sidecar::start_qwen();
            }
            if let Some(p) = sidecar::start_kokoro() {
                mouth.set_kokoro_port(p);
            }
            let t = Instant::now();
            #[cfg(feature = "whisper")]
            match ears::Whisper::load(&paths::models(), true) {
                Ok(w) => {
                    use ears::Transcriber;
                    let z = vec![0.0f32; ears::FS];
                    w.transcribe(&z, true);
                    let fast = ears::FAST.load(Ordering::Relaxed);
                    ears::FAST.store(!fast, Ordering::Relaxed);
                    w.transcribe(&z, false);
                    ears::FAST.store(fast, Ordering::Relaxed);
                    w.transcribe(&z, false);
                    let _ = ears.stt.set(Box::new(w));
                    println!("聽寫模型載入 {:.1} 秒", t.elapsed().as_secs_f64());
                }
                Err(e) => println!("聽寫模型載入失敗：{e}（模型放在 {}）", paths::models().display()),
            }
            std::thread::spawn(move || {
                use brain::BrainApi;
                brain.warm_up()
            });
            mouth.warm_up();
            ctl.st.lock().unwrap().ready = true;
            println!("準備好了：點光球或按快捷鍵開始語音模式");
        });
    }

    let mut app = App {
        proxy,
        ctl,
        menu,
        follow,
        hands,
        window: None,
        presenter: None,
        gpu: None,
        orb: None,
        mover: None,
        hotkeys: None,
        tray: None,
        trusted: true,
        ax_checked: Instant::now(),
        pixels: vec![],
        start: Instant::now(),
        next: Instant::now(),
        unit: 1.0,
    };
    let _ = event_loop.run_app(&mut app);
    quit();
}

fn in_app_bundle() -> bool {
    std::env::current_exe().map_or(false, |p| {
        let s = p.to_string_lossy().to_string();
        s.contains(".app/Contents/MacOS") || (cfg!(windows) && !s.contains("target"))
    })
}

const FIRST_RUN_NOTE: &str = "voice-agent 需要兩個權限，系統會各問一次：\n\n\
1. 輔助使用：找到 Claude App 的輸入框、幫你貼上送出、讀畫面上的對話標題、讓 fn 這類單鍵快捷鍵有反應。\n\
2. 麥克風：聽你講話。聲音只在這台電腦上轉成文字，不會上傳。\n\n\
按「好」之後會跳出系統詢問：輔助使用請到「系統設定 → 隱私權與安全性 → 輔助使用」打開 voice-agent，然後結束 voice-agent 再打開一次（之後不用重開也會自動生效，只是要等幾秒）。";

/// 第一次從正式的 .app 打開：先說明要哪些權限，再請系統問一次。開發時（不在 .app 裡）只檢查不詢問。
fn first_run_permissions(hands: &dyn automation::Automation) -> bool {
    if hands.accessibility_ok(false) {
        return true;
    }
    if !in_app_bundle() {
        return false;
    }
    let mark = paths::logs().join("native-權限說明已顯示.txt");
    if mark.exists() {
        return false;
    }
    let _ = std::fs::create_dir_all(paths::logs());
    let _ = std::fs::write(&mark, "第一次打開時已顯示權限說明\n");
    present::confirm("voice-agent 要用的權限", FIRST_RUN_NOTE, "好", "稍後");
    hands.accessibility_ok(true)
}

/// 系統匣（Mac 選單列右上角、Windows 右下角）的小光球圖示和選單。
fn make_tray() -> Option<tray_icon::TrayIcon> {
    use muda::{Menu, MenuItem, PredefinedMenuItem};
    let n = 44usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f32 + 0.5 - n as f32 / 2.0).hypot(y as f32 + 0.5 - n as f32 / 2.0)) / (n as f32 / 2.0);
            let a = ((1.0 - d) * 2.2).clamp(0.0, 1.0);
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[(186.0 + 69.0 * (1.0 - d)) as u8, 230, 253, (a * 255.0) as u8]);
        }
    }
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &MenuItem::with_id("toggle", "開始／結束對話", true, None),
        &MenuItem::with_id("stop", "停止朗讀", true, None),
        &MenuItem::with_id("settings", "設定…", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("quit", "結束 voice-agent", true, None),
    ]);
    let icon = tray_icon::Icon::from_rgba(rgba, n as u32, n as u32).ok()?;
    tray_icon::TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("voice-agent")
        .with_menu(Box::new(menu))
        .build()
        .map_err(|e| println!("系統匣圖示建不了：{e}"))
        .ok()
}

static SETTINGS_APP: Mutex<Option<std::process::Child>> = Mutex::new(None);

/// 開設定視窗（另一個程式 voice-agent-settings，和這個執行檔放在一起）。已經開著就不再開。
fn open_settings() {
    let mut g = SETTINGS_APP.lock().unwrap();
    if let Some(c) = g.as_mut() {
        if matches!(c.try_wait(), Ok(None)) {
            return;
        }
    }
    let name = if cfg!(windows) { "voice-agent-settings.exe" } else { "voice-agent-settings" };
    let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name))) else { return };
    match std::process::Command::new(&exe).arg("--port").arg(server::port().to_string()).spawn() {
        Ok(c) => *g = Some(c),
        Err(e) => println!("開不了設定視窗 {}：{e}", exe.display()),
    }
}

fn mouth_level(m: &Arc<mouth::Mouth>) -> f32 {
    use mouth::MouthApi;
    m.level()
}

mod bench {
    //! 量聽寫速度：voice-agent --bench-stt 檔案.wav …
    #[cfg(feature = "whisper")]
    use crate::ears::{Transcriber, Whisper, FAST, FS};
    #[cfg(feature = "whisper")]
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    #[cfg(feature = "whisper")]
    fn read_wav(p: &str) -> Vec<f32> {
        let mut r = hound::WavReader::open(p).expect("讀不了 wav");
        let spec = r.spec();
        let x: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
            hound::SampleFormat::Int => r.samples::<i32>().map(|s| s.unwrap() as f32 / (1i64 << (spec.bits_per_sample - 1)) as f32).collect(),
        };
        let ch = spec.channels as usize;
        let mono: Vec<f32> = x.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
        let mut rs = crate::audio::Resampler::new(spec.sample_rate, FS as u32);
        let mut out = vec![];
        rs.process(&mono, &mut out);
        out
    }

    /// 把光球畫成圖（深色底），和網頁版比對：voice-agent --render-orb 狀態 輸出.png [秒數]
    pub fn render_orb() {
        let a: Vec<String> = std::env::args().skip_while(|a| a != "--render-orb").skip(1).collect();
        let state = a.first().cloned().unwrap_or("listening".into());
        let out = a.get(1).cloned().unwrap_or("/tmp/orb.png".into());
        let secs: f64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(3.0);
        let mut o = crate::orb::Orb::new(180.0, 180.0, 2.0, false, 42);
        let st = crate::orb::Input { state, mic_level: 0.25, tts_level: 0.25, ..Default::default() };
        let t = Instant::now();
        let n = (secs * 60.0) as usize;
        for i in 0..n {
            o.frame(&st, i as f64 * 1000.0 / 60.0);
        }
        let per = t.elapsed().as_secs_f64() / n as f64 * 1000.0;
        let mut px = vec![];
        o.rgba8(&mut px);
        for c in px.chunks_mut(4) {
            let a = c[3] as u32;
            for k in 0..3 {
                c[k] = (c[k] as u32 + 0x20 * (255 - a) / 255).min(255) as u8;
            }
            c[3] = 255;
        }
        crate::orb::save_png(std::path::Path::new(&out), o.w, o.h, &px).unwrap();
        println!("每格 {per:.2} 毫秒，存到 {out}");
    }

    /// 用和視窗同一條 GPU 管線畫到離屏圖，存成預乘透明度的原始 RGBA（比對用，不開視窗、不碰任何權限）：
    /// voice-agent --render-gpu 狀態 輸出.rgba 縮放 [格數]
    /// 第一格用 loading（網頁版載入時的狀態），跟網頁版的順序一樣。
    pub fn render_gpu() {
        let a: Vec<String> = std::env::args().skip_while(|a| a != "--render-gpu").skip(1).collect();
        let state = a.first().cloned().unwrap_or("listening".into());
        let out = a.get(1).cloned().unwrap_or("/tmp/orb.rgba".into());
        let dpr: f32 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let frames: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(180);
        let seed: u64 = std::env::var("ORB_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(42);
        let size = (180.0 * dpr) as u32;
        let mut g = crate::gpu::Gpu::offscreen(size, size, dpr).expect("GPU");
        let mut o = crate::orb::Orb::new(180.0, 180.0, dpr, false, seed);
        let mut st = crate::orb::Input { state: "loading".into(), mic_level: 0.25, tts_level: 0.25, ..Default::default() };
        let t = Instant::now();
        for i in 0..=frames {
            if i == 1 {
                st.state = state.clone();
            }
            o.step(&st, i as f64 * 1000.0 / 60.0);
            g.draw(&o.prims, o.keep);
        }
        let px = g.read_rgba();
        std::fs::write(&out, &px).unwrap();
        println!("{size}x{size}，每格 {:.2} 毫秒，存到 {out}", t.elapsed().as_secs_f64() * 1000.0 / frames as f64);
    }

    #[cfg(feature = "whisper")]
    pub fn stt() {
        let files: Vec<String> = std::env::args().skip_while(|a| a != "--bench-stt").skip(1).collect();
        let t = Instant::now();
        let w = Whisper::load(&crate::paths::models(), true).expect("模型");
        println!("載入 {:.2} 秒", t.elapsed().as_secs_f64());
        let z = vec![0.0f32; FS];
        for fast in [true, false] {
            FAST.store(fast, Ordering::Relaxed);
            w.transcribe(&z, false);
            for f in &files {
                let a = read_wav(f);
                let t = Instant::now();
                let text = w.transcribe(&a, false);
                println!("{}\t{:.2} 秒\t{:.1} 秒聲音\t{}", if fast { "small" } else { "large-v3-turbo" }, t.elapsed().as_secs_f64(), a.len() as f32 / FS as f32, crate::ears::clean(&text));
            }
        }
    }
}
