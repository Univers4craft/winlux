#!/bin/sh
# Forgejo #1056 : une fenêtre sans cadre qui a sa propre barre de titre
# sous le bord du haut (SDL, Steam) perd le cadre du gestionnaire. La sonde
# WM_NCHITTEST visait la bande du haut du rectangle Win32, qui contient le
# cadre d'openbox tant qu'il est là : les points tombaient au-dessus de la
# zone client (ou dans son bord HTTOP), jamais sur sa légende, et le cadre
# restait : deux barres de titre. À lancer sous xvfb-run.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_RUNTIME:-$root/target/release/winlux}
exe=$root/target/x86_64-pc-windows-msvc/release/legende_sdl.exe
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "PE absent : $exe" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'kill "$wm" 2>/dev/null || true; rm -rf "$tmp"' EXIT
openbox --sm-disable >/dev/null 2>&1 &
wm=$!
sleep 1.5
WINLUX_WINDOW_DIAG=1 NO_AT_BRIDGE=1 timeout 60 "$runtime" "$exe" >"$tmp/out" 2>"$tmp/err" &
pe=$!
sleep 3
id=$(xwininfo -root -tree | awk '/"LegendeSdl"/ {print $1; exit}')
ext=
[ -z "$id" ] || ext=$(xprop -id "$id" _NET_FRAME_EXTENTS | sed 's/.*= //')
wait "$pe" || true
grep 'cadre 0x' "$tmp/err" | grep NCCALCSIZE | head -3 || true
[ -n "$id" ] || { echo "fenêtre « LegendeSdl » introuvable" >&2; exit 1; }
echo "_NET_FRAME_EXTENTS : $ext"
case "$ext" in
	"0, 0, 0, 0") echo "OK : cadre du gestionnaire retiré, une seule barre de titre (#1056)" ;;
	*) echo "ÉCHEC : le cadre du gestionnaire reste autour d'une fenêtre qui a sa barre de titre (#1056)" >&2; exit 1 ;;
esac
