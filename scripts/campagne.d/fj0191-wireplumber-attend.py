#!/usr/bin/env python3
"""Forgejo #191 : WirePlumber n'est lancé qu'une fois le socket de PipeWire
prêt, dans la session native comme dans celle d'un compte."""
import re, sys
from pathlib import Path

scripts = Path(__file__).resolve().parents[1]
for name in ("winlux-native-session.sh", "winlux-user-session.sh"):
    text = (scripts / name).read_text()
    pipewire = text.find("/usr/bin/pipewire ") if name.startswith("winlux-native") else text.find("start pipewire.log")
    wait = text.find('test -S "$XDG_RUNTIME_DIR/pipewire-0"', pipewire)
    wireplumber = text.find("/usr/bin/wireplumber >", pipewire) if name.startswith("winlux-native") else text.find("start wireplumber.log", pipewire)
    if not (0 <= pipewire < wait < wireplumber):
        sys.exit(f"ERROR: {name} starts WirePlumber without waiting for PipeWire's socket")
    if not re.search(r'-lt 50; do sleep 0\.1', text):
        sys.exit(f"ERROR: {name} waits without a bound")
print("OK: WirePlumber waits for PipeWire's socket in both sessions (#191)")
