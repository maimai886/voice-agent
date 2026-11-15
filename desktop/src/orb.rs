//! 光球的畫面：從 ui/orb.html 的 canvas 動畫一行一行移植。粒子球、光暈、呼吸、四處張望、眨眼、漂浮、拖尾、聲音漣漪。
//! 自己用 CPU 畫在一塊預乘透明度的浮點畫布上（畫面只有 180×180），再交給視窗顯示。

use std::f32::consts::PI;

#[derive(Clone, Copy)]
struct Look {
    core: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    r: f32,
    spin: f32,
    shape: usize, // 0 球、1 軌道、2 光環
}

fn hex(h: &str) -> [f32; 3] {
    let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f32;
    [v(1), v(3), v(5)]
}

fn look(state: &str) -> Look {
    let (core, p1, p2, r, spin, shape) = match state {
        "warming" => ("#94a3b8", "#64748b", "#94a3b8", 0.62, 0.15, 0),
        "listening" => ("#bae6fd", "#38bdf8", "#a5b4fc", 0.92, 0.35, 0),
        "hearing" => ("#ccfbf1", "#2dd4bf", "#67e8f9", 0.98, 0.55, 0),
        "thinking" => ("#e9d5ff", "#a78bfa", "#60a5fa", 0.85, 0.9, 1),
        "speaking" => ("#fef3c7", "#fbbf24", "#fde68a", 0.95, 0.45, 0),
        "asking" => ("#fce7f3", "#f472b6", "#c4b5fd", 0.9, 0.3, 2),
        "loading" => ("#475569", "#334155", "#475569", 0.5, 0.1, 0),
        _ => ("#8b95a8", "#475569", "#7c8aa5", 0.58, 0.10, 0),
    };
    Look { core: hex(core), p1: hex(p1), p2: hex(p2), r, spin, shape }
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn mix_rgb(c: [f32; 3], t: [f32; 3], k: f32) -> [f32; 3] {
    [lerp(c[0], t[0], k), lerp(c[1], t[1], k), lerp(c[2], t[2], k)]
}

/// 小亂數產生器，粒子和眨眼用。
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

struct Particle {
    u: [f32; 3],
    pos: [f32; 3],
    phase: f32,
    jitter: f32,
    ring: usize,
    ang: f32,
    tone: f32,
    size: f32,
}

struct Ripple {
    r: f32,
    a: f32,
}

/// 一格要畫的東西（CSS 像素座標），GPU 和 CPU 都照這份清單畫。
#[derive(Clone, Copy, Debug)]
pub enum Prim {
    /// 放射狀漸層的圓：(位置, 顏色 0～255, 透明度)，最多 4 段
    Radial { cx: f32, cy: f32, r: f32, stops: [(f32, [f32; 3], f32); 4], n: usize },
    /// 實心圓
    Disc { cx: f32, cy: f32, r: f32, c: [f32; 3], a: f32 },
    /// 圓環
    Ring { cx: f32, cy: f32, r: f32, w: f32, c: [f32; 3], a: f32 },
}

fn radial(cx: f32, cy: f32, r: f32, st: &[(f32, [f32; 3], f32)]) -> Prim {
    let mut stops = [(1.0, [0.0; 3], 0.0); 4];
    stops[..st.len()].copy_from_slice(st);
    Prim::Radial { cx, cy, r, stops, n: st.len() }
}

/// 每一格要用的狀態，對應網頁版從 /status 拿到的欄位。
#[derive(Clone, Debug)]
pub struct Input {
    pub state: String,
    pub mic_level: f32,
    pub tts_level: f32,
    pub look: [f32; 2],
    pub vel: [f32; 2],
}

impl Default for Input {
    fn default() -> Self {
        Input { state: "loading".into(), mic_level: 0.0, tts_level: 0.0, look: [0.0; 2], vel: [0.0; 2] }
    }
}

pub struct Orb {
    pub w: usize,
    pub h: usize,
    dpr: f32,
    css_w: f32,
    css_h: f32,
    pub buf: Vec<f32>,
    /// 這一格要畫的東西
    pub prims: Vec<Prim>,
    /// 上一格保留多少（拖尾）
    pub keep: f32,
    rng: Rng,
    calm: bool,
    p: Vec<Particle>,
    t: f32,
    level: f32,
    core: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    radius: f32,
    spin: f32,
    rot_y: f32,
    rot_x: f32,
    mix: [f32; 3],
    gaze: [f32; 2],
    vel: [f32; 2],
    last_ms: f64,
    glance: [f32; 2],
    glance_until: f32,
    glance_gap: f32,
    next_blink: f32,
    blink_at: f32,
    ripples: Vec<Ripple>,
    last_ripple: f32,
    prev_level: f32,
}

impl Orb {
    pub fn new(css_w: f32, css_h: f32, dpr: f32, calm: bool, seed: u64) -> Self {
        let dpr = dpr.clamp(1.0, 2.0);
        let (w, h) = ((css_w * dpr) as usize, (css_h * dpr) as usize);
        let mut rng = Rng::new(seed);
        const N: usize = 360;
        let p = (0..N)
            .map(|i| {
                let y = 1.0 - (i as f32 / (N - 1) as f32) * 2.0;
                let rr = (1.0 - y * y).max(0.0).sqrt();
                let th = i as f32 * 2.399963;
                Particle {
                    u: [th.cos() * rr, y, th.sin() * rr],
                    pos: [0.0; 3],
                    phase: rng.next() * PI * 2.0,
                    jitter: 0.6 + rng.next() * 0.8,
                    ring: i % 3,
                    ang: rng.next() * PI * 2.0,
                    tone: rng.next(),
                    size: 0.5 + rng.next() * 0.9,
                }
            })
            .collect();
        let off = look("off");
        Orb {
            w, h, dpr, css_w, css_h, buf: vec![0.0; w * h * 4], prims: vec![], keep: 0.68, rng, calm, p, t: 0.0, level: 0.0,
            core: off.core, p1: off.p1, p2: off.p2, radius: off.r, spin: off.spin, rot_y: 0.0, rot_x: 0.35,
            mix: [1.0, 0.0, 0.0], gaze: [0.0; 2], vel: [0.0; 2], last_ms: 0.0, glance: [0.0; 2], glance_until: 0.0,
            glance_gap: 2.0, next_blink: 3.0, blink_at: -10.0, ripples: vec![], last_ripple: 0.0, prev_level: 0.0,
        }
    }

    /// 畫一格（CPU）。now_ms 是毫秒時間，跟網頁的 performance.now() 一樣用法。
    pub fn frame(&mut self, st: &Input, now_ms: f64) {
        self.step(st, now_ms);
        self.raster();
    }

    /// 把這一格的清單畫到 CPU 畫布上。
    pub fn raster(&mut self) {
        let keep = self.keep;
        self.buf.iter_mut().for_each(|v| *v *= keep);
        let prims = std::mem::take(&mut self.prims);
        for p in &prims {
            match *p {
                Prim::Radial { cx, cy, r, stops, n } => self.radial(cx, cy, r, &stops[..n]),
                Prim::Disc { cx, cy, r, c, a } => self.disc(cx, cy, r, c, a),
                Prim::Ring { cx, cy, r, w, c, a } => self.ring(cx, cy, r, w, c, a),
            }
        }
        self.prims = prims;
    }

    /// 只算動畫，產生這一格要畫的清單（GPU 用）。
    pub fn step(&mut self, st: &Input, now_ms: f64) {
        self.prims.clear();
        let look = look(&st.state);
        let want = match st.state.as_str() {
            "hearing" | "listening" => st.mic_level * 1.4,
            "speaking" => st.tts_level * 1.2,
            _ => 0.0,
        };
        self.level = lerp(self.level, want.min(1.0), if want > self.level { 0.35 } else { 0.12 });
        let speed = if self.calm { 0.3 } else { 1.0 };
        let last = if self.last_ms == 0.0 { now_ms } else { self.last_ms };
        let mut dt = (((now_ms - last) / 1000.0) as f32).min(0.05);
        if dt <= 0.0 {
            dt = 0.016;
        }
        self.last_ms = now_ms;
        self.t += dt * speed;
        let t = self.t;
        self.core = mix_rgb(self.core, look.core, 0.06);
        self.p1 = mix_rgb(self.p1, look.p1, 0.06);
        self.p2 = mix_rgb(self.p2, look.p2, 0.06);
        self.radius = lerp(self.radius, look.r, 0.06);
        self.spin = lerp(self.spin, look.spin, 0.05);
        for k in 0..3 {
            self.mix[k] = lerp(self.mix[k], if look.shape == k { 1.0 } else { 0.0 }, 0.05);
        }
        // 看的方向（滑鼠或關注的東西）、移動速度
        let v = st.vel;
        let mut g = st.look;
        let idle = matches!(st.state.as_str(), "off" | "listening" | "warming");
        if idle && t > self.glance_until + self.glance_gap {
            // 每隔幾秒隨便看一個方向，看一下再回來
            self.glance = [self.rng.next() * 2.0 - 1.0, self.rng.next() * 1.4 - 0.7];
            self.glance_until = t + 0.6 + self.rng.next() * 0.9;
            self.glance_gap = 2.0 + self.rng.next() * 4.0;
        }
        if idle && t < self.glance_until {
            g = self.glance;
        }
        self.gaze = [lerp(self.gaze[0], g[0], 0.07), lerp(self.gaze[1], g[1], 0.07)];
        // 眨眼：偶爾很快壓扁一下
        if t > self.next_blink {
            self.blink_at = t;
            self.next_blink = t + 3.0 + self.rng.next() * 5.0;
        }
        let bp = (t - self.blink_at) / 0.2;
        let blink = if (0.0..1.0).contains(&bp) { 1.0 - 0.22 * (PI * bp).sin() } else { 1.0 };
        // 呼吸般的上下漂浮，畫在畫面裡，可以停在半個像素
        let (cx, cy) = (self.css_w / 2.0, self.css_h / 2.0);
        let r_big = self.css_w.min(self.css_h) * 0.23;
        let cx0 = cx + (t * 0.7).sin() * 2.2 + (t * 1.9).sin() * 0.8;
        let cy0 = cy + (t * 1.1).sin() * 3.2 + (t * 0.37).sin() * 1.5;
        // 移動時順著方向拉長、側邊變窄
        let sp = self.vel[0].hypot(self.vel[1]);
        let (ux, uy) = if sp > 0.01 { (self.vel[0] / sp, self.vel[1] / sp) } else { (1.0, 0.0) };
        let stretch = 1.0 + sp.min(30.0) * 0.012;
        let shape = |ox: f32, oy: f32| -> (f32, f32) {
            let along = ox * ux + oy * uy;
            let side = -ox * uy + oy * ux;
            let (a, b) = (along * stretch, side / stretch.sqrt());
            (cx0 + a * ux - b * uy, cy0 + (a * uy + b * ux) * blink)
        };
        self.vel = [lerp(self.vel[0], v[0], 0.3), lerp(self.vel[1], v[1], 0.3)];
        self.rot_y += 0.01 * self.spin * speed;
        let tilt_target = if look.shape == 2 { 0.28 } else { 0.35 + (t * 0.3).sin() * 0.12 };
        self.rot_x = lerp(self.rot_x, tilt_target + self.gaze[1] * 0.25, 0.05);

        if self.level - self.prev_level > 0.08 && t - self.last_ripple > 0.12 && !self.calm {
            self.ripples.push(Ripple { r: self.radius * r_big * 0.9, a: 0.5 });
            self.last_ripple = t;
        }
        self.prev_level = self.level;

        // 上一格慢慢淡掉，留下拖尾
        self.keep = if self.calm { 0.0 } else { 0.68 };

        // 核心往看的方向偏，像在盯著看
        let ox = cx0 + self.gaze[0] * r_big * 0.18;
        let oy = cy0 + self.gaze[1] * r_big * 0.18;
        let level = self.level;
        let pulse = self.radius * r_big * (1.0 + level * 0.28 + (t * 2.0).sin() * 0.03);
        let p1 = self.p1;
        self.prims.push(radial(cx0, cy0, pulse * 1.9, &[(0.0, p1, 0.20 + level * 0.15), (0.45, p1, 0.07), (1.0, p1, 0.0)]));
        let cr = pulse * (0.4 + level * 0.08);
        let (core, p2) = (self.core, self.p2);
        self.prims.push(radial(ox, oy, cr * 1.6, &[(0.0, [255.0; 3], 0.42), (0.25, core, 0.45), (0.6, p2, 0.12), (1.0, p2, 0.0)]));

        let mut ripples = std::mem::take(&mut self.ripples);
        ripples.retain_mut(|w| {
            w.r += 1.4;
            w.a *= 0.94;
            self.prims.push(Prim::Ring { cx: cx0, cy: cy0, r: w.r, w: 1.2, c: p2, a: w.a });
            w.a >= 0.02
        });
        self.ripples = ripples;

        // 粒子：轉、透視投影；移動時後面的粒子跟不上，拉出尾巴
        let a = self.rot_y + self.gaze[0] * 0.4;
        let (cyr, syr, cxr, sxr) = (a.cos(), a.sin(), self.rot_x.cos(), self.rot_x.sin());
        let scale = self.radius * r_big;
        let mix = self.mix;
        let mut p = std::mem::take(&mut self.p);
        for q in p.iter_mut() {
            let tg = target(q, t, level, mix);
            for k in 0..3 {
                q.pos[k] = lerp(q.pos[k], tg[k], 0.09);
            }
            let [mut x, mut y, mut z] = q.pos;
            (x, z) = (x * cyr - z * syr, x * syr + z * cyr);
            (y, z) = (y * cxr - z * sxr, y * sxr + z * cxr);
            let persp = 2.6 / (2.6 - z);
            let depth = (z + 1.3) / 2.6;
            let lag = 1.6 * (0.3 + (1.0 - depth) * 0.7) * q.jitter;
            let (qx, qy) = shape(x * scale * persp, y * scale * persp);
            let (px, py) = (qx - self.vel[0] * lag, qy - self.vel[1] * lag);
            let alpha = 0.18 + depth * 0.75;
            let size = q.size * persp * (0.75 + level * 0.45);
            let c = if q.tone < 0.5 { p1 } else { p2 };
            self.prims.push(Prim::Disc { cx: px, cy: py, r: size * 1.9, c, a: alpha * 0.22 });
            self.prims.push(Prim::Disc { cx: px, cy: py, r: size * 0.6, c: mix_rgb(c, [255.0; 3], 0.5), a: alpha });
        }
        self.p = p;
    }

    #[inline]
    fn add(&mut self, i: usize, c: [f32; 3], a: f32) {
        let b = &mut self.buf[i * 4..i * 4 + 4];
        b[0] = (b[0] + c[0] / 255.0 * a).min(1.0);
        b[1] = (b[1] + c[1] / 255.0 * a).min(1.0);
        b[2] = (b[2] + c[2] / 255.0 * a).min(1.0);
        b[3] = (b[3] + a).min(1.0);
    }

    /// 放射狀漸層的圓，疊加（canvas 的 lighter）。stops：(位置, 顏色, 透明度)。
    fn radial(&mut self, cx: f32, cy: f32, r: f32, stops: &[(f32, [f32; 3], f32)]) {
        let d = self.dpr;
        let (cx, cy, r) = (cx * d, cy * d, r * d);
        if r <= 0.0 {
            return;
        }
        let x0 = ((cx - r).floor().max(0.0)) as usize;
        let x1 = ((cx + r).ceil().min(self.w as f32)) as usize;
        let y0 = ((cy - r).floor().max(0.0)) as usize;
        let y1 = ((cy + r).ceil().min(self.h as f32)) as usize;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let f = (dx * dx + dy * dy).sqrt() / r;
                if f >= 1.0 {
                    continue;
                }
                let k = stops.iter().position(|s| s.0 >= f).unwrap_or(stops.len() - 1).max(1);
                let (a, b) = (stops[k - 1], stops[k]);
                let u = ((f - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
                // 預乘後內插
                let alpha = lerp(a.2, b.2, u);
                let col = [lerp(a.1[0] * a.2, b.1[0] * b.2, u), lerp(a.1[1] * a.2, b.1[1] * b.2, u), lerp(a.1[2] * a.2, b.1[2] * b.2, u)];
                let i = y * self.w + x;
                let px = &mut self.buf[i * 4..i * 4 + 4];
                px[0] = (px[0] + col[0] / 255.0).min(1.0);
                px[1] = (px[1] + col[1] / 255.0).min(1.0);
                px[2] = (px[2] + col[2] / 255.0).min(1.0);
                px[3] = (px[3] + alpha).min(1.0);
            }
        }
    }

    /// 實心圓（反鋸齒）。很小的圓當成一個點，亮度照面積分配。
    fn disc(&mut self, cx: f32, cy: f32, r: f32, c: [f32; 3], a: f32) {
        let d = self.dpr;
        let (cx, cy, r) = (cx * d, cy * d, r * d);
        if a <= 0.0 || r <= 0.0 {
            return;
        }
        if r < 0.7 {
            let energy = (PI * r * r).min(1.0) * a;
            let (fx, fy) = (cx - 0.5, cy - 0.5);
            let (ix, iy) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - ix, fy - iy);
            for (dx, dy, wgt) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
                let (x, y) = (ix as i64 + dx, iy as i64 + dy);
                if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
                    self.add(y as usize * self.w + x as usize, c, energy * wgt);
                }
            }
            return;
        }
        let x0 = (cx - r - 1.0).floor().max(0.0) as usize;
        let x1 = ((cx + r + 1.0).ceil().max(0.0) as usize).min(self.w);
        let y0 = (cy - r - 1.0).floor().max(0.0) as usize;
        let y1 = ((cy + r + 1.0).ceil().max(0.0) as usize).min(self.h);
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let cov = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.add(y * self.w + x, c, a * cov);
                }
            }
        }
    }

    /// 圓環（漣漪）。
    fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: [f32; 3], a: f32) {
        let d = self.dpr;
        let (cx, cy, r, hw) = (cx * d, cy * d, r * d, width * d / 2.0);
        let outer = r + hw + 1.0;
        let y0 = (cy - outer).floor().max(0.0) as usize;
        let y1 = ((cy + outer).ceil().max(0.0) as usize).min(self.h);
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            let span = (outer * outer - dy * dy).max(0.0).sqrt();
            let inner = r - hw - 1.0;
            let hole = if inner > dy.abs() { (inner * inner - dy * dy).sqrt() } else { 0.0 };
            for (lo, hi) in [(cx - span, cx - hole), (cx + hole, cx + span)] {
                let x0 = lo.floor().max(0.0) as usize;
                let x1 = (hi.ceil().max(0.0) as usize).min(self.w);
                for x in x0..x1 {
                    let dx = x as f32 + 0.5 - cx;
                    let cov = (hw + 0.5 - ((dx * dx + dy * dy).sqrt() - r).abs()).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.add(y * self.w + x, c, a * cov);
                    }
                }
            }
        }
    }

    /// 轉成 8 位元預乘 RGBA（Mac 的 CGImage 用）。
    pub fn rgba8(&self, out: &mut Vec<u8>) {
        out.resize(self.w * self.h * 4, 0);
        for (o, v) in out.iter_mut().zip(self.buf.iter()) {
            *o = (v * 255.0 + 0.5) as u8;
        }
    }

    /// 轉成 8 位元預乘 BGRA（Windows 的分層視窗用）。
    pub fn bgra8(&self, out: &mut Vec<u8>) {
        out.resize(self.w * self.h * 4, 0);
        for (o, v) in out.chunks_exact_mut(4).zip(self.buf.chunks_exact(4)) {
            o[0] = (v[2] * 255.0 + 0.5) as u8;
            o[1] = (v[1] * 255.0 + 0.5) as u8;
            o[2] = (v[0] * 255.0 + 0.5) as u8;
            o[3] = (v[3] * 255.0 + 0.5) as u8;
        }
    }
}

/// 三種形狀各算一個位置，再依比例混合：換狀態時粒子流過去。
fn target(p: &Particle, t: f32, level: f32, mix: [f32; 3]) -> [f32; 3] {
    let s = 1.0 + 0.06 * (p.phase + t * 2.2).sin() + level * 0.38 * p.jitter * (0.6 + 0.4 * (p.phase * 3.0 + t * 9.0).sin());
    let (sx, sy, sz) = (p.u[0] * s, p.u[1] * s, p.u[2] * s);
    let a = p.ang + t * (1.6 + p.ring as f32 * 0.35);
    let tilt: f32 = [0.0, 1.05, -1.05][p.ring];
    let ring_r = 1.12 + 0.05 * (p.phase + t).sin();
    let (mut rx, mut ry, mut rz) = (a.cos() * ring_r, 0.0f32, a.sin() * ring_r);
    (ry, rz) = (ry * tilt.cos() - rz * tilt.sin(), ry * tilt.sin() + rz * tilt.cos());
    let t7 = tilt * 0.7;
    (rx, ry) = (rx * t7.cos() - ry * t7.sin(), rx * t7.sin() + ry * t7.cos());
    let inner = p.tone < 0.35;
    let ha = p.ang + t * 0.5;
    let hr = if inner { 0.45 } else { 1.25 + 0.04 * (p.phase * 5.0 + t * 3.0).sin() };
    let (hx, hy, hz) = if inner { (p.u[0] * hr, p.u[1] * hr, p.u[2] * hr) } else { (ha.cos() * hr, 0.08 * (p.phase + t * 2.0).sin(), ha.sin() * hr) };
    [sx * mix[0] + rx * mix[1] + hx * mix[2], sy * mix[0] + ry * mix[1] + hy * mix[2], sz * mix[0] + rz * mix[1] + hz * mix[2]]
}

/// 存成沒壓縮的 PNG（測試和比對畫面用）。
pub fn save_png(path: &std::path::Path, w: usize, h: usize, rgba: &[u8]) -> std::io::Result<()> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    let mut raw = vec![];
    for y in 0..h {
        raw.push(0u8);
        // 預乘轉回一般透明度
        for px in rgba[y * w * 4..(y + 1) * w * 4].chunks(4) {
            let a = px[3] as f32 / 255.0;
            let un = |v: u8| if a > 0.0 { ((v as f32 / a).min(255.0)) as u8 } else { 0 };
            raw.extend([un(px[0]), un(px[1]), un(px[2]), px[3]]);
        }
    }
    let mut z = vec![0x78, 0x01];
    for (i, block) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        z.push(last as u8);
        z.extend((block.len() as u16).to_le_bytes());
        z.extend((!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &v in &raw {
        a = (a + v as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = vec![];
    ihdr.extend((w as u32).to_be_bytes());
    ihdr.extend((h as u32).to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_something_in_every_state() {
        for state in ["off", "listening", "hearing", "thinking", "speaking", "asking", "warming"] {
            let mut o = Orb::new(180.0, 180.0, 2.0, false, 7);
            let st = Input { state: state.into(), mic_level: 0.3, tts_level: 0.3, ..Default::default() };
            for i in 0..120 {
                o.frame(&st, i as f64 * 16.7);
            }
            let total: f32 = o.buf.iter().skip(3).step_by(4).sum();
            assert!(total > 100.0, "{state} 幾乎沒畫東西");
            // 四個角落要透明
            assert!(o.buf[3] < 0.01);
        }
    }
}
