#!/usr/bin/python3
"""Écran verrouillé : jamais le compte du navigateur isolé (#1307).

Banc matériel simulé du 23 décembre 2026 : en session Live (root), l'écran
de verrouillage affiché avant la veille saluait « Winlux browser », le compte
interne winlux-web (UID 1001, shell /bin/sh), premier compte ≥ 1000 de
/etc/passwd. On vérifie que session_account() saute les comptes internes,
en Live comme sur un système installé où winlux-web précède la personne.
"""
import os
from pathlib import Path
import runpy
import shutil
import sys
import tempfile

HERE = Path(__file__).resolve().parent
tmp = Path(tempfile.mkdtemp(prefix="winlux-lock-service-"))
failures = 0


def ok(condition, label):
    global failures
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures += 1


try:
    os.environ["WINLUX_LOCK_ROOT"] = str(tmp)
    os.environ.pop("WINLUX_SESSION_USER", None)
    (tmp / "etc").mkdir(parents=True)
    lock = runpy.run_path(str(HERE / "winlux-lock.py"), run_name="lock_service")
    me = os.geteuid()
    uid = lambda n: n if n != me else n + 50  # jamais l'UID du test lui-même
    web = f"winlux-web:!:{uid(1001)}:{uid(1001)}:Winlux browser:/home/winlux-web:/bin/sh\n"
    saver = f"winlux-saver:x:{uid(1002)}:{uid(1002)}:Winlux screensaver:/home/winlux-saver:/bin/sh\n"
    passwd = tmp / "etc/passwd"
    passwd.write_text("root:x:0:0:root:/root:/bin/bash\n" + web + saver)
    ok(lock["session_account"]() == "root", "Live : root, pas « Winlux browser »")
    passwd.write_text("root:x:0:0:root:/root:/bin/bash\n" + web + saver
                      + f"anne:x:{uid(1003)}:{uid(1003)}:Anne:/home/anne:/bin/bash\n")
    ok(lock["session_account"]() == "anne", "installé : la personne, même après winlux-web dans /etc/passwd")
finally:
    shutil.rmtree(tmp, ignore_errors=True)
sys.exit(1 if failures else 0)
