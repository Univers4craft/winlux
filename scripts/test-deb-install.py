#!/usr/bin/env python3
"""#394 : un .deb téléchargé s'ouvre au double-clic dans winlux-deb-install, qui
montre ce qui sera installé, refuse par défaut et passe par le relais root
(Contrôle de compte d'utilisateur), jamais par sudo."""
import os
import runpy
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
failures = []


def check(cond, message):
    if not cond:
        failures.append(message)


os.environ["WINLUX_LANG"] = "fr"
tool = runpy.run_path(str(HERE / "winlux-deb-install.py"), run_name="deb_install_test")
relay = runpy.run_path(str(HERE / "winlux-root.py"), run_name="deb_install_relay_test")

# Champs de contrôle, description longue comprise.
fields = tool["parse_fields"]("Package: demo\nVersion: 1.0\nDescription: Court\n Ligne deux\nInstalled-Size: 2048\n")
check(fields and fields["Package"] == "demo" and fields["Description"] == "Court\nLigne deux", "lecture des champs")
check(tool["parse_fields"]("Version: 1\n") is None, "un paquet sans nom doit être illisible")

# Simulation d'apt : paquets ajoutés et retirés.
added, removed = tool["parse_simulation"]("NOTE: This is only a simulation!\nInst libx (1 Ubuntu:26.04)\n"
                                           "Inst demo (1.0 local-deb)\nRemv oldpkg [2]\nConf demo (1.0)\n")
check(added == ["libx", "demo"] and removed == ["oldpkg"], f"simulation mal lue : {added} {removed}")

# Chemin d'administration : relais root si présent, sinon pkexec ; jamais sudo.
with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    bindir = tmp / "bin"
    bindir.mkdir()
    for name in ("winlux-root", "pkexec", "sudo"):
        (bindir / name).write_text("#!/bin/sh\nexit 0\n")
        (bindir / name).chmod(0o755)
    sock = tmp / "root.sock"
    sock.write_text("")
    old_path, old_sock = os.environ.get("PATH", ""), os.environ.get("WINLUX_ROOT_SOCKET")
    os.environ["PATH"] = str(bindir)
    os.environ["WINLUX_ROOT_SOCKET"] = str(sock)
    deb = tmp / "Téléchargements" / "mon paquet.deb"
    cmd = tool["install_command"](deb)
    if os.geteuid() != 0:
        check(cmd[:2] == ["winlux-root", "exec"], f"le relais root doit être utilisé : {cmd}")
        check(relay["exec_level"](cmd[2:]) == "admin",
              "le relais root refuserait la commande ou ne demanderait pas d'administrateur")
        sock.unlink()
        cmd = tool["install_command"](deb)
        check(cmd[0] == "pkexec", f"sans relais, pkexec : {cmd}")
        check("sudo" not in " ".join(cmd), "jamais de sudo")
    os.environ["PATH"] = old_path
    if old_sock is None:
        os.environ.pop("WINLUX_ROOT_SOCKET", None)
    else:
        os.environ["WINLUX_ROOT_SOCKET"] = old_sock

# Paquets réels construits ici : un pour l'architecture de la machine, un pour
# une autre architecture (refusé sans proposer d'installer).
if shutil.which("dpkg-deb") and shutil.which("apt-get"):
    native = subprocess.run(["dpkg", "--print-architecture"], capture_output=True, text=True).stdout.strip()
    with tempfile.TemporaryDirectory() as tmp:
        def build(arch, name):
            src = Path(tmp) / name
            (src / "DEBIAN").mkdir(parents=True)
            (src / "DEBIAN/control").write_text(
                f"Package: {name}\nVersion: 1.2\nArchitecture: {arch}\nMaintainer: Test <t@example.invalid>\n"
                "Installed-Size: 12\nDescription: Paquet de test\n Deuxième ligne.\n")
            out = Path(tmp) / f"{name}.deb"
            subprocess.run(["dpkg-deb", "--build", "--root-owner-group", str(src), str(out)],
                           check=True, capture_output=True)
            return out
        info = tool["plan"](build(native, "winlux-test-deb-local"))
        check(info["fields"]["Version"] == "1.2", "version du paquet")
        check(info["refusal"] is None or "dépendances" in info["refusal"], f"refus inattendu : {info['refusal']}")
        check(info["removed"] == [], "aucun paquet ne doit être retiré")
        foreign = "s390x" if native != "s390x" else "amd64"
        info = tool["plan"](build(foreign, "winlux-test-deb-foreign"))
        check(info["refusal"] and foreign in info["refusal"], "autre architecture : refus attendu")
        bad = Path(tmp) / "faux.deb"
        bad.write_text("pas un paquet")
        check(tool["plan"](bad)["refusal"], "un faux .deb doit être refusé")

# Refus par défaut : bouton par défaut et focus sur « Ne pas installer ».
source = (HERE / "winlux-deb-install.py").read_text()
check("win.set_default(refuse)" in source and "refuse.grab_focus()" in source,
      "« Ne pas installer » doit être le bouton par défaut")
check("sudo\"" not in source and "\"sudo" not in source, "le script ne doit jamais appeler sudo")

# Lanceur : types MIME des .deb, caché du menu, installé dans l'image.
desktop = (ROOT / "integration/native/applications/winlux-deb-install.desktop").read_text()
check("MimeType=application/vnd.debian.binary-package;application/x-deb;" in desktop, "types MIME du .deb")
check("NoDisplay=true" in desktop and "Exec=/usr/bin/winlux-deb-install %f" in desktop, "lanceur")
check(" winlux-deb-install " in (HERE / "stage-desktop-components.sh").read_text(), "script non installé dans l'image")
check(runpy.run_path(str(HERE / "stage-apt-root.py"), run_name="winlux_test")["winlux_path"](
    "usr/bin/winlux-deb-install"), "script absent du paquet de mise à jour")

if failures:
    print("ÉCHEC test-deb-install :\n  " + "\n  ".join(failures))
    sys.exit(1)
print("OK test-deb-install : fenêtre de confirmation des .deb téléchargés (#394)")
