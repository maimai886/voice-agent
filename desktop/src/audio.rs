//! 麥克風和喇叭（cpal）。麥克風轉成 16 kHz 單聲道；喇叭收 24 kHz 單聲道，自己轉成裝置的取樣率。

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// 線性內插轉取樣率，跨段保留狀態，聲音才不會斷。
pub struct Resampler {
    step: f64,
    pos: f64,
    last: f32,
    taps: usize,
    hist: VecDeque<f32>,
    sum: f32,
    tmp: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let step = from as f64 / to as f64;
        // 降取樣先做移動平均，減少疊頻
        let taps = if step > 1.5 { step.round() as usize } else { 1 };
        Resampler { step, pos: 0.0, last: 0.0, taps, hist: VecDeque::new(), sum: 0.0, tmp: vec![] }
    }

    pub fn process(&mut self, x: &[f32], out: &mut Vec<f32>) {
        if (self.step - 1.0).abs() < 1e-9 {
            out.extend_from_slice(x);
            return;
        }
        let mut tmp = std::mem::take(&mut self.tmp);
        tmp.clear();
        let x: &[f32] = if self.taps > 1 {
            for &v in x {
                self.hist.push_back(v);
                self.sum += v;
                if self.hist.len() > self.taps {
                    self.sum -= self.hist.pop_front().unwrap();
                }
                tmp.push(self.sum / self.hist.len() as f32);
            }
            &tmp
        } else {
            x
        };
        // pos 是相對於 x[0] 的位置；-1 代表上一段的最後一個
        while self.pos < x.len() as f64 - 1.0 {
            let i = self.pos.floor();
            let f = (self.pos - i) as f32;
            let a = if i < 0.0 { self.last } else { x[i as usize] };
            let b = x[(i + 1.0) as usize];
            out.push(a + (b - a) * f);
            self.pos += self.step;
        }
        self.pos -= x.len() as f64;
        if let Some(l) = x.last() {
            self.last = *l;
        }
        self.tmp = tmp;
    }
}

/// 麥克風。存在期間一直收音，丟掉就關。
pub struct Input {
    stop: Sender<()>,
}

impl Input {
    pub fn open(on_audio: Box<dyn FnMut(&[f32]) + Send>) -> Result<Self, String> {
        let (stop_tx, stop_rx) = channel::<()>();
        let (ready_tx, ready_rx) = channel::<Result<(), String>>();
        std::thread::spawn(move || {
            let run = || -> Result<cpal::Stream, String> {
                let dev = cpal::default_host().default_input_device().ok_or("沒有麥克風")?;
                let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
                let (rate, ch) = (cfg.sample_rate(), cfg.channels() as usize);
                let mut rs = Resampler::new(rate, crate::ears::FS as u32);
                let mut on_audio = on_audio;
                let mut mono = vec![];
                let mut out = vec![];
                let stream = dev
                    .build_input_stream::<f32, _, _>(
                        cfg.config(),
                        move |data: &[f32], _| {
                            mono.clear();
                            mono.extend(data.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32));
                            out.clear();
                            rs.process(&mono, &mut out);
                            on_audio(&out);
                        },
                        |e| println!("麥克風錯誤：{e}"),
                        None,
                    )
                    .map_err(|e| e.to_string())?;
                stream.play().map_err(|e| e.to_string())?;
                Ok(stream)
            };
            match run() {
                Ok(stream) => {
                    let _ = ready_tx.send(Ok(()));
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        });
        ready_rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "麥克風沒回應".to_string())??;
        Ok(Input { stop: stop_tx })
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

pub const OUT_FS: u32 = 24000;

struct Buf {
    q: VecDeque<f32>,
    rs: Option<Resampler>,
}

/// 喇叭：一直開著一個輸出串流，沒聲音時暫停。write 會等到緩衝區有空位才回來，像 PortAudio 的阻塞寫入。
pub struct Output {
    buf: Arc<(Mutex<Buf>, Condvar)>,
    rate: u32,
    wake: Sender<()>,
}

impl Output {
    pub fn open() -> Result<Arc<Self>, String> {
        let buf = Arc::new((Mutex::new(Buf { q: VecDeque::new(), rs: None }), Condvar::new()));
        let (wake_tx, wake_rx) = channel::<()>();
        let (ready_tx, ready_rx) = channel::<Result<u32, String>>();
        let b = buf.clone();
        std::thread::spawn(move || {
            let run = || -> Result<(cpal::Stream, u32), String> {
                let dev = cpal::default_host().default_output_device().ok_or("沒有喇叭")?;
                let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
                let (rate, ch) = (cfg.sample_rate(), cfg.channels() as usize);
                let b2 = b.clone();
                let stream = dev
                    .build_output_stream::<f32, _, _>(
                        cfg.config(),
                        move |data: &mut [f32], _| {
                            let (m, cv) = &*b2;
                            let mut g = m.lock().unwrap();
                            for frame in data.chunks_mut(ch) {
                                let v = g.q.pop_front().unwrap_or(0.0);
                                frame.iter_mut().for_each(|s| *s = v);
                            }
                            cv.notify_all();
                        },
                        |e| println!("喇叭錯誤：{e}"),
                        None,
                    )
                    .map_err(|e| e.to_string())?;
                Ok((stream, rate))
            };
            match run() {
                Ok((stream, rate)) => {
                    let _ = ready_tx.send(Ok(rate));
                    let mut playing = false;
                    let mut idle = 0;
                    loop {
                        match wake_rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(()) => {
                                if !playing {
                                    let _ = stream.play();
                                    playing = true;
                                }
                                idle = 0;
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                let empty = b.0.lock().unwrap().q.is_empty();
                                idle = if empty { idle + 1 } else { 0 };
                                if playing && idle > 20 {
                                    let _ = stream.pause();
                                    playing = false;
                                }
                            }
                            Err(_) => return,
                        }
                    }
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        });
        let rate = ready_rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "喇叭沒回應".to_string())??;
        buf.0.lock().unwrap().rs = Some(Resampler::new(OUT_FS, rate));
        Ok(Arc::new(Output { buf, rate, wake: wake_tx }))
    }

    /// 寫入 24 kHz 的聲音；緩衝區超過 0.15 秒就等。
    pub fn write(&self, x: &[f32]) {
        let (m, cv) = &*self.buf;
        let mut out = vec![];
        m.lock().unwrap().rs.as_mut().unwrap().process(x, &mut out);
        let _ = self.wake.send(());
        let limit = (self.rate as f32 * 0.15) as usize;
        let mut g = m.lock().unwrap();
        for chunk in out.chunks(1024) {
            while g.q.len() > limit {
                g = cv.wait_timeout(g, Duration::from_millis(50)).unwrap().0;
            }
            g.q.extend(chunk);
        }
    }

    /// 等全部播完。
    pub fn drain(&self) {
        let (m, cv) = &*self.buf;
        let mut g = m.lock().unwrap();
        let mut n = 0;
        while !g.q.is_empty() && n < 200 {
            g = cv.wait_timeout(g, Duration::from_millis(50)).unwrap().0;
            n += 1;
        }
    }

    /// 馬上停：丟掉還沒播的。
    pub fn abort(&self) {
        let (m, cv) = &*self.buf;
        m.lock().unwrap().q.clear();
        cv.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_keeps_length_ratio() {
        let mut r = Resampler::new(48000, 16000);
        let mut out = vec![];
        for _ in 0..10 {
            r.process(&vec![0.5; 480], &mut out);
        }
        assert!((out.len() as i32 - 1600).abs() <= 1, "{}", out.len());
        assert!(out.iter().all(|v| (v - 0.5).abs() < 1e-6));
        let mut r = Resampler::new(24000, 48000);
        let mut out = vec![];
        r.process(&vec![1.0; 2400], &mut out);
        assert!((out.len() as i32 - 4800).abs() <= 2);
    }
}
