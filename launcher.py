"""開專案的 Claude Code 對話：桌面版用深連結開新對話，終端機開新視窗跑 claude。"""
import shlex
import subprocess
from urllib.parse import quote


def open_project(path: str, target: str, resume: bool = True):
    """resume=True 時終端機接續上次的對話（claude --continue），沒有就開新的。桌面版一律開新對話。"""
    if target == 'terminal':
        cmd = f'cd {shlex.quote(path)} && ' + ('(claude --continue || claude)' if resume else 'claude')
        script = 'on run argv\n tell application "Terminal"\n  activate\n  do script (item 1 of argv)\n end tell\nend run'
        subprocess.run(['osascript', '-e', script, cmd], capture_output=True, timeout=15)
    else:
        subprocess.run(['open', f'claude://code/new?folder={quote(path)}&source=services'], capture_output=True, timeout=15)
