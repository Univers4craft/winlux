#!/bin/sh
# Un caractère sans touche dans la disposition (keysym posé par xdotool sur
# un keycode libre) arrive en VK_PACKET, et un programme qui ne traduit que
# VK_PACKET, comme PuTTY, reçoit bien son WM_CHAR (#928). À lancer sous
# xvfb-run, sans gestionnaire de fenêtres.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_RUNTIME:-$root/target/release/winlux}
exe=${WINLUX_TESTEXE_DIR:-$root/target/x86_64-pc-windows-msvc/release}/clavier_putty.exe
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "PE absent : $exe" >&2; exit 1; }
NO_AT_BRIDGE=1 timeout 60 "$runtime" "$exe" &
pid=$!
win=
for _ in $(seq 1 100); do
    win=$(xdotool search --name '^ClavierPutty$' 2>/dev/null | head -1) || true
    [ -n "$win" ] && break
    sleep 0.1
done
[ -n "$win" ] || { echo "fenêtre ClavierPutty introuvable" >&2; kill "$pid" 2>/dev/null; exit 1; }
xdotool windowfocus "$win"
sleep 0.5
xdotool key eacute
wait "$pid"
echo "OK : é sans touche dans la disposition reçu en WM_CHAR (VK_PACKET)"
