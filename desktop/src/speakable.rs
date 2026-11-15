//! 把 Claude 的 markdown 回覆整理成念得出來的文字。從 speakable.py 移植。

use fancy_regex::{Captures, Regex};
use std::sync::LazyLock;

static CODE_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)```.*?(?:```|\z)").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)]*\)").unwrap());
static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").unwrap());
static INLINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`([^`\n]+)`").unwrap());
static PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:[\w.~-]*/)+([\w.-]+\.\w+)(?::\d+(?:-\d+)?)?").unwrap());
static LINE_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:#{1,6}\s+|>\s*|[-*+]\s+|\d+[.)]\s+)").unwrap());
const INLINE_MAX: usize = 20;

pub fn to_speech(md: &str) -> String {
    let text = CODE_BLOCK.replace_all(md, "程式碼略過。").to_string();
    let mut lines = vec![];
    let mut in_table = false;
    for line in text.split('\n') {
        if line.trim_start().starts_with('|') {
            if !in_table {
                lines.push("表格略過。".to_string());
            }
            in_table = true;
            continue;
        }
        in_table = false;
        let line = LINK.replace_all(line, "$1").to_string();
        let line = URL.replace_all(&line, "連結").to_string();
        let line = INLINE
            .replace_all(&line, |c: &Captures<'_, str>| {
                let code = &c[1];
                if code.chars().count() <= INLINE_MAX { code.to_string() } else { "指令".to_string() }
            })
            .to_string();
        let line = PATH.replace_all(&line, "$1").to_string();
        let line = LINE_MARK.replace(&line, "").to_string();
        let line = line.replace("**", "").replace("__", "").replace('*', "");
        let line = line.trim();
        if !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_to_speech() {
        assert_eq!(to_speech("## 完成\n- 改了 `src/app.py:12`\n```py\nx=1\n```"), "完成\n改了 app.py\n程式碼略過。");
        assert_eq!(to_speech("| a | b |\n|---|---|\n好了"), "表格略過。\n好了");
        assert_eq!(to_speech("看 [文件](http://x.y) 和 https://a.b/c"), "看 文件 和 連結");
        assert_eq!(to_speech("跑 `npm run build -- --watch --verbose`"), "跑 指令");
        assert_eq!(to_speech("**重點**"), "重點");
    }
}
