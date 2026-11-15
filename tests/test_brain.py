from brain import parse_decision


def test_plain_json():
    d = parse_decision('{"action": "new_project", "name": "todo", "say": "已建立 todo。"}')
    assert d == {'action': 'new_project', 'name': 'todo', 'say': '已建立 todo。'}


def test_json_inside_code_fence():
    d = parse_decision('```json\n{"action": "send", "text": "幫我跑測試"}\n```')
    assert d['action'] == 'send' and d['text'] == '幫我跑測試'


def test_json_after_words():
    assert parse_decision('好的：{"action": "reply", "say": "在。"}')['say'] == '在。'


def test_takes_last_valid_when_it_corrects_itself():
    text = '{"action": "open_project", "name": "PartlyHeroic"}\n\nWait，更正：\n{"action": "new_project", "name": ""}'
    assert parse_decision(text) == {'action': 'new_project', 'name': ''}


def test_unknown_action_or_garbage_is_none():
    assert parse_decision('{"action": "dance"}') is None
    assert parse_decision('不是 JSON') is None
    assert parse_decision('') is None
