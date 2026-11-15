from projects import create, find, list_projects


def make_tree(tmp_path):
    root = tmp_path / 'personal'
    for name in ('haretabi', 'claude-trader', 'companion-bot', 'PartlyHeroic', '.hidden'):
        (root / name).mkdir(parents=True)
    (root / 'notes.txt').write_text('x')
    return [str(root)]


def test_list_skips_files_and_hidden(tmp_path):
    names = sorted(list_projects(make_tree(tmp_path)))
    assert names == ['PartlyHeroic', 'claude-trader', 'companion-bot', 'haretabi']


def test_find_exact_and_fuzzy(tmp_path):
    roots = make_tree(tmp_path)
    assert find('haretabi', roots).endswith('/haretabi')
    assert find('claude trader', roots).endswith('/claude-trader')
    assert find('partly heroic', roots).endswith('/PartlyHeroic')
    assert find('hare tabby', roots).endswith('/haretabi')
    assert find('完全不像的名字', roots) is None
    assert find('hare tabby', roots, strict=True) is None
    assert find('claude trader', roots, strict=True).endswith('/claude-trader')


def test_create(tmp_path):
    roots = make_tree(tmp_path)
    path = create('todo app', roots)
    assert path.endswith('/personal/todo-app')
    assert find('todo app', roots) == path
