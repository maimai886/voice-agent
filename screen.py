"""用「輔助使用」讀螢幕上正在跑的東西（不用截圖、不上網）：
最前面的 App 和視窗標題；Claude App 的話再讀目前對話的標題、側邊欄分組、是否執行中、你最近說的話。"""
from AppKit import NSWorkspace

CLAUDE_ID = 'com.anthropic.claudefordesktop'
SKIP_HEADINGS = {'Claude Code', 'Navigation'}
TEXT_ROLES = {'AXStaticText', 'AXButton', 'AXHeading', 'AXPopUpButton'}


def _get(el, attr):
    from ApplicationServices import AXUIElementCopyAttributeValue
    err, v = AXUIElementCopyAttributeValue(el, attr, None)
    return v if err == 0 else None


def _items(win, limit=600):
    """視窗裡依畫面順序排的 (角色, 文字)。"""
    out, stack = [], [win]
    while stack and len(out) < limit:
        el = stack.pop()
        role = _get(el, 'AXRole')
        if role in TEXT_ROLES:
            for attr in ('AXTitle', 'AXDescription', 'AXValue'):
                v = _get(el, attr)
                if isinstance(v, str) and v.strip():
                    out.append((role, ' '.join(v.split())))
                    break
        stack.extend(reversed(_get(el, 'AXChildren') or []))
    return out


def parse_claude(items) -> dict:
    """從 Claude App 的文字找出目前對話。找不到回空 dict。"""
    title = next((t[:-len(', rename session')] for r, t in items if t.endswith(', rename session')), None)
    if not title:
        return {}
    group, running = '', False
    for r, t in items:
        if r == 'AXHeading' and t not in SKIP_HEADINGS and not t.startswith('You said'):
            group = t.replace(' Remote Control', '')
        if r == 'AXButton' and t.startswith(title) and not t.endswith('rename session'):
            running = t.endswith('Running')
            break
    said = [t[len('You said: '):] for r, t in items if r == 'AXHeading' and t.startswith('You said: ')]
    return {'title': title, 'group': group, 'running': running, 'said': said[-3:]}


def snapshot() -> dict:
    """{'app': 最前面的 App, 'window': 視窗標題, 'claude': parse_claude 的結果}。讀不到的欄位就不放。"""
    from ApplicationServices import AXUIElementCreateApplication, AXUIElementSetAttributeValue
    out = {}
    front = NSWorkspace.sharedWorkspace().frontmostApplication()
    if front is None:
        return out
    out['app'] = front.localizedName()
    ax = AXUIElementCreateApplication(front.processIdentifier())
    win = _get(ax, 'AXFocusedWindow')
    if win is not None and _get(win, 'AXTitle'):
        out['window'] = _get(win, 'AXTitle')
    claude = front if front.bundleIdentifier() == CLAUDE_ID else next(
        (a for a in NSWorkspace.sharedWorkspace().runningApplications() if a.bundleIdentifier() == CLAUDE_ID), None)
    if claude is not None:
        cax = AXUIElementCreateApplication(claude.processIdentifier())
        AXUIElementSetAttributeValue(cax, 'AXManualAccessibility', True)  # Electron 要打開才看得到裡面
        cwin = _get(cax, 'AXFocusedWindow') or (_get(cax, 'AXWindows') or [None])[0]
        if cwin is not None:
            info = parse_claude(_items(cwin))
            if info:
                out['claude'] = info
    return out


def describe(snap: dict) -> str:
    """給大腦看的一兩行。"""
    parts = []
    if snap.get('app'):
        parts.append(f"最前面的 App：{snap['app']}" + (f"（視窗：{snap['window']}）" if snap.get('window') else ''))
    c = snap.get('claude')
    if c:
        parts.append(f"Claude App 目前對話：「{c['title']}」，分組 {c['group'] or '無'}，{'執行中' if c['running'] else '待命'}"
                     + (f"；你最近在這個對話說：{' / '.join(c['said'])}" if c['said'] else ''))
    return '；'.join(parts)
