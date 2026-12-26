# Forgejo #132: every Winlux tool that imports Gdk with GTK 3 pins Gdk 3.0
# itself; otherwise, once GTK 4 introspection data is installed, PyGObject
# loads Gdk 4 and the GTK 3 import fails.
import re as _re_132
_sans_132 = []
for _f in sorted((ROOT / "scripts").glob("winlux-*.py")):
    _s = _f.read_text(encoding="utf-8")
    if 'require_version("Gtk", "3.0")' in _s and _re_132.search(r"from gi\.repository import[^\n]*\bGdk\b(?!Pixbuf)", _s) \
            and 'require_version("Gdk", "3.0")' not in _s:
        _sans_132.append(_f.name)
ok(not _sans_132, f"GTK 3 tools pin Gdk 3.0 before importing it (Forgejo #132) {_sans_132}")
