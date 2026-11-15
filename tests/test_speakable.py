from speakable import to_speech


def test_plain_text_unchanged():
    assert to_speech('登入頁改好了。') == '登入頁改好了。'


def test_code_block_skipped():
    md = '改好了：\n```python\nprint(1)\n```\n測試都過了。'
    assert to_speech(md) == '改好了：\n程式碼略過。\n測試都過了。'


def test_table_skipped():
    md = '結果如下：\n| 檔案 | 狀態 |\n|---|---|\n| a.py | 好 |\n完成。'
    assert to_speech(md) == '結果如下：\n表格略過。\n完成。'


def test_markdown_symbols_removed():
    md = '## 結果\n- **登入**可以用了\n1. 打開 *設定*'
    assert to_speech(md) == '結果\n登入可以用了\n打開 設定'


def test_link_keeps_label():
    assert to_speech('看 [說明文件](https://example.com/a/b)') == '看 說明文件'


def test_bare_url_becomes_word():
    assert to_speech('網址是 https://example.com/x?y=1 喔') == '網址是 連結 喔'


def test_long_path_keeps_filename():
    assert to_speech('改了 src/auth/login.ts:42') == '改了 login.ts'


def test_inline_code_short_kept_long_dropped():
    assert to_speech('跑 `npm test` 就好') == '跑 npm test 就好'
    assert to_speech('跑 `npm run build -- --mode production --watch` 就好') == '跑 指令 就好'


def test_markdown_file_link_keeps_label():
    assert to_speech('打開 [login.ts](src/auth/login.ts:42)') == '打開 login.ts'


def test_empty():
    assert to_speech('') == ''
