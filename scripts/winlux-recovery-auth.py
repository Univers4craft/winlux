#!/usr/bin/python3
"""winlux-recovery-auth : mot de passe administrateur pour le menu de secours.

Le menu de secours (winlux-recovery.sh, entrée « Winlux secours » du menu de
démarrage) tourne en root sans session. Son terminal et « Réinitialiser ce
PC » donnent tout l'ordinateur : ils demandent d'abord le nom et le mot de
passe d'un compte administrateur de cet ordinateur (#235).

    winlux-recovery-auth admins          les comptes acceptés, un par ligne
    winlux-recovery-auth check COMPTE    mot de passe lu sur l'entrée standard ;
                                         code 0 s'il est bon, 1 sinon

Accepté : un membre des groupes sudo, wheel ou admin dont l'empreinte de
/etc/shadow correspond, ou dont le mot de passe est vraiment vide. root
n'est accepté que s'il n'y a aucun administrateur personnel. Un compte
verrouillé (« ! », « * ») ne passe jamais.

WINLUX_RECOVERY_ROOT change la racine lue (tests).
"""
import ctypes
import ctypes.util
import hmac
import os
import sys
import time
from pathlib import Path

ROOT = Path(os.environ.get("WINLUX_RECOVERY_ROOT", "/"))
ADMIN_GROUPS = ("sudo", "wheel", "admin")


def lines(name):
    try:
        return (ROOT / name).read_text(errors="replace").splitlines()
    except OSError:
        return []


def admins():
    names = []
    for line in lines("etc/group"):
        parts = line.split(":")
        if len(parts) >= 4 and parts[0] in ADMIN_GROUPS:
            names += [m for m in parts[3].split(",") if m and m not in names and m != "root"]
    return names or ["root"]


def stored_hash(user):
    for line in lines("etc/shadow"):
        parts = line.split(":")
        if len(parts) >= 2 and parts[0] == user:
            return parts[1]
    return None


def crypt(password, setting):
    library = ctypes.CDLL(ctypes.util.find_library("crypt") or "libcrypt.so.1")
    library.crypt.restype = ctypes.c_char_p
    library.crypt.argtypes = (ctypes.c_char_p, ctypes.c_char_p)
    result = library.crypt(password.encode(), setting.encode())
    return result.decode() if result else ""


def check(user, password):
    if user not in admins():
        return False
    stored = stored_hash(user)
    if stored is None:
        return False
    if stored == "":
        return password == ""
    if not stored.startswith("$"):
        return False
    try:
        return hmac.compare_digest(crypt(password, stored), stored)
    except OSError:
        return False


def main(argv):
    if argv[1:] == ["admins"]:
        print("\n".join(admins()))
        return 0
    if len(argv) == 3 and argv[1] == "check":
        password = sys.stdin.readline().rstrip("\n")
        if check(argv[2], password):
            return 0
        time.sleep(float(os.environ.get("WINLUX_RECOVERY_DELAY", "2")))
        return 1
    print(__doc__.strip(), file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
