"""光球的右鍵選單（macOS 原生選單）。"""
import os
import threading

import objc
from AppKit import NSEvent, NSImage, NSMenu, NSMenuItem, NSObject, NSScreen

import settings
from hotkey import PRESETS, describe
from mouth import VOICES


STATE_NAMES = {'warming': '載入中', 'off': '待命', 'listening': '聆聽中', 'hearing': '收音中', 'thinking': '處理中',
               'speaking': '朗讀中', 'asking': '等你回答', 'loading': '連線中'}
STATE_ICONS = {'off': 'moon.zzz.fill', 'listening': 'ear.fill', 'hearing': 'waveform', 'thinking': 'sparkles',
               'speaking': 'speaker.wave.2.fill', 'asking': 'questionmark.bubble.fill', 'warming': 'hourglass'}
TARGET_NAMES = {'app': '傳送到 Claude App', 'terminal': '傳送到終端機', 'chat': '只跟大腦聊'}


class MenuTarget(NSObject):
    """選單項目按下去會呼叫 act:，用 representedObject 分辨是哪一項。"""

    def initWithApp_(self, app):
        self = objc.super(MenuTarget, self).init()
        self.app = app
        return self

    def act_(self, item):
        self.app.on_menu(item.representedObject())


class OrbMenu:
    def __init__(self, ctl, mover):
        self.ctl, self.mover = ctl, mover
        self.prefs = settings.load()
        ctl.target = self.prefs['target']
        mover.follow = self.prefs['follow']
        ctl.mouth.voice = self.prefs['voice']
        ctl.brain_on, ctl.summarize = self.prefs['brain'], self.prefs['summarize']
        ctl.set_hold_mode(self.prefs['hold'])
        ctl.barge_in = self.prefs['barge']
        import ears
        ears.FAST['on'] = self.prefs['fast_asr']
        self.hotkeys = None  # app.py 設定：hotkey.HotkeyMonitor
        if ctl.brain:
            ctl.brain.model = self.prefs['brain_model']
        ctl.set_wake(self.prefs['wake'])
        self.target = MenuTarget.alloc().initWithApp_(self)

    def _item(self, menu, title, key=None, checked=False, enabled=True, icon=None):
        it = NSMenuItem.alloc().initWithTitle_action_keyEquivalent_(title, 'act:' if key else None, '')
        if key:
            it.setTarget_(self.target)
            it.setRepresentedObject_(key)
        it.setState_(1 if checked else 0)
        it.setEnabled_(enabled)
        if icon:
            img = NSImage.imageWithSystemSymbolName_accessibilityDescription_(icon, None)
            if img:
                it.setImage_(img)
        menu.addItem_(it)
        return it

    def _header(self, menu, title):
        """區塊標題（macOS 14 起有原生樣式，舊版用灰字代替）。"""
        menu.addItem_(NSMenuItem.separatorItem())
        if hasattr(NSMenuItem, 'sectionHeaderWithTitle_'):
            menu.addItem_(NSMenuItem.sectionHeaderWithTitle_(title))
        else:
            self._item(menu, title, enabled=False)

    def _submenu(self, menu, title, icon, fill):
        sub = NSMenu.alloc().init()
        sub.setAutoenablesItems_(False)
        fill(sub)
        it = self._item(menu, title, icon=icon)
        it.setSubmenu_(sub)

    def show(self):
        """主執行緒呼叫：在滑鼠位置跳出選單。"""
        c, prefs = self.ctl, self.prefs
        m = NSMenu.alloc().init()
        m.setAutoenablesItems_(False)
        hk = describe(prefs['hotkey'])

        state = STATE_NAMES.get(c.status()['state'], '')
        self._item(m, f'{state}　·　{TARGET_NAMES.get(c.target, "")}', enabled=False, icon=STATE_ICONS.get(c.status()['state']))
        if c.warning:
            self._item(m, c.warning, 'access', icon='exclamationmark.triangle.fill')
        m.addItem_(NSMenuItem.separatorItem())
        self._item(m, f'結束對話　{hk}' if c.voice_on else f'開始對話　{hk}', 'toggle',
                   icon='mic.slash.fill' if c.voice_on else 'mic.fill')
        self._item(m, '停止朗讀　⌃⌥S', 'stop', enabled=c.speaking, icon='speaker.slash.fill')
        p = c.pending
        if p and p.options:
            self._header(m, p.prompt)
            for opt in p.options:
                self._item(m, opt, 'answer:' + opt, icon='hand.point.right.fill')

        self._header(m, '傳送到')
        self._item(m, 'Claude App', 'target:app', checked=c.target == 'app', icon='macwindow')
        self._item(m, '終端機', 'target:terminal', checked=c.target == 'terminal', icon='terminal.fill')
        self._item(m, '只跟大腦聊', 'target:chat', checked=c.target == 'chat', icon='bubble.left.and.bubble.right.fill')

        self._header(m, '語音')
        self._item(m, '喚醒詞「Claude」', 'wake', checked=c.wake, icon='waveform')
        self._item(m, '允許插話打斷', 'barge', checked=c.barge_in, icon='hand.raised.fill')
        self._item(m, '快速辨識', 'fast_asr', checked=prefs['fast_asr'], icon='hare.fill')

        def fill_hotkey(sub):
            for i, preset in enumerate(PRESETS):
                self._item(sub, describe(preset), f'hotkey:{i}', checked=preset == prefs['hotkey'])
            custom = prefs['hotkey'] not in PRESETS
            self._item(sub, f'自訂：{hk}' if custom else '自訂…', 'hotkey:record', checked=custom, icon='record.circle')
            sub.addItem_(NSMenuItem.separatorItem())
            self._item(sub, '按住說話', 'hold', checked=prefs['hold'], icon='hand.tap.fill')
        self._submenu(m, f'快捷鍵　{hk}', 'keyboard', fill_hotkey)

        def fill_voice(sub):
            for vid, label, *_ in VOICES:
                self._item(sub, label, 'voice:' + vid, checked=c.mouth.voice == vid)
        current = next((label for vid, label, *_ in VOICES if vid == c.mouth.voice), '')
        self._submenu(m, f'聲音　{current}', 'person.wave.2.fill', fill_voice)

        if c.brain:
            self._header(m, '大腦')
            self._item(m, '智慧判斷', 'brain', checked=c.brain_on, icon='brain.head.profile')
            self._item(m, '回覆只念重點', 'summarize', checked=c.summarize, enabled=c.brain_on, icon='text.badge.checkmark')

            def fill_model(sub):
                for mid, label in (('haiku', 'Haiku　快'), ('sonnet', 'Sonnet　聰明')):
                    self._item(sub, label, 'brain_model:' + mid, checked=c.brain.model == mid)
            self._submenu(m, f'模型　{c.brain.model.capitalize()}', 'cpu', fill_model)

            def fill_memory(sub):
                self._item(sub, f'查看記憶（{len(c.brain.memory.notes)} 件）', 'mem:open', icon='book.closed.fill')
                self._item(sub, '今天的對話', 'mem:today', enabled=c.history is not None, icon='text.bubble.fill')
                self._item(sub, '所有對話紀錄', 'mem:folder', enabled=c.history is not None, icon='folder.fill')
                sub.addItem_(NSMenuItem.separatorItem())
                self._item(sub, '整理記憶', 'mem:compact', icon='arrow.triangle.2.circlepath')
                self._item(sub, '開新對話', 'mem:new', icon='plus.bubble.fill')
                self._item(sub, '清除記憶…', 'mem:clear', icon='trash.fill')
            self._submenu(m, '記憶', 'memorychip', fill_memory)

        self._header(m, '光球')
        self._item(m, '跟著動作移動', 'follow', checked=self.mover.follow, icon='scope')
        m.addItem_(NSMenuItem.separatorItem())
        self._item(m, '結束 voice-coder', 'quit', icon='power')

        loc = NSEvent.mouseLocation()
        screen = next((sc.frame() for sc in NSScreen.screens()
                       if sc.frame().origin.y <= loc.y <= sc.frame().origin.y + sc.frame().size.height
                       and sc.frame().origin.x <= loc.x <= sc.frame().origin.x + sc.frame().size.width), None)
        low = screen is not None and loc.y < screen.origin.y + screen.size.height / 2
        # 在螢幕下半部就讓最後一項對齊滑鼠，選單往上開，才不會被螢幕底部切掉
        m.popUpMenuPositioningItem_atLocation_inView_(m.itemArray()[-1] if low else None, loc, None)

    def _memory(self, what):
        import subprocess
        c, b = self.ctl, self.ctl.brain
        say = lambda t: threading.Thread(target=c.mouth.say, args=(t,), daemon=True).start()
        if what == 'open':
            if not os.path.exists(b.memory.path):
                b.memory.clear()  # 建一個空的範本讓你直接改
            subprocess.run(['open', '-t', b.memory.path])
        elif what == 'today':
            path = c.history.today_path()
            if not os.path.exists(path):
                c.history.add('紀錄', '今天的對話從這裡開始')
            subprocess.run(['open', '-t', path])
        elif what == 'folder':
            os.makedirs(c.history.folder, exist_ok=True)
            subprocess.run(['open', c.history.folder])
        elif what == 'compact':
            threading.Thread(target=lambda: (b.compact_now(), say('已整理記憶。')), daemon=True).start()
        elif what == 'new':
            threading.Thread(target=lambda: (b.new_chat(), say('已開新對話。')), daemon=True).start()
        elif what == 'clear':
            from AppKit import NSAlert
            alert = NSAlert.alloc().init()
            alert.setMessageText_('清除大腦的全部記憶？')
            alert.setInformativeText_('記住的事和對話摘要都會刪掉，不能復原。對話紀錄檔不會刪。')
            alert.addButtonWithTitle_('清除')
            alert.addButtonWithTitle_('取消')
            if alert.runModal() == 1000:  # 第一個按鈕
                b.clear_memory()
                say('已清除記憶。')

    def on_menu(self, key):
        c = self.ctl
        if key == 'toggle':
            threading.Thread(target=c.toggle, daemon=True).start()
        elif key == 'stop':
            c.stop_speaking()
        elif key.startswith('answer:'):
            c.on_text(key[len('answer:'):])
        elif key.startswith('target:'):
            c.target = self.prefs['target'] = key.split(':', 1)[1]
            settings.save(self.prefs)
        elif key == 'follow':
            self.mover.follow = self.prefs['follow'] = not self.mover.follow
            settings.save(self.prefs)
        elif key == 'access':
            import subprocess
            subprocess.run(['open', 'x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility'])
        elif key == 'hotkey:record' and self.hotkeys:
            def done(cfg):
                self.prefs['hotkey'] = cfg
                settings.save(self.prefs)
                threading.Thread(target=c.mouth.say, args=(f'快捷鍵已設定為 {describe(cfg)}。',), daemon=True).start()
            self.hotkeys.recording = done
            threading.Thread(target=c.mouth.say, args=('請按新的快捷鍵。',), daemon=True).start()
        elif key.startswith('hotkey:') and self.hotkeys:
            from hotkey import Hotkey
            self.prefs['hotkey'] = PRESETS[int(key.split(':')[1])]
            self.hotkeys.hotkey = Hotkey(self.prefs['hotkey'])
            settings.save(self.prefs)
        elif key == 'hold':
            self.prefs['hold'] = not self.prefs['hold']
            c.set_hold_mode(self.prefs['hold'])
            settings.save(self.prefs)
        elif key in ('brain', 'summarize'):
            attr = 'brain_on' if key == 'brain' else 'summarize'
            setattr(c, attr, not getattr(c, attr))
            self.prefs[key] = getattr(c, attr)
            settings.save(self.prefs)
        elif key.startswith('brain_model:') and c.brain:
            c.brain.set_model(key.split(':', 1)[1])
            self.prefs['brain_model'] = c.brain.model
            settings.save(self.prefs)
        elif key.startswith('mem:') and c.brain:
            self._memory(key[4:])
        elif key == 'fast_asr':
            import ears
            ears.FAST['on'] = self.prefs['fast_asr'] = not self.prefs['fast_asr']
            settings.save(self.prefs)
        elif key == 'barge':
            c.barge_in = self.prefs['barge'] = not c.barge_in
            settings.save(self.prefs)
        elif key == 'wake':
            c.set_wake(not c.wake)
            self.prefs['wake'] = c.wake
            settings.save(self.prefs)
        elif key.startswith('voice:'):
            c.mouth.voice = self.prefs['voice'] = key.split(':', 1)[1]
            settings.save(self.prefs)
            threading.Thread(target=c.mouth.say, args=('聲音已切換。',), daemon=True).start()
        elif key == 'quit':
            import subprocess
            here = os.path.dirname(os.path.abspath(__file__))
            subprocess.run(['/bin/zsh', os.path.join(here, 'stop.sh')])  # 動漫女聲引擎一起關
            os._exit(0)
