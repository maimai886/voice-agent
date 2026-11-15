"""找專案資料夾：用講的名字對到 ~/Desktop/project 底下的資料夾。"""
import difflib
import os
import re

ROOTS = ['~/Desktop/project/personal', '~/Desktop/project']


def _norm(s: str) -> str:
    return re.sub(r'[^0-9a-z一-鿿]', '', s.lower())


def list_projects(roots=None) -> dict:
    """{資料夾名稱: 完整路徑}。前面的根目錄優先。"""
    out = {}
    for root in roots or ROOTS:
        root = os.path.expanduser(root)
        if not os.path.isdir(root):
            continue
        for name in sorted(os.listdir(root)):
            path = os.path.join(root, name)
            if not name.startswith('.') and os.path.isdir(path) and name not in out:
                out[name] = path
    return out


def find(name: str, roots=None, strict=False) -> str | None:
    """完全一樣 → 互相包含 → 拼字接近，都沒有回 None。
    strict=True（沒說「專案」）只認完全一樣，避免「打開 Spotify」開成 Sproutia。"""
    projects = list_projects(roots)
    n = _norm(name)
    if not n:
        return None
    normed = {_norm(k): v for k, v in projects.items()}
    if n in normed:
        return normed[n]
    if strict:
        return None
    hits = [k for k in normed if len(n) >= 3 and (n in k or k in n) and len(k) >= 3]
    if hits:
        return normed[min(hits, key=lambda k: abs(len(k) - len(n)))]
    close = difflib.get_close_matches(n, list(normed), n=1, cutoff=0.55)
    return normed[close[0]] if close else None


def create(name: str, roots=None) -> str:
    """在第一個根目錄底下建資料夾，空白換成「-」。沒給名字就叫 new-project、new-project-2…"""
    root = os.path.expanduser((roots or ROOTS)[0])
    slug = re.sub(r'\s+', '-', name.strip()) or 'new-project'
    path, i = os.path.join(root, slug), 2
    while not name.strip() and os.path.exists(path):
        path, i = os.path.join(root, f'{slug}-{i}'), i + 1
    os.makedirs(path, exist_ok=True)
    return path
