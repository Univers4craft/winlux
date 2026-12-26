#!/bin/sh
# Une fenêtre qui apparaît sous un pointeur immobile reçoit WM_MOUSEMOVE
# (OpenTTD 15.3 ignorait ses premiers clics sans ce message). À lancer sous
# xvfb-run, sans gestionnaire de fenêtres : le pointeur est posé au milieu de
# l'écran avant le lancement et ne bouge plus.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_RUNTIME:-$root/target/release/winlux}
exe=${WINLUX_TESTEXE_DIR:-$root/target/x86_64-pc-windows-msvc/release}/souris_apparition.exe
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "PE absent : $exe" >&2; exit 1; }
sw=$(xwininfo -root | awk '/Width:/ {print $2}')
sh=$(xwininfo -root | awk '/Height:/ {print $2}')
xdotool mousemove $((sw / 2)) $((sh / 2))
NO_AT_BRIDGE=1 timeout 60 "$runtime" "$exe"
echo "OK : WM_MOUSEMOVE à l'apparition sous le pointeur"
