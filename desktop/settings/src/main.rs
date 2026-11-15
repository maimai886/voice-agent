//! voice-agent 設定視窗（Slint）。光球的右鍵選單和系統匣選單按「設定…」時開。
//! 不自己存設定：透過本機 HTTP（127.0.0.1）跟光球程式說「按了哪一項」，用的代號和右鍵選單一樣，
//! 光球程式改設定、存回 settings.json。每秒讀一次狀態，別的地方改了這裡也會跟著變。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use serde_json::Value;
use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::time::Duration;

slint::slint! {
    import { Button, CheckBox, ComboBox, GroupBox, ScrollView, VerticalBox, HorizontalBox } from "std-widgets.slint";

    export component Settings inherits Window {
        title: "voice-agent 設定";
        preferred-width: 440px;
        preferred-height: 720px;
        in property <string> status: "連線中…";
        in property <string> warning: "";
        in property <bool> connected: false;
        in property <int> target-index: 0;
        in property <bool> wake: false;
        in property <bool> barge: false;
        in property <bool> fast-asr: false;
        in property <[string]> hotkeys: [];
        in property <int> hotkey-index: 0;
        in property <string> hotkey-label: "";
        in property <bool> hold: false;
        in property <[string]> voices: [];
        in property <int> voice-index: 0;
        in property <bool> has-brain: true;
        in property <bool> brain: true;
        in property <bool> summarize: true;
        in property <int> model-index: 0;
        in property <int> memory-count: 0;
        in property <bool> follow: true;
        in property <bool> voice-on: false;
        callback act(string);
        callback pick-target(int);
        callback pick-hotkey(int);
        callback pick-voice(int);
        callback pick-model(int);

        ScrollView {
            VerticalBox {
                alignment: start;
                HorizontalBox {
                    Text { text: root.status; font-size: 15px; vertical-alignment: center; }
                    Button {
                        text: root.voice-on ? "結束對話" : "開始對話";
                        enabled: root.connected;
                        clicked => { root.act("toggle"); }
                    }
                }
                if root.warning != "": HorizontalBox {
                    Text { text: "⚠︎ " + root.warning; color: #d97706; vertical-alignment: center; }
                    Button { text: "打開系統設定"; clicked => { root.act("access"); } }
                }
                if !root.connected: Text {
                    text: "找不到 voice-agent。請先打開光球，這個視窗會自動連上。";
                    wrap: word-wrap;
                    color: #b91c1c;
                }

                GroupBox {
                    title: "傳送到";
                    enabled: root.connected;
                    ComboBox {
                        model: ["Claude App", "終端機", "只跟大腦聊"];
                        current-index: root.target-index;
                        selected => { root.pick-target(self.current-index); }
                    }
                }

                GroupBox {
                    title: "語音";
                    enabled: root.connected;
                    VerticalBox {
                        CheckBox { text: "喚醒詞「Claude」"; checked: root.wake; toggled => { root.act("wake"); } }
                        CheckBox { text: "允許插話打斷"; checked: root.barge; toggled => { root.act("barge"); } }
                        CheckBox { text: "快速辨識（小模型，快很多）"; checked: root.fast-asr; toggled => { root.act("fast_asr"); } }
                        HorizontalBox {
                            Text { text: "聲音"; vertical-alignment: center; }
                            ComboBox {
                                model: root.voices;
                                current-index: root.voice-index;
                                selected => { root.pick-voice(self.current-index); }
                            }
                        }
                    }
                }

                GroupBox {
                    title: "快捷鍵（目前：" + root.hotkey-label + "）";
                    enabled: root.connected;
                    VerticalBox {
                        ComboBox {
                            model: root.hotkeys;
                            current-index: root.hotkey-index;
                            selected => { root.pick-hotkey(self.current-index); }
                        }
                        Button { text: "錄新的快捷鍵（按下按鈕後按想要的鍵）"; clicked => { root.act("hotkey:record"); } }
                        CheckBox { text: "按住說話（放開馬上送出）"; checked: root.hold; toggled => { root.act("hold"); } }
                        Button { text: "停止朗讀"; clicked => { root.act("stop"); } }
                    }
                }

                if root.has-brain: GroupBox {
                    title: "大腦";
                    enabled: root.connected;
                    VerticalBox {
                        CheckBox { text: "智慧判斷"; checked: root.brain; toggled => { root.act("brain"); } }
                        CheckBox { text: "回覆只念重點"; checked: root.summarize; enabled: root.brain; toggled => { root.act("summarize"); } }
                        HorizontalBox {
                            Text { text: "模型"; vertical-alignment: center; }
                            ComboBox {
                                model: ["Haiku　快", "Sonnet　聰明"];
                                current-index: root.model-index;
                                selected => { root.pick-model(self.current-index); }
                            }
                        }
                    }
                }

                if root.has-brain: GroupBox {
                    title: "記憶";
                    enabled: root.connected;
                    VerticalBox {
                        HorizontalBox {
                            Button { text: "查看記憶（" + root.memory-count + " 件）"; clicked => { root.act("mem:open"); } }
                            Button { text: "今天的對話"; clicked => { root.act("mem:today"); } }
                        }
                        HorizontalBox {
                            Button { text: "所有對話紀錄"; clicked => { root.act("mem:folder"); } }
                            Button { text: "整理記憶"; clicked => { root.act("mem:compact"); } }
                        }
                        HorizontalBox {
                            Button { text: "開新對話"; clicked => { root.act("mem:new"); } }
                            Button { text: "清除記憶…"; clicked => { root.act("mem:clear"); } }
                        }
                    }
                }

                GroupBox {
                    title: "光球";
                    enabled: root.connected;
                    VerticalBox {
                        CheckBox { text: "跟著動作移動"; checked: root.follow; toggled => { root.act("follow"); } }
                        Button { text: "結束 voice-agent"; clicked => { root.act("quit"); } }
                    }
                }
            }
        }
    }
}

const TARGETS: [&str; 3] = ["app", "terminal", "chat"];
const MODELS: [&str; 2] = ["haiku", "sonnet"];

fn base() -> String {
    let a: Vec<String> = std::env::args().collect();
    let port = a.iter().position(|x| x == "--port").and_then(|i| a.get(i + 1).cloned()).or_else(|| std::env::var("VOICE_CODER_PORT").ok()).unwrap_or("8770".into());
    format!("http://127.0.0.1:{port}")
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(2))).build().into()
}

fn fetch(base: &str) -> Option<Value> {
    let t = agent().get(&format!("{base}/settings")).call().ok()?.into_body().read_to_string().ok()?;
    serde_json::from_str(&t).ok()
}

fn send(base: &str, id: &str) {
    let body = serde_json::json!({ "id": id }).to_string();
    let _ = agent().post(&format!("{base}/settings")).send(body.as_bytes());
}

/// 把光球程式的狀態填進視窗。
fn apply(ui: &Settings, v: &Value, voice_ids: &mut Vec<String>) {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let b = |k: &str| v[k].as_bool().unwrap_or(false);
    ui.set_connected(true);
    ui.set_status(SharedString::from(format!("狀態：{}", s("state"))));
    ui.set_warning(s("warning").into());
    ui.set_voice_on(b("voice_on"));
    ui.set_target_index(TARGETS.iter().position(|t| *t == s("target")).unwrap_or(0) as i32);
    ui.set_wake(b("wake"));
    ui.set_barge(b("barge"));
    ui.set_fast_asr(b("fast_asr"));
    let mut hk: Vec<SharedString> = v["hotkey_presets"].as_array().cloned().unwrap_or_default().iter().map(|x| x.as_str().unwrap_or("").into()).collect();
    let idx = v["hotkey_index"].as_i64().unwrap_or(-1);
    if idx < 0 {
        hk.push(format!("自訂：{}", s("hotkey")).into());
    }
    ui.set_hotkeys(ModelRc::from(Rc::new(VecModel::from(hk.clone()))));
    ui.set_hotkey_index(if idx < 0 { hk.len() as i32 - 1 } else { idx as i32 });
    ui.set_hotkey_label(s("hotkey").into());
    ui.set_hold(b("hold"));
    let voices = v["voices"].as_array().cloned().unwrap_or_default();
    *voice_ids = voices.iter().map(|x| x["id"].as_str().unwrap_or("").to_string()).collect();
    let labels: Vec<SharedString> = voices.iter().map(|x| x["label"].as_str().unwrap_or("").into()).collect();
    ui.set_voices(ModelRc::from(Rc::new(VecModel::from(labels))));
    ui.set_voice_index(voice_ids.iter().position(|x| *x == s("voice")).unwrap_or(0) as i32);
    ui.set_has_brain(b("has_brain"));
    ui.set_brain(b("brain"));
    ui.set_summarize(b("summarize"));
    ui.set_model_index(MODELS.iter().position(|m| *m == s("brain_model")).unwrap_or(0) as i32);
    ui.set_memory_count(v["memory_count"].as_i64().unwrap_or(0) as i32);
    ui.set_follow(b("follow"));
}

fn main() -> Result<(), slint::PlatformError> {
    let base = base();
    let ui = Settings::new()?;
    let voice_ids = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let hk_count = Rc::new(std::cell::Cell::new(0usize));

    let refresh = {
        let ui = ui.as_weak();
        let base = base.clone();
        let voice_ids = voice_ids.clone();
        let hk_count = hk_count.clone();
        move || {
            let Some(ui) = ui.upgrade() else { return };
            match fetch(&base) {
                Some(v) => {
                    hk_count.set(v["hotkey_presets"].as_array().map_or(0, |a| a.len()));
                    apply(&ui, &v, &mut voice_ids.borrow_mut());
                }
                None => {
                    ui.set_connected(false);
                    ui.set_status("沒連上 voice-agent".into());
                }
            }
        }
    };
    refresh();

    let act = {
        let base = base.clone();
        let refresh = refresh.clone();
        move |id: String| {
            send(&base, &id);
            if id == "quit" {
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(150));
            refresh();
        }
    };
    {
        let act = act.clone();
        ui.on_act(move |id| act(id.to_string()));
    }
    {
        let act = act.clone();
        ui.on_pick_target(move |i| act(format!("target:{}", TARGETS[(i as usize).min(2)])));
    }
    {
        let act = act.clone();
        let hk_count = hk_count.clone();
        // 選到最後一個「自訂：…」就是目前的設定，不用改
        ui.on_pick_hotkey(move |i| {
            if (i as usize) < hk_count.get() {
                act(format!("hotkey:{i}"))
            }
        });
    }
    {
        let act = act.clone();
        let voice_ids = voice_ids.clone();
        ui.on_pick_voice(move |i| {
            let id = voice_ids.borrow().get(i as usize).cloned();
            if let Some(id) = id {
                act(format!("voice:{id}"));
            }
        });
    }
    {
        let act = act.clone();
        ui.on_pick_model(move |i| act(format!("brain_model:{}", MODELS[(i as usize).min(1)])));
    }

    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), refresh);
    ui.run()
}
