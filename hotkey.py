"""全域快捷鍵：可以在右鍵選單換組合或錄自訂按鍵；支援單按修飾鍵（例如右 Option）。"""
from AppKit import NSEvent

CTRL, OPT, CMD, SHIFT = 1 << 18, 1 << 19, 1 << 20, 1 << 17
MODS = CTRL | OPT | CMD | SHIFT
KEY_DOWN, KEY_UP, FLAGS = 1 << 10, 1 << 11, 1 << 12  # 事件種類遮罩
# 修飾鍵的鍵盤代碼 → (名稱, 對應的旗標)
MODIFIER_KEYS = {61: ('右 Option', OPT), 58: ('左 Option', OPT), 62: ('右 Control', CTRL), 54: ('右 Command', CMD),
                 60: ('右 Shift', SHIFT), 63: ('fn', 1 << 23)}
NAMES = {49: 'Space', 36: 'Return', 53: 'Esc', 48: 'Tab', 122: 'F1', 120: 'F2', 99: 'F3', 118: 'F4', 96: 'F5',
         97: 'F6', 98: 'F7', 100: 'F8', 101: 'F9', 109: 'F10', 103: 'F11', 111: 'F12'}
LETTERS = dict(zip([0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6],
                   'ABCDEFGHIJKLMNOPQRSTUVWXYZ'))
PRESETS = [
    {'key': 9, 'mods': CTRL | OPT},
    {'key': 49, 'mods': OPT},
    {'key': 96, 'mods': 0},
    {'key': 61, 'mods': 0, 'modifier_only': True},
]


def describe(hk: dict) -> str:
    if hk.get('modifier_only'):
        return MODIFIER_KEYS.get(hk['key'], ('修飾鍵',))[0]
    m = hk.get('mods', 0)
    prefix = ''.join(sym for flag, sym in ((CTRL, '⌃'), (OPT, '⌥'), (SHIFT, '⇧'), (CMD, '⌘')) if m & flag)
    return prefix + NAMES.get(hk['key'], LETTERS.get(hk['key'], f'鍵{hk["key"]}'))


class Hotkey:
    def __init__(self, config: dict):
        self.config = config

    @property
    def is_modifier_only(self) -> bool:
        return bool(self.config.get('modifier_only'))

    def matches_down(self, key: int, flags: int) -> bool:
        return not self.is_modifier_only and key == self.config['key'] and flags & MODS == self.config.get('mods', 0)


class HotkeyMonitor:
    """監聽全域按鍵（要輔助使用權限）。on_press / on_release 是按下、放開快捷鍵時呼叫；
    recording 時下一個按鍵變成新的快捷鍵，交給 on_recorded。"""

    def __init__(self, config, on_press, on_release, on_stop_speaking):
        self.hotkey = Hotkey(config)
        self.on_press, self.on_release, self.on_stop_speaking = on_press, on_release, on_stop_speaking
        self.recording = None  # 錄製中：錄好後呼叫的函式
        self._down = False
        self._monitor = NSEvent.addGlobalMonitorForEventsMatchingMask_handler_(KEY_DOWN | KEY_UP | FLAGS, self._on_event)

    def _on_event(self, e):
        kind, key, flags = e.type(), e.keyCode(), e.modifierFlags()
        if self.recording:
            cfg = None
            if kind == 10 and key not in MODIFIER_KEYS:  # 一般鍵
                cfg = {'key': key, 'mods': flags & MODS}
            elif kind == 12 and key in MODIFIER_KEYS and flags & MODIFIER_KEYS[key][1]:  # 只按一個修飾鍵
                cfg = {'key': key, 'mods': 0, 'modifier_only': True}
            if cfg:
                done, self.recording = self.recording, None
                self.hotkey = Hotkey(cfg)
                done(cfg)
            return
        if kind == 10 and key == 1 and flags & MODS == CTRL | OPT:  # ⌃⌥S 停止念
            self.on_stop_speaking()
            return
        hk = self.hotkey
        if hk.is_modifier_only:
            if kind == 12 and key == hk.config['key']:
                pressed = bool(flags & MODIFIER_KEYS[key][1])
                self._edge(pressed)
        elif kind == 10 and hk.matches_down(key, flags) and not e.isARepeat():
            self._edge(True)
        elif kind == 11 and key == hk.config['key'] and self._down:
            self._edge(False)

    def _edge(self, down):
        if down and not self._down:
            self._down = True
            self.on_press()
        elif not down and self._down:
            self._down = False
            self.on_release()
