//! 嘴巴：一句一句念，可以中途停。從 mouth.py 移植。
//! 動漫女聲：舊版的 tts_server.py（Qwen3-TTS，Python）；一般女聲／男聲：Kokoro（Python 小服務 tts/kokoro_server.py）。
//! 切句、快取、提示音、播放、音量都在 Rust。

use crate::audio::{Output, OUT_FS};
use crate::ears::AtomicF32;
use fancy_regex::Regex;
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

const FS: usize = OUT_FS as usize;
/// 右鍵選單的聲音：(代號, 選單名稱)
pub const VOICES: [(&str, &str); 4] =
    [("qwen:E", "動漫女聲 E 軟萌"), ("qwen:F", "動漫女聲 F 俏皮"), ("zf_xiaoxiao", "一般女聲"), ("zm_yunxi", "一般男聲")];
const CACHE_MAX_CHARS: usize = 16;
const COMMON: [&str; 9] = ["處理中。", "在。", "好。", "已允許。", "已拒絕。", "請說好或不要。", "改由畫面確認。", "送出失敗。", "找不到專案。"];
const PIECE: usize = 14;
const END: &str = "。！？!?；;\n";

static SENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^。！？!?；;\n]+[。！？!?；;\n]?").unwrap());
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^，、,]+[，、,]?").unwrap());
static HAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[一-鿿]").unwrap());
static LATIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z][A-Za-z0-9' .-]*[A-Za-z0-9]|[A-Za-z]").unwrap());

/// 依句尾標點和換行切句；長句再從逗號切成短段。
pub fn sentences(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for m in SENT.find_iter(text).flatten() {
        let s = m.as_str().trim();
        if s.trim_matches([' ', '\n']).is_empty() {
            continue;
        }
        if s.chars().count() <= PIECE {
            out.push(s.to_string());
            continue;
        }
        let mut buf = String::new();
        for p in PART.find_iter(s).flatten() {
            buf += p.as_str();
            let last = buf.chars().last().unwrap_or(' ');
            if buf.chars().count() >= 6 && "，、,".contains(last) {
                out.push(buf.trim().to_string());
                buf.clear();
            }
        }
        let rest = buf.trim();
        if !rest.is_empty() {
            if !out.is_empty() && rest.chars().count() < 4 {
                out.last_mut().unwrap().push_str(rest);
            } else {
                out.push(rest.to_string());
            }
        }
    }
    out
}

/// 一句再切成 (語言, 片段)：有漢字的句子裡，英文字單獨用英文念。
pub fn segments(sentence: &str) -> Vec<(&'static str, String)> {
    if !HAN.is_match(sentence).unwrap_or(false) {
        return vec![("en", sentence.to_string())];
    }
    let mut out = vec![];
    let mut pos = 0;
    for m in LATIN.find_iter(sentence).flatten() {
        if !sentence[pos..m.start()].trim().is_empty() {
            out.push(("zh", sentence[pos..m.start()].to_string()));
        }
        out.push(("en", m.as_str().to_string()));
        pos = m.end();
    }
    let tail = &sentence[pos..];
    if !tail.trim_matches(|c: char| c == ' ' || END.contains(c)).is_empty() {
        out.push(("zh", tail.to_string()));
    }
    out
}

/// 提示音：幾個短音接起來。
pub fn tone(freqs: &[f32], dur: f32, gap: f32) -> Vec<f32> {
    let mut out = vec![];
    for &f in freqs {
        let n = (dur * FS as f32) as usize;
        for i in 0..n {
            let t = i as f32 / FS as f32;
            let env = (t.min(dur - t) / 0.01).min(1.0);
            out.push(0.25 * (2.0 * std::f32::consts::PI * f * t).sin() * env);
        }
        out.extend(std::iter::repeat(0.0).take((gap * FS as f32) as usize));
    }
    out
}

pub fn beep_sound(kind: &str) -> Vec<f32> {
    match kind {
        "on" => tone(&[660.0, 990.0], 0.09, 0.03),
        "off" => tone(&[990.0, 660.0], 0.09, 0.03),
        "error" => tone(&[300.0, 300.0], 0.09, 0.03),
        _ => tone(&[1320.0], 0.05, 0.03),
    }
}

pub fn to_simplified(s: &str) -> String {
    zhconv::zhconv(s, zhconv::Variant::ZhHans)
}

/// 中控用到的嘴巴功能；測試時換成假的。
pub trait MouthApi: Send + Sync {
    fn say(&self, text: &str);
    fn stop(&self);
    fn beep(&self, kind: &str);
    fn level(&self) -> f32;
    fn voice(&self) -> String;
    fn set_voice(&self, v: &str);
}

pub struct Mouth {
    out: Option<Arc<Output>>,
    voice: Mutex<String>,
    cancel: Mutex<Arc<AtomicBool>>,
    level: AtomicF32,
    cache: Mutex<HashMap<(String, String), Vec<f32>>>,
    lock: Mutex<()>,
    qwen_url: String,
    kokoro_url: Mutex<String>,
}

fn post_stream(url: &str, text: &str, voice: &str, mut each: impl FnMut(Vec<f32>) -> bool) -> bool {
    let body = serde_json::json!({"text": text, "voice": voice}).to_string();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into();
    let Ok(resp) = agent.post(url).send(body.as_bytes()) else { return false };
    let mut r = resp.into_body().into_reader();
    let mut buf = vec![0u8; 9600];
    let mut rest: Vec<u8> = vec![];
    let mut got = false;
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        rest.extend_from_slice(&buf[..n]);
        let cut = rest.len() / 4 * 4;
        if cut > 0 {
            let samples: Vec<f32> = rest[..cut].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            rest.drain(..cut);
            got = true;
            if !each(samples) {
                break;
            }
        }
    }
    got
}

impl Mouth {
    pub fn new(out: Option<Arc<Output>>) -> Arc<Self> {
        let port = std::env::var("VOICE_CODER_TTS_PORT").unwrap_or_else(|_| "8771".into());
        Arc::new(Mouth {
            out,
            voice: Mutex::new("qwen:E".into()),
            cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            level: AtomicF32::new(0.0),
            cache: Mutex::new(HashMap::new()),
            lock: Mutex::new(()),
            qwen_url: format!("http://127.0.0.1:{port}/speak"),
            kokoro_url: Mutex::new(String::new()),
        })
    }

    pub fn set_kokoro_port(&self, port: u16) {
        *self.kokoro_url.lock().unwrap() = format!("http://127.0.0.1:{port}/speak");
    }

    /// 一句話的聲音，一小段一小段交給 each；回傳 false 代表要停。短句算過就記起來。
    fn chunks(&self, sentence: &str, cancel: &AtomicBool, mut each: impl FnMut(Vec<f32>) -> bool) {
        let voice = self.voice.lock().unwrap().clone();
        let key = (voice.clone(), sentence.to_string());
        if let Some(a) = self.cache.lock().unwrap().get(&key).cloned() {
            each(a);
            return;
        }
        let mut got: Vec<f32> = vec![];
        let mut ok = true;
        if let Some(v) = voice.strip_prefix("qwen:") {
            post_stream(&self.qwen_url, &to_simplified(sentence), v, |c| {
                got.extend_from_slice(&c);
                ok = !cancel.load(Ordering::Relaxed) && each(c);
                ok
            });
            if got.is_empty() {
                println!("動漫女聲引擎沒回應");
            }
        }
        if got.is_empty() && ok {
            // 不是動漫女聲，或引擎沒回應：用 Kokoro
            let kv = if voice.starts_with("qwen:") { "zf_xiaoxiao".to_string() } else { voice.clone() };
            let url = self.kokoro_url.lock().unwrap().clone();
            let mut a = vec![];
            if !url.is_empty() {
                post_stream(&url, sentence, &kv, |c| {
                    a.extend_from_slice(&c);
                    true
                });
            }
            if a.is_empty() {
                println!("Kokoro 沒回應：{sentence}");
                return;
            }
            got.extend_from_slice(&a);
            if !each(a) {
                return;
            }
        }
        let pause = vec![0.0f32; (0.12 * FS as f32) as usize];
        if !cancel.load(Ordering::Relaxed) && ok {
            each(pause.clone());
            if sentence.chars().count() <= CACHE_MAX_CHARS {
                got.extend(pause);
                self.cache.lock().unwrap().insert(key, got);
            }
        }
    }

    /// 載入 Kokoro，再把常用短句先算好存起來（動漫女聲引擎要等它載入完）。
    pub fn warm_up(&self) {
        let never = AtomicBool::new(false);
        let v = self.voice.lock().unwrap().clone();
        *self.voice.lock().unwrap() = "zf_xiaoxiao".into();
        self.chunks("好。", &never, |_| true);
        *self.voice.lock().unwrap() = v.clone();
        if !v.starts_with("qwen:") {
            return;
        }
        let base = self.qwen_url.trim_end_matches("/speak").to_string() + "/";
        for _ in 0..60 {
            let ready = ureq::get(&base)
                .call()
                .ok()
                .and_then(|r| r.into_body().read_to_string().ok())
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .map_or(false, |j| j["ready"] == true);
            if ready {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        for vid in ["E", "F"] {
            *self.voice.lock().unwrap() = format!("qwen:{vid}");
            for p in COMMON {
                self.chunks(p, &never, |_| true);
            }
        }
        *self.voice.lock().unwrap() = v;
    }
}

impl MouthApi for Arc<Mouth> {
    /// 邊產生邊播；stop() 可以中途停。會卡住直到念完。
    fn say(&self, text: &str) {
        let Some(out) = self.out.clone() else {
            // 不出聲（測試用）：照樣產生聲音，只是不播
            let never = AtomicBool::new(false);
            let mut n = 0usize;
            for s in sentences(text) {
                self.chunks(&s, &never, |c| {
                    n += c.len();
                    true
                });
            }
            println!("（不出聲）念了 {:.1} 秒：{text}", n as f32 / FS as f32);
            return;
        };
        let _g = self.lock.lock().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        *self.cancel.lock().unwrap() = cancel.clone();
        let (tx, rx) = sync_channel::<Option<Vec<f32>>>(400);
        let me = self.clone();
        let c2 = cancel.clone();
        let text = text.to_string();
        std::thread::spawn(move || {
            for s in sentences(&text) {
                if c2.load(Ordering::Relaxed) {
                    break;
                }
                me.chunks(&s, &c2, |c| tx.send(Some(c)).is_ok() && !c2.load(Ordering::Relaxed));
            }
            let _ = tx.send(None);
        });
        while !cancel.load(Ordering::Relaxed) {
            let c = match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Some(c)) => c,
                Ok(None) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => continue,
            };
            for piece in c.chunks(2400) {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let rms = (piece.iter().map(|v| v * v).sum::<f32>() / piece.len() as f32 + 1e-12).sqrt();
                self.level.set((rms * 6.0).min(1.0));
                out.write(piece);
            }
        }
        if cancel.load(Ordering::Relaxed) {
            out.abort();
        } else {
            out.drain();
        }
        self.level.set(0.0);
    }

    fn stop(&self) {
        self.cancel.lock().unwrap().store(true, Ordering::Relaxed);
    }

    fn beep(&self, kind: &str) {
        let Some(out) = self.out.clone() else {
            println!("（不出聲）提示音 {kind}");
            return;
        };
        let _g = self.lock.lock().unwrap();
        out.write(&beep_sound(kind));
        out.drain();
    }

    fn level(&self) -> f32 {
        self.level.get()
    }

    fn voice(&self) -> String {
        self.voice.lock().unwrap().clone()
    }

    fn set_voice(&self, v: &str) {
        *self.voice.lock().unwrap() = v.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_like_python() {
        assert_eq!(sentences("好。這是第二句！"), vec!["好。", "這是第二句！"]);
        assert_eq!(
            sentences("這是一個很長很長的句子，裡面有逗號，還有更多的內容要念。"),
            vec!["這是一個很長很長的句子，", "裡面有逗號，", "還有更多的內容要念。"]
        );
        assert_eq!(segments("用 React 寫"), vec![("zh", "用 ".to_string()), ("en", "React".to_string()), ("zh", " 寫".to_string())]);
        assert_eq!(segments("hello world"), vec![("en", "hello world".to_string())]);
        assert_eq!(to_simplified("開發語音"), "开发语音");
    }
}
