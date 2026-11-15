"""對話紀錄：每天一個 markdown 檔，記下你說的、大腦的判斷、念給你聽的、Claude 回覆。"""
import datetime
import os
import threading


class History:
    def __init__(self, folder: str):
        self.folder = folder
        self._lock = threading.Lock()

    def today_path(self) -> str:
        return os.path.join(self.folder, datetime.date.today().isoformat() + '.md')

    def add(self, who: str, text: str):
        text = ' '.join((text or '').split())
        if not text:
            return
        os.makedirs(self.folder, exist_ok=True)
        line = f"- {datetime.datetime.now():%H:%M:%S} {who}：{text}\n"
        with self._lock, open(self.today_path(), 'a') as f:
            f.write(line)
