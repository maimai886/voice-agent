//! 把講的話對應成 Claude Code 要的答案：批准、選擇題，以及把批准請求講成一句話。從 answers.py 移植。

use fancy_regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static NO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"不要|不可以|不行|不好|不用|別|拒絕|取消|\bno\b|\bnope\b|\bdeny\b").unwrap());
static YES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"好|可以|沒問題|做吧|去吧|允許|同意|確定|繼續|對|行|\bok\b|\bokay\b|\byes\b|\bsure\b|\bgo\b").unwrap()
});
static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"第\s*([0-9]+|[一二兩三四五六七八九十])").unwrap());
static DIGIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?<!\d)([1-9])(?!\d)").unwrap());
static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[（(][^）)]*[）)]\s*$").unwrap());
static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s選吧啊好了喔]").unwrap());
const SHORT: usize = 6;

#[derive(Debug, PartialEq)]
pub enum Approval {
    Allow,
    Deny,
}

/// 先看否定，「不可以」才不會被當成「可以」。
pub fn approval(text: &str) -> Option<Approval> {
    let t = text.to_lowercase();
    if NO.is_match(&t).unwrap_or(false) {
        Some(Approval::Deny)
    } else if YES.is_match(&t).unwrap_or(false) {
        Some(Approval::Allow)
    } else {
        None
    }
}

fn num(s: &str) -> Option<usize> {
    if let Ok(n) = s.parse() {
        return Some(n);
    }
    Some(match s {
        "一" => 1,
        "二" | "兩" => 2,
        "三" => 3,
        "四" => 4,
        "五" => 5,
        "六" => 6,
        "七" => 7,
        "八" => 8,
        "九" => 9,
        "十" => 10,
        _ => return None,
    })
}

fn norm(s: &str) -> String {
    SUFFIX.replace(s, "").trim().to_lowercase()
}

fn picks(text: &str, labels: &[String]) -> Vec<usize> {
    let n = labels.len();
    let p: Vec<usize> = ORDINAL
        .captures_iter(text)
        .flatten()
        .filter_map(|c| num(c.get(1)?.as_str()))
        .filter(|k| (1..=n).contains(k))
        .map(|k| k - 1)
        .collect();
    if !p.is_empty() {
        return p;
    }
    let t = text.to_lowercase();
    let mut hits: Vec<(usize, usize)> = labels
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let l = norm(l);
            if l.is_empty() {
                return None;
            }
            t.find(&l).map(|pos| (pos, i))
        })
        .collect();
    if !hits.is_empty() {
        hits.sort();
        return hits.into_iter().map(|(_, i)| i).collect();
    }
    let bare = BARE.replace_all(text, "").to_string();
    if bare.chars().count() <= SHORT {
        let p: Vec<usize> = DIGIT
            .captures_iter(&bare)
            .flatten()
            .filter_map(|c| c.get(1)?.as_str().parse::<usize>().ok())
            .filter(|k| (1..=n).contains(k))
            .map(|k| k - 1)
            .collect();
        if !p.is_empty() {
            return p;
        }
    }
    if text.contains("最後") && n > 0 {
        return vec![n - 1];
    }
    vec![]
}

/// 回選項 label；多選用「, 」連起來；對不到任何選項就把原文當自訂答案。
pub fn choice(text: &str, labels: &[String], multi: bool) -> String {
    let mut p = picks(text, labels);
    if p.is_empty() {
        return text.trim().to_string();
    }
    if !multi {
        p.truncate(1);
    }
    let mut seen = vec![];
    for i in p {
        if !seen.contains(&i) {
            seen.push(i);
        }
    }
    seen.iter().map(|&i| labels[i].clone()).collect::<Vec<_>>().join(", ")
}

fn basename(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or("")
}

fn netloc(url: &str) -> &str {
    match url.find("://") {
        Some(i) => {
            let rest = &url[i + 3..];
            &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())]
        }
        None => "",
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("")
}

/// 把批准請求講成一句系統提示，例如「執行 npm install？」。
pub fn describe_permission(tool: &str, input: &Value) -> String {
    match tool {
        "Bash" => {
            let cmd = s(input, "command").trim();
            let what = if cmd.chars().count() <= 30 && !cmd.contains('\n') {
                cmd.to_string()
            } else {
                let d = s(input, "description");
                if d.is_empty() {
                    cmd.chars().take(30).collect()
                } else {
                    d.to_string()
                }
            };
            format!("執行 {what}？")
        }
        "Edit" | "MultiEdit" | "NotebookEdit" => {
            let p = if s(input, "file_path").is_empty() { s(input, "notebook_path") } else { s(input, "file_path") };
            format!("修改 {}？", basename(p))
        }
        "Write" => format!("寫入 {}？", basename(s(input, "file_path"))),
        "WebFetch" => format!("開啟 {}？", netloc(s(input, "url"))),
        "WebSearch" => format!("搜尋 {}？", s(input, "query")),
        t if t.starts_with("mcp__") => format!("使用 {}？", t.rsplit("__").next().unwrap_or("").replace('_', " ")),
        t => format!("使用 {t}？"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn l(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn approvals() {
        assert_eq!(approval("好啊"), Some(Approval::Allow));
        assert_eq!(approval("不可以"), Some(Approval::Deny));
        assert_eq!(approval("OK"), Some(Approval::Allow));
        assert_eq!(approval("嗯嗯"), None);
    }

    #[test]
    fn choices() {
        let labels = l(&["React", "Vue (推薦)", "Svelte"]);
        assert_eq!(choice("第二個", &labels, false), "Vue (推薦)");
        assert_eq!(choice("用 vue 好了", &labels, false), "Vue (推薦)");
        assert_eq!(choice("選 3", &labels, false), "Svelte");
        assert_eq!(choice("最後一個", &labels, false), "Svelte");
        assert_eq!(choice("第一和第三", &labels, true), "React, Svelte");
        assert_eq!(choice("用 Vue 3 寫一個很長的版本", &labels, false), "Vue (推薦)");
        assert_eq!(choice("隨便", &labels, false), "隨便");
    }

    #[test]
    fn describe() {
        assert_eq!(describe_permission("Bash", &json!({"command": "npm install"})), "執行 npm install？");
        assert_eq!(describe_permission("Edit", &json!({"file_path": "/a/b/c.py"})), "修改 c.py？");
        assert_eq!(describe_permission("WebFetch", &json!({"url": "https://example.com/x"})), "開啟 example.com？");
        assert_eq!(describe_permission("mcp__github__create_issue", &json!({})), "使用 create issue？");
    }
}
