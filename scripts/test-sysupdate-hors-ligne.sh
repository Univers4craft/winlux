#!/bin/sh
# Recherche des mises à jour système sans réseau : apt-get update n'échoue
# pas tout seul (simples avertissements « Failed to fetch »). Sans
# --error-on=any, winlux-sysupdate notait la recherche faite, « à jour »,
# et ne réessayait que 24 h plus tard ; au démarrage, avant le réseau, la
# recherche de la journée était donc perdue (#48).
set -eu
project=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT HUP INT TERM
mkdir -p "$work/bin" "$work/root"
cat > "$work/bin/apt-get" <<'MOCK'
#!/bin/sh
case "$*" in
  *update*)
    if test -n "${FAKE_OFFLINE:-}"; then
        echo "W: Failed to fetch http://archive.ubuntu.com/ubuntu/dists/resolute/InRelease  Temporary failure resolving 'archive.ubuntu.com'"
        case "$*" in *--error-on=any*) exit 100 ;; esac
    fi
    exit 0 ;;
  '-s -q upgrade') echo 'Inst libfoo1 [1.0-1] (1.0-2 Ubuntu:26.04/resolute-updates [amd64])' ;;
esac
MOCK
printf '#!/bin/sh\necho 0\n' > "$work/bin/id"
chmod 755 "$work/bin/apt-get" "$work/bin/id"
export PATH="$work/bin:$PATH" WINLUX_CONTROL_ROOT="$work/root"
state="$work/root/var/lib/winlux/sysupdate.state"

if FAKE_OFFLINE=1 sh "${SYSUPDATE:-$project/scripts/winlux-sysupdate.sh}" --tick >/dev/null 2>&1; then
    echo "ÉCHEC : sans réseau, --tick se termine sans erreur" >&2; exit 1
fi
if grep -q '^LAST_CHECK=' "$state" 2>/dev/null; then
    echo "ÉCHEC : sans réseau, la recherche est notée faite (LAST_CHECK)" >&2; exit 1
fi
echo "OK    sans réseau : recherche non notée, réessayée au prochain passage"

sh "${SYSUPDATE:-$project/scripts/winlux-sysupdate.sh}" --tick >/dev/null
grep -q '^LAST_CHECK=' "$state" && grep -qx 'COUNT=1' "$state" || {
    echo "ÉCHEC : avec réseau, la recherche n'est pas enregistrée" >&2; exit 1; }
echo "OK    réseau revenu : recherche faite, 1 paquet à mettre à jour"
