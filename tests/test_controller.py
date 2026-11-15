import threading
import time

import controller
from controller import Controller


class FakeMouth:
    def __init__(self):
        self.said, self.beeps = [], []

    def say(self, text):
        self.said.append(text)

    def stop(self):
        pass

    def beep(self, kind):
        self.beeps.append(kind)


class FakeHands:
    def __init__(self, ok=True):
        self.sent, self.ok = [], ok

    def send_text(self, text, tty, target='app'):
        self.sent.append((text, tty))
        return self.ok


def make(ok=True):
    m, h = FakeMouth(), FakeHands(ok)
    c = Controller(ears=None, mouth=m, hands=h)
    return c, m, h


def wait_for(cond, timeout=2):
    end = time.time() + timeout
    while not cond() and time.time() < end:
        time.sleep(0.01)
    assert cond()


def test_voice_off_ignores_hooks():
    c, m, h = make()
    assert c.handle_permission({'tool_name': 'Bash', 'tool_input': {'command': 'ls'}}) == {}
    c.handle_stop({'last_assistant_message': '好了'})
    time.sleep(0.1)
    assert m.said == []


def test_toggle_beeps():
    c, m, h = make()
    c.toggle()
    c.toggle()
    assert m.beeps == ['on', 'off']


def test_stop_hook_speaks_cleaned_text_and_remembers_tty():
    c, m, h = make()
    c.set_voice(True)
    c.handle_stop({'last_assistant_message': '改好了：\n```\nx\n```', 'tty': '/dev/ttys003'})
    wait_for(lambda: m.said)
    assert m.said == ['改好了：\n程式碼略過。']
    c.on_text('再改一下')
    assert h.sent == [('再改一下', '/dev/ttys003')]


def test_text_goes_to_terminal_or_complains():
    c, m, h = make(ok=False)
    c.set_voice(True)
    c.on_text('幫我加按鈕')
    wait_for(lambda: m.said)
    assert m.said == ['送出失敗。']
    assert 'error' in m.beeps


def ask_in_background(c, payload):
    box = {}
    t = threading.Thread(target=lambda: box.setdefault('r', c.handle_permission(payload)))
    t.start()
    wait_for(lambda: c.pending is not None)
    return t, box


def test_permission_allow_by_voice():
    c, m, h = make()
    c.set_voice(True)
    t, box = ask_in_background(c, {'tool_name': 'Bash', 'tool_input': {'command': 'npm install'}})
    c.on_text('好')
    t.join(2)
    assert box['r'] == {'hookSpecificOutput': {'hookEventName': 'PermissionRequest', 'decision': {'behavior': 'allow'}}}
    assert '執行 npm install？' in m.said
    assert h.sent == []


def test_permission_unclear_then_deny():
    c, m, h = make()
    c.set_voice(True)
    t, box = ask_in_background(c, {'tool_name': 'Edit', 'tool_input': {'file_path': '/a/b.py'}})
    c.on_text('那是什麼')
    wait_for(lambda: '請說好或不要。' in m.said and c.pending is not None)
    c.on_text('不要')
    t.join(2)
    assert box['r']['hookSpecificOutput']['decision']['behavior'] == 'deny'


def test_turning_voice_off_gives_question_back():
    c, m, h = make()
    c.set_voice(True)
    t, box = ask_in_background(c, {'tool_name': 'Bash', 'tool_input': {'command': 'ls'}})
    c.set_voice(False)
    t.join(2)
    assert box['r'] == {}


def test_permission_timeout_gives_back(monkeypatch):
    monkeypatch.setattr(controller, 'ANSWER_TIMEOUT', 0.1)
    c, m, h = make()
    c.set_voice(True)
    assert c.handle_permission({'tool_name': 'Bash', 'tool_input': {'command': 'ls'}}) == {}


def test_ask_user_question_answers():
    c, m, h = make()
    c.set_voice(True)
    q = {'questions': [{'question': '用哪個框架？', 'header': '框架', 'multiSelect': False,
                        'options': [{'label': 'React', 'description': ''}, {'label': 'Vue', 'description': ''}]}]}
    t, box = ask_in_background(c, {'tool_name': 'AskUserQuestion', 'tool_input': q})
    c.on_text('第二個')
    t.join(2)
    d = box['r']['hookSpecificOutput']['decision']
    assert d['behavior'] == 'allow'
    assert d['updatedInput']['answers'] == {'用哪個框架？': 'Vue'}
    assert d['updatedInput']['questions'] == q['questions']
    assert '用哪個框架？。一，React；二，Vue。' in m.said


def test_status_states_for_orb():
    c, m, h = make()
    assert c.status()['state'] == 'off'
    c.set_voice(True)
    assert c.status()['state'] == 'listening'
    c.on_text('幫我改按鈕')
    s = c.status()
    assert s['state'] == 'thinking' and s['heard'] == '幫我改按鈕'
    c.handle_stop({'last_assistant_message': ''})
    assert c.status()['state'] == 'listening'


def test_status_shows_options_while_asking():
    c, m, h = make()
    c.set_voice(True)
    t, box = ask_in_background(c, {'tool_name': 'Bash', 'tool_input': {'command': 'ls'}})
    s = c.status()
    assert s['state'] == 'asking' and s['options'] == ['好', '不要'] and s['question'] == '執行 ls？'
    c.on_text('好')
    t.join(2)


class FakeLauncher:
    def __init__(self):
        self.opened = []

    def open_project(self, path, target, resume=True):
        self.opened.append((path, target, resume))


class FakeAssistant:
    def __init__(self):
        self.asked = []

    def run(self, request):
        self.asked.append(request)
        return '已開啟 Spotify。'


class FakeProjects:
    def find(self, name, strict=False):
        return '/p/haretabi' if 'hare' in name else None

    def create(self, name):
        return '/p/' + name.replace(' ', '-')


class FakeApps:
    def __init__(self):
        self.opened = []

    def find(self, name):
        return 'Spotify' if name.lower() == 'spotify' else None

    def open_app(self, app):
        self.opened.append(app)
        return True


def make_cmd():
    c, m, h = make()
    c.launcher, c.assistant, c.projects, c.apps = FakeLauncher(), FakeAssistant(), FakeProjects(), FakeApps()
    c.set_voice(True)
    return c, m, h


def test_open_project_by_voice():
    c, m, h = make_cmd()
    c.on_text('打開 haretabi 專案')
    wait_for(lambda: '已開啟 haretabi。' in m.said)
    assert c.launcher.opened == [('/p/haretabi', 'app', True)] and h.sent == []


def test_new_project_by_voice():
    c, m, h = make_cmd()
    c.on_text('開一個新專案叫 todo app')
    wait_for(lambda: '已建立 todo-app。' in m.said)
    assert c.launcher.opened == [('/p/todo-app', 'app', False)]


def test_open_app_directly():
    c, m, h = make_cmd()
    c.on_text('打開 Spotify')
    wait_for(lambda: '已開啟 Spotify。' in m.said)
    assert c.apps.opened == ['Spotify'] and c.assistant.asked == []


def test_unknown_open_goes_to_assistant():
    c, m, h = make_cmd()
    c.on_text('打開藍牙')
    wait_for(lambda: c.assistant.asked)
    assert c.assistant.asked == ['打開藍牙']


def test_unknown_project_says_not_found():
    c, m, h = make_cmd()
    c.on_text('打開 abc 專案')
    wait_for(lambda: '找不到專案 abc。' in m.said)


def test_off_by_voice():
    c, m, h = make_cmd()
    c.on_text('結束語音模式')
    wait_for(lambda: not c.voice_on)


class FakeBrain:
    def __init__(self, decision):
        self.decision, self.asked = decision, []

    def decide(self, text, ctx=''):
        self.asked.append(text)
        return self.decision

    def summarize(self, reply):
        return '重點：改好了。'


def test_coding_request_goes_through_brain_then_claude():
    c, m, h = make_cmd()
    c.brain = FakeBrain({'action': 'send', 'text': '把按鈕改成藍色'})
    c.on_text('幫我把按鈕改成藍色')
    wait_for(lambda: h.sent)
    assert h.sent == [('把按鈕改成藍色', None)] and c.brain.asked == ['幫我把按鈕改成藍色']
    wait_for(lambda: 'sent' in m.beeps)


def test_brain_off_sends_directly():
    c, m, h = make_cmd()
    c.brain = FakeBrain({'action': 'reply', 'say': 'x'})
    c.brain_on = False
    c.on_text('幫我把按鈕改成藍色')
    assert h.sent == [('幫我把按鈕改成藍色', None)] and c.brain.asked == []


def test_brain_fixes_misheard_new_project():
    c, m, h = make_cmd()
    c.brain = FakeBrain({'action': 'new_project', 'name': 'todo-app'})
    c.on_text('開啟新莊案叫 todo')
    wait_for(lambda: c.launcher.opened)
    assert c.launcher.opened == [('/p/todo-app', 'app', False)]


def test_brain_reply_is_spoken():
    c, m, h = make_cmd()
    c.brain = FakeBrain({'action': 'reply', 'say': '在，請說。'})
    c.on_text('你好')
    wait_for(lambda: '在，請說。' in m.said)


def test_brain_down_falls_back_to_rules():
    c, m, h = make_cmd()
    c.brain = FakeBrain(None)
    c.on_text('打開 haretabi 專案')
    wait_for(lambda: c.launcher.opened)


def test_reply_summarized_by_brain():
    c, m, h = make_cmd()
    c.brain = FakeBrain(None)
    c.thinking = True
    c.handle_stop({'session_id': 'A', 'last_assistant_message': '很長的回覆' * 30})
    wait_for(lambda: '重點：改好了。' in m.said)


class FakeListener:
    def __init__(self):
        self.paused, self.running, self.speaking = False, False, False

    def start(self):
        self.running = True

    def stop(self):
        self.running = False

    talking = False


class SlowMouth(FakeMouth):
    def say(self, text):
        time.sleep(0.3)
        self.said.append(text)


def test_mic_resumes_for_wake_after_turning_off_mid_speech():
    m, h = SlowMouth(), FakeHands()
    c = Controller(ears=None, mouth=m, hands=h, listener=FakeListener())
    c.wake = True
    c.set_voice(True)
    c.say('一句比較長的話。')
    wait_for(lambda: c.speaking)
    assert c.listener.speaking is True  # 念的時候照聽，可以插話
    c.set_voice(False)
    wait_for(lambda: not c.speaking, 3)
    assert c.listener.paused is False and c.listener.speaking is False and c.listener.running


def test_chat_mode_sends_everything_to_brain():
    c, m, h = make_cmd()
    c.target = 'chat'
    c.brain = FakeBrain({'action': 'reply', 'say': '今天天氣不錯呢。'})
    c.on_text('你覺得今天怎樣')
    wait_for(lambda: '今天天氣不錯呢。' in m.said)
    assert h.sent == []


def test_chat_mode_coding_request_goes_to_app():
    c, m, h = make_cmd()
    c.target = 'chat'
    c.brain = FakeBrain({'action': 'send', 'text': '把登入頁改成深色'})
    c.on_text('叫 Claude 把登入頁改成深色')
    wait_for(lambda: h.sent)
    assert h.sent == [('把登入頁改成深色', None)]


class RecordingBrain(FakeBrain):
    def decide(self, text, ctx=''):
        self.ctx = ctx
        return super().decide(text, ctx)


def test_brain_gets_previous_route_as_context():
    c, m, h = make_cmd()
    c.brain = RecordingBrain({'action': 'send', 'text': '改按鈕'})
    c.on_text('幫我改按鈕')
    wait_for(lambda: h.sent)
    c.on_text('那改成紅色呢')
    wait_for(lambda: len(h.sent) == 2)
    assert '上一句的對象：Claude Code' in c.brain.ctx


def test_current_folder_from_activity():
    c, m, h = make()
    assert c.current_folder() == ''
    c.note_activity({'session_id': 'A', 'cwd': '/p/haretabi'})
    c.note_activity({'session_id': 'B', 'cwd': '/p/voice-coder'})
    assert c.current_folder() == '/p/voice-coder'
    c.active_session = 'A'
    assert c.current_folder() == '/p/haretabi'


class FakeEars:
    def __init__(self, text):
        self.text = text

    def hear(self, audio, wake=False):
        return self.text


def test_wake_word_turns_voice_on_and_sends_rest():
    c, m, h = make()
    c.wake = True
    c.ears = FakeEars('Claude，幫我改按鈕')
    c.on_utterance(None)
    assert c.voice_on and h.sent == [('幫我改按鈕', None)]


def test_only_the_session_i_talk_to_is_read():
    c, m, h = make()
    c.set_voice(True)
    c.on_text('幫我跑測試')
    c.handle_stop({'session_id': 'A', 'last_assistant_message': '測試過了。'})
    c.handle_stop({'session_id': 'B', 'last_assistant_message': '別的專案。'})
    assert c.handle_permission({'session_id': 'B', 'tool_name': 'Bash', 'tool_input': {'command': 'ls'}}) == {}
    wait_for(lambda: m.said)
    time.sleep(0.1)
    assert m.said == ['測試過了。']


def test_name_only_while_on_sends_nothing():
    c, m, h = make()
    c.set_voice(True)
    c.ears = FakeEars('嘿嘿嘿嘿,Cloud。')
    c.on_utterance(None)
    assert h.sent == []


def test_without_wake_word_ignored_when_off():
    c, m, h = make()
    c.wake = True
    c.ears = FakeEars('今天天氣不錯')
    c.on_utterance(None)
    assert not c.voice_on and h.sent == []
