"""手：把講的話送進 Claude Code。
- 預設送進 Claude 桌面版 App：切到 App、把游標放進輸入框（Prompt）、貼上、按 Enter（要「輔助使用」權限）
- 設成終端機時，用 Terminal 的 AppleScript 送進跑 claude 的分頁（hook 回報過的 tty 優先，不然找最前面的）"""
import subprocess
import time

CLAUDE_ID = 'com.anthropic.claudefordesktop'
KEY_V, KEY_RETURN = 9, 36

TERMINAL = '''
on run argv
  set t to item 1 of argv
  set wantTty to item 2 of argv
  tell application "Terminal"
    repeat with w in windows
      repeat with tb in tabs of w
        if tty of tb is wantTty and (processes of tb) contains "claude" then
          do script t in tb
          return "ok"
        end if
      end repeat
    end repeat
    repeat with w in windows
      set tb to selected tab of w
      if (processes of tb) contains "claude" then
        do script t in tb
        return "ok"
      end if
    end repeat
  end tell
  return "none"
end run
'''


def _send_terminal(text, tty) -> bool:
    r = subprocess.run(['osascript', '-e', TERMINAL, text, tty], capture_output=True, text=True, timeout=15)
    return r.returncode == 0 and r.stdout.strip() == 'ok'


def _ax_get(el, attr):
    from ApplicationServices import AXUIElementCopyAttributeValue
    err, v = AXUIElementCopyAttributeValue(el, attr, None)
    return v if err == 0 else None


def find_prompt(pid):
    """在 Claude App 最前面的視窗裡找輸入框。Claude App 是 Electron，要先打開 AXManualAccessibility 才看得到裡面。"""
    from ApplicationServices import AXUIElementCreateApplication, AXUIElementSetAttributeValue
    app = AXUIElementCreateApplication(pid)
    AXUIElementSetAttributeValue(app, 'AXManualAccessibility', True)
    focused = _ax_get(app, 'AXFocusedUIElement')
    if focused is not None and _ax_get(focused, 'AXDescription') == 'Prompt':
        return focused
    for _ in range(10):  # 剛打開 AXManualAccessibility 時樹還沒建好，等一下
        win = _ax_get(app, 'AXFocusedWindow') or (_ax_get(app, 'AXWindows') or [None])[0]
        stack = [win] if win is not None else []
        while stack:
            el = stack.pop()
            if _ax_get(el, 'AXRole') == 'AXTextArea' and _ax_get(el, 'AXDescription') == 'Prompt':
                return el
            stack.extend(_ax_get(el, 'AXChildren') or [])
        time.sleep(0.15)
    return None


def _key(code, cmd=False):
    import Quartz
    for down in (True, False):
        e = Quartz.CGEventCreateKeyboardEvent(None, code, down)
        if cmd:
            Quartz.CGEventSetFlags(e, Quartz.kCGEventFlagMaskCommand)
        Quartz.CGEventPost(Quartz.kCGHIDEventTap, e)
        time.sleep(0.02)


def _send_desktop(text) -> bool:
    from AppKit import NSPasteboard, NSPasteboardTypeString, NSWorkspace
    from ApplicationServices import AXUIElementSetAttributeValue
    apps = [a for a in NSWorkspace.sharedWorkspace().runningApplications() if a.bundleIdentifier() == CLAUDE_ID]
    if not apps:
        print('送不進 Claude：Claude App 沒開', flush=True)
        return False
    app = apps[0]
    app.activateWithOptions_(1 << 1)  # 只把最前面的視窗叫出來
    time.sleep(0.25)
    prompt = find_prompt(app.processIdentifier())
    if prompt is None:
        print('送不進 Claude：找不到輸入框', flush=True)
        return False
    AXUIElementSetAttributeValue(prompt, 'AXFocused', True)
    time.sleep(0.1)
    pb = NSPasteboard.generalPasteboard()
    old = pb.stringForType_(NSPasteboardTypeString)
    pb.clearContents()
    pb.setString_forType_(text, NSPasteboardTypeString)
    _key(KEY_V, cmd=True)
    time.sleep(0.2)
    _key(KEY_RETURN)
    time.sleep(0.3)
    pb.clearContents()  # 剪貼簿換回原本的內容
    if old is not None:
        pb.setString_forType_(old, NSPasteboardTypeString)
    return True


def interrupt(target: str = 'app'):
    """叫 Claude Code 停下手上的工作：切到 App 或終端機，按 Esc。"""
    from AppKit import NSWorkspace
    bundle = 'com.apple.Terminal' if target == 'terminal' else CLAUDE_ID
    for a in NSWorkspace.sharedWorkspace().runningApplications():
        if a.bundleIdentifier() == bundle:
            a.activateWithOptions_(1 << 1)
            time.sleep(0.25)
            _key(53)  # Esc
            return True
    return False


def send_text(text: str, tty: str | None = None, target: str = 'app') -> bool:
    """送一句話加 Enter 到 target（'app' 桌面版、'terminal' 終端機）。失敗回 False。"""
    text = ' '.join(text.split())  # 換行會被當成送出，先接成一行
    if target == 'terminal':
        ok = _send_terminal(text, tty or '')
        if not ok:
            print('送不進終端機：找不到跑 claude 的分頁', flush=True)
        return ok
    try:
        return _send_desktop(text)
    except Exception as e:
        print('送不進 Claude：', repr(e), flush=True)
        return False
