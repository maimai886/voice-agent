"""Kokoro 小服務：原生版念「一般女聲／一般男聲」用（動漫女聲引擎沒回應時也用它）。
直接用舊版 mouth.py 的 Kokoro 設定，聲音和舊版一模一樣。用舊版的 .venv 跑，只開在 127.0.0.1。
POST /speak {"text": 一句話, "voice": "zf_xiaoxiao"} → 24 kHz float32 原始聲音。
GET / → {"ready": true/false}。標準輸入關掉（原生版結束）就跟著結束。"""
import json
import os
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, ROOT)

import mouth  # noqa: E402  舊版的嘴巴，只用它的 Kokoro 部分

_m = mouth.Mouth()
_lock = threading.Lock()
_ready = threading.Event()


def render(text: str, voice: str):
    with _lock:
        _m.voice = voice
        return _m.render(text)


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        body = json.dumps({'ready': _ready.is_set()}).encode()
        self.send_response(200)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        if self.headers.get('Origin'):  # 網頁不准用
            self.send_response(403)
            self.end_headers()
            return
        n = int(self.headers.get('Content-Length') or 0)
        req = json.loads(self.rfile.read(n) or b'{}')
        try:
            audio = render(req.get('text', ''), req.get('voice', 'zf_xiaoxiao'))
        except Exception as e:
            print('Kokoro 念不出來：', repr(e), flush=True)
            audio = None
        body = b'' if audio is None else audio.astype('float32').tobytes()
        self.send_response(200)
        self.send_header('Content-Type', 'application/octet-stream')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):
        pass


def _watch_stdin():
    try:
        sys.stdin.read()
    finally:
        os._exit(0)


def _warm():
    render('好。', 'zf_xiaoxiao')
    _ready.set()
    print('Kokoro 準備好了', flush=True)


if __name__ == '__main__':
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 0
    srv = ThreadingHTTPServer(('127.0.0.1', port), Handler)
    threading.Thread(target=_watch_stdin, daemon=True).start()
    threading.Thread(target=_warm, daemon=True).start()
    print('Kokoro 小服務啟動', srv.server_address[1], flush=True)
    srv.serve_forever()
