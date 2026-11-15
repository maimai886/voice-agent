"""大腦的長期記憶，存成 markdown：
- 記住的事：只有使用者說「記住…／忘記…」才會改
- 最近對話摘要：大腦對話太長時自動整理，整段覆蓋"""
import os
import re
import threading

NOTES, SUMMARY = '## 記住的事', '## 最近對話摘要'


class Memory:
    def __init__(self, path: str):
        self.path = path
        self._lock = threading.Lock()
        self.notes, self.summary = [], ''
        self._load()

    def _load(self):
        if not os.path.exists(self.path):
            return
        text = open(self.path).read()
        if NOTES not in text and SUMMARY not in text:  # 舊版只有摘要
            self.summary = text.strip()
            return
        notes = text.split(NOTES, 1)[1].split(SUMMARY, 1)[0] if NOTES in text else ''
        self.notes = [re.sub(r'^-\s*', '', l).strip() for l in notes.splitlines() if l.strip().startswith('-')]
        self.summary = text.split(SUMMARY, 1)[1].strip() if SUMMARY in text else ''

    def _save(self):
        lines = ['# voice-coder 大腦的記憶', '', NOTES, ''] + [f'- {n}' for n in self.notes] + ['', SUMMARY, '', self.summary, '']
        with open(self.path, 'w') as f:
            f.write('\n'.join(lines))

    def remember(self, note: str):
        note = note.strip()
        with self._lock:
            if note and note not in self.notes:
                self.notes.append(note)
                self._save()

    def forget(self, keyword: str) -> list:
        """刪掉包含 keyword 的記住的事，回傳刪了哪些。"""
        with self._lock:
            gone = [n for n in self.notes if keyword and keyword in n]
            self.notes = [n for n in self.notes if n not in gone]
            self._save()
            return gone

    def set_summary(self, summary: str):
        with self._lock:
            self.summary = summary.strip()
            self._save()

    def clear(self):
        with self._lock:
            self.notes, self.summary = [], ''
            self._save()

    def as_prompt(self) -> str:
        parts = []
        if self.notes:
            parts.append('使用者要你記住的事：\n' + '\n'.join(f'- {n}' for n in self.notes))
        if self.summary:
            parts.append('之前對話的摘要：' + self.summary)
        return '\n\n'.join(parts)
