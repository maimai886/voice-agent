from apps import find


def make(tmp_path):
    for name in ('Spotify', 'Google Chrome', 'Safari', 'Visual Studio Code', 'Notes'):
        (tmp_path / f'{name}.app').mkdir()
    return [str(tmp_path)]


def test_exact_and_prefix(tmp_path):
    d = make(tmp_path)
    assert find('Spotify', d) == 'Spotify'
    assert find('spotify', d) == 'Spotify'
    assert find('visual studio', d) == 'Visual Studio Code'


def test_alias(tmp_path):
    d = make(tmp_path)
    assert find('瀏覽器', d) == 'Safari'
    assert find('Chrome', d) == 'Google Chrome'
    assert find('備忘錄', d) == 'Notes'


def test_close_spelling_and_none(tmp_path):
    d = make(tmp_path)
    assert find('Spotfy', d) == 'Spotify'
    assert find('haretabi', d) is None
