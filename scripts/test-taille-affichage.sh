#!/bin/sh
# Forgejo #1725 : à l'affichage d'une fenêtre de premier niveau sous un
# gestionnaire de fenêtres (openbox, Xvfb), aucun WM_SIZE ne donne sa
# taille extérieure : chaque WM_SIZE reçu vaut la zone client finale.
# Avant le correctif, le ConfigureNotify synthétique qu'openbox envoie en
# prenant la fenêtre en charge (taille d'avant le retrait du cadre)
# donnait un WM_SIZE 400x300 entre deux 398x275. À lancer sous xvfb-run.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_RUNTIME:-$root/target/release/winlux}
exe=$root/target/x86_64-pc-windows-msvc/release/taille_affichage.exe
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "PE absent : $exe" >&2; exit 1; }
tmp=$(mktemp -d)
wm=
trap 'if [ -n "$wm" ]; then kill "$wm" 2>/dev/null || true; fi; rm -rf "$tmp"' EXIT
openbox --sm-disable >/dev/null 2>&1 &
wm=$!
sleep 1.5
NO_AT_BRIDGE=1 timeout 60 "$runtime" "$exe" >"$tmp/out" 2>"$tmp/err" && rc=0 || rc=$?
cat "$tmp/out"
test "$rc" -eq 0 || { cat "$tmp/err" >&2; echo "taille_affichage a échoué ($rc)" >&2; exit 1; }
line=$(grep '^client=' "$tmp/out" || true)
[ -n "$line" ] || { echo "aucun relevé" >&2; exit 1; }
client=${line#client=}
client=${client%% *}
sizes=${line#* sizes=}
sizes=${sizes% fin}
[ "$client" != 400x300 ] || { echo "openbox n'a posé aucun cadre : test sans objet" >&2; exit 1; }
[ -n "$sizes" ] || { echo "ÉCHEC : aucun WM_SIZE reçu" >&2; exit 1; }
for s in $sizes; do
	[ "$s" = "$client" ] || { echo "ÉCHEC : WM_SIZE $s à l'affichage, zone client $client (#1725)" >&2; exit 1; }
done
echo "OK : tous les WM_SIZE valent la zone client $client (#1725)"
