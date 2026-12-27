#!/usr/bin/env python3
"""Capture d'écran de la session native (#765) : raccourcis Impr. écran et
Windows + Maj + S, lanceur du menu Démarrer, dossier et nom des fichiers,
capture de tout l'écran sous Xvfb quand il est là (jamais sur l'écran réel)."""
import importlib.util
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parent.parent
HERE = ROOT / "scripts"
spec = importlib.util.spec_from_file_location("snip", HERE / "winlux-snip.py")
snip = importlib.util.module_from_spec(spec)
os.environ["WINLUX_LANG"] = "fr"
spec.loader.exec_module(snip)
fails = 0


def ok(cond, msg):
    global fails
    print(("OK   " if cond else "ÉCHEC ") + msg)
    fails += 0 if cond else 1


ns = "{http://openbox.org/3.4/rc}"
rc = ET.parse(ROOT / "integration/native/config/openbox/rc.xml").getroot()
bindings = {k.get("key"): k.findtext(f"{ns}action/{ns}command") for k in rc.iter(f"{ns}keybind")}
ok(bindings.get("Print") == "winlux-snip full", "Impr. écran : tout l'écran")
ok(bindings.get("W-S-s") == "winlux-snip", "Windows + Maj + S : zone à encadrer")
ok(bindings.get("W-Print") == "winlux-snip full", "Windows + Impr. écran : tout l'écran (#1474)")
ok(bindings.get("A-Print") == "winlux-snip window", "Alt + Impr. écran : fenêtre active (#1474)")
config = (HERE / "winlux-native-config.py").read_text(encoding="utf-8")
ok('"Print", "W-S-s"' in config, "raccourcis ajoutés aux comptes existants (ADDED_KEYS)")
ok('"W-Print", "A-Print"' in config, "nouveaux raccourcis ajoutés aux comptes existants (#1474)")
ok("'winlux-snip.py:winlux-snip'" in (HERE / "stage-desktop-components.sh").read_text(), "installé dans /usr/bin")
desktop = (ROOT / "integration/native/applications/winlux-snip.desktop").read_text(encoding="utf-8")
ok("Exec=/usr/bin/winlux-snip" in desktop and all(f"Name[{l}]=" in desktop for l in ("en", "es", "de")),
   "lanceur du menu Démarrer traduit")
ok((ROOT / "integration/native/icons/Winlux/scalable/apps/winlux-snip.svg").is_file(), "icône du lanceur")

with tempfile.TemporaryDirectory() as home:
    pathlib.Path(home, ".config").mkdir()
    pathlib.Path(home, ".config/user-dirs.dirs").write_text('XDG_PICTURES_DIR="$HOME/Photos"\n')
    ok(snip.folder(home) == pathlib.Path(home, "Photos", "Captures d’écran"), "dossier Images de xdg-user-dirs")
    ok(snip.folder(tempfile.gettempdir() + "/inexistant") .name == "Captures d’écran", "dossier par défaut")
    first = snip.file_name(0)
    ok(first.startswith("Capture d’écran ") and first.endswith(".png"), f"nom de fichier ({first})")
    ok(snip.file_name(0, {first}).endswith(" (2).png"), "pas d'écrasement d'une capture du même instant")

    xvfb = shutil.which("xvfb-run")
    if xvfb:
        env = dict(os.environ, HOME=home, WINLUX_SNIP_NO_WAIT="1", WINLUX_LANG="fr")
        env.pop("DISPLAY", None)
        r = subprocess.run([xvfb, "-a", "-s", "-screen 0 640x480x24", sys.executable, "-I",
                            str(HERE / "winlux-snip.py"), "full"], env=env, capture_output=True, text=True, timeout=60)
        files = list(pathlib.Path(home, "Photos", "Captures d’écran").glob("*.png"))
        ok(r.returncode == 0 and len(files) == 1 and files[0].read_bytes()[:8] == b"\x89PNG\r\n\x1a\n",
           f"Impr. écran sous Xvfb : un PNG enregistré ({r.returncode} {r.stderr[-300:]})")
        # Alt + Impr. écran sans gestionnaire de fenêtres : pas de fenêtre
        # active, donc tout l'écran (#1474).
        r = subprocess.run([xvfb, "-a", "-s", "-screen 0 640x480x24", sys.executable, "-I",
                            str(HERE / "winlux-snip.py"), "window"], env=env, capture_output=True, text=True, timeout=60)
        files = sorted(pathlib.Path(home, "Photos", "Captures d’écran").glob("*.png"))
        ok(r.returncode == 0 and len(files) == 2, f"Alt + Impr. écran sans fenêtre active : tout l'écran ({r.returncode} {r.stderr[-300:]})")
    else:
        print("-- xvfb-run absent : capture réelle non jouée")

# Découpe de la fenêtre active, bornée à l'écran (#1474).
try:
    import gi
    gi.require_version("GdkPixbuf", "2.0")
    from gi.repository import GdkPixbuf
except (ImportError, ValueError):
    GdkPixbuf = None
if GdkPixbuf is not None:
    shot = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 640, 480)
    part = snip.crop(shot, (100, 50, 300, 200))
    ok(part is not None and (part.get_width(), part.get_height()) == (300, 200), "fenêtre active découpée")
    part = snip.crop(shot, (500, -20, 300, 200))
    ok(part is not None and (part.get_width(), part.get_height()) == (140, 180), "fenêtre qui dépasse : bornée à l'écran")
    ok(snip.crop(shot, (700, 10, 50, 50)) is None, "fenêtre hors de l'écran : rien")
sys.exit(1 if fails else 0)
