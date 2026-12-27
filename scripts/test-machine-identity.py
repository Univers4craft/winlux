#!/usr/bin/env python3
"""Each installed system gets its own machine-id and drops the image's shared
snakeoil TLS pair, once (#229). The block of winlux-system-services.sh runs
against a fake root with a fake dbus-uuidgen."""
import os, subprocess, tempfile
from pathlib import Path

source = (Path(__file__).resolve().parent / "winlux-system-services.sh").read_text()
block = source[source.index("identity_marker=/var/lib/winlux/machine-identity"):source.index("chmod 755 /var/lib/dbus")]

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    for folder in ("etc/ssl/private", "etc/ssl/certs", "var/lib/dbus", "usr/bin"):
        (root / folder).mkdir(parents=True)
    image_id = "e6b8f56eae01456e97b5d6524296ccee"
    (root / "etc/machine-id").write_text(image_id + "\n")
    (root / "etc/ssl/private/ssl-cert-snakeoil.key").write_text("shared key\n")
    (root / "etc/ssl/certs/ssl-cert-snakeoil.pem").write_text("shared cert\n")
    (root / "etc/ssl/certs/1a2b3c4d.0").symlink_to("ssl-cert-snakeoil.pem")
    (root / "etc/ssl/certs/other.pem").write_text("kept\n")
    uuidgen = root / "usr/bin/dbus-uuidgen"
    uuidgen.write_text('#!/bin/sh\nfile=${1#--ensure=}\ntest -s "$file" || od -An -N16 -tx1 /dev/urandom | tr -d " \\n" > "$file"\n')
    uuidgen.chmod(0o755)
    script = block
    for path in ("/etc/", "/var/", "/usr/bin/"):
        script = script.replace(path, f"{root}{path}")

    def run():
        result = subprocess.run(["sh", "-eu", "-c", script], capture_output=True, text=True, timeout=30)
        assert result.returncode == 0, result.stderr
        return (root / "etc/machine-id").read_text().strip()

    first = run()
    assert first and first != image_id, first
    assert not (root / "etc/ssl/private/ssl-cert-snakeoil.key").exists()
    assert not (root / "etc/ssl/certs/ssl-cert-snakeoil.pem").exists()
    assert not os.path.lexists(root / "etc/ssl/certs/1a2b3c4d.0")
    assert (root / "etc/ssl/certs/other.pem").exists()
    assert (root / "var/lib/winlux/machine-identity").exists()
    assert run() == first                      # never twice
print("OK: own machine-id and no shared snakeoil key, once per system")
