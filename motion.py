"""光球的移動：決定現在該飄到哪裡（關注的位置），用彈簧動畫移過去，並算出視線方向給畫面用。
座標一律用 AppKit 的螢幕座標（原點在主螢幕左下，y 往上）。"""
import math
import random
import threading
import time

from AppKit import NSApp, NSEvent, NSScreen, NSWorkspace

CLAUDE_ID, TERMINAL_ID = 'com.anthropic.claudefordesktop', 'com.apple.Terminal'
SENT_FLY = 1.6  # 送出後幾秒內停在輸入框旁
STIFF, DAMP, MAX_SPEED, CURL = 0.012, 0.88, 30, 0.035  # 彈簧硬度、阻尼、最快每格幾點、轉彎力道


def _ax(el, attr):
    from ApplicationServices import AXUIElementCopyAttributeValue
    err, v = AXUIElementCopyAttributeValue(el, attr, None)
    return v if err == 0 else None


def _ax_rect(el):
    """AX 給的是左上原點的位置和大小，轉成 AppKit 座標的 (x, y, w, h)。"""
    from ApplicationServices import AXValueGetValue, kAXValueCGPointType, kAXValueCGSizeType
    pos, size = _ax(el, 'AXPosition'), _ax(el, 'AXSize')
    if pos is None or size is None:
        return None
    _, p = AXValueGetValue(pos, kAXValueCGPointType, None)
    _, s = AXValueGetValue(size, kAXValueCGSizeType, None)
    top = NSScreen.screens()[0].frame().size.height
    return p.x, top - p.y - s.height, s.width, s.height


def _running(bundle_id):
    for a in NSWorkspace.sharedWorkspace().runningApplications():
        if a.bundleIdentifier() == bundle_id:
            return a
    return None


class Mover:
    def __init__(self, ctl, size):
        self.ctl, self.size = ctl, size
        self.follow = True
        self.pos = None  # 光球中心
        self.vel = [0.0, 0.0]
        self.goal = None
        self.gaze_at = None  # 光球在看的點
        self._prompt = None  # 快取 Claude App 輸入框的 AX 元素
        self.window = None
        self._curl = None  # 這一趟往哪邊彎
        self._origin = None  # 視窗目前的整數位置
        self._near = None
        threading.Thread(target=self._plan_loop, daemon=True).start()

    # ---- 決定目標（背景執行緒，每 0.2 秒） ----

    def home(self):
        f = NSScreen.screens()[0].visibleFrame()
        return f.origin.x + f.size.width - self.size * 0.5 - 8, f.origin.y + self.size * 0.5 + 8

    def _app_rects(self):
        """回傳 (視窗, 輸入框)；終端機模式下輸入框是視窗底部。"""
        from ApplicationServices import AXUIElementCreateApplication
        bundle = TERMINAL_ID if self.ctl.target == 'terminal' else CLAUDE_ID
        app = _running(bundle)
        if app is None:
            return None, None
        ax = AXUIElementCreateApplication(app.processIdentifier())
        win = _ax(ax, 'AXFocusedWindow') or (_ax(ax, 'AXWindows') or [None])[0]
        wr = _ax_rect(win) if win is not None else None
        if wr is None:
            return None, None
        if bundle == TERMINAL_ID:
            x, y, w, h = wr
            return wr, (x, y, w, 40)
        pr = _ax_rect(self._prompt) if self._prompt is not None else None
        if pr is None:
            from hands import find_prompt
            self._prompt = find_prompt(app.processIdentifier())
            pr = _ax_rect(self._prompt) if self._prompt is not None else None
        return wr, pr

    def _plan(self):
        c, s = self.ctl, self.size
        mouse = NSEvent.mouseLocation()
        mouse = (mouse.x, mouse.y)
        state = c.status()['state']
        if not self.follow or state in ('off', 'warming', 'loading'):
            return self.home(), mouse
        if state in ('listening', 'hearing') or c.target == 'chat':  # 聊天模式：一直待在你旁邊
            # 飄在滑鼠右上方，像在旁邊看著你；靠近螢幕邊緣就換到另一邊
            dx = s * 0.75 if mouse[0] < NSScreen.screens()[0].frame().size.width - s * 1.2 else -s * 0.75
            return (mouse[0] + dx, mouse[1] + s * 0.55), mouse
        win, prompt = self._app_rects()
        if win is None:
            return self.home(), mouse
        wx, wy, ww, wh = win
        if time.time() - c.sent_at < SENT_FLY and prompt is not None:
            px, py, pw, ph = prompt
            return (px + pw - s * 0.2, py + ph + s * 0.35), (px + pw * 0.5, py + ph * 0.5)
        if state == 'thinking':
            return (wx + ww - s * 0.25, wy + wh - s * 0.2), (wx + ww * 0.5, wy + wh * 0.5)
        # 念回覆、等你回答：待在視窗右邊、回覆區旁
        return (wx + ww + s * 0.15, wy + wh * 0.45), (wx + ww * 0.6, wy + wh * 0.5)

    def _plan_loop(self):
        while True:
            try:
                self.goal, self.gaze_at = self._plan()
            except Exception as e:
                print('光球定位失敗：', repr(e), flush=True)
            time.sleep(0.2)

    # ---- 動畫（主執行緒，每秒 60 次） ----

    def _clamp(self, x, y):
        """不要跑出螢幕：找離目標最近的螢幕，夾在可見範圍內。"""
        best = None
        for sc in NSScreen.screens():
            f = sc.frame()
            cx = min(max(x, f.origin.x + self.size * 0.3), f.origin.x + f.size.width - self.size * 0.3)
            cy = min(max(y, f.origin.y + self.size * 0.3), f.origin.y + f.size.height - self.size * 0.3)
            d = (cx - x) ** 2 + (cy - y) ** 2
            if best is None or d < best[0]:
                best = (d, cx, cy)
        return best[1], best[2]

    def _place(self):
        s = self.size
        origin = (round(self.pos[0] - s / 2), round(self.pos[1] - s / 2))
        if origin != self._origin:
            self.window.setFrameOrigin_(origin)
            self._origin = origin

    def tick(self):
        if self.window is None:
            for w in NSApp.windows():
                if w.title() == 'voice-coder':
                    self.window = w
            if self.window is None:
                return
        if self.pos is None:
            self.pos = list(self.home())
        goal = self._clamp(*(self.goal or self.home()))
        dx, dy = goal[0] - self.pos[0], goal[1] - self.pos[1]
        dist = math.hypot(dx, dy)
        speed = math.hypot(*self.vel)
        if self._origin is None:  # 剛啟動：視窗還在 pywebview 放的位置，先擺到目前位置
            self._place()
        if dist < 2 and speed < 0.4:
            # 到了就停：視窗只能停在整數像素，慢慢挪會一格一格跳；閒置的漂浮交給畫面去畫
            self.vel = [0.0, 0.0]
            self._curl = None
        else:
            if self._curl is None:  # 每趟隨機往左或往右彎，飛起來是弧線
                self._curl = random.choice((-1, 1)) * CURL
            ax, ay = dx * STIFF, dy * STIFF
            ax += -self.vel[1] * self._curl * min(1.0, dist / 200)
            ay += self.vel[0] * self._curl * min(1.0, dist / 200)
            self.vel = [self.vel[0] * DAMP + ax, self.vel[1] * DAMP + ay]
            k = min(1.0, MAX_SPEED / max(1e-6, math.hypot(*self.vel)))
            self.vel = [self.vel[0] * k, self.vel[1] * k]
            self.pos = [self.pos[0] + self.vel[0], self.pos[1] + self.vel[1]]
            self._place()
        # 只有滑鼠在光球本體上才接點擊，旁邊透明的地方讓點擊穿過去
        m = NSEvent.mouseLocation()
        near = math.hypot(m.x - self.pos[0], m.y - self.pos[1]) < self.size * 0.3
        if near != self._near:
            self.window.setIgnoresMouseEvents_(not near)
            self._near = near
        # 給畫面：視線方向（-1～1）、速度（畫面座標 y 往下）
        look = self.gaze_at or (m.x, m.y)
        lx, ly = look[0] - self.pos[0], look[1] - self.pos[1]
        d = max(1.0, math.hypot(lx, ly))
        k = min(1.0, d / 300) / d
        self.ctl.motion = {'look': [lx * k, -ly * k], 'vel': [self.vel[0], -self.vel[1]]}
