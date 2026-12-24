#!/usr/bin/python3
"""Window frame: no dark line under windows in light mode (#881).

The openbox theme of an account (Winlux-user) takes the colours of the mode
for the title bar and also for the bottom resize handle and its corners; an
existing account gets its theme rewritten by winlux-native-config.
"""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS = ROOT / "scripts"
SOURCE = ROOT / "integration/native/themes/Winlux/openbox-3/themerc"
failures = []


def ok(condition, label):
    print(("OK   " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


def values(text):
    return {line.split(":", 1)[0].strip(): line.split(":", 1)[1].strip() for line in text.splitlines() if ":" in line}


os.environ.pop("DISPLAY", None)
personalize = runpy.run_path(str(SCRIPTS / "winlux-personalize.py"), run_name="winlux_personalize")
for dark in (False, True):
    mode = "dark" if dark else "light"
    theme = values(personalize["openbox_themerc"](SOURCE.read_text(), dark, "#6a3df0"))
    ok(theme["window.active.handle.bg.color"] == theme["window.active.title.bg.color"]
       == theme["window.active.grip.bg.color"], f"{mode}: bottom handle and corners in the title colour (active)")
    ok(theme["window.inactive.handle.bg.color"] == theme["window.inactive.title.bg.color"]
       == theme["window.inactive.grip.bg.color"], f"{mode}: bottom handle and corners in the title colour (inactive)")
    ok(theme["window.active.border.color"] == "#6a3df0", f"{mode}: accent border kept")
    ok(theme["window.handle.width"] == "0", f"{mode}: no band under windows, only the 1 px border")
light = values(personalize["openbox_themerc"](SOURCE.read_text(), False, "#6a3df0"))
ok(all(light[key] not in ("#242a38", "#202430", "#343b4b") for key in
       ("window.active.handle.bg.color", "window.inactive.handle.bg.color", "window.inactive.border.color")),
   "light: no dark handle, corner or border left")

with tempfile.TemporaryDirectory() as directory:
    home = Path(directory) / "home"
    target = home / ".local/share/themes/Winlux-user/openbox-3/themerc"
    target.parent.mkdir(parents=True)
    # Account themed in light mode by an older Winlux: light title, dark handle.
    old = SOURCE.read_text().replace("window.active.title.bg.color: #242a38", "window.active.title.bg.color: #ffffff")
    target.write_text(old)
    (home / ".config/winlux").mkdir(parents=True)
    (home / ".config/winlux/appearance.json").write_text('{"theme": "light", "accent": "#0078d4"}')
    env = {**os.environ, "HOME": str(home), "WINLUX_NATIVE_SOURCE": str(ROOT / "integration/native"),
           "WINLUX_PERSONALIZE": str(SCRIPTS / "winlux-personalize.py"), "WINLUX_OPENBOX_THEME": str(SOURCE)}
    subprocess.run([sys.executable, "-B", str(SCRIPTS / "winlux-native-config.py")], env=env,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
    rewritten = values(target.read_text())
    ok(rewritten.get("window.active.handle.bg.color") == "#ffffff"
       and rewritten.get("window.active.border.color") == "#0078d4",
       "existing account: theme rewritten in light mode with its accent")

if failures:
    print(f"{len(failures)} failure(s)")
    sys.exit(1)
print("OK: window frame follows the light or dark mode")
