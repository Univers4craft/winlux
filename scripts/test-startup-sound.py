#!/usr/bin/python3
"""Startup sound (#605): "Éveil" on by default, Settings switch, never audible here.

pw-play, paplay and pactl are stubs in a temporary PATH that only record their
arguments: this test never sends anything to a real sound card.
"""
import os
import shutil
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
    for name in ("pw-play", "paplay"):
        stub = bin_dir / name
        stub.write_text(f"#!/bin/sh\necho \"{name} $*\" >> '{log}'\nexit 0\n")
        stub.chmod(0o755)
    # Fake output: volume and mute read from two small files.
    out_volume, out_mute = tmp / "volume", tmp / "mute"
    out_volume.write_text("100")
    out_mute.write_text("no")
    (bin_dir / "pactl").write_text(f"""#!/bin/sh
case "$1" in
  get-sink-volume) v=$(cat '{out_volume}'); echo "Volume: front-left: 65536 / $v% / 0.00 dB,   front-right: 65536 / $v% / 0.00 dB";;
  get-sink-mute) echo "Mute: $(cat '{out_mute}')";;
esac
exit 0
""")
    (bin_dir / "pactl").chmod(0o755)
    sounds = tmp / "sons"
    (sounds / "startup").mkdir(parents=True)
    for name in NAMES:
        (sounds / "startup" / f"{name}.ogg").write_bytes((ASSETS / f"{name}.ogg").read_bytes())
    # PATH holds the stubs only (plus cat for them): a real player can never be
    # reached, even when a stub is removed. No sound server address either.
    (bin_dir / "cat").symlink_to(shutil.which("cat"))
    env = {key: value for key, value in os.environ.items()
           if key not in ("XDG_RUNTIME_DIR", "PULSE_SERVER", "PIPEWIRE_REMOTE", "DISPLAY", "WAYLAND_DISPLAY")}
    env = {**env, "PATH": str(bin_dir), "HOME": str(tmp),
           "XDG_CONFIG_HOME": str(tmp / "config"), "WINLUX_SOUNDS_DIR": str(sounds)}
    path = f"{sounds}/startup/eveil.ogg"
    # Output at 100 %: stream at 40 % (cubic 0.064), never louder than that.
    eveil = f"pw-play --volume=0.0640 {path}"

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

    # Always soft whatever the output volume (damien, 19/12/2026).
    out_volume.write_text("80")   # 0.40 / 0.80 = 0.5 -> 0.125
    tool("play")
    assert played() == [f"pw-play --volume=0.1250 {path}"]
    out_volume.write_text("150")  # over-amplified output: even softer stream
    tool("play")
    assert played() == [f"pw-play --volume=0.0190 {path}"]
    out_volume.write_text("25")   # output already low: full stream, still quieter than at 100 %
    tool("play")
    assert played() == [f"pw-play --volume=1.0000 {path}"]
    out_volume.write_text("100")
    out_mute.write_text("yes")    # muted output: nothing at all, Listen included
    tool("play")
    tool("preview", "eveil")
    assert played() == []
    out_mute.write_text("no")
    (bin_dir / "pw-play").unlink()  # paplay takes the cubic scale: 40 % = 26214
    tool("play")
    assert played() == [f"paplay --volume=26214 {path}"]

    # Settings > Sound: the section finds the tool and names the sound.
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    import runpy
    pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="startup_sound_test")
    assert pages["startup_sound_tool"]() is not None
    assert pages["STARTUP_SOUND_NAMES"] == {"eveil": "Éveil"}

print("startup sound: ok")
