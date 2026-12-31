#!/usr/bin/env python3
"""systemctl de Winlux : options avant et après la commande (#1634).

deb-systemd-helper appelle « systemctl --root=/ preset atd.service » et
deb-systemd-invoke « systemctl --quiet --system start … » : le script
répondait « unsupported command: --root=/ ». Le test lance le script avec
ses dossiers redirigés dans un dossier temporaire.
"""
import pathlib
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
source = (ROOT / "scripts/winlux-systemctl.sh").read_text(encoding="utf-8")

with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    units = tmp / "units"
    units.mkdir()
    (units / "demo.service").write_text("[Service]\nType=oneshot\nExecStart=/bin/true\n")
    script = (source
              .replace('UNIT_DIRS="/etc/systemd/system /usr/lib/systemd/system /lib/systemd/system /run/systemd/system"',
                       f'UNIT_DIRS="{units}"')
              .replace('ENABLED_DIR="/etc/winlux/services-enabled"', f'ENABLED_DIR="{tmp}/enabled"')
              .replace('RUN_DIR="/run/winlux/services"', f'RUN_DIR="{tmp}/run"')
              .replace('LOG_DIR="/run/winlux"', f'LOG_DIR="{tmp}"'))
    assert script.count(str(tmp)) >= 4, "dossiers du script introuvables"
    shim = tmp / "systemctl"
    shim.write_text(script)

    def run(*args):
        r = subprocess.run(["sh", str(shim), *args], capture_output=True, text=True, timeout=20)
        return r.returncode, r.stdout + r.stderr

    rc, out = run("--root=/", "preset", "demo.service")
    assert rc == 0 and "unsupported" not in out, out
    rc, out = run("--root", "/", "--quiet", "enable", "demo.service")
    assert rc == 0 and (tmp / "enabled/demo.service").exists(), out
    rc, out = run("--system", "is-enabled", "demo.service")
    assert rc == 0 and out.strip() == "enabled", out
    rc, out = run("disable", "--no-reload", "demo.service")
    assert rc == 0 and not (tmp / "enabled/demo.service").exists(), out
    rc, out = run("--root=/srv/image", "enable", "demo.service")
    assert rc == 1 and "non géré" in out and not (tmp / "enabled/demo.service").exists(), out
    rc, out = run("--frobnicate")
    assert rc == 1, out
print("ok: systemctl accepte les options de deb-systemd-helper (#1634)")
