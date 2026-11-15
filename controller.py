"""中控：語音模式開關、把聽到的話送去對的地方、念 Claude 的回覆、等我回答批准和選擇題。
耳朵、嘴巴、手、麥克風都從外面傳進來，測試時換成假的。"""
import queue
import threading
import time

import apps
import assistant
import launcher
import projects
from answers import approval, choice, describe_permission
from commands import parse, strip_wake
from speakable import to_speech

ANSWER_TIMEOUT = 100  # 秒；超過就不回答，讓 Claude Code 照常跳出畫面（hook 的上限設 120 秒）
NUMS = '一二三四五六七八九十'


class Pending:
    """正在等我回答的問題。kind 是 'approval' 或 'choice'。"""

    def __init__(self, kind, prompt='', options=None):
        self.kind = kind
        self.prompt = prompt
        self.options = options or []  # 選擇題的選項，光球畫面上可以直接點
        self.text = None
        self.event = threading.Event()


class Controller:
    def __init__(self, ears, mouth, hands, listener=None):
        self.ears, self.mouth, self.hands = ears, mouth, hands
        self.listener = listener
        self.voice_on = False
        self.speaking = False
        self.pending = None
        self.last_tty = None
        self.target = 'app'  # 講的話送到哪裡：'app' 桌面版、'terminal' 終端機
        self.sent_at = 0.0  # 最後一次送出的時間，光球會先飛到輸入框
        self.wake = False  # 語音模式關著時，叫「Claude」就打開
        self.active_session = None  # 用語音在講的那個 Claude 對話
        self.brain = None  # brain.Brain；沒有就只用固定規則
        self.brain_on = True
        self.summarize = True  # Claude 回完念重點（大腦整理）；關掉就念全文
        self.last_reply = ''  # Claude 上一次的回覆，大腦回答「它剛剛說什麼」用
        self.thinking_brain = False  # 大腦正在想
        self.history = None  # history.History：對話紀錄
        self.barge_in = True  # 念的時候可以插話打斷
        self.sessions = {}  # Claude 對話 id → (資料夾, 最後動靜時間)
        self.screen = None  # screen 模組：讀螢幕上的 Claude 對話；測試時不用
        self.last_route = ''  # 上一句交給誰：'send'（Claude Code）、'reply'（聊天）…，大腦接續上下文用
        self.launcher, self.assistant, self.projects, self.apps = launcher, assistant, projects, apps  # 測試時換成假的
        self.heard = ''  # 最後聽到的一句，光球字幕用
        self.saying = ''  # 正在念的內容
        self.thinking = False  # 話送出去了、Claude 還沒回完
        self.warning = ''  # 光球上顯示的提醒，例如還沒開輔助使用權限
        self._speech = queue.Queue()
        self._ask_lock = threading.Lock()  # 一次只問一題
        threading.Thread(target=self._speaker, daemon=True).start()

    # ---- 開關 ----

    def toggle(self):
        """點光球、按快捷鍵都走這裡；打開時跟叫名字一樣回「在。」"""
        self.set_voice(not self.voice_on)
        if self.voice_on:
            self.say('在。')

    def set_voice(self, on: bool):
        if on == self.voice_on:
            return
        print('語音模式：', '開' if on else '關', flush=True)
        self.voice_on = on
        if self.listener:
            self.listener.waiting_wake = not on
        if on:
            self.mouth.beep('on')
            if self.listener:
                self.listener.paused = False
                self.listener.start()
        else:
            if self.listener and not self.wake:
                self.listener.stop()
            self.stop_speaking()
            self._clear_speech()
            if self.pending:  # 關掉時正在問的題目交回給畫面
                self.pending.event.set()
            self.mouth.beep('off')
            if self.listener and self.wake:
                self.listener.paused = False  # 念到一半被關掉，麥克風不能停在暫停

    # ---- 快捷鍵 ----

    def set_hold_mode(self, on: bool):
        """按住說話模式：按著鍵才錄、放開就送；關掉就是按一下開關語音模式。"""
        self.hold_mode = on
        if self.listener:
            self.listener.gated = on

    def hotkey_press(self):
        if not getattr(self, 'hold_mode', False):
            return threading.Thread(target=self.toggle, daemon=True).start()
        self.stop_speaking()  # 像對講機：按下就打斷它念
        if not self.voice_on:
            self.set_voice(True)
        if self.listener:
            self.listener.paused = False
            self.listener.hold(True)

    def hotkey_release(self):
        if getattr(self, 'hold_mode', False) and self.listener:
            self.listener.hold(False)

    def stop_speaking(self):
        self._clear_speech()
        self.mouth.stop()

    # ---- 念 ----

    def say(self, text: str):
        """排進待念清單，馬上回來。"""
        if text.strip():
            self._log('念', text)
            self._speech.put(text)

    def _log(self, who, text):
        if self.history:
            self.history.add(who, text)

    def _clear_speech(self):
        while not self._speech.empty():
            try:
                self._speech.get_nowait()
            except queue.Empty:
                break

    def _speaker(self):
        while True:
            text = self._speech.get()
            if not self.voice_on:
                continue
            self.speaking = True
            self.saying = text
            if self.listener:
                if self.barge_in and self.voice_on:
                    self.listener.speaking = True  # 念的時候照聽，你一開口就停
                else:
                    self.listener.paused = True
            try:
                self.mouth.say(text)
            except Exception as e:
                print('念失敗：', repr(e), flush=True)
            self.saying = ''
            if self._speech.empty():
                time.sleep(0.3)  # 喇叭的尾音不要被麥克風收進去
                self.speaking = False
                if self.listener:
                    self.listener.speaking = False
                if self.listener and (self.voice_on or self.wake):  # 語音喚醒也要繼續聽
                    self.listener.paused = False

    def on_barge(self):
        """念到一半你開口了：停下來，聽你講。"""
        self._log('插話', '停下朗讀')
        self.stop_speaking()

    def wait_quiet(self, timeout=60):
        """等念完（問問題前先念完，才開始等答案）。"""
        end = time.time() + timeout
        while (self.speaking or not self._speech.empty()) and time.time() < end:
            time.sleep(0.05)

    # ---- 聽 ----

    def set_wake(self, on: bool):
        """語音喚醒：關著語音模式時麥克風也開著，只等「Claude」這個名字。"""
        self.wake = on
        if self.listener:
            self.listener.waiting_wake = not self.voice_on
            if on:
                self.listener.paused = False
                self.listener.start()
            elif not self.voice_on:
                self.listener.stop()

    def on_utterance(self, audio):
        if not self.voice_on and not self.wake:
            return
        t0 = time.time()
        text = self.ears.hear(audio, wake=not self.voice_on)
        print(f'轉文字 {time.time() - t0:.2f} 秒', flush=True)
        if not text:
            return
        woke, rest = strip_wake(text)
        if not self.voice_on:
            if not woke:
                print('沒叫名字，不理：', text, flush=True)
                return  # 等名字，其他話不理
            print('喚醒：', text, flush=True)
            self.set_voice(True)
            if len(rest) < 2:
                self.say('在。')
                return
            text = self.ears.hear(audio)  # 名字後面還有話：用大模型重聽，中文才準
            woke, rest = strip_wake(text)
        print('聽到：', text, flush=True)
        if woke and not rest:
            return  # 只叫名字，沒有內容
        self.on_text(rest if woke else text)

    def on_text(self, text: str):
        self.heard = text
        self._log('你', text)
        p = self.pending
        if p:
            p.text = text
            p.event.set()
            return
        cmd = parse(text)
        if self.brain and (self.brain_on or self.target == 'chat'):  # 每句都由大腦判斷：寫程式、操作電腦還是聊天
            threading.Thread(target=self._ask_brain, args=(text, cmd), daemon=True).start()
            return
        if cmd:
            threading.Thread(target=self._command, args=cmd, daemon=True).start()
            return
        self._send(text)

    def _send(self, text: str):
        target = 'app' if self.target == 'chat' else self.target  # 聊天模式要寫程式時交給 Claude App
        if self.hands.send_text(text, self.last_tty, target):
            print('已送出：', text, flush=True)
            threading.Thread(target=self.mouth.beep, args=('sent',), daemon=True).start()  # 「滴」：送進 Claude Code 了
            self.sent_at = time.time()
            self.thinking = True
        else:
            self.mouth.beep('error')
            self.say('送出失敗。')

    # ---- voice-coder 自己的指令 ----

    def _ask_brain(self, text, cmd):
        """大腦判斷要做什麼；它沒回應就照固定規則。"""
        self.thinking_brain = True
        try:
            where = {'terminal': '終端機', 'chat': '只跟你聊天'}.get(self.target, 'Claude App')
            ctx = (f"目前狀態：講的話送到{where}；"
                   f"Claude Code {'正在做事' if self.thinking else '待命'}；Claude 上一次回覆：{self.last_reply[:300] or '無'}")
            folder = self.current_folder()
            if folder:
                ctx += f"；目前專案資料夾：{folder}"
            if self.screen:
                try:
                    seen = self.screen.describe(self.screen.snapshot())
                    if seen:
                        ctx += '\n螢幕上：' + seen
                except Exception as e:
                    print('讀螢幕失敗：', repr(e), flush=True)
            ctx += f"；上一句的對象：{ {'send': 'Claude Code', 'reply': '跟你聊天', 'computer': '操作電腦'}.get(self.last_route, '無') }"
            if self.target == 'chat':
                ctx += '\n現在是聊天模式：一般對話用 reply 自然地回答（最多兩句、口語），只有使用者明確要 Claude Code 寫程式時才用 send。'
            d = self.brain.decide(text, ctx)
        finally:
            self.thinking_brain = False
        if d is None:
            return self._command(*cmd) if cmd else self._send(text)
        self._act(d, text)

    def _act(self, d: dict, heard: str):
        a, name, say = d.get('action'), (d.get('name') or '').strip(), d.get('say')
        self._log('大腦判斷', ' '.join(str(v) for k, v in d.items() if k != 'say'))
        if a in ('send', 'reply', 'computer'):
            self.last_route = a
        if a == 'send':
            return self._send(d.get('text') or heard)
        if a == 'open_project':
            return self._command('open', name or heard)
        if a == 'new_project':
            return self._command('new', name)
        if a == 'open_app':
            app = self.apps.find(name)
            if app and self.apps.open_app(app):
                return self.say(f'已開啟 {app}。')
            return self._run_assistant(heard)
        if a == 'computer':
            self.say('處理中。')
            return self._run_assistant(d.get('text') or heard)
        if a == 'stop':
            return self.stop_speaking()
        if a == 'interrupt':
            self.hands.interrupt(self.target)
            self.thinking = False
            return self.say('已中斷。')
        if a == 'off':
            return self.set_voice(False)
        if a == 'remember' and d.get('text'):
            self.brain.remember(d['text'])
            return self.say(say or '已記住。')
        if a == 'forget' and d.get('text'):
            gone = self.brain.forget(d['text'])
            return self.say(say or ('已忘記。' if gone else '沒有這條記憶。'))
        if a == 'new_chat':
            self.brain.new_chat()
            self.last_route = ''
            return self.say(say or '已開新對話。')
        if say:
            self.say(say)

    def _command(self, kind, arg):
        if kind == 'off':
            self.set_voice(False)
        elif kind == 'new':
            path = self.projects.create(arg)
            self.launcher.open_project(path, self.target, resume=False)
            self.say(f'已建立 {_plain(path.rsplit("/", 1)[-1])}。')
        elif kind in ('open', 'open?'):
            path = self.projects.find(arg, strict=kind == 'open?')
            app = None if path else self.apps.find(arg)
            if path:
                self.launcher.open_project(path, self.target)
                self.say(f'已開啟 {_plain(path.rsplit("/", 1)[-1])}。')
            elif app and self.apps.open_app(app):
                self.say(f'已開啟 {app}。')
            elif kind == 'open':
                self.say(f'找不到專案 {arg}。')
            else:
                self._run_assistant(self.heard)  # 不是專案也不是 App，交給電腦助理
        elif kind == 'pc':
            self._run_assistant(arg)

    def _run_assistant(self, request):
        self.thinking = True
        try:
            reply = self.assistant.run(request)
        finally:
            self.thinking = False
        self.say(reply)

    # ---- hook 進來的事 ----

    def note_activity(self, payload: dict):
        """hook 回報：某個 Claude 對話剛送出或剛回完，記下它的資料夾。"""
        sid, cwd = payload.get('session_id'), payload.get('cwd')
        if sid and cwd:
            self.sessions[sid] = (cwd, time.time())

    def current_folder(self) -> str:
        """目前在用的專案資料夾：語音在講的那個對話優先，不然取最近有動靜的。"""
        if self.active_session in self.sessions:
            return self.sessions[self.active_session][0]
        if self.sessions:
            return max(self.sessions.values(), key=lambda v: v[1])[0]
        return ''

    def _mine(self, payload: dict) -> bool:
        """是不是我用語音在講的那個對話。剛送出話、還在等回覆時，第一個回來的對話就記成「我的」。
        其他對話（例如另一個專案剛好做完）不念、不問。"""
        sid = payload.get('session_id')
        if self.thinking and sid:
            self.active_session = sid
        return not sid or sid == self.active_session

    def handle_stop(self, payload: dict) -> dict:
        if not self._mine(payload):
            print('別的對話回完，不念', flush=True)
            return {}
        self.last_tty = payload.get('tty') or self.last_tty
        self.thinking = False
        reply = payload.get('last_assistant_message') or ''
        self.last_reply = reply
        self._log('Claude 回覆', reply[:500])
        if self.voice_on:
            if self.brain and self.brain_on and self.summarize:
                threading.Thread(target=self._say_summary, args=(reply,), daemon=True).start()  # hook 要馬上回去，整理放背景
            else:
                self.say(to_speech(reply))
        return {}

    def _say_summary(self, reply: str):
        self.say(self.brain.summarize(reply) or to_speech(reply))

    def handle_permission(self, payload: dict) -> dict:
        """回 hook 要印出的 JSON；空的代表不回答，讓 Claude Code 照常跳出畫面。"""
        if not self.voice_on or not self._mine(payload):
            return {}
        self.last_tty = payload.get('tty') or self.last_tty
        self.thinking = False
        tool, tool_input = payload.get('tool_name', ''), payload.get('tool_input') or {}
        with self._ask_lock:
            if tool == 'AskUserQuestion':
                return self._ask_questions(tool_input)
            return self._ask_approval(tool, tool_input)

    def _wait_answer(self, kind, prompt, options=None):
        """念出問題，等我講一句話（或在光球上點選項）；超時或關掉語音模式回 None。"""
        self.pending = Pending(kind, prompt, options)
        try:
            self.say(prompt)
            self.wait_quiet()
            if not self.pending.event.wait(ANSWER_TIMEOUT) or not self.voice_on:
                return None
            return self.pending.text
        finally:
            self.pending = None

    def _ask_approval(self, tool, tool_input):
        prompt = describe_permission(tool, tool_input)
        for _ in range(3):
            text = self._wait_answer('approval', prompt, ['好', '不要'])
            if text is None:
                self._give_back()
                return {}
            decision = approval(text)
            if decision == 'allow':
                self.say('已允許。')
                return _decision({'behavior': 'allow'})
            if decision == 'deny':
                self.say('已拒絕。')
                return _decision({'behavior': 'deny', 'message': f'使用者用講的拒絕了：{text}'})
            prompt = '請說好或不要。'
        self._give_back()
        return {}

    def _ask_questions(self, tool_input):
        answers = {}
        for q in tool_input.get('questions') or []:
            labels = [o.get('label', '') for o in q.get('options') or []]
            listing = '；'.join(f'{NUMS[i] if i < 10 else i + 1}，{_plain(l)}' for i, l in enumerate(labels))
            more = '，可複選' if q.get('multiSelect') else ''
            text = self._wait_answer('choice', f"{_plain(q.get('question', ''))}{more}。{listing}。", labels)
            if text is None:
                self._give_back()
                return {}
            answers[q.get('question', '')] = choice(text, labels, bool(q.get('multiSelect')))
            self.say(f'已選 {_plain(answers[q.get("question", "")])}。')
        return _decision({'behavior': 'allow', 'updatedInput': {**tool_input, 'answers': answers}})

    def status(self) -> dict:
        """光球畫面每 0.1 秒來問一次。"""
        p = self.pending
        if not getattr(self, 'ready', True):
            state = 'warming'
        elif not self.voice_on:
            state = 'off'
        elif p:
            state = 'asking'
        elif self.speaking:
            state = 'speaking'
        elif self.listener and self.listener.talking:
            state = 'hearing'
        elif self.thinking or self.thinking_brain:
            state = 'thinking'
        else:
            state = 'listening'
        return {
            'voice_on': self.voice_on, 'state': state, 'speaking': self.speaking, 'pending': bool(p),
            'question': p.prompt if p else '', 'options': p.options if p else [],
            'heard': self.heard, 'saying': self.saying, 'warning': self.warning,
            'mic_level': getattr(self.listener, 'level', 0.0) if self.listener else 0.0,
            'tts_level': getattr(self.mouth, 'level', 0.0),
            **getattr(self, 'motion', {}),  # 光球的視線和速度，由 app.py 的移動控制填入
        }

    def _give_back(self):
        if self.voice_on:
            self.say('改由畫面確認。')


def _plain(s: str) -> str:
    return to_speech(s).replace('\n', '，')


def _decision(d: dict) -> dict:
    return {'hookSpecificOutput': {'hookEventName': 'PermissionRequest', 'decision': d}}
