from screen import parse_claude

ITEMS = [
    ('AXHeading', 'Claude Code'),
    ('AXHeading', 'Navigation'),
    ('AXHeading', 'claude-trader'),
    ('AXButton', '交易'),
    ('AXHeading', 'personal'),
    ('AXButton', 'New session in personal'),
    ('AXButton', '語音驅動的 Cloud Code 開發 Running'),
    ('AXStaticText', '語音驅動的 Cloud Code 開發'),
    ('AXButton', '語音驅動的 Cloud Code 開發, rename session'),
    ('AXHeading', 'You said: 第一句'),
    ('AXHeading', 'You said: 第二句'),
    ('AXHeading', 'You said: 第三句'),
    ('AXHeading', 'You said: 第四句'),
    ('AXPopUpButton', 'Model: Opus 5.5 High'),
]


def test_finds_current_session_group_and_running():
    info = parse_claude(ITEMS)
    assert info['title'] == '語音驅動的 Cloud Code 開發'
    assert info['group'] == 'personal'
    assert info['running'] is True
    assert info['said'] == ['第二句', '第三句', '第四句']


def test_idle_session_and_nothing_found():
    items = [('AXHeading', 'haretabi'), ('AXButton', '登入頁'), ('AXButton', '登入頁, rename session')]
    info = parse_claude(items)
    assert info['group'] == 'haretabi' and info['running'] is False
    assert parse_claude([]) == {}
