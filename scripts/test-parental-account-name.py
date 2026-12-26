#!/usr/bin/python3
"""Contrôle parental : la page « Gérer » nomme le compte qu'elle règle (#890).

Test VM du 21 décembre 2026 : avec Bob, Carole et Dave surveillés, « Gérer »
ouvrait temps d'écran, applications et sites sans dire de qui. Ici, sous
Xvfb avec le vrai GTK : liste des comptes, puis « Gérer » de chacun ; la
page affiche « Nom complet (identifiant) », ou l'identifiant seul.
Sans root : réponses du service simulées.
"""
import importlib.util
from importlib.machinery import SourceFileLoader
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
work = Path(tempfile.mkdtemp(prefix="winlux-parental-nom."))
os.environ["WINLUX_PARENTAL_ROOT"] = str(work)
os.environ["WINLUX_LANG"] = "fr"
os.environ["NO_AT_BRIDGE"] = "1"
failures = 0


def check(cond, label):
    global failures
    print(("OK   " if cond else "ÉCHEC ") + label, flush=True)
    if not cond:
        failures += 1


try:
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import GLib, Gtk
except (ImportError, ValueError) as error:
    print(f"ÉCHEC prérequis manquant : PyGObject et GTK 3 (python3-gi, gir1.2-gtk-3.0) : {error}")
    sys.exit(1)
if not Gtk.init_check(sys.argv)[0]:
    print("ÉCHEC prérequis manquant : affichage X (lancer sous xvfb-run)")
    sys.exit(1)

loader = SourceFileLoader("winlux_parental", str(HERE / "winlux-parental.py"))
spec = importlib.util.spec_from_loader("winlux_parental", loader)
parental = importlib.util.module_from_spec(spec)
loader.exec_module(parental)

ACCOUNTS = [
    {"name": "testeur", "fullname": "Testeur", "admin": True, "enabled": False, "configured": False},
    {"name": "bob", "fullname": "Bob Martin", "admin": False, "enabled": True, "configured": True, "today": {"used": 0}},
    {"name": "dave", "fullname": "Dave Roux", "admin": False, "enabled": True, "configured": True, "today": {"used": 600}},
    {"name": "eve", "fullname": "", "admin": False, "enabled": True, "configured": True, "today": {"used": 0}},
]


class Panel(parental.ParentalPanel):
    """Le vrai panneau ; le service répond tout de suite, les sections du
    détail (testées ailleurs) ne sont pas construites."""

    def __init__(self):
        self.Gtk, self.GLib = Gtk, GLib
        self.box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        self.user = self.cfg = None
        self.me = "testeur"

    def background(self, args, after, stdin=None):
        if args[0] == "list":
            after({"ok": True, "accounts": ACCOUNTS})
        elif args[0] == "get":
            after({"ok": True, "config": {}})
        elif args[0] == "report":
            after({"today": {}})

    def time_section(self, today):
        pass

    def apps_section(self, report):
        pass

    def web_section(self):
        pass

    def activity_section(self, report):
        pass


def find(widget, name):
    if widget.get_name() == name:
        return widget
    for child in widget.get_children() if isinstance(widget, Gtk.Container) else ():
        found = find(child, name)
        if found is not None:
            return found
    return None


panel = Panel()
window = Gtk.Window()
window.add(panel.box)
for name, expected in (("bob", "Bob Martin (bob)"), ("dave", "Dave Roux (dave)"), ("eve", "eve")):
    panel.load_accounts()
    window.show_all()
    manage = find(panel.box, f"parental-manage-{name}")
    check(manage is not None, f"liste : bouton « Gérer » de {name}")
    if manage is None:
        continue
    manage.clicked()
    while Gtk.events_pending():
        Gtk.main_iteration()
    heading = find(panel.box, "parental-account")
    shown = heading.get_text() if heading is not None and heading.get_mapped() else None
    check(shown == expected, f"« Gérer » de {name} : la page affiche « {expected} » ({shown!r})")
    back = find(panel.box, "parental-back")
    check(back is not None and heading is not None and
          panel.box.get_children().index(heading) == panel.box.get_children().index(back) + 1,
          f"{name} : le nom suit « ‹ Tous les comptes »")

if failures:
    print(f"ÉCHEC : {failures} vérification(s)")
    sys.exit(1)
print("OK : contrôle parental, la page « Gérer » nomme le compte")
