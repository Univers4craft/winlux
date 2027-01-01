#!/bin/sh
# Infobulle en mode suivi (TTF_TRACK) montrée par le programme, comme le
# fait WinForms pour les barres ToolStrip (#938) : l'exécutable témoin
# vérifie qu'elle est visible à sa position, et ce script en prend une
# capture pendant qu'elle est affichée. À lancer sous xvfb-run.
# WINLUX_CAPTURE=fichier.png garde la capture.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_RUNTIME:-$root/target/release/winlux}
exe=${WINLUX_TESTEXE_DIR:-$root/target/x86_64-pc-windows-msvc/release}/infobulle_suivie.exe
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "PE absent : $exe" >&2; exit 1; }
NO_AT_BRIDGE=1 timeout 60 "$runtime" "$exe" &
pid=$!
sleep 2
if [ -n "${WINLUX_CAPTURE:-}" ] && command -v import >/dev/null 2>&1; then
    import -window root "$WINLUX_CAPTURE" || true
fi
wait "$pid"
echo "OK : infobulle suivie affichée à sa position puis cachée"
