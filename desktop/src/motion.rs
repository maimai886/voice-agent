//! 光球的移動：決定現在該飄到哪裡（關注的位置），用彈簧動畫移過去，並算出視線方向給畫面用。從 motion.py 移植。
//! 座標左上角為原點（Mac 用點，Windows 用像素）。視窗只在「飛過去」的時候移動；原地的漂浮畫在畫面裡。

use crate::automation::{Automation, Rect, Screen};
use crate::controller::Controller;
use crate::orb::Rng;
use crate::util::now;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SENT_FLY: f64 = 1.6;
const STIFF: f64 = 0.012;
const DAMP: f64 = 0.88;
const MAX_SPEED: f64 = 30.0;
const CURL: f64 = 0.035;

#[derive(Default, Clone)]
struct Plan {
    goal: Option<(f64, f64)>,
    gaze: Option<(f64, f64)>,
    screens: Vec<Screen>,
}

pub struct Mover {
    ctl: Arc<Controller>,
    hands: Arc<dyn Automation>,
    /// 視窗邊長（螢幕座標單位）
    pub size: f64,
    /// 螢幕座標單位跟點的比例：Mac 1，Windows 是縮放比例
    pub unit: f64,
    pub follow: AtomicBool,
    plan: Mutex<Plan>,
    pos: Option<[f64; 2]>,
    vel: [f64; 2],
    curl: Option<f64>,
    origin: Option<(i64, i64)>,
    near: Option<bool>,
    rng: Rng,
}

/// 每一格要對視窗做的事。
pub struct Tick {
    pub move_to: Option<(f64, f64)>,
    pub ignore_mouse: Option<bool>,
    pub look: [f32; 2],
    pub vel: [f32; 2],
}

/// 決定目標：(目標點, 看的點)。純計算，方便測試。
pub fn plan(state: &str, target: &str, follow: bool, sent_ago: f64, size: f64, mouse: (f64, f64), screens: &[Screen],
            rects: impl FnOnce() -> (Option<Rect>, Option<Rect>)) -> ((f64, f64), (f64, f64)) {
    let s = size;
    let home = home(size, screens);
    if !follow || matches!(state, "off" | "warming" | "loading") {
        return (home, mouse);
    }
    if matches!(state, "listening" | "hearing") || target == "chat" {
        // 飄在滑鼠右上方，像在旁邊看著你；靠近螢幕邊緣就換到另一邊
        let width = screens.first().map_or(1920.0, |sc| sc.frame.2);
        let dx = if mouse.0 < width - s * 1.2 { s * 0.75 } else { -s * 0.75 };
        return ((mouse.0 + dx, mouse.1 - s * 0.55), mouse);
    }
    let (win, prompt) = rects();
    let Some((wx, wy, ww, wh)) = win else { return (home, mouse) };
    if sent_ago < SENT_FLY {
        if let Some((px, py, pw, ph)) = prompt {
            return ((px + pw - s * 0.2, py - s * 0.35), (px + pw * 0.5, py + ph * 0.5));
        }
    }
    if state == "thinking" {
        return ((wx + ww - s * 0.25, wy + s * 0.2), (wx + ww * 0.5, wy + wh * 0.5));
    }
    // 念回覆、等你回答：待在視窗右邊、回覆區旁
    ((wx + ww + s * 0.15, wy + wh * 0.55), (wx + ww * 0.6, wy + wh * 0.5))
}

/// 主螢幕右下角。
pub fn home(size: f64, screens: &[Screen]) -> (f64, f64) {
    let (x, y, w, h) = screens.first().map_or((0.0, 0.0, 1920.0, 1080.0), |s| s.visible);
    (x + w - size * 0.5 - 8.0, y + h - size * 0.5 - 8.0)
}

/// 不要跑出螢幕：找離目標最近的螢幕，夾在範圍內。
pub fn clamp(x: f64, y: f64, size: f64, screens: &[Screen]) -> (f64, f64) {
    let mut best: Option<(f64, f64, f64)> = None;
    for sc in screens {
        let (fx, fy, fw, fh) = sc.frame;
        let cx = x.max(fx + size * 0.3).min(fx + fw - size * 0.3);
        let cy = y.max(fy + size * 0.3).min(fy + fh - size * 0.3);
        let d = (cx - x).powi(2) + (cy - y).powi(2);
        if best.map_or(true, |b| d < b.0) {
            best = Some((d, cx, cy));
        }
    }
    best.map_or((x, y), |b| (b.1, b.2))
}

impl Mover {
    pub fn new(ctl: Arc<Controller>, hands: Arc<dyn Automation>, size: f64, unit: f64) -> Arc<Mutex<Self>> {
        let screens = hands.screens();
        let m = Arc::new(Mutex::new(Mover {
            ctl, hands, size, unit, follow: AtomicBool::new(true), plan: Mutex::new(Plan { screens, ..Default::default() }),
            pos: None, vel: [0.0; 2], curl: None, origin: None, near: None, rng: Rng::new(now() as u64),
        }));
        // 決定目標：背景執行緒，每 0.2 秒
        let (ctl, hands) = {
            let g = m.lock().unwrap();
            (g.ctl.clone(), g.hands.clone())
        };
        let weak = Arc::downgrade(&m);
        std::thread::spawn(move || loop {
            let Some(me) = weak.upgrade() else { return };
            let follow = me.lock().unwrap().follow.load(Ordering::Relaxed);
            let screens = hands.screens();
            let mouse = hands.mouse();
            let (target, sent_at) = {
                let s = ctl.st.lock().unwrap();
                (s.target.clone(), s.sent_at)
            };
            let state = ctl.state_name();
            let (goal, gaze) = plan(&state, &target, follow, now() - sent_at, size, mouse, &screens, || hands.app_rects(&target));
            *me.lock().unwrap().plan.lock().unwrap() = Plan { goal: Some(goal), gaze: Some(gaze), screens };
            drop(me);
            std::thread::sleep(Duration::from_millis(200));
        });
        m
    }

    /// 每秒 60 次：彈簧動畫。
    pub fn tick(&mut self) -> Tick {
        let plan = self.plan.lock().unwrap().clone();
        let u = self.unit;
        let home = home(self.size, &plan.screens);
        if self.pos.is_none() {
            self.pos = Some([home.0, home.1]);
        }
        let mut pos = self.pos.unwrap();
        let g = plan.goal.unwrap_or(home);
        let goal = clamp(g.0, g.1, self.size, &plan.screens);
        let (dx, dy) = (goal.0 - pos[0], goal.1 - pos[1]);
        let dist = dx.hypot(dy);
        let speed = self.vel[0].hypot(self.vel[1]);
        let mut move_to = None;
        if self.origin.is_none() {
            move_to = Some(self.place(pos));
        }
        if dist < 2.0 * u && speed < 0.4 * u {
            // 到了就停：視窗只能停在整數像素，慢慢挪會一格一格跳；閒置的漂浮交給畫面去畫
            self.vel = [0.0, 0.0];
            self.curl = None;
        } else {
            if self.curl.is_none() {
                self.curl = Some(if self.rng.next() < 0.5 { -CURL } else { CURL });
            }
            let c = self.curl.unwrap();
            let k = (dist / (200.0 * u)).min(1.0);
            let ax = dx * STIFF - self.vel[1] * c * k;
            let ay = dy * STIFF + self.vel[0] * c * k;
            self.vel = [self.vel[0] * DAMP + ax, self.vel[1] * DAMP + ay];
            let lim = (MAX_SPEED * u / self.vel[0].hypot(self.vel[1]).max(1e-6)).min(1.0);
            self.vel = [self.vel[0] * lim, self.vel[1] * lim];
            pos = [pos[0] + self.vel[0], pos[1] + self.vel[1]];
            move_to = Some(self.place(pos));
        }
        self.pos = Some(pos);
        let move_to = move_to.filter(|o| {
            let r = (o.0.round() as i64, o.1.round() as i64);
            if Some(r) != self.origin {
                self.origin = Some(r);
                true
            } else {
                false
            }
        });
        // 只有滑鼠在光球本體上才接點擊，旁邊透明的地方讓點擊穿過去
        let m = self.hands.mouse();
        let near = (m.0 - pos[0]).hypot(m.1 - pos[1]) < self.size * 0.3;
        let ignore_mouse = if Some(near) != self.near {
            self.near = Some(near);
            Some(!near)
        } else {
            None
        };
        // 給畫面：視線方向（-1～1）、速度
        let look = plan.gaze.unwrap_or(m);
        let (lx, ly) = (look.0 - pos[0], look.1 - pos[1]);
        let d = lx.hypot(ly).max(1.0);
        let k = (d / (300.0 * u)).min(1.0) / d;
        Tick { move_to, ignore_mouse, look: [(lx * k) as f32, (ly * k) as f32], vel: [(self.vel[0] / u) as f32, (self.vel[1] / u) as f32] }
    }

    fn place(&self, pos: [f64; 2]) -> (f64, f64) {
        (pos[0] - self.size / 2.0, pos[1] - self.size / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        vec![Screen { frame: (0.0, 0.0, 1440.0, 900.0), visible: (0.0, 25.0, 1440.0, 875.0) }]
    }

    #[test]
    fn plan_targets() {
        let sc = screens();
        let none = || (None, None);
        // 關著：回右下角
        assert_eq!(plan("off", "app", true, 99.0, 180.0, (10.0, 10.0), &sc, none).0, (1440.0 - 98.0, 900.0 - 98.0));
        // 在聽：滑鼠右上方
        assert_eq!(plan("listening", "app", true, 99.0, 180.0, (100.0, 500.0), &sc, none).0, (235.0, 401.0));
        // 靠右邊：換到左邊
        assert_eq!(plan("listening", "app", true, 99.0, 180.0, (1400.0, 500.0), &sc, none).0.0, 1265.0);
        let rects = || (Some((100.0, 100.0, 800.0, 600.0)), Some((200.0, 600.0, 400.0, 80.0)));
        // 剛送出：輸入框右上角
        let (g, look) = plan("thinking", "app", true, 0.5, 180.0, (0.0, 0.0), &sc, rects);
        assert_eq!(g, (564.0, 537.0));
        assert_eq!(look, (400.0, 640.0));
        // 執行中：視窗右上角
        assert_eq!(plan("thinking", "app", true, 9.0, 180.0, (0.0, 0.0), &sc, rects).0, (855.0, 136.0));
        // 念回覆：視窗右邊
        assert_eq!(plan("speaking", "app", true, 9.0, 180.0, (0.0, 0.0), &sc, rects).0, (927.0, 430.0));
        // 不跟著：右下角
        assert_eq!(plan("speaking", "app", false, 9.0, 180.0, (0.0, 0.0), &sc, rects).0, home(180.0, &sc));
    }

    #[test]
    fn clamp_inside_screen() {
        assert_eq!(clamp(-50.0, 2000.0, 180.0, &screens()), (54.0, 846.0));
    }
}
