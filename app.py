"""voice-coder 背景程式：會跟著動作移動的光球（浮在最上層）＋全域快捷鍵。
點光球或 ⌃⌥V 開始／結束語音模式，⌃⌥S 停止念，右鍵開選單。"""
import sys
import threading

import webview
import objc
from AppKit import NSApp, NSEvent, NSObject, NSTimer
from PyObjCTools import AppHelper

import os

from brain import Brain
from history import History
from controller import Controller
from projects import list_projects
from ears import Ears, Listener
from hands import send_text
from hotkey import HotkeyMonitor
from menu import OrbMenu
from motion import Mover
from mouth import Mouth
from server import PORT, serve_in_background

SIZE = 180  # 光球視窗邊長
HERE = os.path.dirname(os.path.abspath(__file__))
_monitor = _ticker = None  # 留著參考，不然會被回收


class Hands:
    send_text = staticmethod(send_text)


def accept_first_click():
    """光球不在最前面時，macOS 預設把第一下點擊拿去切換視窗、不傳給畫面，要點兩下才有反應。
    讓網頁畫面接受第一下點擊。"""
    import objc
    from webview.platforms.cocoa import BrowserView

    def acceptsFirstMouse_(self, event):
        return True

    objc.classAddMethods(BrowserView.WebKitHost, [objc.selector(acceptsFirstMouse_, selector=b'acceptsFirstMouse:', signature=b'Z@:@')])


def accessibility_ok() -> bool:
    """沒權限時順便跳出系統的詢問視窗，帶使用者去開。"""
    from ApplicationServices import AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt
    return bool(AXIsProcessTrustedWithOptions({kAXTrustedCheckOptionPrompt: True}))


class Ticker(NSObject):
    """每秒 60 次叫光球移動一格。"""

    def initWithMover_(self, mover):
        self = objc.super(Ticker, self).init()
        self.mover = mover
        return self

    def tick_(self, _):
        try:
            self.mover.tick()
        except Exception as e:
            print('光球移動失敗：', repr(e), flush=True)


class Api:
    """網頁裡 window.pywebview.api 可以呼叫的東西。"""

    def __init__(self):
        self._menu = None

    def menu(self):
        if self._menu:
            AppHelper.callAfter(self._menu.show)


def setup_mac(ctl, api):
    """在主執行緒做：不顯示在 Dock、註冊全域快捷鍵、開始移動、準備右鍵選單。"""
    global _monitor, _ticker
    NSApp.setActivationPolicy_(1)  # 1 = 配件程式：沒有 Dock 圖示，不搶焦點

    mover = Mover(ctl, SIZE)
    api._menu = OrbMenu(ctl, mover)
    _monitor = HotkeyMonitor(api._menu.prefs['hotkey'], ctl.hotkey_press, ctl.hotkey_release, ctl.stop_speaking)
    api._menu.hotkeys = _monitor
    _ticker = Ticker.alloc().initWithMover_(mover)
    NSTimer.scheduledTimerWithTimeInterval_target_selector_userInfo_repeats_(1 / 60, _ticker, 'tick:', None, True)


def main():
    ears, mouth = Ears(), Mouth()
    ctl = Controller(ears=ears, mouth=mouth, hands=Hands())
    ctl.listener = Listener(on_utterance=ctl.on_utterance)
    ctl.listener.echo_fn = lambda: mouth.level / 6  # mouth.level 是 rms×6
    ctl.listener.barge_fn = ctl.on_barge
    ctl.brain = Brain(lambda: list(list_projects()))
    ctl.history = History(os.path.join(HERE, 'logs', '對話紀錄'))
    import screen
    ctl.screen = screen
    ctl.ready = False  # 模型載入前光球顯示「載入中」
    try:
        serve_in_background(ctl)
    except OSError:
        print(f'埠號 {PORT} 已經有人在用：voice-coder 可能已經開著了', flush=True)
        sys.exit(1)
    if not accessibility_ok():
        ctl.warning = '開啟輔助使用權限'

    accept_first_click()
    api = Api()
    webview.create_window('voice-coder', f'http://127.0.0.1:{PORT}/ui', width=SIZE, height=SIZE, js_api=api,
                          frameless=True, easy_drag=False, transparent=True, on_top=True, resizable=False,
                          focus=False, shadow=False)

    def started():
        AppHelper.callAfter(setup_mac, ctl, api)
        ears.warm_up()
        threading.Thread(target=ctl.brain.warm_up, daemon=True).start()
        mouth.warm_up()
        ctl.ready = True
        print('準備好了：點光球或按 ⌃⌥V 開始語音模式', flush=True)

    webview.start(started)


if __name__ == '__main__':
    main()
