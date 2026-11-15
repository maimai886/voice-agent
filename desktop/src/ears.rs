//! 耳朵：麥克風一直收音，偵測一句講完，用 Whisper（whisper.cpp）轉成繁體文字。從 ears.py 移植。
//! Apple 晶片用 Metal，Windows 用 CPU；模型和舊版一樣：叫醒用 small，一般句子用 large-v3-turbo（快速辨識也用 small）。

use fancy_regex::Regex;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, LazyLock, Mutex};

pub const FS: usize = 16000;
pub const PROMPT: &str = "以下是繁體中文的程式開發對話，會夾雜 React、API、commit、npm、Python、Claude 這類英文。";
pub const WAKE_PROMPT: &str = "Hey Claude. 嘿 Claude，";
const MIN_VOICED_S: f32 = 0.1;

static PHANTOM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[\s,，。.!！]*(字幕(由|提供|製作|by).*|請不吝點贊.*|(謝謝|感謝)(觀看|收看|大家)[。！!]*|明鏡與點點欄目.*|ご視聴ありがとうございました[。！]*|チャンネル登録.*|thanks? (you )?for watching[.!]*|subtitles by.*|amara\.org.*)$").unwrap()
});
static LOOP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)(\D{4,30}?)(?:[\s,，、]*\1){3,}").unwrap());
static PROMPT_ECHO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"以下是繁體中文的程式開發對話.*").unwrap());
static WAKE_ECHO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*Hey Claude\.\s*嘿 Claude[，,]?\s*$").unwrap());

/// 快速辨識：一般句子也用小模型。
pub static FAST: AtomicBool = AtomicBool::new(true);

/// Whisper 中文常吐簡體，轉成台灣繁體（含用語，例如「软件」→「軟體」）。
pub fn to_traditional(s: &str) -> String {
    zhconv::zhconv(s, zhconv::Variant::ZhTW)
}

/// 去掉幻聽、重複、念回來的提示詞。
pub fn clean(text: &str) -> String {
    let t = to_traditional(text.trim());
    let t = PROMPT_ECHO.replace_all(&t, "").to_string();
    let t = PHANTOM.replace_all(&t, "").to_string();
    let t = LOOP.replace_all(&t, "$1").to_string();
    crate::util::chars(t.trim(), 500)
}

/// 有音高（母音）的秒數。人講話一定有母音；敲鍵盤、拍桌子沒有。
/// 舊版用 pyworld 的 DIO；這裡用正規化自相關找 70～500 Hz 的週期，判斷每 10 毫秒有沒有音高。
pub fn voiced_seconds(audio: &[f32]) -> f32 {
    let hop = FS / 100;
    let n = audio.len() / hop;
    if n == 0 {
        return 0.0;
    }
    let rms: Vec<f32> = (0..n).map(|i| (audio[i * hop..(i + 1) * hop].iter().map(|x| x * x).sum::<f32>() / hop as f32).sqrt()).collect();
    let max = rms.iter().cloned().fold(0.0, f32::max);
    let gate = (max * 0.1).max(1e-3);
    let (min_lag, max_lag) = (FS / 500, FS / 70);
    let win = 2 * max_lag;
    let mut voiced = 0;
    for i in 0..n {
        if rms[i] <= gate {
            continue;
        }
        let center = i * hop + hop / 2;
        let start = center.saturating_sub(win / 2);
        if start + win + max_lag > audio.len() {
            continue;
        }
        let x = &audio[start..start + win];
        let e0: f32 = x.iter().map(|v| v * v).sum();
        let mut best = 0.0f32;
        for lag in min_lag..=max_lag {
            let y = &audio[start + lag..start + lag + win];
            let (mut xy, mut e1) = (0.0f32, 0.0f32);
            for k in 0..win {
                xy += x[k] * y[k];
                e1 += y[k] * y[k];
            }
            let r = xy / (e0 * e1).sqrt().max(1e-9);
            if r > best {
                best = r;
            }
        }
        if best > VOICED_R {
            voiced += 1;
        }
    }
    voiced as f32 / 100.0
}

const VOICED_R: f32 = 0.7;

/// 轉文字。測試時換成假的。
pub trait Transcriber: Send + Sync {
    fn transcribe(&self, audio: &[f32], wake: bool) -> String;
}

pub struct Ears {
    /// 模型載入完才有
    pub stt: std::sync::OnceLock<Box<dyn Transcriber>>,
}

impl Ears {
    /// audio：16 kHz 單聲道。沒聽到人講話回空字串。
    pub fn hear(&self, audio: &[f32], wake: bool) -> String {
        if (audio.len() as f32) < FS as f32 * 0.3 || voiced_seconds(audio) < MIN_VOICED_S {
            println!("不像人聲，略過");
            return String::new();
        }
        match self.stt.get() {
            Some(stt) => clean(&stt.transcribe(audio, wake)),
            None => {
                println!("模型還在載入");
                String::new()
            }
        }
    }
}

/// whisper.cpp：兩個模型都留在記憶體，切換不用重新載入。
#[cfg(feature = "whisper")]
pub struct Whisper {
    small: Mutex<whisper_rs::WhisperState>,
    large: Option<Mutex<whisper_rs::WhisperState>>,
    _ctx: Vec<whisper_rs::WhisperContext>,
}

#[cfg(feature = "whisper")]
impl Whisper {
    pub fn load(models: &Path, load_large: bool) -> Result<Self, String> {
        whisper_rs::install_logging_hooks();
        let open = |name: &str| -> Result<(whisper_rs::WhisperContext, whisper_rs::WhisperState), String> {
            let p = models.join(name);
            let mut params = whisper_rs::WhisperContextParameters::default();
            params.flash_attn = std::env::var_os("VOICE_CODER_NO_FLASH").is_none();
            let ctx = whisper_rs::WhisperContext::new_with_params(&p, params)
                .map_err(|e| format!("載入 {name} 失敗：{e}"))?;
            let st = ctx.create_state().map_err(|e| format!("{name}：{e}"))?;
            Ok((ctx, st))
        };
        let (c1, s1) = open("ggml-small.bin")?;
        let mut ctxs = vec![c1];
        let large = if load_large {
            let (c2, s2) = open("ggml-large-v3-turbo.bin")?;
            ctxs.push(c2);
            Some(Mutex::new(s2))
        } else {
            None
        };
        Ok(Whisper { small: Mutex::new(s1), large, _ctx: ctxs })
    }

    fn run(st: &Mutex<whisper_rs::WhisperState>, audio: &[f32], lang: Option<&str>, prompt: &str) -> String {
        let mut p = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy { best_of: 1 });
        p.set_language(lang);
        p.set_initial_prompt(prompt);
        p.set_no_context(true);
        p.set_temperature(0.0);
        p.set_temperature_inc(0.0);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_special(false);
        p.set_print_timestamps(false);
        p.set_n_threads(std::thread::available_parallelism().map(|n| n.get().min(4) as i32).unwrap_or(4));
        let mut st = st.lock().unwrap();
        if let Err(e) = st.full(p, audio) {
            println!("轉文字失敗：{e}");
            return String::new();
        }
        st.as_iter().filter_map(|s| s.to_str_lossy().ok().map(|c| c.to_string())).collect::<Vec<_>>().join("")
    }
}

#[cfg(feature = "whisper")]
impl Transcriber for Whisper {
    fn transcribe(&self, audio: &[f32], wake: bool) -> String {
        if wake {
            let t = Self::run(&self.small, audio, Some("en"), WAKE_PROMPT);
            return if WAKE_ECHO.is_match(&t).unwrap_or(false) { String::new() } else { t };
        }
        let lang = std::env::var("VOICE_CODER_LANG").unwrap_or_else(|_| "zh".into());
        let lang = if lang.is_empty() { None } else { Some(lang.as_str()) };
        let st = match (&self.large, FAST.load(Ordering::Relaxed)) {
            (Some(l), false) => l,
            _ => &self.small,
        };
        Self::run(st, audio, lang, PROMPT)
    }
}

fn env_f32(k: &str, d: f32) -> f32 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

struct LState {
    frames: Vec<Vec<f32>>,
    loud: u32,
    quiet: u32,
    talking: bool,
    noise: f32,
    coupling: f32,
    barge: u32,
    held: bool,
    pending: Vec<f32>,
}

pub struct AtomicF32(AtomicU32);
impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        AtomicF32(AtomicU32::new(v.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
}

/// 麥克風一直收音；聲音比背景大就開始錄，安靜超過 END_SILENCE 秒就把整段交出去。
/// paused 時丟掉聲音（念東西的時候用）。
pub struct Listener {
    pub paused: AtomicBool,
    pub waiting_wake: AtomicBool,
    pub gated: AtomicBool,
    pub speaking: AtomicBool,
    pub level: AtomicF32,
    pub echo_fn: Mutex<Box<dyn Fn() -> f32 + Send>>,
    pub barge_fn: Mutex<Option<Box<dyn Fn() + Send>>>,
    st: Mutex<LState>,
    tx: Sender<Vec<f32>>,
    mic: Mutex<Option<crate::audio::Input>>,
    use_mic: bool,
    end_silence: f32,
    min_start: f32,
}

const BLOCK: usize = 480;
const PRE_ROLL: usize = 10;
const START_FRAMES: u32 = 3;
const WAKE_SILENCE: f32 = 0.5;
const MAX_SECONDS: usize = 60;
const BARGE_FRAMES: u32 = 5;
const BARGE_RATIO: f32 = 2.5;
const BARGE_MIN: f32 = 0.015;

impl Listener {
    pub fn new(on_utterance: Box<dyn Fn(Vec<f32>) + Send>, use_mic: bool) -> Arc<Self> {
        let (tx, rx) = channel::<Vec<f32>>();
        std::thread::spawn(move || {
            for audio in rx {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_utterance(audio)));
                if r.is_err() {
                    println!("處理一句話失敗");
                }
            }
        });
        Arc::new(Listener {
            paused: AtomicBool::new(false),
            waiting_wake: AtomicBool::new(false),
            gated: AtomicBool::new(false),
            speaking: AtomicBool::new(false),
            level: AtomicF32::new(0.0),
            echo_fn: Mutex::new(Box::new(|| 0.0)),
            barge_fn: Mutex::new(None),
            st: Mutex::new(LState {
                frames: vec![], loud: 0, quiet: 0, talking: false, noise: 0.003, coupling: 0.3, barge: 0, held: false, pending: vec![],
            }),
            tx,
            mic: Mutex::new(None),
            use_mic: use_mic && std::env::var_os("VOICE_CODER_NO_MIC").is_none(),
            end_silence: env_f32("VOICE_CODER_SILENCE", 0.6),
            min_start: env_f32("VOICE_CODER_MIN_LEVEL", 0.008),
        })
    }

    fn reset(s: &mut LState) {
        s.frames.clear();
        s.loud = 0;
        s.quiet = 0;
        s.talking = false;
    }

    pub fn talking(&self) -> bool {
        self.st.lock().unwrap().talking
    }

    pub fn start(self: &Arc<Self>) {
        let mut mic = self.mic.lock().unwrap();
        if mic.is_some() || !self.use_mic {
            return;
        }
        Self::reset(&mut self.st.lock().unwrap());
        let me = Arc::downgrade(self);
        match crate::audio::Input::open(Box::new(move |x: &[f32]| {
            if let Some(me) = me.upgrade() {
                me.push(x)
            }
        })) {
            Ok(i) => *mic = Some(i),
            Err(e) => println!("開不了麥克風：{e}"),
        }
    }

    pub fn stop(&self) {
        self.level.set(0.0);
        self.mic.lock().unwrap().take();
        Self::reset(&mut self.st.lock().unwrap());
    }

    /// 麥克風來的 16 kHz 聲音，湊滿 30 毫秒一段再處理。
    fn push(&self, x: &[f32]) {
        let blocks = {
            let mut s = self.st.lock().unwrap();
            s.pending.extend_from_slice(x);
            let n = s.pending.len() / BLOCK;
            let out: Vec<Vec<f32>> = (0..n).map(|i| s.pending[i * BLOCK..(i + 1) * BLOCK].to_vec()).collect();
            s.pending.drain(..n * BLOCK);
            out
        };
        for b in blocks {
            self.feed(b);
        }
    }

    /// 按住說話：按下開始錄，放開馬上送出。
    pub fn hold(&self, down: bool) {
        let mut s = self.st.lock().unwrap();
        if down {
            Self::reset(&mut s);
            s.held = true;
            return;
        }
        s.held = false;
        let frames = std::mem::take(&mut s.frames);
        Self::reset(&mut s);
        if !frames.is_empty() && frames.len() * BLOCK >= (0.3 * FS as f32) as usize {
            let audio = frames.concat();
            println!("按住錄到：{:.1} 秒", audio.len() as f32 / FS as f32);
            let _ = self.tx.send(audio);
        }
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32 + 1e-12).sqrt()
    }

    /// 處理一小段聲音（測試也直接呼叫這個）。
    pub fn feed(&self, x: Vec<f32>) {
        if self.gated.load(Ordering::Relaxed) && !self.waiting_wake.load(Ordering::Relaxed) {
            let mut s = self.st.lock().unwrap();
            let rms = Self::rms(&x);
            self.level.set(if s.held { (rms * 12.0).min(1.0) } else { 0.0 });
            if s.held {
                s.frames.push(x);
                s.talking = true;
            }
            return;
        }
        if self.speaking.load(Ordering::Relaxed) && self.barge_fn.lock().unwrap().is_some() {
            return self.feed_while_speaking(x);
        }
        let mut s = self.st.lock().unwrap();
        if self.paused.load(Ordering::Relaxed) {
            Self::reset(&mut s);
            self.level.set(0.0);
            return;
        }
        let rms = Self::rms(&x);
        self.level.set((rms * 12.0).min(1.0));
        let start_level = (s.noise * 4.0).max(self.min_start);
        if !s.talking {
            s.frames.push(x);
            if s.frames.len() > PRE_ROLL {
                let k = s.frames.len() - PRE_ROLL;
                s.frames.drain(..k);
            }
            if rms > start_level {
                s.loud += 1;
                if s.loud >= START_FRAMES {
                    s.talking = true;
                    s.quiet = 0;
                }
            } else {
                s.loud = 0;
                s.noise = 0.95 * s.noise + 0.05 * rms;
            }
            return;
        }
        s.frames.push(x);
        s.quiet = if rms < start_level * 0.5 { s.quiet + 1 } else { 0 };
        let too_long = s.frames.len() * BLOCK >= MAX_SECONDS * FS;
        let silence = if self.waiting_wake.load(Ordering::Relaxed) { WAKE_SILENCE } else { self.end_silence };
        if (s.quiet as usize * BLOCK) as f32 >= silence * FS as f32 || too_long {
            let audio = s.frames.concat();
            let peak = audio.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            println!("錄到一段：{:.1} 秒，最大音量 {:.3}，背景 {:.4}", audio.len() as f32 / FS as f32, peak, s.noise);
            let _ = self.tx.send(audio);
            Self::reset(&mut s);
        }
    }

    fn feed_while_speaking(&self, x: Vec<f32>) {
        let rms = Self::rms(&x);
        let out = (self.echo_fn.lock().unwrap())();
        let fire = {
            let mut s = self.st.lock().unwrap();
            s.frames.push(x);
            if s.frames.len() > PRE_ROLL {
                let k = s.frames.len() - PRE_ROLL;
                s.frames.drain(..k);
            }
            if out > 0.005 && rms / out < s.coupling * BARGE_RATIO {
                s.coupling = 0.97 * s.coupling + 0.03 * (rms / out);
            }
            let threshold = BARGE_MIN.max(out * s.coupling * BARGE_RATIO);
            s.barge = if rms > threshold { s.barge + 1 } else { 0 };
            if s.barge >= BARGE_FRAMES {
                println!("插話：麥克風 {rms:.3}，回音門檻 {threshold:.3}，回音比例 {:.2}", s.coupling);
                s.barge = 0;
                true
            } else {
                false
            }
        };
        if fire {
            let frames = self.st.lock().unwrap().frames.clone();
            if let Some(f) = self.barge_fn.lock().unwrap().as_ref() {
                f();
            }
            self.speaking.store(false, Ordering::Relaxed);
            let mut s = self.st.lock().unwrap();
            s.frames = frames;
            s.talking = true;
            s.quiet = 0;
            s.loud = 0;
        }
        self.level.set((rms * 12.0).min(1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_filters_like_python() {
        assert_eq!(clean("帮我打开软件"), "幫我打開軟體");
        assert_eq!(clean("好的 谢谢观看"), "好的");
        assert_eq!(clean("對對對對，對對對對，對對對對，對對對對，對對對對"), "對對對對");
        assert_eq!(clean("以下是繁體中文的程式開發對話，會夾雜"), "");
    }

    fn tone(f: f32, secs: f32) -> Vec<f32> {
        (0..(secs * FS as f32) as usize).map(|i| 0.3 * (2.0 * std::f32::consts::PI * f * i as f32 / FS as f32).sin()).collect()
    }

    #[test]
    fn voiced_detects_pitch_not_noise() {
        assert!(voiced_seconds(&tone(180.0, 1.0)) > 0.8);
        let mut seed = 1u32;
        let noise: Vec<f32> = (0..FS)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
            })
            .collect();
        assert!(voiced_seconds(&noise) < 0.1);
    }

    #[test]
    fn listener_cuts_an_utterance() {
        let got = Arc::new(Mutex::new(vec![]));
        let g = got.clone();
        let l = Listener::new(Box::new(move |a| g.lock().unwrap().push(a.len())), false);
        for _ in 0..20 {
            l.feed(vec![0.0005; BLOCK]);
        }
        for _ in 0..30 {
            l.feed(vec![0.1; BLOCK]);
        }
        assert!(l.talking());
        for _ in 0..25 {
            l.feed(vec![0.0; BLOCK]);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(got.lock().unwrap().len(), 1);
        assert!(!l.talking());
    }
}
