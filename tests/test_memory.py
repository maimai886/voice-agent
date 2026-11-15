from memory import Memory


def test_empty(tmp_path):
    m = Memory(str(tmp_path / 'm.md'))
    assert m.notes == [] and m.summary == ''
    assert m.as_prompt() == ''


def test_remember_forget_and_persist(tmp_path):
    p = str(tmp_path / 'm.md')
    m = Memory(p)
    m.remember('專案都用 TypeScript')
    m.remember('早上不要念太長')
    m.set_summary('在做 haretabi 的登入頁')
    m2 = Memory(p)
    assert m2.notes == ['專案都用 TypeScript', '早上不要念太長']
    assert m2.summary == '在做 haretabi 的登入頁'
    assert m2.forget('TypeScript') == ['專案都用 TypeScript']
    assert Memory(p).notes == ['早上不要念太長']


def test_summary_does_not_erase_notes(tmp_path):
    m = Memory(str(tmp_path / 'm.md'))
    m.remember('喜歡動漫女聲')
    m.set_summary('新的摘要')
    assert m.notes == ['喜歡動漫女聲']
    assert '喜歡動漫女聲' in m.as_prompt() and '新的摘要' in m.as_prompt()


def test_clear(tmp_path):
    m = Memory(str(tmp_path / 'm.md'))
    m.remember('a')
    m.set_summary('b')
    m.clear()
    assert Memory(m.path).notes == [] and Memory(m.path).summary == ''
