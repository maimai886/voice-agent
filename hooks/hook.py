"""Claude Code 的 hook：把 Stop（回完）和 PermissionRequest（要批准、選擇題）交給 voice-coder 背景程式。
背景程式沒開或語音模式關著就馬上結束、不印任何東西，Claude Code 照常運作。只用標準函式庫。"""
import json
import os
import subprocess
import sys
import urllib.request

URL = 'http://127.0.0.1:' + os.environ.get('VOICE_CODER_PORT', '8770')
PATHS = {'Stop': '/stop', 'PermissionRequest': '/permission'}
WAIT = {'Stop': 2, 'PermissionRequest': 115}  # 等批准最多 115 秒；settings.json 裡 hook 的上限是 120 秒


def find_tty():
    """往上找到 claude 所在的終端機分頁（/dev/ttysXXX），背景程式才知道話要送回哪個分頁。"""
    pid = os.getppid()
    for _ in range(6):
        out = subprocess.run(['ps', '-o', 'tty=,ppid=', '-p', str(pid)], capture_output=True, text=True).stdout.split()
        if len(out) < 2:
            return None
        if out[0] not in ('??', '-'):
            return '/dev/' + out[0]
        pid = int(out[1])
    return None


def post(path, payload, timeout):
    req = urllib.request.Request(URL + path, data=json.dumps(payload).encode(), headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read() or b'{}')


def main():
    data = json.load(sys.stdin)
    event = data.get('hook_event_name')
    if os.environ.get('VOICE_CODER_ASSISTANT') and event in ('Stop', 'UserPromptSubmit'):
        return  # 大腦和電腦助理自己的 claude：不回報、回覆由 voice-coder 自己念（批准照常用語音問）
    if event in ('Stop', 'UserPromptSubmit'):
        try:  # 不管語音模式開不開，都回報「這個對話在哪個資料夾、剛剛有動靜」
            post('/activity', {'session_id': data.get('session_id'), 'cwd': data.get('cwd'), 'event': event}, 0.3)
        except Exception:
            pass
    if event not in PATHS:
        return
    with urllib.request.urlopen(URL + '/status', timeout=0.5) as r:
        if not json.loads(r.read()).get('voice_on'):
            return
    payload = {k: data.get(k) for k in ('tool_name', 'tool_input', 'last_assistant_message', 'cwd', 'session_id')}
    payload['tty'] = find_tty()
    out = post(PATHS[event], payload, WAIT[event])
    if out:
        print(json.dumps(out, ensure_ascii=False))


if __name__ == '__main__':
    try:
        main()
    except Exception:
        pass  # 背景程式沒開、逾時：什麼都不做，交給 Claude Code 原本的流程
    sys.exit(0)
