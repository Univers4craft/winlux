#!/usr/bin/python3
"""Paramètres › Comptes › Supprimer : boîte titrée, icône d’avertissement,
nom affiché comme dans la liste, bouton « Supprimer » (#867)."""
import os
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
os.environ["WINLUX_RUN_DIR"] = tempfile.mkdtemp()
os.environ["WINLUX_LANG"] = "fr"
if not os.environ.get("DISPLAY"):
    print("SKIP: test-account-remove-dialog (pas d’affichage)")
    sys.exit(0)

import gi  # noqa: E402
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402

pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="account_remove_test")
failures = []


def check(condition, message):
    print(("OK    " if condition else "ÉCHEC ") + message)
    if not condition:
        failures.append(message)


label = pages["account_label"]
check(label({"name": "bob", "fullname": "Bob Martin"}) == "Bob Martin (bob)", "nom complet et identifiant")
check(label({"name": "bob", "fullname": ""}) == "bob", "sans nom complet : l’identifiant")
check(label({"name": "bob", "fullname": "bob"}) == "bob", "nom complet identique : pas de doublon")


class Page(Gtk.Window, pages["ExtraPages"]):
    def __init__(self):
        super().__init__()
        self.actions = []

    def account_action(self, args, *rest):
        self.actions.append(args)


seen = {}


def inspect():
    for window in Gtk.Window.list_toplevels():
        if isinstance(window, Gtk.MessageDialog) and window.get_visible():
            seen["title"] = window.get_title() or ""
            seen["type"] = window.get_property("message-type")
            seen["text"] = window.get_property("text")
            buttons = [w for w in window.get_action_area().get_children() if isinstance(w, Gtk.Button)]
            seen["buttons"] = [b.get_label() for b in buttons]
            seen["destructive"] = [b.get_label() for b in buttons if b.get_style_context().has_class("destructive-action")]
            window.response(Gtk.ResponseType.CANCEL)
            return False
    return True


page = Page()
GLib.timeout_add(100, inspect)
page.remove_account({"name": "bob", "fullname": "Bob Martin", "admin": False})
check(seen.get("title") == "Supprimer le compte", "la boîte a un titre : %r" % seen.get("title"))
check(seen.get("type") == Gtk.MessageType.WARNING, "icône d’avertissement, pas l’ampoule d’information")
check(seen.get("text") == "Supprimer le compte Bob Martin (bob) ?", "le nom est celui de la liste : %r" % seen.get("text"))
check(seen.get("buttons") == ["Annuler", "Supprimer"], "boutons « Annuler » / « Supprimer » : %r" % seen.get("buttons"))
check(seen.get("destructive") == ["Supprimer"], "« Supprimer » marqué comme action destructive")
check(page.actions == [], "Annuler ne supprime rien")

print("ÉCHECS : %d" % len(failures) if failures else "Boîte de suppression de compte : OK")
sys.exit(1 if failures else 0)
