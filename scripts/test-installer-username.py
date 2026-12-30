#!/usr/bin/env python3
"""Forgejo #1321 : page Compte local de l'installateur. Le nom d'utilisateur
est proposé d'après le nom complet (« Élodie Martin » → « elodie ») tant
qu'il n'a pas été tapé à la main, et ses règles sont dites d'emblée. Sans
GTK : fonctions tirées de la source, champs remplacés par des témoins."""
import ast
import pathlib
import re
import sys
import unicodedata

ROOT = pathlib.Path(__file__).resolve().parent.parent
source = (ROOT / "scripts/winlux-installer.py").read_text(encoding="utf-8")
tree = ast.parse(source)
errors = []

top = [n for n in tree.body if (isinstance(n, ast.FunctionDef) and n.name == "suggest_username")
       or (isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == "RESERVED_USERNAMES")]
klass = next(n for n in tree.body if isinstance(n, ast.ClassDef)
             and any(isinstance(f, ast.FunctionDef) and f.name == "on_account_changed" for f in n.body))
method = next(f for f in klass.body if isinstance(f, ast.FunctionDef) and f.name == "on_account_changed")
ns = {"re": re, "unicodedata": unicodedata, "tr": lambda key, **kw: key}
page = ast.ClassDef(name="Page", bases=[], keywords=[], body=[method], decorator_list=[], type_params=[])
exec(compile(ast.fix_missing_locations(ast.Module(body=top + [page], type_ignores=[])), "installer", "exec"), ns)
suggest = ns["suggest_username"]

for full, expected in (("Élodie Martin", "elodie"), ("  lucas  ", "lucas"), ("François-Xavier Dupont", "francois-xavier"),
                       ("Jürgen Groß", "jurgen"), ("Œdipe", "oedipe"), ("3 Mousquetaires", "mousquetaires"),
                       ("李 小龙", ""), ("Root", ""), ("", "")):
    got = suggest(full)
    if got != expected:
        errors.append(f"suggestion pour {full!r} : {got!r}, attendu {expected!r}")
    if got and not re.match(r"^[a-z_][a-z0-9_-]*$", got):
        errors.append(f"suggestion {got!r} refusée par la règle de l'installateur")


class Entry:
    def __init__(self, page, key, text=""):
        self.page, self.key, self.text = page, key, text

    def get_text(self):
        return self.text

    def set_text(self, text):
        self.text = text
        self.page.on_account_changed(self, self.key)


class Label:
    def set_text(self, text):
        self.text = text


class Page(ns["Page"]):
    def __init__(self):
        self.config = {}
        self.account_error = Label()
        self.account_entries = {}

    def validate_step(self):
        pass


p = Page()
full = p.account_entries["fullname"] = Entry(p, "fullname")
user = p.account_entries["username"] = Entry(p, "username")
for text in ("É", "Élo", "Élodie Martin"):
    full.set_text(text)
if user.get_text() != "elodie" or p.config.get("username") != "elodie":
    errors.append(f"nom tapé lettre à lettre : utilisateur {user.get_text()!r}, config {p.config.get('username')!r}")
user.set_text("emartin")
full.set_text("Élodie Martin-Durand")
if user.get_text() != "emartin":
    errors.append(f"nom d'utilisateur tapé à la main remplacé : {user.get_text()!r}")
user.set_text("")
full.set_text("Lucas Petit")
if user.get_text() != "lucas":
    errors.append(f"champ vidé : nouvelle suggestion attendue, {user.get_text()!r}")

translations = next(n for n in tree.body if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == "TRANSLATIONS")
for lang, strings in ast.literal_eval(translations.value).items():
    if not strings.get("username_hint"):
        errors.append(f"{lang} : « username_hint » manquant")
start = source.index("    def build_account_page(self):")
if 'tr("username_hint")' not in source[start:source.index("\n    def ", start + 10)]:
    errors.append("les règles du nom d'utilisateur ne sont pas affichées sur la page")

for e in errors:
    print("ÉCHEC :", e)
print("nom d'utilisateur proposé (#1321) :", "OK" if not errors else f"{len(errors)} erreur(s)")
sys.exit(1 if errors else 0)
