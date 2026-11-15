"""電腦助理：「電腦，…」這類要求交給一個獨立的 claude -p，在家目錄用指令和 AppleScript 操作 Mac。
要批准的步驟一樣會經過 PermissionRequest hook，用講的回答。"""
import os
import shutil
import subprocess

SYSTEM = ('你是使用者 Mac 上的語音助理。用 shell 指令、open、osascript 完成要求。'
          '做完只回一句繁體中文短句，像系統提示，例如「已開啟 Spotify。」「音量已調到 30%。」，不加客套。')
TIMEOUT = 300
CLAUDE = shutil.which('claude') or os.path.expanduser('~/.nodebrew/current/bin/claude')  # 從 App 啟動時 PATH 很短


def run(request: str) -> str:
    """跑完回傳要念的那句話。"""
    env = {**os.environ, 'VOICE_CODER_ASSISTANT': '1'}  # hook 看到這個就不念 Stop，避免念兩次
    try:
        r = subprocess.run([CLAUDE, '-p', request, '--append-system-prompt', SYSTEM, '--output-format', 'text'],
                           cwd=os.path.expanduser('~'), env=env, capture_output=True, text=True, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return '執行逾時。'
    except FileNotFoundError:
        return '找不到 claude 指令。'
    out = (r.stdout or '').strip()
    if r.returncode != 0 or not out:
        print('助理失敗：', (r.stderr or '').strip()[:300], flush=True)
        return '執行失敗。'
    return out.splitlines()[-1][:200]
