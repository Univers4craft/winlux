#!/bin/sh
set -eu
case "${1:-}" in
    context) exec /usr/bin/xdotool key --clearmodifiers super+F10 ;;
    menu) exec /usr/bin/winlux-start-menu ;;
    # Relit vraiment le dossier du bureau et redessine ses icônes, comme F5
    # sur le bureau (Forgejo #788) ; le catalogue des applications suit.
    refresh) /usr/bin/winlux-applications refresh || true; exec /usr/bin/xfdesktop --reload ;;
    paste) exec /usr/bin/winlux-desktop-paste ;;
    folder|text)
        # Le vrai dossier du bureau du compte (user-dirs.dirs), comme Coller,
        # et des noms dans sa langue (Forgejo #789).
        directory=
        dirs="${XDG_CONFIG_HOME:-${HOME:-/root}/.config}/user-dirs.dirs"
        if test -r "$dirs"; then
            directory=$(sed -n 's/^XDG_DESKTOP_DIR="\(.*\)"$/\1/p' "$dirs" | tail -n 1)
            directory=$(printf '%s' "$directory" | sed "s|^\\\$HOME|${HOME:-/root}|")
        fi
        case "$directory" in /*) ;; *) directory="${HOME:-/root}/Bureau" ;; esac
        test "$directory" != "${HOME:-/root}" || directory="${HOME:-/root}/Bureau"
        mkdir -p "$directory"
        case "${WINLUX_LANG:-${LC_ALL:-${LC_MESSAGES:-${LANG:-fr}}}}" in
            en*) folder='New folder'; document='New Text Document' ;;
            es*) folder='Nueva carpeta'; document='Nuevo documento de texto' ;;
            de*) folder='Neuer Ordner'; document='Neues Textdokument' ;;
            *) folder='Nouveau dossier'; document='Nouveau document texte' ;;
        esac
        if test "$1" = folder; then name=$folder; suffix=; else name=$document; suffix=.txt; fi
        n=0
        while :; do
            if test "$n" = 0; then target="$directory/$name$suffix"; else target="$directory/$name ($n)$suffix"; fi
            if test "$1" = folder; then
                if mkdir "$target" 2>/dev/null; then break; fi
            else
                if (set -C; : > "$target") 2>/dev/null; then break; fi
            fi
            n=$((n + 1)); test "$n" -lt 1000 || exit 1
        done
        if test "$1" = text; then exec /usr/bin/winlux-shell-app notepad "$target"; fi
        exec /usr/bin/winlux-shell-app explorer "$directory" ;;
    # #3454 : « mode: off » n'affiche plus d'économiseur sur inactivité ;
    # -select 1 lance quand même les tuyaux 3D quand on le demande.
    screensaver) exec /usr/bin/xscreensaver-command -select 1 ;;
    screensaver-settings) exec /usr/bin/xscreensaver-settings ;;
    # Boîte de confirmation au style Windows 11, puis arrêt réel (winlux-power).
    shutdown|reboot) exec /usr/bin/winlux-power ask "$1" ;;
    lock) exec /usr/bin/winlux-lock now ;;
    *) exit 2 ;;
esac
