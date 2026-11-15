//! 對話紀錄：每天一個 markdown 檔，格式和舊版 history.py 一樣。

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct History {
    pub folder: PathBuf,
    lock: Mutex<()>,
}

impl History {
    pub fn new(folder: PathBuf) -> Self {
        History { folder, lock: Mutex::new(()) }
    }

    pub fn today_path(&self) -> PathBuf {
        self.folder.join(format!("{}.md", chrono::Local::now().format("%Y-%m-%d")))
    }

    pub fn add(&self, who: &str, text: &str) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return;
        }
        let _g = self.lock.lock().unwrap();
        let _ = std::fs::create_dir_all(&self.folder);
        let line = format!("- {} {who}：{text}\n", chrono::Local::now().format("%H:%M:%S"));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.today_path()) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}
