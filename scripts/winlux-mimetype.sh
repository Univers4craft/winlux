#!/bin/sh
# Type MIME d'un fichier pour xdg-utils dans la session Winlux (Forgejo #1439).
#
# XDG_CURRENT_DESKTOP=Winlux n'est pas un bureau connu d'xdg-utils : xdg-mime
# prend alors son chemin générique, qui demande le type à « mimetype » puis à
# file. Sans l'un ni l'autre, aucun type n'était trouvé et xdg-open envoyait
# tout document au navigateur. Installé en /usr/lib/winlux/xdg/mimetype, en
# tête du PATH de la session, il répond comme mimetype --brief avec GIO
# (shared-mime-info), comme le faisait xdg-utils sous un bureau connu : le
# nom du fichier compte d'abord, si bien qu'un .exe renommé « facture.pdf »
# reste un PDF et n'est jamais lancé, alors que file le reconnaît au contenu.
set -u
case "${1:-}" in
    --version) echo "winlux-mimetype 1"; exit 0 ;;
esac
brief=
file=
for argument in "$@"; do
    case "$argument" in
        --brief|-b) brief=1 ;;
        -*) ;;
        *) file=$argument ;;
    esac
done
test -n "$file" || exit 1
type=$(gio info -a standard::content-type -- "$file" 2>/dev/null | sed -n 's/^ *standard::content-type: //p')
test -n "$type" || exit 1
if test -n "$brief"; then
    printf '%s\n' "$type"
else
    printf '%s: %s\n' "$file" "$type"
fi
