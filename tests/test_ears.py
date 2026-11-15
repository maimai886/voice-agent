import queue
import time

import numpy as np

from ears import FS, Ears, Listener, clean


def test_clean_converts_and_drops_phantom():
    assert clean('帮我改登录页。谢谢观看') == '幫我改登入頁'


def test_clean_drops_prompt_echo():
    assert clean('以下是繁體中文的程式開發對話，會夾雜 React') == ''


def test_hear_skips_silence():
    calls = []
    ears = Ears(transcribe_fn=lambda a, wake=False: calls.append(a) or '亂講')
    assert ears.hear(np.zeros(FS, np.float32)) == ''
    assert calls == []


def _chunks(seconds, level):
    n = int(seconds * FS / Listener.BLOCK)
    rng = np.random.default_rng(0)
    return [(rng.standard_normal(Listener.BLOCK) * level).astype(np.float32) for _ in range(n)]


def test_listener_cuts_one_utterance():
    got = queue.Queue()
    lis = Listener(on_utterance=got.put)
    for x in _chunks(1, 0.002) + _chunks(1.5, 0.1) + _chunks(1.2, 0.002):
        lis.feed(x)
    item = got.get(timeout=1)
    assert 1.5 * FS <= len(item) <= 3 * FS


def test_listener_paused_drops_audio():
    got = queue.Queue()
    lis = Listener(on_utterance=got.put)
    lis.paused = True
    for x in _chunks(1.5, 0.1) + _chunks(1.2, 0.002):
        lis.feed(x)
    assert got.empty()


def test_push_to_talk_records_only_while_held_and_sends_on_release():
    got = queue.Queue()
    lis = Listener(on_utterance=got.put)
    lis.gated = True
    for x in _chunks(1, 0.1):  # 沒按著：不錄
        lis.feed(x)
    lis.hold(True)
    for x in _chunks(1.2, 0.002) + _chunks(0.8, 0.1):  # 按著：安靜和講話都錄，不會因為停頓就切
        lis.feed(x)
    assert got.empty()
    lis.hold(False)  # 放開馬上送出
    item = got.get(timeout=1)
    assert 1.8 * FS <= len(item) <= 2.2 * FS


def test_push_to_talk_too_short_is_dropped():
    got = queue.Queue()
    lis = Listener(on_utterance=got.put)
    lis.gated = True
    lis.hold(True)
    for x in _chunks(0.1, 0.1):
        lis.feed(x)
    lis.hold(False)
    time.sleep(0.1)
    assert got.empty()


def _tone(seconds, level, freq=220):
    n = int(seconds * FS / Listener.BLOCK)
    t = np.arange(Listener.BLOCK) / FS
    return [(np.sin(2 * np.pi * freq * (t + i * Listener.BLOCK / FS)) * level * 1.414).astype(np.float32) for i in range(n)]


def test_echo_alone_does_not_interrupt():
    barged = []
    lis = Listener(on_utterance=lambda a: None)
    lis.echo_fn = lambda: 0.08  # 喇叭正在念
    lis.barge_fn = lambda: barged.append(1)
    lis.speaking = True
    for x in _tone(2, 0.016):  # 麥克風只收到回音（輸出的五分之一）
        lis.feed(x)
    assert barged == []


def test_loud_voice_over_echo_interrupts_and_keeps_recording():
    barged, got = [], queue.Queue()
    lis = Listener(on_utterance=got.put)
    lis.echo_fn = lambda: 0.08
    lis.barge_fn = lambda: (barged.append(1), setattr(lis, 'speaking', False))
    lis.speaking = True
    for x in _tone(1, 0.016):  # 先學回音有多大
        lis.feed(x)
    for x in _tone(0.6, 0.08, 300):  # 使用者插話，比回音大很多
        lis.feed(x)
    assert barged == [1]
    lis.echo_fn = lambda: 0.0
    for x in _chunks(0.8, 0.002):  # 講完安靜下來
        lis.feed(x)
    item = got.get(timeout=1)
    assert len(item) >= 0.5 * FS  # 插話那段有錄進去
