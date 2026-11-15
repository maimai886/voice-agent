import os

from history import History


def test_appends_to_daily_file(tmp_path):
    h = History(str(tmp_path))
    h.add('你', '幫我改按鈕')
    h.add('大腦', 'send：把按鈕改成藍色')
    path = h.today_path()
    assert os.path.basename(path).endswith('.md')
    text = open(path).read()
    assert '你：幫我改按鈕' in text and '大腦：send：把按鈕改成藍色' in text
    assert text.index('你：') < text.index('大腦：')
