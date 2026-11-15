"""把講的話對應成 Claude Code 要的答案：批准、選擇題，以及把批准請求講成一句話。"""
import os
import re
from urllib.parse import urlparse

NO = re.compile(r'不要|不可以|不行|不好|不用|別|拒絕|取消|\bno\b|\bnope\b|\bdeny\b')
YES = re.compile(r'好|可以|沒問題|做吧|去吧|允許|同意|確定|繼續|對|行|\bok\b|\bokay\b|\byes\b|\bsure\b|\bgo\b')

NUM = {'一': 1, '二': 2, '兩': 2, '三': 3, '四': 4, '五': 5, '六': 6, '七': 7, '八': 8, '九': 9, '十': 10}
ORDINAL = re.compile(r'第\s*([0-9]+|[一二兩三四五六七八九十])')
DIGIT = re.compile(r'(?<!\d)([1-9])(?!\d)')
SUFFIX = re.compile(r'\s*[（(][^）)]*[）)]\s*$')
SHORT = 6  # 只有數字（「選 3」）時，整句要這麼短才算選號碼，避免「用 Vue 3」被當成選第三個


def approval(text: str) -> str | None:
    """回 'allow'、'deny'，聽不出來回 None。先看否定，「不可以」才不會被當成「可以」。"""
    t = text.lower()
    if NO.search(t):
        return 'deny'
    if YES.search(t):
        return 'allow'
    return None


def _norm(s: str) -> str:
    return SUFFIX.sub('', s).strip().lower()


def _picks(text: str, labels: list[str]) -> list[int]:
    """依序找：「第幾個」→ 選項名稱 → 短句裡的數字 →「最後」。回傳選到的編號（從 0 開始）。"""
    n = len(labels)
    nums = [int(x) if x.isdigit() else NUM[x] for x in ORDINAL.findall(text)]
    picks = [k - 1 for k in nums if 1 <= k <= n]
    if picks:
        return picks
    t = text.lower()
    hits = sorted((t.find(_norm(l)), i) for i, l in enumerate(labels) if _norm(l) and _norm(l) in t)
    if hits:
        return [i for _, i in hits]
    bare = re.sub(r'[\s選吧啊好了喔]', '', text)
    if len(bare) <= SHORT:
        picks = [int(x) - 1 for x in DIGIT.findall(bare) if 1 <= int(x) <= n]
        if picks:
            return picks
    if '最後' in text:
        return [n - 1]
    return []


def choice(text: str, labels: list[str], multi: bool) -> str:
    """回選項 label；多選用「, 」連起來；對不到任何選項就把原文當自訂答案。"""
    picks = _picks(text, labels)
    if not picks:
        return text.strip()
    if not multi:
        picks = picks[:1]
    seen = []
    for i in picks:
        if i not in seen:
            seen.append(i)
    return ', '.join(labels[i] for i in seen)


def describe_permission(tool_name: str, tool_input: dict) -> str:
    """把批准請求講成一句系統提示，例如「執行 npm install？」。"""
    if tool_name == 'Bash':
        cmd = (tool_input.get('command') or '').strip()
        what = cmd if len(cmd) <= 30 and '\n' not in cmd else tool_input.get('description') or cmd[:30]
        return f'執行 {what}？'
    if tool_name in ('Edit', 'MultiEdit', 'NotebookEdit'):
        return f"修改 {os.path.basename(tool_input.get('file_path') or tool_input.get('notebook_path') or '')}？"
    if tool_name == 'Write':
        return f"寫入 {os.path.basename(tool_input.get('file_path') or '')}？"
    if tool_name == 'WebFetch':
        return f"開啟 {urlparse(tool_input.get('url') or '').netloc}？"
    if tool_name == 'WebSearch':
        return f"搜尋 {tool_input.get('query') or ''}？"
    if tool_name.startswith('mcp__'):
        return f"使用 {tool_name.split('__')[-1].replace('_', ' ')}？"
    return f'使用 {tool_name}？'
