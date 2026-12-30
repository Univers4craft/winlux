#!/usr/bin/python3
"""Page Polices des Paramètres (#1296) : familles lues dans fonts.txt de
winlux-fonts, page 45 dans Personnalisation, installation et désinstallation
par winlux-fonts. Aucune fenêtre n'est ouverte."""
import ast
from pathlib import Path
import re
import subprocess
import tempfile
import os

HERE = Path(__file__).resolve().parent
PAGES = HERE / "winlux-settings-pages.py"
SETTINGS = HERE / "winlux-settings.py"

tree = ast.parse(PAGES.read_text(encoding="utf-8"))
wanted = [node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name in ("font_families", "styles_text", "own_file_text")]
assert len(wanted) == 3
module = ast.Module(body=wanted, type_ignores=[])
ast.fix_missing_locations(module)
import stat
space = {"_t": lambda text: text, "os": os, "stat": stat}
exec(compile(module, str(PAGES), "exec"), space)
font_families, styles_text, own_file_text = space["font_families"], space["styles_text"], space["own_file_text"]

# /run/winlux est partagé : seul un vrai fichier du compte est lu.
with tempfile.TemporaryDirectory() as folder:
    mine = Path(folder) / "fonts.txt"
    mine.write_text("font=A|Regular|system|/a.ttf\n")
    assert own_file_text(mine) == "font=A|Regular|system|/a.ttf\n"
    link = Path(folder) / "lien.txt"
    link.symlink_to(mine)
    assert own_file_text(link) == ""
    assert own_file_text(Path(folder) / "absent.txt") == ""
    assert own_file_text(Path(folder)) == ""
    os.mkfifo(Path(folder) / "tube")
    assert own_file_text(Path(folder) / "tube") == ""

listing = """font=DejaVu Sans|Book|system|/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf
font=DejaVu Sans|Bold|system|/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf
font=dejavu sans|Oblique|system|/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf
font=Ma Police|Regular|user|/home/a/.local/share/fonts/ma|police.ttf
font=Ma Police|Regular|user|/home/a/.local/share/fonts/ma|police.ttf
font=Ma Police|Italic|user|/home/a/.local/share/fonts/ma-italic.otf
font=Aller|Regular|system|/usr/share/fonts/aller.ttf
font=Aller|Light|user|/home/a/.local/share/fonts/aller-light.ttf
font=|Regular|system|/usr/share/fonts/sans-nom.ttf
font=Coupée|Regular
ligne étrangère
"""
families = font_families(listing)
assert [f["family"] for f in families] == ["Aller", "DejaVu Sans", "Ma Police"], families
aller, dejavu, mine = families
assert dejavu["styles"] == ["Bold", "Book", "Oblique"] and dejavu["user"] == [] and dejavu["system"]
# Un « | » dans le chemin reste dans le chemin ; un fichier en double compte une fois.
assert mine["user"] == ["/home/a/.local/share/fonts/ma|police.ttf", "/home/a/.local/share/fonts/ma-italic.otf"]
assert mine["styles"] == ["Italic", "Regular"] and not mine["system"]
# Famille mixte : seule la police du compte est désinstallable.
assert aller["system"] and aller["user"] == ["/home/a/.local/share/fonts/aller-light.ttf"]
assert font_families("") == []
assert styles_text(0) == "1 style" and styles_text(1) == "1 style" and styles_text(3) == "3 styles"

# Le vrai winlux-fonts, sans fontconfig, écrit un fonts.txt que la page lit.
with tempfile.TemporaryDirectory() as folder:
    root = Path(folder).resolve()
    home = root / "home"
    user_fonts = home / ".local/share/fonts"
    user_fonts.mkdir(parents=True)
    (root / "usr/share/fonts").mkdir(parents=True)
    (root / "usr/share/fonts/Systeme.ttf").write_bytes(b"\x00\x01\x00\x00" + b"\x00" * 60)
    (user_fonts / "Perso.otf").write_bytes(b"OTTO" + b"\x00" * 60)
    env = dict(os.environ, HOME=str(home), WINLUX_CONTROL_ROOT=str(root), WINLUX_DRIVE_C=str(root / "c"),
               PATH="/usr/bin:/bin", WINLUX_LANG="en")
    env.pop("XDG_DATA_HOME", None)
    # Sans fc-list : le service parcourt les dossiers lui-même.
    tools = root / "bin"
    tools.mkdir()
    for name in ("sh", "od", "tr", "find", "basename", "awk", "sort", "mktemp", "chmod", "mv", "mkdir", "sed", "cut", "head", "cat", "cp", "cmp", "rm"):
        found = subprocess.run(["sh", "-c", f"command -v {name}"], capture_output=True, text=True).stdout.strip()
        if found: (tools / name).symlink_to(found)
    env["PATH"] = str(tools)
    result = subprocess.run([str(tools / "sh"), str(HERE / "winlux-fonts.sh"), "list"], env=env, capture_output=True, text=True, timeout=30)
    assert result.returncode == 0, result.stderr
    text = (root / "run/winlux/fonts.txt").read_text()
    families = {f["family"]: f for f in font_families(text)}
    assert families["Systeme"]["system"] and not families["Systeme"]["user"], text
    assert families["Perso"]["user"] == [str(user_fonts / "Perso.otf")], text

# Page 45, dans Personnalisation, nom ms-settings et recherche.
settings = SETTINGS.read_text(encoding="utf-8")
assert re.search(r'_t\("Stockage"\),\s*_t\("Polices"\)\]', settings)
assert '(_t("Personnalisation"), [21, 13, 45])' in settings
assert '"fonts": 45' in settings and "    45: (\"police\"" in settings
assert "    'Polices': ('Fonts'," in settings
pages = PAGES.read_text(encoding="utf-8")
assert "PAGE_FONTS = 45" in pages and 'PAGE_FONTS: "page_fonts"' in pages
assert 'if page == PAGE_FONTS:\n        return have("winlux-fonts")' in pages
page = pages.split("    def page_fonts(self):", 1)[1].split("\n    def page_storage(", 1)[0]
for needed in ('"install", name', "own_file_text(RUN / \"fonts.txt\")) if listed else []",
               'own_file_text(RUN / "fonts-action.txt")', '"\\n".join(e["user"])', '[tool, "remove", path] for path in e["user"]', "self.confirm(", "drag_dest_set(",
               '"text/uri-list"', "set_filter_func(", 'fonts-action.txt', "font_family="):
    assert needed in page, needed
for key in ("Installer une police…", "Rechercher une police", "Polices disponibles", "Aucune police ne correspond.",
            "Police du système", "Votre police", "1 style", "{n} styles", "Désinstaller la police {name} ?",
            "Glissez-déposez des fichiers .ttf ou .otf ici pour les installer.", "Fichiers de police",
            "Bonjour, voici un aperçu de cette police.", "Polices"):
    assert re.search(r'^    "' + re.escape(key) + r'": \("[^"]+", "[^"]+", "[^"]+"\),$', pages, re.M), key
print("page Polices : familles, winlux-fonts, page 45 et traductions — ok")
