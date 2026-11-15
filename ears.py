"""耳朵：麥克風一直收音，偵測一句講完，用 Whisper（Mac 本機，mlx）轉成繁體文字。
過濾規則從 companion-bot/voice/hear.py 複製過來，兩邊各自改。"""
import os
import queue
import re
import threading

import numpy as np

MODEL = 'mlx-community/whisper-large-v3-turbo'
FS = 16000
PROMPT = '以下是繁體中文的程式開發對話，會夾雜 React、API、commit、npm、Python、Claude 這類英文。'
WAKE_PROMPT = 'Hey Claude. 嘿 Claude，'
# 等喚醒用小模型、英文模式：2026-11-15 測 9 段全對，每段 0.23 秒（大模型要 1.8 秒）
WAKE_MODEL = 'mlx-community/whisper-small-mlx'

# Whisper 從 YouTube 字幕學來的幻聽，常常接在真的話後面
PHANTOM = re.compile(
    r'[\s,，。.!！]*(字幕(由|提供|製作|by).*|請不吝點贊.*|(謝謝|感謝)(觀看|收看|大家)[。！!]*|明鏡與點點欄目.*|'
    r'ご視聴ありがとうございました[。！]*|チャンネル登録.*|thanks? (you )?for watching[.!]*|subtitles by.*|amara\.org.*)$', re.I)
LOOP = re.compile(r'(\D{4,30}?)(?:[\s,，、]*\1){3,}', re.S)  # 同一段重複 4 次以上只留一次
PROMPT_ECHO = re.compile(r'以下是繁體中文的程式開發對話.*')
WAKE_ECHO = re.compile(r'^\s*Hey Claude\.\s*嘿 Claude[，,]?\s*$')  # 沒人講話時把提示詞原樣念回來  # 沒人講話時 Whisper 偶爾把提示詞念回來

MIN_VOICED_S = 0.1  # 有音高（母音）的時間少於這樣就不是人在講話

_s2t = None


def to_traditional(s: str) -> str:
    """Whisper 中文常吐簡體，轉成台灣繁體。"""
    global _s2t
    if _s2t is None:
        from opencc import OpenCC
        _s2t = OpenCC('s2twp')
    return _s2t.convert(s)


def clean(text: str) -> str:
    """去掉幻聽、重複、念回來的提示詞。"""
    text = PROMPT_ECHO.sub('', to_traditional(text.strip()))
    text = PHANTOM.sub('', text)
    return LOOP.sub(r'\1', text).strip()[:500]


def voiced_seconds(audio):
    """有音高的時間（秒）。人講話一定有母音；敲鍵盤、拍桌子沒有，Whisper 聽到這些會自己生出「謝謝觀看」。"""
    import pyworld as pw
    x = audio.astype(np.float64)
    f0, _ = pw.dio(x, FS, f0_floor=70, f0_ceil=500, frame_period=10)
    n = FS // 100
    rms = np.sqrt((x[: len(x) // n * n].reshape(-1, n) ** 2).mean(1))
    m = min(len(f0), len(rms))
    loud = rms[:m] > max(rms.max() * 0.1, 1e-3)
    return (f0[:m][loud] > 0).sum() / 100


_patched = False


def _keep_both_models():
    """mlx_whisper 只快取一個模型：叫醒用小模型、一般句子用大模型，每次切換都重新載入（要 1～2 秒）。改成兩個都留著。"""
    global _patched
    if _patched:
        return
    import importlib
    t = importlib.import_module('mlx_whisper.transcribe')  # 套件把同名函式蓋掉了，要拿模組本身
    from mlx_whisper.load_models import load_model
    cache = {}

    def get_model(cls, model_path, dtype):
        key = (model_path, str(dtype))
        if key not in cache:
            cache[key] = load_model(model_path, dtype=dtype)
        return cache[key]

    t.ModelHolder.get_model = classmethod(get_model)
    _patched = True


FAST = {'on': True}  # 快速辨識：一般句子也用小模型（0.28 秒，偶爾錯字由大腦修正）；關掉用大模型（1 秒，較準）


def transcribe(audio, wake=False) -> str:
    import mlx_whisper
    _keep_both_models()
    if wake:
        r = mlx_whisper.transcribe(audio, path_or_hf_repo=WAKE_MODEL, initial_prompt=WAKE_PROMPT,
                                   condition_on_previous_text=False, language='en', temperature=0.0)
        return '' if WAKE_ECHO.match(r.get('text', '')) else r.get('text', '')
    r = mlx_whisper.transcribe(audio, path_or_hf_repo=WAKE_MODEL if FAST['on'] else MODEL, initial_prompt=PROMPT, temperature=0.0,
                               condition_on_previous_text=False, language=os.environ.get('VOICE_CODER_LANG', 'zh') or None)  # 預設中文：自動判斷常把國語當成日文
    return r.get('text', '')


class Ears:
    def __init__(self, transcribe_fn=None):
        self._transcribe = transcribe_fn or transcribe  # 測試時換成假的

    def hear(self, audio: np.ndarray, wake: bool = False) -> str:
        """audio：16 kHz 單聲道 float32。沒聽到人講話回空字串。wake=True 時用等喚醒的提示詞。"""
        audio = audio.astype(np.float32)
        if len(audio) < FS * 0.3 or voiced_seconds(audio) < MIN_VOICED_S:
            print('不像人聲，略過', flush=True)
            return ''
        return clean(self._transcribe(audio, wake=True) if wake else self._transcribe(audio))

    def warm_up(self):
        """先跑一次讓模型載入，第一句才不會等很久。"""
        self._transcribe(np.zeros(FS, dtype=np.float32))
        if self._transcribe is transcribe:
            transcribe(np.zeros(FS, dtype=np.float32), wake=True)
            on, FAST['on'] = FAST['on'], not FAST['on']  # 兩個模型都先載入，切換時不用等
            transcribe(np.zeros(FS, dtype=np.float32))
            FAST['on'] = on


class Listener:
    """麥克風一直收音；聲音比背景大就開始錄，安靜超過 END_SILENCE 秒就把整段交給 on_utterance。
    paused 時丟掉聲音（念東西的時候用，才不會把自己的聲音錄進去）。"""

    BLOCK = 480  # 30 ms
    PRE_ROLL = 10  # 開始前多留 0.3 秒，第一個字才不會被切掉
    START_FRAMES = 3  # 連續 90 ms 夠大聲才算開始講
    END_SILENCE = float(os.environ.get('VOICE_CODER_SILENCE', '0.6'))  # 語音模式中：停頓這麼久算講完
    WAKE_SILENCE = 0.5  # 等叫醒時：「Claude」很短，停頓短一點就處理
    MAX_SECONDS = 60
    MIN_START = float(os.environ.get('VOICE_CODER_MIN_LEVEL', '0.008'))

    def __init__(self, on_utterance):
        self.on_utterance = on_utterance
        self.paused = False
        self._q = queue.Queue()
        self.waiting_wake = False  # 中控設定：語音模式關著、只等名字
        self.gated = False  # 按住說話模式：只在按著鍵時錄
        self._held = False
        # 插話：念東西時麥克風不關，聲音明顯比喇叭回音大就叫 barge_fn，然後照常錄下這句
        self.speaking = False
        self.echo_fn = lambda: 0.0  # 喇叭現在輸出的音量（rms）
        self.barge_fn = None
        self._coupling = 0.3  # 喇叭聲傳進麥克風的比例，邊念邊學
        self._barge = 0
        self._stream = None
        self._noise = 0.003
        self.level = 0.0  # 目前麥克風音量 0～1，光球動畫用
        self._reset()
        threading.Thread(target=self._deliver, daemon=True).start()

    def _reset(self):
        self._frames, self._loud, self._quiet, self._talking = [], 0, 0, False

    def start(self):
        import sounddevice as sd
        if self._stream or os.environ.get('VOICE_CODER_NO_MIC'):  # 測試時不開麥克風
            return
        self._reset()
        self._stream = sd.InputStream(samplerate=FS, channels=1, dtype='float32', blocksize=self.BLOCK, callback=self._on_audio)
        self._stream.start()

    def stop(self):
        self.level = 0.0
        if self._stream:
            self._stream.stop()
            self._stream.close()
            self._stream = None
        self._reset()

    @property
    def talking(self):
        return self._talking

    def _on_audio(self, data, frames, t, status):
        self.feed(data[:, 0].copy())

    def hold(self, down: bool):
        """按住說話：按下開始錄，放開馬上送出，不用等停頓。"""
        if down:
            self._reset()
            self._held = True
            return
        self._held = False
        frames, self._frames = self._frames, []
        self._reset()
        if frames and len(frames) * self.BLOCK >= 0.3 * FS:
            audio = np.concatenate(frames)
            print(f'按住錄到：{len(audio) / FS:.1f} 秒', flush=True)
            self._q.put(audio)

    def feed(self, x):
        """處理一小段聲音（測試也直接呼叫這個）。"""
        if self.gated and not self.waiting_wake:
            rms = float(np.sqrt((x ** 2).mean() + 1e-12))
            self.level = min(1.0, rms * 12) if self._held else 0.0
            if self._held:
                self._frames.append(x)
                self._talking = True
            return
        if self.speaking and self.barge_fn:
            return self._feed_while_speaking(x)
        if self.paused:
            self._reset()
            self.level = 0.0
            return
        rms = float(np.sqrt((x ** 2).mean() + 1e-12))
        self.level = min(1.0, rms * 12)
        start_level = max(self._noise * 4, self.MIN_START)
        if not self._talking:
            self._frames = (self._frames + [x])[-self.PRE_ROLL:]
            if rms > start_level:
                self._loud += 1
                if self._loud >= self.START_FRAMES:
                    self._talking, self._quiet = True, 0
            else:
                self._loud = 0
                self._noise = 0.95 * self._noise + 0.05 * rms  # 只在沒講話時更新背景音量
            return
        self._frames.append(x)
        self._quiet = self._quiet + 1 if rms < start_level * 0.5 else 0
        too_long = len(self._frames) * self.BLOCK >= self.MAX_SECONDS * FS
        silence = self.WAKE_SILENCE if self.waiting_wake else self.END_SILENCE
        if self._quiet * self.BLOCK >= silence * FS or too_long:
            audio = np.concatenate(self._frames)
            print(f'錄到一段：{len(audio) / FS:.1f} 秒，最大音量 {np.abs(audio).max():.3f}，背景 {self._noise:.4f}', flush=True)
            self._q.put(audio)
            self._reset()

    BARGE_FRAMES = 5  # 連續 150 ms 比回音大很多才算插話
    BARGE_RATIO = 2.5
    BARGE_MIN = 0.015

    def _feed_while_speaking(self, x):
        rms = float(np.sqrt((x ** 2).mean() + 1e-12))
        out = self.echo_fn()
        self._frames = (self._frames + [x])[-self.PRE_ROLL:]
        if out > 0.005 and rms / out < self._coupling * self.BARGE_RATIO:  # 像回音：更新回音比例
            self._coupling = 0.97 * self._coupling + 0.03 * (rms / out)
        threshold = max(self.BARGE_MIN, out * self._coupling * self.BARGE_RATIO)
        self._barge = self._barge + 1 if rms > threshold else 0
        if self._barge >= self.BARGE_FRAMES:
            print(f'插話：麥克風 {rms:.3f}，回音門檻 {threshold:.3f}，回音比例 {self._coupling:.2f}', flush=True)
            self._barge = 0
            frames = self._frames
            self.barge_fn()
            self.speaking = False
            self._frames, self._talking, self._quiet, self._loud = frames, True, 0, 0  # 剛剛那段算這句話的開頭
        self.level = min(1.0, rms * 12)

    def _deliver(self):
        while True:
            audio = self._q.get()
            try:
                self.on_utterance(audio)
            except Exception as e:  # 一句處理失敗不要讓整個耳朵停掉
                print('處理一句話失敗：', repr(e), flush=True)
