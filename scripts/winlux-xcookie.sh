#!/bin/sh
# winlux-xcookie : jeton d'accès d'un serveur X (#71).
#
# Usage : winlux-xcookie FICHIER
#
# Écrit dans FICHIER un jeton MIT-MAGIC-COOKIE-1 tiré au hasard, au format
# Xauthority, lisible par root seul. Le serveur X lancé avec « -auth FICHIER »
# refuse alors toute connexion qui n'a ni ce jeton ni une autorisation
# « xhost +si:localuser:COMPTE » : sans -auth, Xorg acceptait n'importe quel
# processus local, et un compte pouvait regarder l'écran d'un autre compte et
# lire ce qu'il y tapait.
#
# L'entrée vaut pour toute adresse et tout numéro d'écran (famille 0xffff,
# adresse et numéro vides) : root s'en sert le temps de s'autoriser lui-même
# et d'autoriser le compte de la session, sans dépendre du nom de la machine
# ni du paquet xauth.
set -eu
file=${1:?usage : winlux-xcookie FICHIER}
dir=$(dirname "$file")
umask 077
# Dossier à root seul : un lien ou un dossier posé d'avance par un compte
# est remplacé.
if test -L "$dir" || { test -e "$dir" && test "$(stat -c %u "$dir")" != "$(id -u)"; }; then rm -rf "$dir"; fi
mkdir -p "$dir"
chmod 700 "$dir"
tmp="$file.$$"
rm -f "$tmp"
{
    # famille 0xffff, adresse vide, numéro vide, nom (18 octets), jeton (16 octets)
    printf '\377\377\000\000\000\000\000\022MIT-MAGIC-COOKIE-1\000\020'
    head -c 16 /dev/urandom
} > "$tmp"
test "$(wc -c < "$tmp")" -eq 44 || { rm -f "$tmp"; echo "winlux-xcookie : jeton incomplet" >&2; exit 1; }
chmod 600 "$tmp"
mv -f "$tmp" "$file"
