#!/bin/sh
# Forgejo #1724 : un gestionnaire de fenêtres lancé après le programme. La
# première fenêtre naît sans gestionnaire (pas de cadre) ; openbox démarre
# pendant la pause ; la seconde fenêtre, créée en 400x300, doit garder
# 400x300 cadre compris, et AdjustWindowRectEx doit rendre le cadre
# d'openbox. Avant le correctif, le « pas de cadre » restait retenu pour
# tout le processus : fenêtre 402x325, AdjustWindowRectEx nul. À lancer
# sous xvfb-run.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_RUNTIME:-$root/target/release/winlux}
exe=$root/target/x86_64-pc-windows-msvc/release/cadre_tardif.exe
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "PE absent : $exe" >&2; exit 1; }
tmp=$(mktemp -d)
wm=
trap 'if [ -n "$wm" ]; then kill "$wm" 2>/dev/null || true; fi; rm -rf "$tmp"' EXIT
WINLUX_TEST_PAUSE_MS=5000 NO_AT_BRIDGE=1 timeout 60 "$runtime" "$exe" >"$tmp/out" 2>"$tmp/err" &
pe=$!
# La première fenêtre est mesurée 1 s après sa création : openbox vient
# après.
sleep 2.5
openbox --sm-disable >/dev/null 2>&1 &
wm=$!
wait "$pe" && rc=0 || rc=$?
cat "$tmp/out"
test "$rc" -eq 0 || { cat "$tmp/err" >&2; echo "cadre_tardif a échoué ($rc)" >&2; exit 1; }
first=$(grep '^first ' "$tmp/out" || true)
second=$(grep '^second ' "$tmp/out" || true)
[ -n "$second" ] || { echo "seconde fenêtre non mesurée" >&2; exit 1; }
case "$first" in
	*"adjust=0,0,0,0 "*) ;;
	*) echo "openbox était déjà là pour la première fenêtre : test sans objet" >&2; exit 1 ;;
esac
case "$second" in
	*"adjust=0,0,0,0 "*) echo "ÉCHEC : cadre d'openbox inconnu après son démarrage (#1724)" >&2; exit 1 ;;
esac
case "$second" in
	*" window=400x300 "*) ;;
	*) echo "ÉCHEC : la seconde fenêtre ne fait pas 400x300 cadre compris (#1724)" >&2; exit 1 ;;
esac
case "$second" in
	*" client=400x300") echo "ÉCHEC : zone client sans le cadre retiré (#1724)" >&2; exit 1 ;;
esac
echo "OK : cadre d'openbox appris après son démarrage tardif (#1724)"
