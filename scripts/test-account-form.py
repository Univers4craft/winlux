#!/usr/bin/python3
"""Paramètres › Comptes › Ajouter un compte : l’erreur nomme le champ et dit
ce qui ne va pas, sans répéter l’aide ni déplacer Valider (#866)."""
import os
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
os.environ["WINLUX_RUN_DIR"] = tempfile.mkdtemp()
os.environ["WINLUX_LANG"] = "fr"
if not os.environ.get("DISPLAY"):
    print("SKIP: test-account-form (pas d’affichage)")
    sys.exit(0)

pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="account_form_test")
problem = pages["account_form_problem"]
failures = []


def check(condition, message):
    print(("OK    " if condition else "ÉCHEC ") + message)
    if not condition:
        failures.append(message)


HINT = "Lettres minuscules, chiffres, - et _ (32 au plus), en commençant par une lettre."
base = {"name": "bob", "fullname": "", "password": "x", "confirm": "x", "admin": False}

check(problem(base, {"testeur"}) is None, "nom et mots de passe valables : aucun défaut")
field, text = problem(dict(base, name="Bob"), {"testeur"})
check(field == "name", "« Bob » : le défaut porte sur le nom du compte")
check("majuscules" in text and "« bob »" in text, "« Bob » : le message parle des majuscules et propose « bob » : " + text)
check(text != HINT, "le message n’est plus l’aide répétée")
field, text = problem(dict(base, name="1bob"), set())
check(field == "name" and text.startswith("Nom du compte : "), "« 1bob » : message qui nomme le champ : " + text)
field, text = problem(dict(base, name=""), set())
check(field == "name" and "entrez un nom" in text, "nom vide : on demande un nom")
field, text = problem(dict(base, name="testeur"), {"testeur"})
check(field == "name" and "« testeur » existe déjà" in text, "nom déjà pris : il est cité")
field, text = problem(dict(base, name="Testeur"), {"testeur"})
check("convient" not in text, "« Testeur » : pas de suggestion d’un nom déjà pris")
field, text = problem(dict(base, confirm="y"), set())
check(field == "confirm" and text.startswith("Confirmer le mot de passe : "), "mots de passe différents : défaut sur la confirmation")
check(problem({"password": "a", "confirm": "a"}, set(), name_field=False) is None, "changement de mot de passe : pas de nom à valider")

source = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
start = source.index("    def account_dialog(")
body = source[start:source.index("    def add_account(", start)]
check("set_size_request" in body, "place réservée pour le message : Valider ne bouge pas")
check("account_form_problem(" in body and 'add_class("error")' in body and "grab_focus()" in body,
      "le champ fautif est mis en évidence et reprend le focus")
check(HINT not in body.split("if name_field:", 1)[1].split("dialog.show_all()", 1)[1],
      "l’aide n’est plus recopiée comme message d’erreur")

print("ÉCHECS : %d" % len(failures) if failures else "Formulaire de compte : OK")
sys.exit(1 if failures else 0)
