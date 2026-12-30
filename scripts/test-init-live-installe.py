#!/usr/bin/env python3
"""Session live après une installation réussie : l'init redémarre seule (#1637).

Le média retiré, le bureau et l'installateur plantent avant d'envoyer le
signal de « Redémarrer maintenant », et l'init restait dans failure_stop,
machine figée sur le logo. Le test exécute failure_stop de l'init
(scripts/build-live-iso.sh) avec un safe_power factice :
- session live + marque de l'installateur : redémarrage ;
- sans marque, sur un système installé, ou marque en lien symbolique :
  le message habituel, pas de redémarrage.
Il vérifie aussi mark_install_done de l'installateur : fichier créé en
root seulement, jamais à travers un lien.
"""
import os
import pathlib
import re
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
source = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
init = re.search(r'^cat >"\$stage/init" <<.INIT.\n(.*?)^INIT$', source, re.S | re.M).group(1)
function = re.search(r"^failure_stop\(\) \{\n.*?^\}\n", init, re.S | re.M)
assert function, "failure_stop introuvable dans l'init"
function = function.group(0)


def run(live, mark):
    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        cmdline = tmp / "cmdline"
        cmdline.write_text("quiet winlux.interactive=1\n")
        done = tmp / "install-done"
        if mark == "file":
            done.write_text("")
        elif mark == "link":
            (tmp / "ailleurs").write_text("")
            done.symlink_to(tmp / "ailleurs")
        body = (function.replace("/proc/cmdline", str(cmdline))
                .replace("/run/winlux-init/install-done", str(done))
                .replace("/bin/busybox grep", "grep")
                .replace("/bin/busybox sleep 3600", "sleep 0.2")
                .replace("/usr/bin/winlux-rescue-screen", str(tmp / "absent")))
        script = ("power_live=1\n" if live else "") + \
            'safe_power() { echo "SAFE $1"; exit 0; }\n' + body + "\nfailure_stop\n"
        try:
            out = subprocess.run(["sh", "-c", script], capture_output=True, text=True, timeout=2).stdout
        except subprocess.TimeoutExpired as e:
            out = (e.stdout or b"").decode() if isinstance(e.stdout, bytes) else (e.stdout or "")
        return out


out = run(True, "file")
assert "SAFE reboot" in out and "redémarrage" in out, out
for live, mark in ((True, None), (False, "file"), (True, "link")):
    out = run(live, mark)
    assert "SAFE" not in out, (live, mark, out)
    assert "ne peut pas continuer" in out, (live, mark, out)

# mark_install_done : extraite de l'installateur (sans GTK).
installer = (ROOT / "scripts/winlux-installer.py").read_text(encoding="utf-8")
code = re.search(r"^def mark_install_done\(.*?(?=^\S)", installer, re.S | re.M).group(0)
names = {"os": os, "INSTALL_DONE_MARK": "/run/winlux-init/install-done"}
exec(code, names)
mark_install_done = names["mark_install_done"]
with tempfile.TemporaryDirectory() as tmp:
    target = os.path.join(tmp, "install-done")
    real = os.geteuid
    try:
        os.geteuid = lambda: 1000
        assert not mark_install_done(target) and not os.path.exists(target)
        os.geteuid = lambda: 0
        assert not mark_install_done(os.path.join(tmp, "absent", "install-done"))
        assert mark_install_done(target) and os.path.isfile(target)
        assert oct(os.stat(target).st_mode & 0o777) == oct(0o600 & ~os.umask(os.umask(0)))
        os.remove(target)
        victim = os.path.join(tmp, "victime")
        pathlib.Path(victim).write_text("garder")
        os.symlink(victim, target)
        assert not mark_install_done(target)
        assert pathlib.Path(victim).read_text() == "garder"
    finally:
        os.geteuid = real
print("ok: init live redémarre après une installation réussie (#1637)")
