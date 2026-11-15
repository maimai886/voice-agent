"""啟動舊版的動漫女聲引擎 tts_server.py（檔案不改），多加一件事：標準輸入關掉（原生版結束）就跟著結束。
用舊版的 .venv-tts 跑。"""
import os
import runpy
import sys
import threading

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def _watch_stdin():
    try:
        sys.stdin.read()
    finally:
        os._exit(0)


if __name__ == '__main__':
    threading.Thread(target=_watch_stdin, daemon=True).start()
    sys.path.insert(0, ROOT)
    runpy.run_path(os.path.join(ROOT, 'tts_server.py'), run_name='__main__')
