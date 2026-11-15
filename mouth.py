"""嘴巴：Kokoro（Mac 本機）用正常人聲一句一句念，可以中途停。
切句、中英分段從 companion-bot/voice/pink_voice.py 複製過來，拿掉 Pink 的機器人音效。"""
import os
import queue
import re
import threading
import time

import numpy as np

FS = 24000
VOICE = os.environ.get('VOICE_CODER_VOICE', 'zm_yunxi')
# 右鍵選單的聲音：(代號, 選單名稱, 引擎設定)
# qwen：動漫女聲引擎（tts_server.py）照 voices/ 的樣本仿聲；kokoro：(聲音, 升幾個半音, 語速)
VOICES = [
    ('qwen:E', '動漫女聲 E 軟萌', None),
    ('qwen:F', '動漫女聲 F 俏皮', None),
    ('zf_xiaoxiao', '一般女聲', ('zf_xiaoxiao', 0, 1.15)),
    ('zm_yunxi', '一般男聲', ('zm_yunxi', 0, 1.15)),
]
PRESETS = {v[0]: v[2] for v in VOICES if v[2]}
DEFAULT_VOICE = 'qwen:E'
CACHE_MAX_CHARS = 16  # 這麼短的句子算過就記起來
COMMON = ['處理中。', '在。', '好。', '已允許。', '已拒絕。', '請說好或不要。', '改由畫面確認。', '送出失敗。', '找不到專案。']
TTS_URL = 'http://127.0.0.1:' + os.environ.get('VOICE_CODER_TTS_PORT', '8771') + '/speak'
_t2s = None


def to_simplified(s: str) -> str:
    """動漫女聲引擎主要用簡體字訓練，繁體字念起來腔調怪，先轉簡體。"""
    global _t2s
    if _t2s is None:
        from opencc import OpenCC
        _t2s = OpenCC('t2s')
    return _t2s.convert(s)
SPEED = float(os.environ.get('VOICE_CODER_SPEED', '1.15'))

HAN = re.compile(r'[一-鿿]')
LATIN = re.compile(r"[A-Za-z][A-Za-z0-9' .-]*[A-Za-z0-9]|[A-Za-z]")
END = '。！？!?；;\n'


def _fix_espeak():
    """pip 版 espeak-ng 的資料路徑寫死成打包機的路徑（英文會整個靜音），有 Homebrew 版就改用。"""
    lib, data = '/opt/homebrew/lib/libespeak-ng.dylib', '/opt/homebrew/share/espeak-ng-data'
    if os.path.exists(lib):
        import espeakng_loader
        espeakng_loader.get_library_path = lambda: lib
        espeakng_loader.get_data_path = lambda: data


PIECE = 14  # 超過這麼多字的句子在逗號切開：越短第一段聲音越快出來


def sentences(text: str) -> list[str]:
    """依句尾標點和換行切句；長句再從逗號切成短段。"""
    out = []
    for s in re.findall(rf'[^{END}]+[{END}]?', text):
        s = s.strip()
        if not s.strip(' \n'):
            continue
        if len(s) <= PIECE:
            out.append(s)
            continue
        buf = ''
        for part in re.findall(r'[^，、,]+[，、,]?', s):
            buf += part
            if len(buf) >= 6 and buf[-1] in '，、,':
                out.append(buf.strip())
                buf = ''
        if buf.strip():
            if out and len(buf.strip()) < 4:
                out[-1] += buf.strip()
            else:
                out.append(buf.strip())
    return out


def segments(sentence: str) -> list[tuple[str, str]]:
    """一句再切成 (語言, 片段)：有漢字的句子裡，英文字單獨用英文念。"""
    if not HAN.search(sentence):
        return [('en', sentence)]
    out, pos = [], 0
    for m in LATIN.finditer(sentence):
        if sentence[pos:m.start()].strip():
            out.append(('zh', sentence[pos:m.start()]))
        out.append(('en', m.group()))
        pos = m.end()
    if sentence[pos:].strip(' ' + END):
        out.append(('zh', sentence[pos:]))
    return out


def tone(freqs, dur=0.09, gap=0.03):
    """提示音：幾個短音接起來。"""
    parts = []
    for f in freqs:
        t = np.arange(int(dur * FS)) / FS
        env = np.minimum(1, np.minimum(t, dur - t) / 0.01)
        parts += [0.25 * np.sin(2 * np.pi * f * t) * env, np.zeros(int(gap * FS))]
    return np.concatenate(parts).astype(np.float32)


BEEPS = {'on': tone([660, 990]), 'off': tone([990, 660]), 'error': tone([300, 300]), 'sent': tone([1320], dur=0.05)}


class Mouth:
    def __init__(self):
        _fix_espeak()
        self._pipes = {}
        self.voice = DEFAULT_VOICE
        self._cancel = threading.Event()
        self._level = 0.0  # 正在念的音量，光球動畫用
        self._cache = {}  # (聲音, 句子) → 算好的聲音
        self._lock = threading.Lock()  # 一次只念一段

    def _pipe(self, lang):
        if lang not in self._pipes:
            from kokoro import KPipeline
            self._pipes[lang] = KPipeline(lang_code={'zh': 'z', 'en': 'a'}[lang], repo_id='hexgrad/Kokoro-82M',
                                          device=os.environ.get('VOICE_CODER_TTS_DEVICE', 'cpu'))
        return self._pipes[lang]

    def _stream_qwen(self, sentence: str, voice: str):
        """邊算邊收：動漫女聲引擎每算好約 0.3 秒就送過來。連不上時什麼都不產生。"""
        import json
        import urllib.request
        req = urllib.request.Request(TTS_URL, data=json.dumps({'text': to_simplified(sentence), 'voice': voice}).encode())
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                rest = b''
                while True:
                    data = r.read(9600)
                    if not data:
                        break
                    data = rest + data
                    cut = len(data) // 4 * 4
                    rest = data[cut:]
                    if cut:
                        yield np.frombuffer(data[:cut], dtype=np.float32)
        except Exception as e:
            print('動漫女聲引擎沒回應：', repr(e), flush=True)

    def chunks(self, sentence: str):
        """一句話的聲音，一小段一小段產生。短句算過一次就記起來，下次馬上念。"""
        key = (self.voice, sentence)
        if key in self._cache:
            yield self._cache[key]
            return
        got = []
        if self.voice.startswith('qwen:'):
            for c in self._stream_qwen(sentence, self.voice.split(':', 1)[1]):
                got.append(c)
                yield c
        if not got:  # 不是動漫女聲，或引擎沒回應：用 Kokoro
            a = self.render(sentence)
            got.append(a)
            yield a
        pause = np.zeros(int(0.12 * FS), np.float32)
        yield pause
        if len(sentence) <= CACHE_MAX_CHARS:
            self._cache[key] = np.concatenate(got + [pause])

    def render(self, sentence: str) -> np.ndarray:
        """Kokoro 一次念完整句。"""
        parts = []
        for lang, seg in segments(sentence):
            spec, semis, speed = PRESETS.get(self.voice, ('zf_xiaoxiao', 0, SPEED))
            ratio = 2 ** (semis / 12)
            # 先用慢 ratio 倍的速度念，再整段加速 ratio 倍：音高變高、長度不變
            for _, _, audio in self._pipe(lang)(seg, voice=spec, speed=speed / ratio):
                a = audio.numpy().astype(np.float32)
                if ratio != 1:
                    a = np.interp(np.arange(0, len(a) - 1, ratio), np.arange(len(a)), a).astype(np.float32)
                loud = np.where(np.abs(a) > 0.02 * np.abs(a).max())[0]
                if not len(loud):
                    continue
                parts += [a[max(0, loud[0] - 1200): loud[-1] + 720], np.zeros(int(0.03 * FS), np.float32)]
        return np.concatenate(parts) if parts else np.zeros(0, np.float32)

    @property
    def level(self) -> float:
        """正在念的音量 0～1，光球動畫用。"""
        return self._level

    def say(self, text: str):
        """邊產生邊播；stop() 可以中途停。會卡住直到念完。"""
        import sounddevice as sd
        with self._lock:
            cancel = self._cancel = threading.Event()  # 每次念都有自己的停止開關
            q = queue.Queue(maxsize=400)

            def produce():
                try:
                    for s in sentences(text):
                        for c in self.chunks(s):
                            if cancel.is_set():
                                return
                            q.put(c)
                except Exception as e:
                    print('念不出來：', repr(e), flush=True)
                finally:
                    q.put(None)

            threading.Thread(target=produce, daemon=True).start()
            with sd.OutputStream(samplerate=FS, channels=1, dtype='float32') as out:
                while not cancel.is_set():
                    try:
                        c = q.get(timeout=0.1)
                    except queue.Empty:
                        continue
                    if c is None:
                        break
                    for i in range(0, len(c), 2400):  # 每 0.1 秒寫一次，才停得快、光球跟得上聲音
                        if cancel.is_set():
                            break
                        piece = c[i:i + 2400]
                        self._level = min(1.0, float(np.sqrt((piece ** 2).mean() + 1e-12)) * 6)
                        out.write(piece.reshape(-1, 1))
                if cancel.is_set():
                    out.abort()
            self._level = 0.0

    def stop(self):
        self._cancel.set()

    def beep(self, kind: str):
        import sounddevice as sd
        with self._lock:
            sd.play(BEEPS[kind], FS, blocking=True)

    def warm_up(self):
        """載入 Kokoro，再把常用短句先算好存起來（動漫女聲引擎要等它載入完）。"""
        self.render('好。')
        if not self.voice.startswith('qwen:'):
            return
        import json
        import urllib.request
        for _ in range(60):
            try:
                with urllib.request.urlopen(TTS_URL.rsplit('/', 1)[0] + '/', timeout=2) as r:
                    if json.loads(r.read()).get('ready'):
                        break
            except Exception:
                pass
            time.sleep(1)
        for vid in ('E', 'F'):
            voice, self.voice = self.voice, 'qwen:' + vid
            for p in COMMON:
                for _ in self.chunks(p):
                    pass
            self.voice = voice
