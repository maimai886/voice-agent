"""把 Claude 的 markdown 回覆整理成念得出來的文字：程式碼、表格不念，網址、路徑縮短，符號拿掉。"""
import re

CODE_BLOCK = re.compile(r'```.*?(?:```|\Z)', re.S)
LINK = re.compile(r'\[([^\]]+)\]\([^)]*\)')
URL = re.compile(r'https?://\S+')
INLINE = re.compile(r'`([^`\n]+)`')
PATH = re.compile(r'(?:[\w.~-]*/)+([\w.-]+\.\w+)(?::\d+(?:-\d+)?)?')
LINE_MARK = re.compile(r'^\s*(?:#{1,6}\s+|>\s*|[-*+]\s+|\d+[.)]\s+)')
INLINE_MAX = 20  # 行內程式碼超過這麼多字就不念，只說「指令」


def _inline(m):
    code = m.group(1)
    return code if len(code) <= INLINE_MAX else '指令'


def to_speech(md: str) -> str:
    text = CODE_BLOCK.sub('程式碼略過。', md)
    lines, in_table = [], False
    for line in text.split('\n'):
        if line.lstrip().startswith('|'):
            if not in_table:
                lines.append('表格略過。')
            in_table = True
            continue
        in_table = False
        line = LINK.sub(r'\1', line)
        line = URL.sub('連結', line)
        line = INLINE.sub(_inline, line)
        line = PATH.sub(r'\1', line)
        line = LINE_MARK.sub('', line)
        line = line.replace('**', '').replace('__', '').replace('*', '')
        line = line.strip()
        if line:
            lines.append(line)
    return '\n'.join(lines)
