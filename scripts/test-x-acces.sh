#!/bin/sh
# Écran X protégé par un jeton (#71) : avec le jeton de winlux-xcookie et
# -auth, un vrai serveur X (Xvfb, mêmes règles d'accès que Xorg) refuse un
# client sans jeton, et n'accepte par l'identité que les comptes autorisés
# par xhost +si:localuser. Sans -auth, il acceptait tout processus local :
# c'est ce qui laissait un compte voir l'écran d'un autre.
set -eu
project=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
for tool in Xvfb xhost xdpyinfo; do
    command -v "$tool" >/dev/null 2>&1 || { echo "Accès aux écrans X : $tool absent, test ignoré"; exit 0; }
done
work=$(mktemp -d "${TMPDIR:-/tmp}/winlux-x-acces.XXXXXX")
xpid=
cleanup() { test -z "$xpid" || kill "$xpid" 2>/dev/null || true; rm -rf "$work"; }
trap cleanup EXIT HUP INT TERM
fail() { echo "ÉCHEC : $*" >&2; exit 1; }
me=$(id -un)
other=nobody
test "$me" != nobody || other=root

sh "$project/scripts/winlux-xcookie.sh" "$work/x/X.auth"
test "$(wc -c < "$work/x/X.auth")" -eq 44 || fail "jeton mal formé"
test "$(stat -c %a "$work/x/X.auth")" = 600 || fail "jeton lisible par les autres comptes"
test "$(stat -c %a "$work/x")" = 700 || fail "dossier du jeton ouvert"

# Même réglage que l'écran du bureau : -noreset garde la liste xhost.
Xvfb -displayfd 3 -noreset -nolisten tcp -auth "$work/x/X.auth" 3>"$work/display" >"$work/xvfb.log" 2>&1 &
xpid=$!
tries=0
while ! test -s "$work/display"; do
    tries=$((tries + 1)); test "$tries" -lt 100 || fail "Xvfb ne démarre pas"; sleep 0.1
done
DISPLAY=:$(cat "$work/display")
export DISPLAY
anon() { XAUTHORITY="$work/absent" xdpyinfo >/dev/null 2>&1; }
cookie() { XAUTHORITY="$work/x/X.auth" "$@"; }

if anon; then fail "client sans jeton accepté"; fi
cookie xdpyinfo >/dev/null 2>&1 || fail "client avec le jeton refusé"
cookie xhost "+si:localuser:$other" >/dev/null 2>&1
if anon; then fail "compte non autorisé accepté (seul $other l'est)"; fi
cookie xhost "+si:localuser:$me" >/dev/null 2>&1
anon || fail "compte autorisé par xhost +si:localuser refusé"
cookie xhost "-si:localuser:$me" >/dev/null 2>&1
if anon; then fail "compte retiré de la liste encore accepté"; fi
echo "Accès aux écrans X : OK"
