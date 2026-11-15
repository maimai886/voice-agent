#!/bin/zsh
# 安裝 voice-coder：建 Python 環境、裝套件、把 hook 加進 ~/.claude/settings.json（會先備份）
set -e
cd "$(dirname "$0")"
DIR="$PWD"
[ -f /opt/homebrew/lib/libespeak-ng.dylib ] || brew install espeak-ng
[ -d .venv ] || /opt/homebrew/bin/python3.11 -m venv .venv
.venv/bin/pip install -q -r requirements.txt
SETTINGS="$HOME/.claude/settings.json"
cp "$SETTINGS" "$SETTINGS.bak-voice-coder-$(date +%Y%m%d-%H%M%S)"
.venv/bin/python - "$SETTINGS" "$DIR" <<'PY'
import json, sys
path, d = sys.argv[1], sys.argv[2]
cmd = f'"{d}/.venv/bin/python" "{d}/hooks/hook.py"'
s = json.load(open(path))
hooks = s.setdefault('hooks', {})
for event, timeout in (('Stop', 5), ('PermissionRequest', 120), ('UserPromptSubmit', 3)):
    groups = [g for g in hooks.get(event, []) if not any('voice-coder/hooks/hook.py' in h.get('command', '') for h in g.get('hooks', []))]
    groups.append({'matcher': '', 'hooks': [{'type': 'command', 'command': cmd, 'timeout': timeout}]} if event == 'PermissionRequest'
                  else {'hooks': [{'type': 'command', 'command': cmd, 'timeout': timeout}]})
    hooks[event] = groups
json.dump(s, open(path, 'w'), indent=2, ensure_ascii=False)
print('hook 已加進', path)
PY
mkdir -p logs
echo "裝好了。接著跑 ./start.sh"
