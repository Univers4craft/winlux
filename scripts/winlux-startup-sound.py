#!/usr/bin/python3
"""Startup sound, played once when the session opens (#605). On by default.

    winlux-startup-sound play           session start (winlux-session-startup)
    winlux-startup-sound preview NAME   "Listen" button in Settings > Sound
    winlux-startup-sound status         enabled=0|1, sound=NAME, sounds=a,b,…
    winlux-startup-sound set on|off [NAME]

The choice lives in ~/.config/winlux/startup-sound (key=value). The sounds are
$WINLUX_SOUNDS_DIR/startup/<name>.ogg (default /usr/share/winlux/sounds),
synthesized by scripts/render-startup-sounds.py (Éveil, chosen
by damien on 19/12/2026). "Play" never plays when
system sounds are turned off (~/.config/winlux/system-sounds-off).

Always soft, whatever the computer's volume (damien, 19/12/2026): nothing at
all when the output is muted, and the stream volume compensates the output
volume so the sound is never louder than the output at LEVEL, even with the
volume at 100 %. With the output below LEVEL it simply plays quieter.
"""
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

CONFIG = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "winlux"
PREF = CONFIG / "startup-sound"
SOUNDS_OFF = CONFIG / "system-sounds-off"
SOUNDS = Path(os.environ.get("WINLUX_SOUNDS_DIR", "/usr/share/winlux/sounds")) / "startup"
DEFAULT_SOUND = "eveil"
DEFAULT_ENABLED = True
# Perceived level (PulseAudio/PipeWire percent scale, cubic) the sound never
# exceeds: output volume x stream volume <= LEVEL. FALLBACK when unknown.
LEVEL = 0.40
FALLBACK = 0.30


def available():
    return sorted(path.stem for path in SOUNDS.glob("*.ogg")) if SOUNDS.is_dir() else []


def read_pref():
    values = {}
    try:
        for line in PREF.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            values[key.strip()] = value.strip()
    except OSError:
        pass
    names = available()
    sound = values.get("sound", DEFAULT_SOUND)
    if sound not in names:
        sound = DEFAULT_SOUND if DEFAULT_SOUND in names or not names else names[0]
    enabled = values.get("enabled", "1" if DEFAULT_ENABLED else "0") == "1"
    return enabled, sound


def write_pref(enabled, sound):
    CONFIG.mkdir(parents=True, exist_ok=True)
    temporary = PREF.with_suffix(".tmp")
    temporary.write_text(f"enabled={int(enabled)}\nsound={sound}\n", encoding="utf-8")
    temporary.replace(PREF)


def wait_for_audio(limit=8.0):
    """The sound server may start a moment after the session: wait a little."""
    pactl = shutil.which("pactl")
    if not pactl:
        return
    end = time.monotonic() + limit
    while time.monotonic() < end:
        try:
            if subprocess.run([pactl, "info"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              timeout=2).returncode == 0:
                return
        except (OSError, subprocess.TimeoutExpired):
            pass
        time.sleep(0.5)


def output_state():
    """(muted, volume as a fraction of 100 %) of the default output; None if unknown."""
    pactl = shutil.which("pactl")
    if not pactl:
        return None
    try:
        mute = subprocess.run([pactl, "get-sink-mute", "@DEFAULT_SINK@"], capture_output=True, text=True, timeout=3)
        volume = subprocess.run([pactl, "get-sink-volume", "@DEFAULT_SINK@"], capture_output=True, text=True, timeout=3)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if mute.returncode != 0 or volume.returncode != 0:
        return None
    muted = mute.stdout.split(":", 1)[-1].strip().lower() in ("yes", "oui", "true", "1")
    percents = [int(word[:-1]) for word in volume.stdout.split() if word.endswith("%") and word[:-1].isdigit()]
    if not percents:
        return None
    return muted, max(percents) / 100


def stream_level():
    """Stream volume (percent scale) to play at; 0 when the output is muted."""
    state = output_state()
    if state is None:
        return FALLBACK
    muted, volume = state
    if muted or volume <= 0:
        return 0.0
    return min(1.0, LEVEL / volume)


def play_file(path):
    """Plays an Ogg file in the background, softly, without ever failing."""
    level = stream_level()
    if level <= 0:
        return True  # muted: silence is the expected result
    for player in ("pw-play", "paplay"):
        exe = shutil.which(player)
        if exe:
            # pw-play takes a linear amplitude, paplay a pa_volume_t (cubic scale).
            option = f"--volume={level ** 3:.4f}" if player == "pw-play" else f"--volume={int(level * 65536)}"
            try:
                subprocess.Popen([exe, option, str(path)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                 start_new_session=True)
                return True
            except OSError:
                continue
    return False


def main(args):
    command = args[0] if args else "status"
    if command == "status":
        enabled, sound = read_pref()
        print(f"enabled={int(enabled)}\nsound={sound}\nsounds={','.join(available())}")
        return 0
    if command == "set" and len(args) in (2, 3) and args[1] in ("on", "off"):
        enabled, sound = read_pref()
        if len(args) == 3:
            if args[2] not in available():
                print(f"unknown sound: {args[2]}", file=sys.stderr)
                return 2
            sound = args[2]
        write_pref(args[1] == "on", sound)
        return 0
    if command == "preview" and len(args) == 2:
        if args[1] not in available():
            return 2
        return 0 if play_file(SOUNDS / f"{args[1]}.ogg") else 1
    if command == "play":
        enabled, sound = read_pref()
        path = SOUNDS / f"{sound}.ogg"
        if not enabled or SOUNDS_OFF.exists() or not path.is_file():
            return 0
        wait_for_audio()
        return 0 if play_file(path) else 1
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
