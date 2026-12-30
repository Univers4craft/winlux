#!/usr/bin/python3
"""#92 : un programme sans icône reçoit l'icône générique de programme.

window_icon_file() est tiré de winlux-applications.py : un .exe sans
ressource d'icône, sans lanceur et hors des applications intégrées reçoit
application-x-executable du thème, et non plus rien (la barre des tâches
montrait alors une autre icône, celle du dossier de l'Explorateur). Une
application intégrée garde la sienne."""
import ast
import os
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
source = (HERE / "winlux-applications.py").read_text(encoding="utf-8")
wanted = {"window_icon_file", "theme_icon"}
tree = ast.parse(source).body
nodes = [item for item in tree if isinstance(item, ast.FunctionDef) and item.name in wanted]
constants = [item for item in tree if isinstance(item, ast.Assign)
             and any(isinstance(t, ast.Name) and t.id in ("GENERIC_PROGRAM_ICON", "BUILTIN_ICONS", "SHELL_APP_ICONS")
                     for t in item.targets)]
problems = []
if {node.name for node in nodes} != wanted:
    print("ÉCHEC : fonctions absentes", wanted - {node.name for node in nodes})
    sys.exit(1)

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    icons = root / "icons"
    generic = icons / "Winlux/scalable/mimetypes/application-x-executable.svg"
    calc = icons / "Winlux/scalable/apps/accessories-calculator.svg"
    for path in (generic, calc):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("<svg/>")
    tests = root / "tests"
    tests.mkdir()
    environ = root / "environ"
    environ.write_bytes(b"PATH=/usr/bin\0")
    scope = {
        "Path": Path, "os": os, "ICON_ROOT": icons,
        "BUILTIN_DIRS": (tests,), "icon_theme": lambda: "Winlux-Sombre",
        "icon_for": lambda target, identity: "application-x-executable",
        "launcher_icon": lambda target: None,
        "hashlib": __import__("hashlib"),
    }
    exec(compile(ast.Module(body=constants + nodes, type_ignores=[]), "winlux-applications.py", "exec"), scope)
    window_icon_file = scope["window_icon_file"]
    real_read = Path.read_bytes
    Path.read_bytes = lambda self: real_read(environ) if str(self).endswith("/environ") else real_read(self)
    try:
        got = window_icon_file("1", tests / "dlg32.exe", False, {})
        if got != str(generic):
            problems.append(f"programme sans icône : {got} au lieu de l'icône générique")
        got = window_icon_file("1", tests / "calc.exe", False, {})
        if got != str(calc):
            problems.append(f"calc.exe intégré : {got} au lieu de sa propre icône")
        got = window_icon_file("1", root / "jeu.exe", False, {})
        if got != str(generic):
            problems.append(f"programme hors des dossiers intégrés : {got}")
    finally:
        Path.read_bytes = real_read

for problem in problems:
    print("ÉCHEC :", problem)
if problems:
    sys.exit(1)
print("Programme sans icône : icône générique de programme dans la barre et le titre (#92).")
