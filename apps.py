"""「打開 Spotify」這種直接用 open -a 開電腦裡的 App，不用交給電腦助理（快很多）。"""
import difflib
import os
import re
import subprocess

DIRS = ['/Applications', '/System/Applications', '/System/Applications/Utilities', '~/Applications']
# 中文講法對到 App 名稱
ALIASES = {'瀏覽器': 'Safari', '音樂': 'Music', '終端機': 'Terminal', '設定': 'System Settings', '系統設定': 'System Settings',
           '備忘錄': 'Notes', '行事曆': 'Calendar', '計算機': 'Calculator', '訊息': 'Messages', '郵件': 'Mail', '地圖': 'Maps',
           '照片': 'Photos', '提醒事項': 'Reminders', 'finder': 'Finder', '谷歌': 'Google Chrome', 'chrome': 'Google Chrome'}


def _norm(s: str) -> str:
    return re.sub(r'[^0-9a-z一-鿿]', '', s.lower())


def installed(dirs=None) -> dict:
    """{正規化名稱: App 名稱}。"""
    out = {}
    for d in dirs or DIRS:
        d = os.path.expanduser(d)
        if not os.path.isdir(d):
            continue
        for f in os.listdir(d):
            if f.endswith('.app'):
                out[_norm(f[:-4])] = f[:-4]
    out.setdefault('finder', 'Finder')
    return out


def find(name: str, dirs=None) -> str | None:
    """完全一樣 → 別名 → App 名稱以它開頭 → 拼字很接近（0.8 以上）。"""
    apps = installed(dirs)
    n = _norm(name)
    if not n:
        return None
    alias = ALIASES.get(name.strip()) or ALIASES.get(n)
    if alias and _norm(alias) in apps:
        return apps[_norm(alias)]
    if n in apps:
        return apps[n]
    starts = [k for k in apps if len(n) >= 3 and k.startswith(n)]
    if starts:
        return apps[min(starts, key=len)]
    close = difflib.get_close_matches(n, list(apps), n=1, cutoff=0.8)
    return apps[close[0]] if close else None


def open_app(app: str) -> bool:
    return subprocess.run(['open', '-a', app], capture_output=True, timeout=15).returncode == 0
