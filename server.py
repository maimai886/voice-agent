"""本機 HTTP：hook 用來找背景程式。只開在 127.0.0.1。"""
import json
import os
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

UI = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'ui', 'orb.html')
PORT = int(os.environ.get('VOICE_CODER_PORT', '8770'))


def make_server(ctl, port=PORT):
    class Handler(BaseHTTPRequestHandler):
        def _send(self, obj, code=200):
            body = json.dumps(obj, ensure_ascii=False).encode()
            self.send_response(code)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if self.path == '/status':
                self._send(ctl.status())
            elif self.path == '/ui':
                print('光球畫面載入', flush=True)
                body = open(UI, 'rb').read()
                self.send_response(200)
                self.send_header('Content-Type', 'text/html; charset=utf-8')
                self.send_header('Content-Length', str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            else:
                self._send({'error': 'not found'}, 404)

        def do_POST(self):
            n = int(self.headers.get('Content-Length') or 0)
            payload = json.loads(self.rfile.read(n) or b'{}')
            if self.path == '/stop':
                print('Claude 回完：', (payload.get('last_assistant_message') or '')[:40].replace('\n', ' '), flush=True)
                self._send(ctl.handle_stop(payload))
            elif self.path == '/activity':
                ctl.note_activity(payload)
                self._send({})
            elif self.path == '/permission':
                print('Claude 要批准：', payload.get('tool_name'), flush=True)
                self._send(ctl.handle_permission(payload))
            elif self.path == '/say':  # 測試用：直接念一句
                ctl.say(payload.get('text', ''))
                self._send({})
            elif self.path == '/hear':  # 測試用：假裝聽到一句話
                ctl.on_text(payload.get('text', ''))
                self._send({})
            elif self.path == '/toggle':  # 點光球
                threading.Thread(target=ctl.toggle, daemon=True).start()
                self._send({})
            elif self.path == '/stop_speaking':
                ctl.stop_speaking()
                self._send({})
            elif self.path == '/quit':
                self._send({})
                threading.Timer(0.2, lambda: os._exit(0)).start()
            elif self.path == '/voice':  # 測試用：開關語音模式
                ctl.set_voice(bool(payload.get('on')))
                self._send({'voice_on': ctl.voice_on})
            else:
                self._send({'error': 'not found'}, 404)

        def log_message(self, *a):
            pass

    return ThreadingHTTPServer(('127.0.0.1', port), Handler)


def serve_in_background(ctl, port=PORT):
    srv = make_server(ctl, port)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv
