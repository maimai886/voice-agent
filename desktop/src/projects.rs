//! 找專案資料夾：用講的名字對到 ~/Desktop/project 底下的資料夾。從 projects.py 移植。

use crate::difflib;
use crate::paths::home;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn roots() -> Vec<PathBuf> {
    vec![home().join("Desktop/project/personal"), home().join("Desktop/project")]
}

pub fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || ('\u{4e00}'..='\u{9fff}').contains(c)).collect()
}

/// [(資料夾名稱, 完整路徑)]，前面的根目錄優先，名稱照字母排。
pub fn list_projects(roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = vec![];
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        let mut names: Vec<String> = rd.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
        names.sort();
        for name in names {
            if !name.starts_with('.') && !out.iter().any(|(n, _)| n == &name) {
                out.push((name.clone(), root.join(&name)));
            }
        }
    }
    out
}

/// 完全一樣 → 互相包含 → 拼字接近；strict（沒說「專案」）只認完全一樣。
pub fn find(name: &str, roots: &[PathBuf], strict: bool) -> Option<PathBuf> {
    let n = norm(name);
    if n.is_empty() {
        return None;
    }
    let mut normed: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut order: Vec<String> = vec![];
    for (k, v) in list_projects(roots) {
        let nk = norm(&k);
        if !normed.contains_key(&nk) {
            order.push(nk.clone());
        }
        normed.insert(nk, v);
    }
    if let Some(p) = normed.get(&n) {
        return Some(p.clone());
    }
    if strict {
        return None;
    }
    let nl = n.chars().count();
    let hits: Vec<&String> = order.iter().filter(|k| nl >= 3 && (k.contains(&n) || n.contains(k.as_str())) && k.chars().count() >= 3).collect();
    let mut best: Option<(i64, &String)> = None;
    for k in hits {
        let d = (k.chars().count() as i64 - nl as i64).abs();
        if best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, k));
        }
    }
    if let Some((_, k)) = best {
        return normed.get(k).cloned();
    }
    difflib::close_match(&n, order.iter(), 0.55).and_then(|k| normed.get(&k).cloned())
}

/// 在第一個根目錄底下建資料夾，空白換成「-」。沒給名字就叫 new-project、new-project-2…
pub fn create(name: &str, roots: &[PathBuf]) -> PathBuf {
    let root = &roots[0];
    let slug = name.split_whitespace().collect::<Vec<_>>().join("-");
    let slug = if slug.is_empty() { "new-project".to_string() } else { slug };
    let mut path = root.join(&slug);
    let mut i = 2;
    while name.trim().is_empty() && path.exists() {
        path = root.join(format!("{slug}-{i}"));
        i += 1;
    }
    let _ = std::fs::create_dir_all(&path);
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_and_create() {
        let root = std::env::temp_dir().join(format!("vc-proj-{}", std::process::id()));
        for n in ["haretabi", "claude-trader", "voice-coder", "sproutia"] {
            std::fs::create_dir_all(root.join(n)).unwrap();
        }
        let roots = vec![root.clone()];
        assert_eq!(find("haretabi", &roots, false), Some(root.join("haretabi")));
        assert_eq!(find("Hare Tabi", &roots, false), Some(root.join("haretabi")));
        assert_eq!(find("trader", &roots, false), Some(root.join("claude-trader")));
        assert_eq!(find("voice coda", &roots, false), Some(root.join("voice-coder")));
        assert_eq!(find("spotify", &roots, true), None);
        assert_eq!(create("todo app", &roots), root.join("todo-app"));
        assert_eq!(create("", &roots), root.join("new-project"));
        assert_eq!(create("", &roots), root.join("new-project-2"));
    }
}
