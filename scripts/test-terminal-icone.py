#!/usr/bin/python3
"""Terminal Winlux : son icône, pas le « X » d'xterm (#87).

winlux-terminal passe à xterm la ressource iconHint vers l'XPM installé, avant
une éventuelle commande -e, et sa propre classe (Winlux-terminal) au lieu de
XTerm ; l'XPM livré est lisible et fait 48×48.
"""
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
failures = []


def ok(condition, label):
    print(("OK    " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


with tempfile.TemporaryDirectory() as directory:
    tmp = Path(directory)
    fake = tmp / "xterm"
    fake.write_text('#!/bin/sh\nfor a in "$@"; do printf "%s\\n" "$a"; done\n')
    fake.chmod(0o755)
    icon = tmp / "winlux-terminal.xpm"
    icon.write_text((ROOT / "integration/winlux-terminal.xpm").read_text())

    def run(*args, icon_path):
        env = dict(os.environ, WINLUX_XTERM=str(fake), WINLUX_TERMINAL_ICON=str(icon_path))
        return subprocess.run(["sh", str(ROOT / "integration/winlux-terminal"), *args], env=env,
                              capture_output=True, text=True, timeout=30, check=True).stdout.split("\n")

    argv = run("-e", "htop", icon_path=icon)
    hint = f"winlux-terminal*iconHint: {icon}"
    ok(hint in argv and argv[argv.index(hint) - 1] == "-xrm", "icône du Terminal passée à xterm (iconHint)")
    ok(hint in argv and argv.index(hint) < argv.index("-e"), "iconHint avant la commande -e (sinon pris pour un argument)")
    ok(argv[argv.index("-e") + 1] == "htop", "commande -e intacte")
    ok(argv[argv.index("-class") + 1] == "Winlux-terminal",
       "classe Winlux-terminal : la barre des tâches ne prend plus l'icône « xterm » du thème")
    ok(not any(a.startswith("XTerm*") for a in argv),
       "ressources sur le nom d'instance (la classe XTerm ne s'applique plus)")
    argv = run(icon_path=tmp / "absente.xpm")
    ok(not any("iconHint" in a for a in argv), "sans fichier XPM, xterm garde ses options habituelles")

xpm = (ROOT / "integration/winlux-terminal.xpm").read_text()
ok(xpm.startswith("/* XPM */") and '"48 48 ' in xpm, "XPM livré : 48×48")
stage = (ROOT / "scripts/stage-terminal.sh").read_text()
ok("usr/share/winlux/icons/winlux-terminal.xpm" in stage, "XPM copié dans l'image par stage-terminal.sh")
try:
    import gi
    gi.require_version("GdkPixbuf", "2.0")
    from gi.repository import GdkPixbuf
    pixbuf = GdkPixbuf.Pixbuf.new_from_file(str(ROOT / "integration/winlux-terminal.xpm"))
    ok((pixbuf.get_width(), pixbuf.get_height()) == (48, 48), "XPM lisible (GdkPixbuf)")
except (ImportError, ValueError):
    print("GdkPixbuf absent : lecture de l'XPM non vérifiée")

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("OK: icône du Terminal Winlux")
