#!/usr/bin/python3
"""Barre des tâches redessinée (#703), sans affichage.

- winlux-tray status : réseau, son et batterie en un seul bouton (Réglages rapides) ;
- winlux-tray search : zone « Rechercher » traduite, loupe seule au choix ou
  sous 1500 px ;
- winlux-tray notifications : pastille du nombre de notifications ;
- icônes et horloge claires ou foncées selon le thème du compte ;
- winlux-personalize : couleurs de la barre dans le thème du compte (clair,
  sombre, accent, repères sous les fenêtres), style flottant, réglages
  taskbar-style / search ;
- winlux-native-config : anciennes couleurs de gtk.css retirées, thème du
  compte réécrit ;
- Paramètres : style et recherche dans Personnalisation, en quatre langues.

La barre réelle (winlux-taskbar sous Xvfb : positions, styles, masquage,
zone de notification) est vérifiée par test-taskbar.
"""
import ast
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


work = Path(tempfile.mkdtemp(prefix="winlux-barre-"))


def tray(kind, **env):
    home = env.pop("home", work / "home")
    result = subprocess.run([sys.executable, "-B", str(HERE / "winlux-tray.py"), kind], capture_output=True, text=True,
                            env={**os.environ, "HOME": str(home), "XDG_CONFIG_HOME": str(home / ".config"),
                                 "XDG_STATE_HOME": str(home / ".local/state"), "WINLUX_TRAY_DIR": str(work / "tray"),
                                 "WINLUX_LANG": "fr", **env}, timeout=30)
    if result.returncode:
        print(result.stderr)
    image = re.search(r"<img>(.*?)</img>", result.stdout)
    return result.stdout, Path(image[1]) if image else None


# ── 1. Réseau + son + batterie : un seul bouton ─────────────────────────────
power = work / "power"
(power / "BAT0").mkdir(parents=True)
(power / "BAT0/capacity").write_text("64\n")
(power / "BAT0/status").write_text("Discharging\n")
output, icon = tray("status", WINLUX_POWER_SUPPLY=str(power), WINLUX_PANEL_THEME="dark")
svg = icon.read_text() if icon else ""
ok("<click>/usr/bin/winlux-popup quick</click>" in output, "état : un clic ouvre les Réglages rapides")
ok(svg.count("<g transform=") == 3 and 'width="84"' in svg, "état : réseau, son et batterie dans une seule image (84 px)")
tooltip = re.search(r"<tool>(.*?)</tool>", output, re.S)[1]
ok("Batterie : 64 %" in tooltip and tooltip.count("\n") == 2, f"état : une ligne d'infobulle par élément ({tooltip!r})")
(work / "nobattery").mkdir()
output, icon = tray("status", WINLUX_POWER_SUPPLY=str(work / "nobattery"), WINLUX_PANEL_THEME="dark")
svg = icon.read_text() if icon else ""
ok(svg.count("<g transform=") == 2 and "Batterie" not in output, "état : sans batterie (PC fixe), rien à sa place")

# ── 2. Recherche : zone, loupe, langue, petit écran ─────────────────────────
fake = work / "bin"
fake.mkdir()
(fake / "xdpyinfo").write_text("#!/bin/sh\necho \"  dimensions:    ${FAKE_WIDTH:-1920}x1080 pixels\"\n")
(fake / "xdpyinfo").chmod(0o755)
path = f"{fake}:{os.environ['PATH']}"
output, icon = tray("search", PATH=path, WINLUX_PANEL_THEME="dark")
svg = icon.read_text() if icon else ""
ok(">Rechercher</text>" in svg and 'width="196"' in svg and "<click>/usr/bin/winlux-start-menu</click>" in output,
   "recherche : zone « Rechercher » de 196 px, ouvre la recherche")
ok("<tool>Rechercher (Windows + S)</tool>" in output, "recherche : infobulle avec le raccourci")
output, icon = tray("search", PATH=path, WINLUX_PANEL_THEME="dark", WINLUX_LANG="de")
ok(icon is not None and ">Suchen</text>" in icon.read_text(), "recherche : traduite (allemand)")
output, icon = tray("search", PATH=path, WINLUX_PANEL_THEME="dark", FAKE_WIDTH="1366")
ok(icon is not None and 'width="24"' in icon.read_text(), "recherche : loupe seule sous 1500 px (portable 1366x768)")
home = work / "home-icon"
(home / ".config/winlux").mkdir(parents=True)
(home / ".config/winlux/taskbar.conf").write_text("STYLE=classic\nSEARCH=icon\n")
output, icon = tray("search", PATH=path, WINLUX_PANEL_THEME="dark", home=home)
ok(icon is not None and 'width="24"' in icon.read_text(), "recherche : « Icône seule » choisie dans Personnalisation")

# ── 3. Cloche : pastille du nombre de notifications ─────────────────────────
state = work / "home/.local/state/winlux"
state.mkdir(parents=True)
# La pastille compte les notifications nouvelles, tenues par le démon (#3057).
(state / "notifications.json").write_text(json.dumps([{"id": n} for n in range(12)]))
(state / "notifications-nouvelles").write_text("3\n")
output, icon = tray("notifications", WINLUX_PANEL_THEME="dark")
ok(icon is not None and ">3</text>" in icon.read_text() and "<click>/usr/bin/winlux-popup notifications</click>" in output,
   "cloche : pastille « 3 »")
(state / "notifications-nouvelles").write_text("12\n")
output, icon = tray("notifications", WINLUX_PANEL_THEME="dark")
ok(icon is not None and ">9+</text>" in icon.read_text(), "cloche : « 9+ » au-delà de neuf")
(state / "notifications-nouvelles").write_text("0\n")
output, icon = tray("notifications", WINLUX_PANEL_THEME="dark")
ok(icon is not None and "<text" not in icon.read_text(), "cloche : pas de pastille sans notification nouvelle (12 gardées, toutes vues)")

# ── 4. Barre claire ou sombre selon le thème du compte ──────────────────────
for theme, expected in (("Winlux-light-2", "l"), ("Winlux-dark-1", "d"), ("Adwaita", "l"), ("HighContrastInverse", "d")):
    home = work / f"home-{theme}"
    (home / ".config/gtk-3.0").mkdir(parents=True)
    (home / ".config/gtk-3.0/settings.ini").write_text(f"[Settings]\ngtk-theme-name={theme}\n")
    output, icon = tray("notifications", home=home)
    ok(icon is not None and icon.name.endswith(f"-{expected}.svg"), f"thème {theme} : icônes {'claires' if expected == 'd' else 'foncées'}")
    clock = subprocess.run(["/bin/sh", str(HERE / "winlux-clock.sh")], capture_output=True, text=True,
                           env={**os.environ, "HOME": str(home), "XDG_CONFIG_HOME": str(home / ".config")}).stdout
    ok(('foreground="#f3f0fa"' if expected == "d" else 'foreground="#1d1a24"') in clock, f"thème {theme} : couleur de l'heure")

# ── 5. Couleurs de la barre dans le thème du compte ─────────────────────────
os.environ["HOME"] = str(work / "home-personalize")
personalize = runpy.run_path(str(HERE / "winlux-personalize.py"), run_name="winlux_personalize")
dark_css = personalize["panel_css"](True, "#6a3df0")
light_css = personalize["panel_css"](False, "#6a3df0")
ok(".xfce4-panel {background-color:#1c1a26" in dark_css and ".xfce4-panel {background-color:#f3f0f9" in light_css,
   "barre sombre en thème sombre, claire en thème clair")
ok(".tasklist button:checked" in dark_css and "linear-gradient(#6a3df0,#6a3df0)" in light_css,
   "repère de la fenêtre active à la couleur d'accent")
ok("#XfcePanelWindow.xfce4-panel" not in dark_css, "style classique : pas de capsule")
floating = personalize["panel_css"](True, "#6a3df0", True)
ok("#XfcePanelWindow.xfce4-panel" in floating and "border-radius:10px;" in floating and " / " not in floating.split("#XfcePanelWindow.xfce4-panel", 1)[1].split("}", 1)[0]
   and "background-clip:padding-box" in floating and "border-color:transparent" in floating,
   "style flottant : capsule à coins arrondis détachée des bords par une marge transparente (#889)")
ok('panel_css(dark,accent,floating,taskbar["POSITION"])' in (HERE / "winlux-personalize.py").read_text(), "le thème GTK du compte inclut la barre")
top = personalize["panel_css"](True, "#6a3df0", True, "top")
ok("border-width:6px 8px 3px 8px;" in top and "margin-top:6px; margin-bottom:3px;" in top
   and "border-bottom:1px solid" in top and "border-top:1px solid" not in top,
   "capsule en haut : grand vide et filet côté bureau, sous la barre (#110)")
ok("border-right:1px solid" in personalize["panel_css"](True, "#6a3df0", False, "left"),
   "barre à gauche : filet sur son bord droit, côté bureau (#110)")
wrapper = re.search(r"#XfcePanelWindowWrapper\.xfce4-panel \{([^}]*)\}", floating)
ok(wrapper is not None and "border:none" in wrapper.group(1) and "inset 0 -1px 0" in wrapper.group(1)
   and "transparent" not in wrapper.group(1),
   "style flottant : greffons externes peints jusqu'en bas, bas de capsule continu (#70)")
taskbar = Path(os.environ["HOME"]) / ".config/winlux/taskbar.conf"
taskbar.parent.mkdir(parents=True)
taskbar.write_text("STYLE=floating\nSEARCH=hidden\n")
ok("#XfcePanelWindow.xfce4-panel" in personalize["appearance_css"](True, "#6a3df0"), "taskbar.conf : style flottant appliqué au thème")
ok(personalize["taskbar_preferences"]() == {"STYLE": "floating", "SEARCH": "hidden", "POSITION": "bottom", "AUTOHIDE": "off", "LABELS": "off"}, "taskbar.conf relu")
taskbar.write_text("STYLE=floating\nSEARCH=box\nPOSITION=left\n")
ok(personalize["taskbar_preferences"]()["POSITION"] == "left" and "#XfcePanelWindow.xfce4-panel" not in personalize["appearance_css"](True, "#6a3df0"),
   "barre à gauche : position relue, pas de capsule flottante dans le thème (#110)")
taskbar.write_text("STYLE=nimporte\nSEARCH=\n")
ok(personalize["taskbar_preferences"]() == {"STYLE": "classic", "SEARCH": "box", "POSITION": "bottom", "AUTOHIDE": "off", "LABELS": "off"}, "valeurs inconnues ignorées")
source = (HERE / "winlux-personalize.py").read_text()
ok('elif kind in TASKBAR_KINDS:' in source and '"taskbar-autohide":"AUTOHIDE","taskbar-labels":"LABELS"' in source
   and '("taskbar-autohide", "off"), ("taskbar-labels", "off"), ("taskbar-position", "bottom"), ("taskbar-style", "classic"), ("search", "box")' in source,
   "winlux-personalize taskbar-style / search, remis d'origine par « Rétablir »")
shipped_css = (ROOT / "integration/native/config/gtk-3.0/gtk.css").read_text()
block = shipped_css[shipped_css.index("/* Winlux panel */"):shipped_css.index("/* End Winlux panel */")]
rules = re.sub(r"/\*.*?\*/", "", block, flags=re.S)
ok(not re.search(r"#[0-9a-fA-F]{3,6}\b|rgba?\(", re.sub(r"#XfcePanelWindowWrapper|#clock-button", "", rules)) and ".xfce4-panel {" not in shipped_css,
   "gtk.css livré : la forme seule, aucune couleur (elle passerait au-dessus du thème)")

# ── 6. Compte d'avant #703 : anciennes couleurs, thème du compte ────────────
# (l'ancienne configuration de xfce4-panel n'est plus migrée : la barre de
# Winlux a ses propres réglages, #799 ; positions et styles dans test-taskbar).
config_source = (HERE / "winlux-native-config.py").read_text()
migration = {"ET": ET, "Path": Path, "os": os, "re": re}
for node in ast.parse(config_source).body:
    if isinstance(node, ast.FunctionDef) and node.name in ("drop_legacy_panel_css", "refresh_account_theme") \
            or isinstance(node, ast.Assign) and any(getattr(t, "id", "") == "LEGACY_PANEL_CSS" for t in node.targets):
        exec(compile(ast.Module([node], []), "winlux-native-config", "exec"), migration)
ok("redesign_taskbar" not in config_source and "xfce4-panel.xml" not in config_source,
   "migration : plus aucune réécriture de la configuration de xfce4-panel (#799)")
account = work / "account"
account.mkdir(parents=True)

# Anciennes couleurs de ~/.config/gtk-3.0/gtk.css retirées, thème du compte réécrit.
style = account / "gtk.css"
style.write_text("".join(line + "\n" for line in migration["LEGACY_PANEL_CSS"]) + ".perso { color: red; }\n")
ok(migration["drop_legacy_panel_css"](style) and style.read_text().strip() == ".perso { color: red; }",
   "gtk.css du compte : anciennes couleurs de barre retirées, le reste gardé")
user = work / "home-theme"
(user / ".config/gtk-3.0").mkdir(parents=True)
(user / ".config/gtk-3.0/settings.ini").write_text("[Settings]\ngtk-theme-name=Winlux-light-2\n")
(user / ".config/winlux").mkdir(parents=True)
(user / ".config/winlux/appearance.json").write_text('{"theme": "light", "accent": "#0f7b6c"}')
theme_css = user / ".local/share/themes/Winlux-light-2/gtk-3.0/gtk.css"
theme_css.parent.mkdir(parents=True)
theme_css.write_text('@import url("x");\n/* Winlux appearance */\nwindow {color: red;}\n/* End Winlux appearance */\n')
os.environ["HOME"] = str(user)
changed = migration["refresh_account_theme"](user, HERE / "winlux-personalize.py")
text = theme_css.read_text()
ok(changed and ".xfce4-panel {background-color:#f3f0f9" in text and "linear-gradient(#0f7b6c,#0f7b6c)" in text and text.startswith('@import url("x");'),
   "thème du compte réécrit avec la barre claire et son accent")
ok(not migration["refresh_account_theme"](user, HERE / "winlux-personalize.py"), "thème déjà à jour : pas réécrit")

# ── 7. Modèle livré et Paramètres ───────────────────────────────────────────
pages = (HERE / "winlux-settings-pages.py").read_text()
# Le style flottant suit l'alignement : son libellé ne promet pas le centre (#36).
ok("Flottante, au centre" not in pages and "boutons, au centre," not in pages,
   "Paramètres : le style flottant ne se dit pas « au centre »")
ok('"winlux-personalize", "taskbar-style"' in pages and '"winlux-personalize", "search"' in pages,
   "Paramètres : style et recherche de la barre dans Personnalisation")
for label in ("Classique, sur toute la largeur", "Flottante, au plus juste", "Zone de recherche", "Icône seule", "Masquée",
              "Windows + S ouvre toujours la recherche, même masquée.",
              "Flottante : la barre prend la largeur de ses boutons, coins arrondis, au centre ou à gauche selon l’alignement."):
    row = re.search(r'\n    "' + re.escape(label) + r'": \(("[^"]+"), ("[^"]+"), ("[^"]+")\)', pages)
    ok(row is not None, f"traduit en anglais, espagnol et allemand : « {label} »")

# ── 8. Menu Démarrer au-dessus de la barre (#732) ───────────────────────────
import ast as _ast
menu_source = (HERE / "winlux-start-menu.py").read_text(encoding="utf-8")
menu_tree = _ast.parse(menu_source)
helper = next(node for node in menu_tree.body if isinstance(node, _ast.FunctionDef) and node.name == "taskbar_on_left")
space = {"os": os, "Path": Path}
exec(compile(_ast.Module(body=[helper], type_ignores=[]), "winlux-start-menu.py", "exec"), space)
menu_home = Path(tempfile.mkdtemp())
preferences = menu_home / "preferences.conf"
os.environ["WINLUX_PREFERENCES"] = str(preferences)
os.environ["XDG_CONFIG_HOME"] = str(menu_home / "config")
(menu_home / "config/winlux").mkdir(parents=True)
for align, style, expected in (("left", "classic", True), ("center", "classic", False),
                               ("left", "floating", True), ("center", "floating", False)):
    preferences.write_text(f"THEME=dark\nTASKBAR_ALIGN={align}\n")
    (menu_home / "config/winlux/taskbar.conf").write_text(f"STYLE={style}\nSEARCH=box\n")
    ok(space["taskbar_on_left"]() is expected,
       f"menu Démarrer : barre {align}/{style} → {'à gauche' if expected else 'centré'}")
ok("self.menu_left = taskbar_on_left()" in menu_source and "pointer_x" not in menu_source,
   "menu Démarrer : placement selon l'alignement de la barre, plus selon le pointeur (clic ou touche Windows)")

if failures:
    print(f"{len(failures)} échec(s)")
    raise SystemExit(1)
print("OK: barre des tâches redessinée (#703)")
