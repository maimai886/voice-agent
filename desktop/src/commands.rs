//! 講的話先看是不是給 voice-coder 自己的指令（喚醒、結束、開專案、操作電腦），不是才送給 Claude。
//! 從 commands.py 移植，規則一樣。

use fancy_regex::Regex;
use std::sync::LazyLock;

const PUNCT: &str = r"[\s,，、。.!！?？~～]";
const NAME: &str = r"(?:claude|claud|clod|cloud|clyde|klaud|克勞德|可勞德|克洛德|柯勞德|克老德|可樂德|克勞|可樂)";
const GREET: &str = r"(?:hey|hi|hello|嘿|黑|哈囉|嗨|你好)";

static WAKE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?i)^\s*(?:(?:{GREET}{PUNCT}*)+{NAME}?|{NAME}){PUNCT}*")).unwrap());
static OFF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)^(?:結束|關閉|關掉|停止)(?:語音|對話)|^(?:掰掰|拜拜|bye(?: bye)?){PUNCT}*$")).unwrap()
});
static NEW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)^(?:幫我)?(?:開啟|打開|開|建立|新增|新建|做)(?:一個)?新(?:的)?(?:專案|項目|project){PUNCT}*(?:叫做?|名字(?:叫|是)?)?\s*(.*?){PUNCT}*$"
    ))
    .unwrap()
});
static OPEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)^(?:幫我)?(?:打開|開啟|切到|切換到|進入|回到)\s*(.+?)\s*(專案|項目|project)?{PUNCT}*$")).unwrap()
});
static PC: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"^(?:電腦|助理|管家){PUNCT}*(.+?){PUNCT}*$")).unwrap());
static PROJECT_SOUNDALIKE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[專莊裝狀張章撞轉][案按岸暗安]").unwrap());
const OPEN_MAX: usize = 15;

/// (有沒有叫名字, 去掉名字後的內容)
pub fn strip_wake(text: &str) -> (bool, String) {
    match WAKE.find(text).ok().flatten() {
        Some(m) if m.start() == 0 => (true, text[m.end()..].trim().to_string()),
        _ => (false, text.trim().to_string()),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Off,
    New(String),
    Open(String),
    OpenMaybe(String),
    Pc(String),
}

impl Cmd {
    pub fn kind(&self) -> &'static str {
        match self {
            Cmd::Off => "off",
            Cmd::New(_) => "new",
            Cmd::Open(_) => "open",
            Cmd::OpenMaybe(_) => "open?",
            Cmd::Pc(_) => "pc",
        }
    }
}

fn cap(re: &Regex, t: &str) -> Option<Vec<Option<String>>> {
    let c = re.captures(t).ok().flatten()?;
    if c.get(0)?.start() != 0 {
        return None;
    }
    Some((1..c.len()).map(|i| c.get(i).map(|m| m.as_str().to_string())).collect())
}

pub fn parse(text: &str) -> Option<Cmd> {
    let t = PROJECT_SOUNDALIKE.replace_all(text.trim(), "專案").to_string();
    if OFF.is_match(&t).unwrap_or(false) {
        return Some(Cmd::Off);
    }
    if let Some(g) = cap(&NEW, &t) {
        return Some(Cmd::New(g[0].clone().unwrap_or_default().trim().to_string()));
    }
    if let Some(g) = cap(&PC, &t) {
        return Some(Cmd::Pc(g[0].clone().unwrap_or_default().trim().to_string()));
    }
    if let Some(g) = cap(&OPEN, &t) {
        let name = g[0].clone().unwrap_or_default().trim().to_string();
        if g[1].is_some() {
            return Some(Cmd::Open(name));
        }
        if name.chars().count() <= OPEN_MAX && !name.contains('的') {
            return Some(Cmd::OpenMaybe(name));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_words() {
        assert_eq!(strip_wake("Claude，打開專案"), (true, "打開專案".into()));
        assert_eq!(strip_wake("嘿嘿嘿，Cloud 你好嗎"), (true, "你好嗎".into()));
        assert_eq!(strip_wake("hello"), (true, "".into()));
        assert_eq!(strip_wake("幫我跑測試"), (false, "幫我跑測試".into()));
    }

    #[test]
    fn commands() {
        assert_eq!(parse("結束語音"), Some(Cmd::Off));
        assert_eq!(parse("掰掰"), Some(Cmd::Off));
        assert_eq!(parse("開一個新專案叫 todo app"), Some(Cmd::New("todo app".into())));
        assert_eq!(parse("開一個新莊案"), Some(Cmd::New("".into())));
        assert_eq!(parse("打開 haretabi 專案"), Some(Cmd::Open("haretabi".into())));
        assert_eq!(parse("打開 Spotify"), Some(Cmd::OpenMaybe("Spotify".into())));
        assert_eq!(parse("打開設定頁的程式碼看一下"), None);
        assert_eq!(parse("電腦，把音量調小"), Some(Cmd::Pc("把音量調小".into())));
        assert_eq!(parse("幫我修 bug"), None);
    }
}
