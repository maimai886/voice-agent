from answers import approval, choice, describe_permission


def test_approval_yes():
    for t in ['好', '好啊', '可以', 'OK', 'ok 啊', '沒問題', '做吧', 'yes', '允許', '對']:
        assert approval(t) == 'allow', t


def test_approval_no_wins_over_yes_words():
    for t in ['不要', '不可以', '不行', '不好', 'no', '拒絕', '取消', '先不要']:
        assert approval(t) == 'deny', t


def test_approval_unknown():
    assert approval('那個檔案是什麼') is None
    assert approval('') is None


LABELS = ['React', 'Vue', 'Svelte']


def test_choice_by_ordinal():
    assert choice('第一個', LABELS, False) == 'React'
    assert choice('第二個吧', LABELS, False) == 'Vue'
    assert choice('選 3', LABELS, False) == 'Svelte'
    assert choice('最後一個', LABELS, False) == 'Svelte'


def test_choice_by_label():
    assert choice('用 vue 好了', LABELS, False) == 'Vue'


def test_choice_label_with_recommended_suffix():
    assert choice('自己的網頁', ['自己的網頁（推薦）', '終端機'], False) == '自己的網頁（推薦）'


def test_choice_multi():
    assert choice('第一個和第三個', LABELS, True) == 'React, Svelte'


def test_choice_free_text_when_no_match():
    assert choice('都不要，用原生 JS', LABELS, False) == '都不要，用原生 JS'


def test_describe_bash():
    s = describe_permission('Bash', {'command': 'npm install', 'description': 'Install deps'})
    assert s == '執行 npm install？'


def test_describe_bash_long_command_uses_description():
    cmd = 'cd /a/b && python -m pytest tests/test_x.py -k something --maxfail=1 -q'
    s = describe_permission('Bash', {'command': cmd, 'description': 'Run tests'})
    assert s == '執行 Run tests？'


def test_describe_edit():
    assert describe_permission('Edit', {'file_path': '/x/src/app.py'}) == '修改 app.py？'
    assert describe_permission('Write', {'file_path': '/x/new.md'}) == '寫入 new.md？'


def test_describe_web():
    assert describe_permission('WebFetch', {'url': 'https://docs.python.org/3/x'}) == '開啟 docs.python.org？'


def test_describe_other():
    assert describe_permission('mcp__github__create_issue', {}) == '使用 create issue？'
