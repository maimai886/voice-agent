"""使用者設定，存在 voice-coder/settings.json。"""
import json
import os

PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'settings.json')
# target：講的話送到 'app' 或 'terminal'；follow：光球跟著動作移動；voice：Kokoro 聲音；wake：叫「Claude」喚醒
# brain：大腦開關；brain_model：haiku 或 sonnet；summarize：Claude 回完念重點（關掉念全文）
DEFAULTS = {'target': 'app', 'follow': True, 'voice': 'qwen:E', 'wake': True, 'brain': True, 'brain_model': 'haiku', 'summarize': True,
            'hotkey': {'key': 9, 'mods': (1 << 18) | (1 << 19)}, 'hold': False, 'barge': True, 'fast_asr': True}  # barge：念的時候可以插話  # hotkey 預設 ⌃⌥V；hold：按住說話


def load() -> dict:
    try:
        with open(PATH) as f:
            return {**DEFAULTS, **json.load(f)}
    except (OSError, ValueError):
        return dict(DEFAULTS)


def save(values: dict):
    with open(PATH, 'w') as f:
        json.dump(values, f, ensure_ascii=False, indent=2)
