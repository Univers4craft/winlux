#!/bin/sh
# Connexion X perdue pendant une boîte modale (#1432) : le serveur X
# (Xvfb privé) est arrêté pendant qu'un programme attend dans MessageBoxW.
# Le processus doit se terminer en quelques secondes avec un message clair,
# au lieu de rester vivant en boucle sur la socket fermée (99 % d'un cœur
# pendant des jours, vu avec l'installateur de VC++ 2008).
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
winlux=${WINLUX_BIN:-$root/target/release/winlux}
cc=${WINLUX_MINGW_CC:-x86_64-w64-mingw32-gcc}
for t in "$cc" Xvfb xwininfo; do
    command -v "$t" >/dev/null || { echo "$t absent : test sauté"; exit 0; }
done
test -x "$winlux" || { echo "runtime absent : test sauté"; exit 0; }
work=$(mktemp -d)
xpid= wpid=
cleanup() { kill $xpid $wpid 2>/dev/null || true; rm -rf "$work"; }
trap cleanup EXIT
"$cc" -O1 -o "$work/boite.exe" "$root/testc/boite/messagebox_x_perdu.c" -luser32
Xvfb -displayfd 3 -screen 0 1024x768x24 -nolisten tcp 3>"$work/display" >/dev/null 2>&1 & xpid=$!
for _ in $(seq 100); do test -s "$work/display" && break; sleep 0.1; done
export DISPLAY=:$(head -1 "$work/display")
(cd "$work" && NO_AT_BRIDGE=1 exec "$winlux" boite.exe) >"$work/out.txt" 2>&1 & wpid=$!
shown=0
for _ in $(seq 300); do
    if xwininfo -root -tree 2>/dev/null | grep -q '"x-perdu"'; then shown=1; break; fi
    kill -0 "$wpid" 2>/dev/null || break
    sleep 0.1
done
if test "$shown" != 1; then
    echo "ÉCHEC : la boîte n'est jamais apparue" >&2; cat "$work/out.txt" >&2; exit 1
fi
sleep 1
kill "$xpid"; wait "$xpid" 2>/dev/null || true; xpid=
# Le programme doit s'arrêter seul, sans consommer un cœur entre-temps.
ended=0
for _ in $(seq 100); do
    if ! kill -0 "$wpid" 2>/dev/null; then ended=1; break; fi
    sleep 0.1
done
if test "$ended" != 1; then
    ticks=$(awk '{print $14 + $15}' "/proc/$wpid/stat" 2>/dev/null || echo "?")
    echo "ÉCHEC : toujours vivant 10 s après l'arrêt du serveur X (temps CPU : $ticks tops)" >&2
    cat "$work/out.txt" >&2
    exit 1
fi
code=0; wait "$wpid" || code=$?; wpid=
grep -q "connexion au serveur X perdue" "$work/out.txt" || {
    echo "ÉCHEC : fin sans le message « connexion au serveur X perdue » (code $code)" >&2; cat "$work/out.txt" >&2; exit 1; }
echo "OK: connexion X perdue pendant une boîte modale : fin du programme (code $code) (#1432)"
