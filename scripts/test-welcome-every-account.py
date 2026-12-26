#!/usr/bin/python3
"""Bienvenue s'ouvre à la première ouverture de chaque compte, y compris un
compte ouvert par « Changer d'utilisateur » (session non principale, #875)."""
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
failures = []


def check(condition, message):
    print(("OK    " if condition else "ÉCHEC ") + message)
    if not condition:
        failures.append(message)


def conditions(text, needle):
    """Conditions des « if » ouverts autour de la première ligne qui contient needle."""
    stack = []
    for line in text.splitlines():
        code = line.split("#", 1)[0].strip() if not line.lstrip().startswith("#") else ""
        if needle in line and not line.lstrip().startswith("#"):
            return stack
        if re.match(r"^(if|elif) .*; then$", code) and not code.startswith("elif"):
            stack.append(code)
        elif re.match(r"^if .*; then .*\bfi$", code):
            pass
        elif re.match(r"^fi\b", code):
            if stack: stack.pop()
    return None


text = (HERE / "winlux-user-session.sh").read_text(encoding="utf-8")
found = conditions(text, "exec /usr/bin/winlux-welcome")
check(found is not None, "winlux-user-session lance Bienvenue")
check(found is not None and not any("primary" in c for c in found),
      "Bienvenue n'est pas réservée à la session principale : %r" % found)
check(found is not None and any("welcome-complete" in c for c in found),
      "Bienvenue reste liée à l'état du compte (welcome-complete)")
check(found is not None and any("WINLUX_NO_WELCOME" in c for c in found), "WINLUX_NO_WELCOME la coupe toujours")
welcome = (HERE / "winlux-welcome.py").read_text(encoding="utf-8")
check('Path.home() / ".config/winlux/welcome-complete"' in welcome,
      "l'état « vue » est dans le dossier du compte, pas commun à tous")

print("ÉCHECS : %d" % len(failures) if failures else "Bienvenue pour chaque compte : OK")
sys.exit(1 if failures else 0)
