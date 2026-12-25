#!/usr/bin/python3
"""Icône XPM du Terminal Winlux (#87), tirée de l'icône du menu Démarrer
(integration/native/icons/Winlux/scalable/apps/utilities-terminal.svg).

xterm n'affiche dans la barre de titre et la barre des tâches que l'icône de
ses WM_HINTS ; sans « iconHint », c'est son « X » intégré. La ressource
iconHint ne lit que le format XPM : ce script le produit depuis notre propre
icône (transparence en tout ou rien, seuil à 50 %), rendue par GdkPixbuf.

    python3 scripts/render-terminal-xpm.py   # écrit integration/winlux-terminal.xpm
"""
from pathlib import Path
import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "integration/native/icons/Winlux/scalable/apps/utilities-terminal.svg"
SIZE = 48
TARGET = ROOT / "integration/winlux-terminal.xpm"
CHARS = "".join(chr(c) for c in range(35, 127) if chr(c) not in '"\\')


def main():
    pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_size(str(SOURCE), SIZE, SIZE)
    if not pixbuf.get_has_alpha():
        pixbuf = pixbuf.add_alpha(False, 0, 0, 0)
    width, height, stride = pixbuf.get_width(), pixbuf.get_height(), pixbuf.get_rowstride()
    data = pixbuf.get_pixels()
    colors, rows = {}, []
    for y in range(height):
        row = []
        for x in range(width):
            r, g, b, a = data[y * stride + x * 4:y * stride + x * 4 + 4]
            key = None if a < 128 else f"#{r:02X}{g:02X}{b:02X}"
            row.append(key)
            colors.setdefault(key, None)
        rows.append(row)
    keys = sorted(colors, key=lambda k: (k is not None, k or ""))
    per = 1 if len(keys) <= len(CHARS) else 2
    def code(i):
        return CHARS[i] if per == 1 else CHARS[i // len(CHARS)] + CHARS[i % len(CHARS)]
    codes = {k: code(i) for i, k in enumerate(keys)}
    lines = ["/* XPM */", "/* Terminal Winlux : produit par scripts/render-terminal-xpm.py (#87) */",
             "static char *winlux_terminal[] = {", f'"{width} {height} {len(keys)} {per}",']
    lines += [f'"{codes[k]} c {k or "None"}",' for k in keys]
    lines += ['"' + "".join(codes[k] for k in row) + '",' for row in rows]
    lines[-1] = lines[-1].rstrip(",")
    lines.append("};")
    TARGET.write_text("\n".join(lines) + "\n", encoding="ascii")
    print(f"{TARGET.relative_to(ROOT)} : {width}×{height}, {len(keys)} couleurs")


if __name__ == "__main__":
    main()
