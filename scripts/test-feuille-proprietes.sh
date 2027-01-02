#!/bin/sh
# Forgejo #1684 : PropertySheetW ouvre une vraie feuille de propriétés. Le
# programme témoin feuille_proprietes.exe affiche deux pages ; le script
# clique, sous Xvfb avec openbox, la case de la première page (Appliquer
# doit s'activer), le second onglet (PSN_KILLACTIVE puis PSN_SETACTIVE),
# Appliquer (PSN_APPLY aux deux pages, case cochée), puis OK : la feuille se
# ferme et PropertySheetW rend une valeur positive. Avant le correctif,
# PropertySheetW rendait 0 sans rien ouvrir. À lancer sous xvfb-run.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_RUNTIME:-$root/target/release/winlux}
exe=$root/target/x86_64-pc-windows-msvc/release/feuille_proprietes.exe
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "PE absent : $exe" >&2; exit 1; }
command -v xdotool >/dev/null || { echo "xdotool absent" >&2; exit 1; }
tmp=$(mktemp -d)
wm=
pe=
trap 'for p in $pe $wm; do kill "$p" 2>/dev/null || true; done; rm -rf "$tmp"' EXIT
openbox --sm-disable >/dev/null 2>&1 &
wm=$!
sleep 1
HOME=$tmp NO_AT_BRIDGE=1 timeout 60 "$runtime" "$exe" >"$tmp/out" 2>"$tmp/err" &
pe=$!
fail() {
	echo "ÉCHEC : $1 (#1684)" >&2
	cat "$tmp/out" "$tmp/err" >&2
	exit 1
}
wait_line() {
	i=0
	while ! grep -q "$1" "$tmp/out"; do
		i=$((i + 1))
		[ "$i" -le 150 ] || fail "$2"
		kill -0 "$pe" 2>/dev/null || { sleep 0.2; grep -q "$1" "$tmp/out" || fail "$2"; }
		sleep 0.2
	done
}
click() {
	xdotool mousemove "${1%,*}" "${1#*,}" click 1
	sleep 0.8
}
wait_line '^coords ' "aucune feuille affichée"
set -- $(sed -n 's/^coords case=\([0-9,-]*\) onglet2=\([0-9,-]*\) appliquer=\([0-9,-]*\) ok=\([0-9,-]*\)$/\1 \2 \3 \4/p' "$tmp/out")
[ $# -eq 4 ] || fail "coordonnées illisibles"
xdotool search --name '^Options témoin$' >/dev/null || fail "fenêtre « Options témoin » non affichée"
grep -q '^setactive 1$' "$tmp/out" || fail "PSN_SETACTIVE absent sur la première page"
click "$1"
wait_line '^change ' "la case ne signale pas de changement"
grep -q '^change appliquer=1$' "$tmp/out" || fail "Appliquer reste grisé après PSM_CHANGED"
click "$2"
wait_line '^setactive 2$' "le second onglet n'active pas sa page"
grep -q '^killactive 1$' "$tmp/out" || fail "PSN_KILLACTIVE absent en quittant la première page"
click "$3"
wait_line '^apply 2 ' "Appliquer n'envoie pas PSN_APPLY"
grep -q '^apply 1 coche=1$' "$tmp/out" || fail "PSN_APPLY de la première page sans la case cochée"
click "$4"
wait_line '^resultat=' "OK ne ferme pas la feuille"
wait "$pe" || true
pe=
grep -q '^resultat=[1-9]' "$tmp/out" || fail "PropertySheetW rend 0 après OK"
cat "$tmp/out"
echo "OK : feuille de propriétés ouverte, pages, onglets, Appliquer et OK (#1684)"
