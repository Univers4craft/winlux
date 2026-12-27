#!/bin/sh
# Sessions simultanées : création, bascule, liste et fermeture, avec un faux
# serveur X (socket Unix) et un faux bureau, sans terminal virtuel réel.
set -eu
project=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/winlux-sessions-test.XXXXXX")
cleanup() {
    for p in $(cat "$work/pids" 2>/dev/null); do kill "$p" 2>/dev/null || true; done
    rm -rf "$work"
}
trap cleanup EXIT HUP INT TERM
root="$work/root"
mkdir -p "$root/etc/winlux" "$work/x11" "$work/bin"
printf 'root:root:winlux\nalice:user:secret\nbob:user:secret\n' > "$root/etc/winlux/users.conf"
export WINLUX_CONTROL_ROOT="$root" WINLUX_X11_SOCKETS="$work/x11" WINLUX_TEST_LOG="$work/log"
cat > "$work/bin/Xorg" <<MOCK
#!/bin/sh
echo \$\$ >> "$work/pids"
printf '%s\n' "\$*" > "$work/xorg-args\${1#:}"
exec python3 -c 'import socket,sys,time; s=socket.socket(socket.AF_UNIX); s.bind(sys.argv[1]); s.listen(1); time.sleep(600)' "$work/x11/X\${1#:}"
MOCK
cat > "$work/bin/desktop" <<MOCK
#!/bin/sh
echo \$\$ >> "$work/pids"
printf '%s %s %s\n' "\$DISPLAY" "\$WINLUX_SESSION_USER" "\$HOME" > "$work/desktop-\$WINLUX_SESSION_USER"
printf '%s|%s\n' "\${WINLUX_CONTROL_RELAYED:-}" "\${WINLUX_PEER_USER:-}" > "$work/env-\$WINLUX_SESSION_USER"
printf '%s\n' "\${WINLUX_LOCK_AT_START:-}" > "$work/lock-\$WINLUX_SESSION_USER"
exec sleep 600
MOCK
chmod 755 "$work/bin/"*
export WINLUX_XORG="$work/bin/Xorg" WINLUX_SESSION_SHELL="$work/bin/desktop"
export WINLUX_XCOOKIE="$project/scripts/winlux-xcookie.sh"
sessions() { sh "$project/scripts/winlux-sessions.sh" "$@"; }
fail() { echo "ÉCHEC : $*" >&2; cat "$root/run/winlux/sessions.txt" >&2 2>/dev/null || true; exit 1; }
# Attend qu'une condition devienne vraie (jusqu'à 10 s) : un délai fixe ne
# suffit pas quand la machine est chargée (#778).
attendre() { i=0; until "$@"; do i=$((i + 1)); test "$i" -lt 100 || return 0; sleep 0.1; done; }

# Bureau principal : root se connecte sur :0 (terminal 1).
python3 -c 'import socket,sys,time; s=socket.socket(socket.AF_UNIX); s.bind(sys.argv[1]); s.listen(1); time.sleep(600)' "$work/x11/X0" &
echo $! >> "$work/pids"
attendre test -S "$work/x11/X0"
DISPLAY=:0 WINLUX_TEST_VT=1 sessions register root
grep -qx 'session=root|:0|1|active' "$root/run/winlux/sessions.txt" || fail "session principale absente"
if sessions switch '../x' 2>/dev/null; then fail "compte invalide accepté"; fi
if sessions switch mallory 2>/dev/null; then fail "compte inconnu accepté"; fi

# Changement rapide : alice obtient son propre écran sans fermer celui de root.
# Lancé par le relais root (#825) : ses variables ne passent pas au bureau.
WINLUX_CONTROL_RELAYED=1 WINLUX_PEER_USER=root WINLUX_TEST_VT=1 sessions switch alice
grep -qx 'chvt 2' "$work/log" || fail "pas de bascule vers le terminal d'alice"
attendre grep -q '^:1 alice /home/alice$' "$work/desktop-alice"
grep -q '^:1 alice /home/alice$' "$work/desktop-alice" || fail "bureau d'alice mal lancé"
test -d "$root/home/alice/Documents" || fail "dossiers personnels absents"
grep -qx '|' "$work/env-alice" || fail "bureau d'alice lancé avec l'environnement du relais root (#825)"
grep -qx '0' "$work/lock-alice" || fail "bureau d'alice ouvert verrouillé sans raison"
WINLUX_TEST_VT=2 sessions list
grep -qx 'session=alice|:1|2|active' "$root/run/winlux/sessions.txt" || fail "session alice absente"
grep -qx 'session=root|:0|1|background' "$root/run/winlux/sessions.txt" || fail "session root perdue"
test "$(sessions display alice)" = :1 || fail "écran d'alice introuvable"
# Écran d'alice protégé par un jeton à root (#71) : Xorg reçoit -auth.
grep -q -- "-auth $root/run/winlux-x/X1.auth" "$work/xorg-args1" || fail "écran :1 lancé sans -auth : $(cat "$work/xorg-args1")"
test "$(wc -c < "$root/run/winlux-x/X1.auth")" -eq 44 || fail "jeton de :1 mal formé"
test "$(stat -c %a "$root/run/winlux-x/X1.auth")" = 600 || fail "jeton de :1 lisible par d'autres comptes"
test "$(stat -c %a "$root/run/winlux-x")" = 700 || fail "dossier des jetons ouvert aux autres comptes"

# Retour vers root : simple bascule, aucune nouvelle session.
: > "$work/log"
WINLUX_TEST_VT=2 sessions switch root
grep -qx 'chvt 1' "$work/log" || fail "pas de retour vers root"
test "$(ls "$work/x11" | wc -l)" -eq 2 || fail "un serveur X de trop"

# Déconnexion d'alice depuis sa session : retour sur le bureau de root.
: > "$work/log"
WINLUX_TEST_VT=2 sessions logoff alice
grep -qx 'chvt 1' "$work/log" || fail "pas de retour après déconnexion"
sleep 0.5
WINLUX_TEST_VT=1 sessions list
if grep -q alice "$root/run/winlux/sessions.txt"; then fail "session alice encore listée"; fi
sleep 1
test ! -e "$root/run/winlux-x/X1.auth" || fail "jeton de :1 laissé après la déconnexion"
grep -qx 'session=root|:0|1|active' "$root/run/winlux/sessions.txt" || fail "session root perdue"
# « Se déconnecter » du bureau principal (#1564) : sans PID suivi, l'init
# le ferme et rouvre l'écran de connexion ; l'entrée du registre reste.
rm -f "$root/run/winlux/session-action"
: > "$work/log"
WINLUX_TEST_VT=1 sessions logoff root
test "$(cat "$root/run/winlux/session-action" 2>/dev/null)" = logoff-session || fail "déconnexion du bureau principal non transmise à l'init"
test -f "$root/run/winlux/sessions/root" || fail "bureau principal retiré du registre par la déconnexion"
if grep -q chvt "$work/log"; then fail "déconnexion du bureau principal : changement de terminal inattendu"; fi
rm -f "$root/run/winlux/session-action"
# Système installé : le premier bureau est sur le VT 2 (celui de l'init) ;
# un second compte ne doit pas viser le même terminal (écran noir).
rm -f "$root/run/winlux/sessions/"* "$work/x11/X1" "$work/x11/X2" "$work/x11/X3"
DISPLAY=:0 WINLUX_TEST_VT=2 sessions register root
: > "$work/log"
WINLUX_TEST_VT=2 sessions switch bob
if grep -qx 'chvt 2' "$work/log"; then fail "second bureau lancé sur le terminal du premier"; fi
WINLUX_TEST_VT=3 sessions logoff bob
# Depuis l'écran verrouillé d'un autre compte (#343) : la session s'ouvre
# verrouillée, le mot de passe se tape sur son propre écran.
: > "$work/log"
rm -f "$work/lock-bob"
WINLUX_TEST_VT=2 sessions switch-locked bob
attendre test -s "$work/lock-bob"
grep -qx '1' "$work/lock-bob" || fail "session ouverte depuis l'écran d'un autre compte sans verrou (#343)"
grep -q '^chvt ' "$work/log" || fail "pas de bascule vers la session verrouillée"
WINLUX_TEST_VT=3 sessions logoff bob
# Second compte : temps réel pour PipeWire comme le premier (sans RTKit).
grep -q 'exec prlimit --rtprio=20 --nice=31 setpriv --reuid=' "$(dirname "$0")/winlux-sessions.sh" || fail "second compte sans priorité temps réel"
echo "Sessions simultanées : OK"
