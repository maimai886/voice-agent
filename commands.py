"""講的話先看是不是給 voice-coder 自己的指令（喚醒、結束、開專案、操作電腦），不是才送給 Claude。"""
import re

PUNCT = r'[\s,，、。.!！?？~～]'
# 「Claude」和 Whisper 常把它聽成的字；打招呼（hello、哈囉、嗨）本身也算叫它
NAME = r'(?:claude|claud|clod|cloud|clyde|klaud|克勞德|可勞德|克洛德|柯勞德|克老德|可樂德|克勞|可樂)'
GREET = r'(?:hey|hi|hello|嘿|黑|哈囉|嗨|你好)'
WAKE = re.compile(rf'^\s*(?:(?:{GREET}{PUNCT}*)+{NAME}?|{NAME}){PUNCT}*', re.I)  # 「嘿嘿嘿，Cloud」整段都算叫名字
OFF = re.compile(rf'^(?:結束|關閉|關掉|停止)(?:語音|對話)|^(?:掰掰|拜拜|bye(?: bye)?){PUNCT}*$', re.I)
NEW = re.compile(rf'^(?:幫我)?(?:開啟|打開|開|建立|新增|新建|做)(?:一個)?新(?:的)?(?:專案|項目|project){PUNCT}*(?:叫做?|名字(?:叫|是)?)?\s*(.*?){PUNCT}*$', re.I)
OPEN = re.compile(rf'^(?:幫我)?(?:打開|開啟|切到|切換到|進入|回到)\s*(.+?)\s*(專案|項目|project)?{PUNCT}*$', re.I)
PC = re.compile(rf'^(?:電腦|助理|管家){PUNCT}*(.+?){PUNCT}*$')
# Whisper 常把「專案」聽成同音字
PROJECT_SOUNDALIKE = re.compile(r'[專莊裝狀張章撞轉][案按岸暗安]')
OPEN_MAX = 15  # 沒說「專案」時，名字要這麼短才算，「打開設定頁的程式碼看一下」不算


def strip_wake(text: str) -> tuple[bool, str]:
    """回傳 (有沒有叫名字, 去掉名字後的內容)。"""
    m = WAKE.match(text)
    if not m:
        return False, text.strip()
    return True, text[m.end():].strip()


def parse(text: str):
    """回傳 (種類, 內容)；種類是 'off'、'new'、'open'（有說「專案」）、'open?'（沒說，可能是 App）、'pc'。不是指令回 None。"""
    t = PROJECT_SOUNDALIKE.sub('專案', text.strip())
    if OFF.search(t):
        return 'off', ''
    m = NEW.match(t)
    if m:
        return 'new', m.group(1).strip()
    m = PC.match(t)
    if m:
        return 'pc', m.group(1).strip()
    m = OPEN.match(t)
    if m:
        name, said_project = m.group(1).strip(), m.group(2)
        if said_project:
            return 'open', name
        if len(name) <= OPEN_MAX and '的' not in name:
            return 'open?', name
    return None
