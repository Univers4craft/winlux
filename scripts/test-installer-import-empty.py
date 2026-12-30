#!/usr/bin/env python3
"""Forgejo #1320 : page « Importer depuis Windows » de l'installateur.
« Tout sélectionner » / « Tout désélectionner » n'apparaissent qu'au-dessus
d'éléments cochables : ni pendant la recherche, ni sans Windows, ni quand le
profil trouvé n'a rien à importer. Les méthodes de la page sont tirées de
la source et posées sur un objet minimal (GTK réel, sous xvfb-run)."""
import ast
import pathlib
import sys

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
source = (ROOT / "scripts/winlux-installer.py").read_text(encoding="utf-8")
tree = ast.parse(source)
installer = next(n for n in tree.body if isinstance(n, ast.ClassDef)
                 and any(isinstance(f, ast.FunctionDef) and f.name == "build_import_page" for f in n.body))
wanted = {"build_import_page", "refresh_import_page", "on_import_select"}
methods = [f for f in installer.body if isinstance(f, ast.FunctionDef) and f.name in wanted]
assert len(methods) == len(wanted), "méthodes de la page d'import introuvables"
ns = {"Gtk": Gtk, "tr": lambda key, **kw: key, "page_name": lambda key: key, "WIN_FOLDERS": [],
      "human_size": lambda n: f"{n} o"}
klass = ast.ClassDef(name="Page", bases=[], keywords=[], body=methods, decorator_list=[], type_params=[])
exec(compile(ast.fix_missing_locations(ast.Module(body=[klass], type_ignores=[])), "installer", "exec"), ns)


class Page(ns["Page"]):
    def __init__(self):
        self.pages = Gtk.Stack()
        self.config = {"disk": {}, "install_type": "full"}
        self.toggled = 0

    def on_import_toggled(self):
        self.toggled += 1


errors = []
window = Gtk.Window()
page = Page()
page.build_import_page()
window.add(page.pages)
window.show_all()


def visible():
    return page.import_sel_row.get_visible() and page.import_sel_row.get_mapped()


def pump():
    while Gtk.events_pending():
        Gtk.main_iteration_do(False)


pump()
if visible():
    errors.append("« Tout sélectionner » visible pendant la recherche")

page.win_detect_state = "done"
page.win_sources = []
page.refresh_import_page()
pump()
if visible():
    errors.append("aucun Windows : « Tout sélectionner » visible")

empty = {"part": {"disk": "sdb", "partition": "sdb3", "size": 1}, "user": "elodie",
         "data": {"wallpaper": "", "bookmarks": [], "folders": {}}}
page.win_sources = [empty]
page.import_source.append_text("elodie")
page.import_source.set_active(0)
page.refresh_import_page()
pump()
if visible():
    errors.append("profil sans rien à importer : « Tout sélectionner » visible au-dessus d'une liste vide")

full = dict(empty, data={"wallpaper": "C:/fond.jpg", "bookmarks": [], "folders": {}})
page.win_sources = [full]
page.refresh_import_page()
pump()
if not visible():
    errors.append("fond d'écran à importer : « Tout sélectionner » absent")
labels = [c.get_label() for c in page.import_sel_row.get_children() if isinstance(c, Gtk.Button) and c.get_mapped()]
if labels != ["import_select_all", "import_select_none"]:
    errors.append(f"boutons affichés : {labels}")

for e in errors:
    print("ÉCHEC :", e)
print("import depuis Windows, liste vide (#1320) :", "OK" if not errors else f"{len(errors)} erreur(s)")
sys.exit(1 if errors else 0)
