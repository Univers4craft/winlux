#!/usr/bin/python3
"""Paramètres › Système › Notifications (#812).

1. La page 43 existe, rangée dans Système juste après Son, trouvée par
   « notif » dans les Paramètres et dans Démarrer, ouverte par
   « winlux-settings notifications ».
2. Le service de notifications suit les réglages : tout couper (rien gardé),
   une application coupée (rien gardé), bulles ou son coupés pour une
   application, Ne pas déranger (gardé, ni bulle ni son).

    python3 -B scripts/test-notification-reglages.py
"""
import json
import os
import re
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
problems = []


def check(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label, flush=True)
    if not condition: problems.append(label)


home = Path(tempfile.mkdtemp(prefix="notification-reglages-"))
os.environ.update(HOME=str(home), XDG_CONFIG_HOME=str(home / "config"), XDG_STATE_HOME=str(home / "state"),
                  WINLUX_LANG="fr", NO_AT_BRIDGE="1")
os.environ.pop("DISPLAY", None)

# ── 1. Page et recherche ──
settings = (HERE / "winlux-settings.py").read_text(encoding="utf-8")
pages = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
start = (HERE / "winlux-start-menu.py").read_text(encoding="utf-8")
# Pages comptées dans la liste PAGES : les pages ajoutées ensuite (Stockage,
# 44) viennent après sans changer les numéros.
page_list = re.findall(r'_t\("([^"]+)"\)', settings.split("PAGES = [", 1)[1].split("]", 1)[0])
check(page_list[42:44] == ["Contrôle parental", "Notifications"], "page 43 « Notifications » (numéros inchangés)")
check('[8, 16, 43, 23,' in settings, "Système : Écran, Son, Notifications, Alimentation (ordre de Windows 11)")
check('"notifications": 43' in settings, "winlux-settings notifications ouvre la page")
check('PAGE_NOTIFICATIONS: "page_notifications"' in pages and "def page_notifications(self)" in pages,
      "page construite par les Paramètres natifs")
check('(43, "Notifications",' in start, "Démarrer trouve la page des notifications")
for lang, word in (("en", "Notifications"), ("es", "Notificaciones"), ("de", "Benachrichtigungen")):
    check(f"'Notifications': ('Notifications', 'Notificaciones', 'Benachrichtigungen')" in settings, f"titre traduit ({lang} : {word})")

# ── 2. Service de notifications ──
service = runpy.run_path(str(HERE / "winlux-notifications.py"), run_name="test_812")
policy = service["app_policy"]
config = home / "config/winlux"
config.mkdir(parents=True)
check(policy("Essai") == (True, True, True), "par défaut : gardée, bulle et son")
(config / "notifications-apps.json").write_text(json.dumps({
    "Muette": {"sound": False}, "Discrète": {"banner": False}, "Coupée": {"show": False}}), encoding="utf-8")
check(policy("Muette") == (True, True, False), "application sans son : bulle seulement")
check(policy("Discrète") == (True, False, False), "application sans bulle : gardée dans le centre seulement")
check(policy("Coupée") == (False, False, False), "application coupée : rien")
check(policy("Autre") == (True, True, True), "les autres applications ne changent pas")
(config / "do-not-disturb").touch()
check(policy("Autre") == (True, False, False), "Ne pas déranger : gardée, ni bulle ni son")
(config / "notifications-off").touch()
check(policy("Autre") == (False, False, False), "notifications coupées : rien n'est gardé")
(config / "notifications-apps.json").write_text("{abîmé", encoding="utf-8")
(config / "notifications-off").unlink()
(config / "do-not-disturb").unlink()
check(policy("Essai") == (True, True, True), "réglages illisibles : comportement par défaut")
check("keep, banner, sound = app_policy(app[:256])" in (HERE / "winlux-notifications.py").read_text(),
      "Notify applique ces réglages")

sys.exit(1 if problems else 0)
