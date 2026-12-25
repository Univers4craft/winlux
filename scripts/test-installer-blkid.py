#!/usr/bin/env python3
"""Installateur : UUID lus sans dépendre d'un blkid rapide (#759), page
d'erreur qui ne ressemble pas à une réussite (#760). Sans GTK ni disque."""
import os
import pathlib
import subprocess
import sys
import tempfile
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
import winlux_partitioner as wp  # noqa: E402

fails = 0


def ok(cond, msg):
    global fails
    print(("OK   " if cond else "ÉCHEC ") + msg)
    fails += 0 if cond else 1


with tempfile.TemporaryDirectory() as d:
    dev = os.path.join(d, "vda3")
    open(dev, "w").close()
    by_uuid = os.path.join(d, "by-uuid")
    by_part = os.path.join(d, "by-partuuid")
    os.makedirs(by_uuid)
    os.makedirs(by_part)
    os.symlink("../vda3", os.path.join(by_uuid, "a388579c-af11"))
    os.symlink("../vda3", os.path.join(by_part, "1234-03"))
    links = {"UUID": by_uuid, "PARTUUID": by_part}
    with mock.patch("subprocess.check_output", side_effect=AssertionError("blkid appelé")):
        ok(wp.blkid_tag(dev, "UUID", links=links) == "a388579c-af11", "UUID lu dans les liens udev, sans blkid")
        ok(wp.blkid_tag(dev, "PARTUUID", links=links) == "1234-03", "PARTUUID lu dans les liens udev")
    other = os.path.join(d, "vda2")
    open(other, "w").close()
    calls = []

    def slow_then_ok(cmd, **kw):
        calls.append(kw.get("timeout"))
        if len(calls) == 1:
            raise subprocess.TimeoutExpired(cmd, kw.get("timeout"))
        return "efgh\n"
    with mock.patch("subprocess.check_output", side_effect=slow_then_ok), \
            mock.patch("subprocess.run"):
        ok(wp.blkid_tag(other, "UUID", links=links) == "efgh", "blkid lent : un second essai au lieu d'abandonner")
    ok(calls and min(calls) >= 60, f"délai de blkid assez long après la copie ({calls})")
    with mock.patch("subprocess.check_output", side_effect=subprocess.TimeoutExpired("blkid", 1)), \
            mock.patch("subprocess.run"):
        try:
            wp.blkid_tag(other, "UUID", links=links)
            ok(False, "échec définitif signalé")
        except subprocess.TimeoutExpired:
            ok(True, "échec définitif signalé")
        ok(wp.blkid_uuid(other) == "", "blkid_uuid (fstab) rend une chaîne vide en cas d'échec")

src = (ROOT / "scripts/winlux-installer.py").read_text(encoding="utf-8")
ok("timeout=10).strip()" not in src.split("def blkid_value", 1)[1].split("\ndef ", 1)[0],
   "blkid_value ne garde plus le délai de 10 s")
err = src.split("def install_error", 1)[1].split("\ndef main", 1)[0]
ok("error-icon" in err and "success-icon" in err, "page d'erreur : icône d'erreur à la place du ✓")
ok("done_reboot_btn" in err and ".hide()" in err, "page d'erreur : pas de bouton Redémarrer")
ok("sys.stderr" in err, "page d'erreur : raison écrite dans la sortie de l'installateur")
ok(src.count('"error_subtitle":') == 6, "phrase d'erreur traduite dans les 6 langues")
sys.exit(1 if fails else 0)
