//! 「打開 Spotify」這種直接開電腦裡的 App，不用交給電腦助理。從 apps.py 移植。
//! Mac 找 /Applications 裡的 .app；Windows 找開始功能表的捷徑（.lnk）。

use crate::difflib;
use std::collections::BTreeMap;
use std::path::PathBuf;

const ALIASES_MAC: &[(&str, &str)] = &[
    ("瀏覽器", "Safari"), ("音樂", "Music"), ("終端機", "Terminal"), ("設定", "System Settings"), ("系統設定", "System Settings"),
    ("備忘錄", "Notes"), ("行事曆", "Calendar"), ("計算機", "Calculator"), ("訊息", "Messages"), ("郵件", "Mail"), ("地圖", "Maps"),
    ("照片", "Photos"), ("提醒事項", "Reminders"), ("finder", "Finder"), ("谷歌", "Google Chrome"), ("chrome", "Google Chrome"),
];
const ALIASES_WIN: &[(&str, &str)] = &[
    ("瀏覽器", "Microsoft Edge"), ("終端機", "Terminal"), ("設定", "Settings"), ("系統設定", "Settings"), ("計算機", "Calculator"),
    ("記事本", "Notepad"), ("檔案總管", "File Explorer"), ("郵件", "Outlook"), ("谷歌", "Google Chrome"), ("chrome", "Google Chrome"),
];

fn norm(s: &str) -> String {
    crate::projects::norm(s)
}

/// {正規化名稱: (App 名稱, 開啟用的路徑)}
pub fn installed(dirs: &[PathBuf]) -> BTreeMap<String, (String, PathBuf)> {
    let mut out = BTreeMap::new();
    let ext = if cfg!(windows) { "lnk" } else { "app" };
    for d in dirs {
        let mut stack = vec![d.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map_or(false, |x| x == ext) {
                    let name = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                    out.insert(norm(&name), (name, p));
                } else if cfg!(windows) && p.is_dir() {
                    stack.push(p);
                }
            }
        }
    }
    if cfg!(target_os = "macos") {
        out.entry("finder".into()).or_insert(("Finder".into(), PathBuf::from("Finder")));
    }
    out
}

pub fn default_dirs() -> Vec<PathBuf> {
    let h = crate::paths::home();
    if cfg!(windows) {
        let mut v = vec![];
        if let Some(p) = std::env::var_os("ProgramData") {
            v.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Some(p) = std::env::var_os("APPDATA") {
            v.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        v
    } else {
        vec!["/Applications".into(), "/System/Applications".into(), "/System/Applications/Utilities".into(), h.join("Applications")]
    }
}

/// 完全一樣 → 別名 → App 名稱以它開頭 → 拼字很接近（0.8 以上）。回傳 (App 名稱, 開啟用的路徑)。
pub fn find(name: &str, dirs: &[PathBuf]) -> Option<(String, PathBuf)> {
    let apps = installed(dirs);
    let n = norm(name);
    if n.is_empty() {
        return None;
    }
    let aliases = if cfg!(windows) { ALIASES_WIN } else { ALIASES_MAC };
    let alias = aliases.iter().find(|(k, _)| *k == name.trim() || *k == n).map(|(_, v)| *v);
    if let Some(a) = alias {
        if let Some(v) = apps.get(&norm(a)) {
            return Some(v.clone());
        }
    }
    if let Some(v) = apps.get(&n) {
        return Some(v.clone());
    }
    let nl = n.chars().count();
    let starts = apps.keys().filter(|k| nl >= 3 && k.starts_with(&n)).min_by_key(|k| (k.chars().count(), (*k).clone()));
    if let Some(k) = starts {
        return apps.get(k).cloned();
    }
    let keys: Vec<String> = apps.keys().cloned().collect();
    difflib::close_match(&n, keys.iter(), 0.8).and_then(|k| apps.get(&k).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_apps() {
        let d = std::env::temp_dir().join(format!("vc-apps-{}", std::process::id()));
        let ext = if cfg!(windows) { "lnk" } else { "app" };
        for n in ["Spotify", "Safari", "Google Chrome", "Visual Studio Code"] {
            let p = d.join(format!("{n}.{ext}"));
            if cfg!(windows) { std::fs::write(&p, "").unwrap() } else { std::fs::create_dir_all(&p).unwrap() }
        }
        let dirs = vec![d];
        assert_eq!(find("spotify", &dirs).unwrap().0, "Spotify");
        assert_eq!(find("谷歌", &dirs).unwrap().0, "Google Chrome");
        assert_eq!(find("visual", &dirs).unwrap().0, "Visual Studio Code");
        assert_eq!(find("spotifi", &dirs).unwrap().0, "Spotify");
        assert!(find("xyz", &dirs).is_none());
    }
}
