from hotkey import CTRL, OPT, PRESETS, Hotkey, describe


def test_combo_matches_exact_modifiers():
    hk = Hotkey({'key': 9, 'mods': CTRL | OPT})  # ⌃⌥V
    assert hk.matches_down(9, CTRL | OPT)
    assert not hk.matches_down(9, CTRL)
    assert not hk.matches_down(1, CTRL | OPT)


def test_modifier_only_key():
    hk = Hotkey({'key': 61, 'mods': 0, 'modifier_only': True})  # 右 Option
    assert hk.is_modifier_only


def test_describe():
    assert describe({'key': 9, 'mods': CTRL | OPT}) == '⌃⌥V'
    assert describe({'key': 49, 'mods': OPT}) == '⌥Space'
    assert describe({'key': 61, 'mods': 0, 'modifier_only': True}) == '右 Option'
    assert describe({'key': 96, 'mods': 0}) == 'F5'


def test_presets_have_names():
    assert all(describe(p) for p in PRESETS)
