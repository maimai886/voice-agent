import json
import os
import subprocess
import sys
import threading
import time

from server import make_server
from tests.test_controller import make, wait_for

HOOK = os.path.join(os.path.dirname(__file__), '..', 'hooks', 'hook.py')
PORT = 18770


def run_hook(event, timeout=10, **extra):
    data = {'hook_event_name': event, 'session_id': 'x', 'cwd': '/tmp', **extra}
    env = {**os.environ, 'VOICE_CODER_PORT': str(PORT)}
    start = time.time()
    r = subprocess.run([sys.executable, HOOK], input=json.dumps(data), capture_output=True, text=True, env=env, timeout=timeout)
    return r, time.time() - start


def test_hook_exits_fast_when_app_not_running():
    r, took = run_hook('PermissionRequest', tool_name='Bash', tool_input={'command': 'ls'})
    assert r.returncode == 0 and r.stdout == ''
    assert took < 1.5


def serve(c):
    srv = make_server(c, PORT)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


def test_hook_silent_when_voice_off():
    c, m, h = make()
    srv = serve(c)
    try:
        r, _ = run_hook('PermissionRequest', tool_name='Bash', tool_input={'command': 'ls'})
        assert r.stdout == ''
    finally:
        srv.shutdown()
        srv.server_close()


def test_hook_returns_decision_when_answered():
    c, m, h = make()
    c.set_voice(True)
    c.thinking = True  # 剛用語音送出一句話
    srv = serve(c)
    try:
        box = {}
        t = threading.Thread(target=lambda: box.setdefault('r', run_hook('PermissionRequest', tool_name='Bash', tool_input={'command': 'ls'})))
        t.start()
        wait_for(lambda: c.pending is not None, 5)
        c.on_text('可以')
        t.join(5)
        out = json.loads(box['r'][0].stdout)
        assert out['hookSpecificOutput']['decision'] == {'behavior': 'allow'}
    finally:
        srv.shutdown()
        srv.server_close()


def test_stop_hook_speaks():
    c, m, h = make()
    c.set_voice(True)
    c.thinking = True  # 剛用語音送出一句話
    srv = serve(c)
    try:
        r, _ = run_hook('Stop', last_assistant_message='好了。', stop_hook_active=False)
        assert r.stdout == ''
        wait_for(lambda: m.said == ['好了。'])
    finally:
        srv.shutdown()
        srv.server_close()
