#!/usr/bin/python3
"""Barre « Petite » (#58) : boutons sans marge verticale, heure et cloche entières."""
import runpy
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
personalize = runpy.run_path(str(HERE / "winlux-personalize.py"), run_name="personalize_test")
compact = personalize["compact_panel_css"]
start, end = personalize["COMPACT"], personalize["END_COMPACT"]
rule = ".xfce4-panel button { margin-top: 0; margin-bottom: 0; padding-top: 0; padding-bottom: 0; } .xfce4-panel label { font-size: 8pt; }"

with tempfile.TemporaryDirectory() as folder:
    css = Path(folder) / "gtk.css"
    shipped = "/* Winlux panel */\n.xfce4-panel button { margin: 4px 1px; }\n/* End Winlux panel */\n"
    css.write_text(shipped)
    assert compact("32", css) and not compact("32", css), "32 px : bloc ajouté une fois"
    text = css.read_text()
    assert text.count(start) == 1 and rule in text, text
    assert text.index(start) > text.index("/* End Winlux panel */"), "le bloc compact suit le bloc de forme"
    for size in ("40", "48", "56", "64"):
        css.write_text(text)
        assert compact(size, css) and css.read_text() == shipped, (size, css.read_text())
        assert not compact(size, css)
    missing = Path(folder) / "absent.css"
    assert not compact("40", missing) and not missing.exists()

native = (HERE / "winlux-native-config.py").read_text(encoding="utf-8")
assert start in native and end in native and rule in native, "winlux-native-config remet le bloc compact à l'ouverture de session"
source = (HERE / "winlux-personalize.py").read_text(encoding="utf-8")
assert "if compact_panel_css(value):" in source and '"xfce4-panel","-r"' in source, "changement de taille : barre relancée"
print("OK: barre Petite, bloc compact ajouté à 32 px, retiré ailleurs, remis à l'ouverture de session (#58)")
