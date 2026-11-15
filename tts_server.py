"""動漫女聲引擎：Qwen3-TTS（MLX，本機）照 voices/ 裡的樣本仿聲。
跑在獨立的 .venv-tts（套件和主程式分開），只開在 127.0.0.1:8771。
POST /speak {"text": 簡體中文, "voice": "E"} → 邊算邊送 24 kHz float32 原始聲音。"""
import json
import os
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
PORT = int(os.environ.get('VOICE_CODER_TTS_PORT', '8771'))
MODEL = os.environ.get('VOICE_CODER_TTS_MODEL', 'mlx-community/Qwen3-TTS-12Hz-0.6B-Base-6bit')
REF_TEXT = open(os.path.join(HERE, 'voices', 'ref.txt')).read().strip()

_model = None
_lock = threading.Lock()  # 一次只算一句


def model():
    global _model
    if _model is None:
        from mlx_audio.tts.utils import load_model
        _model = load_model(MODEL)
    return _model


def speak(text: str, voice: str):
    """邊算邊產生聲音片段（每約 0.3 秒一段）。"""
    ref = os.path.join(HERE, 'voices', f'{voice}.wav')
    with _lock:
        for r in model().generate(text=text, ref_audio=ref, ref_text=REF_TEXT, language='chinese',
                                  stream=True, streaming_interval=0.32):
            yield np.array(r.audio, dtype=np.float32)


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        body = json.dumps({'ready': _model is not None}).encode()
        self.send_response(200)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        n = int(self.headers.get('Content-Length') or 0)
        req = json.loads(self.rfile.read(n) or b'{}')
        t, first, total = time.time(), None, 0
        self.send_response(200)
        self.send_header('Content-Type', 'application/octet-stream')
        self.end_headers()
        try:
            for chunk in speak(req.get('text', ''), req.get('voice', 'E')):
                if first is None:
                    first = time.time() - t
                total += len(chunk)
                self.wfile.write(chunk.tobytes())
                self.wfile.flush()
        except Exception as e:
            print('產生失敗：', repr(e), flush=True)
        print(f"{req.get('voice')} {total / 24000:.1f} 秒，第一段 {first or 0:.2f} 秒、全部 {time.time() - t:.1f} 秒：{req.get('text', '')[:20]}", flush=True)

    def log_message(self, *a):
        pass


if __name__ == '__main__':
    srv = ThreadingHTTPServer(('127.0.0.1', PORT), Handler)
    threading.Thread(target=lambda: list(speak('好。', 'E')), daemon=True).start()  # 先載入模型
    print('動漫女聲引擎啟動', PORT, flush=True)
    srv.serve_forever()
