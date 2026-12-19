#!/usr/bin/python3
"""Startup sound (#605): "Éveil" on by default, Settings switch, never audible here.

pw-play, paplay and pactl are stubs in a temporary PATH that only record their
arguments: this test never sends anything to a real sound card.
"""
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOL = HERE / "winlux-startup-sound.py"
ASSETS = HERE.parent / "assets/sounds/startup"
NAMES = ["eveil"]

assert sorted(p.stem for p in ASSETS.glob("*.ogg")) == NAMES, list(ASSETS.glob("*"))
for path in ASSETS.glob("*.ogg"):
    data = path.read_bytes()
    assert data[:4] == b"OggS" and b"vorbis" in data[:64] and 20_000 < len(data) < 200_000, path

with tempfile.TemporaryDirectory() as folder:
    tmp = Path(folder)
    bin_dir, log = tmp / "bin", tmp / "played.log"
    bin_dir.mkdir()
    for name in ("pw-play", "paplay", "pactl"):
        stub = bin_dir / name
        stub.write_text(f"#!/bin/sh\necho \"{name} $*\" >> '{log}'\nexit 0\n")
        stub.chmod(0o755)
    sounds = tmp / "sons"
    (sounds / "startup").mkdir(parents=True)
    for name in NAMES:
        (sounds / "startup" / f"{name}.ogg").write_bytes((ASSETS / f"{name}.ogg").read_bytes())
    env = {**os.environ, "PATH": f"{bin_dir}:/usr/bin:/bin", "HOME": str(tmp),
           "XDG_CONFIG_HOME": str(tmp / "config"), "WINLUX_SOUNDS_DIR": str(sounds)}
    eveil = f"pw-play {sounds}/startup/eveil.ogg"

    def tool(*args, code=0):
        result = subprocess.run([sys.executable, str(TOOL), *args], env=env, capture_output=True, text=True, timeout=30)
        assert result.returncode == code, (args, result)
        return dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)

    def played():
        time.sleep(0.3)
        lines = [line for line in log.read_text().splitlines() if not line.startswith("pactl")] if log.exists() else []
        log.unlink(missing_ok=True)
        return lines

    # On by default: "Éveil" is played once at sign-in, with pw-play.
    assert tool("status") == {"enabled": "1", "sound": "eveil", "sounds": "eveil"}, tool("status")
    tool("play")
    assert played() == [eveil]

    # System sounds off: the startup sound stays silent too.
    (tmp / "config/winlux/system-sounds-off").parent.mkdir(parents=True, exist_ok=True)
    (tmp / "config/winlux/system-sounds-off").write_text("")
    tool("play")
    assert played() == []
    (tmp / "config/winlux/system-sounds-off").unlink()

    # Turned off in Settings: silent, and the choice is kept.
    tool("set", "off")
    assert tool("status") == {"enabled": "0", "sound": "eveil", "sounds": "eveil"}
    tool("play")
    assert played() == []

    # "Listen" in Settings plays it even when the switch is off.
    tool("preview", "eveil")
    assert played() == [eveil]

    # Turned on again; unknown names are refused, a removed sound falls back.
    tool("set", "on")
    tool("play")
    assert played() == [eveil]
    tool("set", "on", "nope", code=2)
    tool("preview", "nope", code=2)
    (tmp / "config/winlux/startup-sound").write_text("enabled=1\nsound=disparu\n")
    assert tool("status")["sound"] == "eveil"

    # Settings > Sound: the section finds the tool and names the sound.
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    import runpy
    pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="startup_sound_test")
    assert pages["startup_sound_tool"]() is not None
    assert pages["STARTUP_SOUND_NAMES"] == {"eveil": "Éveil"}

print("startup sound: ok")
