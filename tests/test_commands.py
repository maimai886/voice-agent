from commands import parse, strip_wake


def test_wake_word():
    assert strip_wake('Claude，幫我改按鈕') == (True, '幫我改按鈕')
    assert strip_wake('嘿 克勞德') == (True, '')
    assert strip_wake('hey cloud 打開 haretabi') == (True, '打開 haretabi')
    assert strip_wake('幫我改按鈕') == (False, '幫我改按鈕')
    assert strip_wake('Hello, 你好。') == (True, '')
    assert strip_wake('哈囉 打開 haretabi 專案') == (True, '打開 haretabi 專案')
    assert strip_wake('Cloud 幫我跑測試') == (True, '幫我跑測試')
    assert strip_wake('可樂德，你在嗎') == (True, '你在嗎')
    assert strip_wake('嘿嘿嘿嘿,Cloud。') == (True, '')
    assert strip_wake('嘿嘿 Claude 幫我跑測試') == (True, '幫我跑測試')


def test_off():
    assert parse('結束語音模式') == ('off', '')
    assert parse('掰掰') == ('off', '')


def test_open_project():
    assert parse('打開 haretabi 專案') == ('open', 'haretabi')
    assert parse('切到 claude trader') == ('open?', 'claude trader')
    assert parse('打開 Spotify') == ('open?', 'Spotify')
    assert parse('幫我開啟陪伴機器人專案。') == ('open', '陪伴機器人')


def test_new_project():
    assert parse('開一個新專案叫 todo app') == ('new', 'todo app')
    assert parse('建立新專案') == ('new', '')
    assert parse('開啟新專案') == ('new', '')
    assert parse('開啟新莊案。') == ('new', '')
    assert parse('開啟新裝按') == ('new', '')
    assert parse('打開 haretabi 狀案') == ('open', 'haretabi')


def test_computer():
    assert parse('電腦，把音量調小') == ('pc', '把音量調小')
    assert parse('助理 幫我打開 Spotify') == ('pc', '幫我打開 Spotify')


def test_normal_sentence_goes_to_claude():
    assert parse('幫我把登入按鈕改成藍色') is None
    assert parse('打開設定頁的程式碼看一下有沒有錯') is None
