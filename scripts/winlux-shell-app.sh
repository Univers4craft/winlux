#!/bin/sh
set -eu
export WINLUX_NATIVE_SHELL=1
unset WINLUX_DESKTOP_DEMO
# Demande du choix du navigateur propre au compte (#2243), lue par Paramètres PE.
WINLUX_BROWSER_CHOOSER="Z:\\run\\winlux\\browser-chooser-$(id -u)"
export WINLUX_BROWSER_CHOOSER
# Demande de relevé d'état du compte (#3126) : le bureau et les Paramètres PE
# la réécrivent tant qu'ils affichent l'état (en root : dans /run, pas dans
# /run/winlux collant).
if test "$(id -u)" = 0; then WINLUX_CONTROL_DEMAND_PE='Z:\run\winlux-control-demande'
else WINLUX_CONTROL_DEMAND_PE="Z:\\run\\winlux\\control-$(id -u)\\demande"; fi
export WINLUX_CONTROL_DEMAND_PE
# Relevé d'état du compte (#74), lu par le bureau, les Paramètres, la
# visionneuse et le lecteur PE.
if test "$(id -u)" = 0; then WINLUX_CONTROL_STATUS_PE='Z:\run\winlux\control.txt'
else WINLUX_CONTROL_STATUS_PE="Z:\\run\\winlux\\control-$(id -u)\\control.txt"; fi
export WINLUX_CONTROL_STATUS_PE
# Runtime : celui de WINLUX_RUNTIME quand il est posé (passes « par
# chemin » avec un binaire frais), comme winlux-open ; sinon l'installé (#2987).
runtime=${WINLUX_RUNTIME:-/usr/bin/winlux}

# Chemin passé à l'Explorateur. xdg-open et GIO donnent parfois une URI
# (file:///home/damien/T%C3%A9l%C3%A9chargements) : on la décode (accents,
# espaces, # ? % …) en chemin Linux, puis /a/b devient Z:\a\b. Un chemin
# du lecteur C: (le dossier personnel, ou WINLUX_DRIVE_C / WINLUX_HOME comme
# dans le runtime) devient C:\… : l'Explorateur l'affiche alors comme quand
# on y arrive par le volet de gauche, « Dossier personnel (C:) › Documents »,
# et non « Système Linux (Z:) › home › damien › Documents » (#3025).
shell_path() {
    value=$1
    case "$value" in
        [Ff][Ii][Ll][Ee]:*)
            value=$(/usr/bin/python3 -I -c '
import os, sys
from urllib.parse import unquote_to_bytes, urlsplit
uri = urlsplit(sys.argv[1])
if uri.netloc not in ("", "localhost") or not uri.path.startswith("/"):
    sys.exit(1)
path = unquote_to_bytes(os.fsencode(uri.path))
if b"\0" in path:
    sys.exit(1)
sys.stdout.buffer.write(path)
' "$value") || return 1 ;;
    esac
    drive_c=${WINLUX_DRIVE_C:-${WINLUX_HOME:-${HOME:-}}}
    drive_c=${drive_c%/}
    case "$drive_c" in
        /?*)
            case "$value" in
                "$drive_c"|"$drive_c"/*)
                    printf 'C:\\%s' "${value#"$drive_c"}" | sed 's@/@\\@g; s@^C:\\\\@C:\\@'
                    return ;;
            esac ;;
    esac
    case "$value" in
        /*) printf 'Z:%s' "$value" | sed 's@/@\\@g' ;;
        *) printf '%s' "$value" ;;
    esac
}

if test "${1:-}" = --chemin; then
    shell_path "${2:-}"
    exit
fi
case "${1:-explorer}" in
    explorer|settings)
        export WINLUX_SHELL_APP=$1
        if test "$1" = settings && test -n "${2:-}"; then
            # Nom de page (about, display…) : traduit par winlux-settings.
            case "$2" in
                *[!0-9]*)
                    case "$2" in *[!A-Za-z0-9:_-]*) exit 2 ;; esac
                    test "${WINLUX_LEGACY_SETTINGS:-0}" != 1 || exit 2
                    exec /usr/bin/python3 /usr/bin/winlux-settings "$2" ;;
            esac
            export WINLUX_SETTINGS_PAGE=$2
        fi
        # « Extraire tout… » du clic droit du Bureau : l'Explorateur s'ouvre
        # sur le dossier de l'archive et l'extrait dans un nouveau dossier.
        if test "$1" = explorer && test "${2:-}" = --extraire; then
            test -n "${3:-}" || exit 2
            WINLUX_SHELL_EXTRACT=$(shell_path "$3") || exit 2
            export WINLUX_SHELL_EXTRACT
        elif test "$1" = explorer && test -n "${2:-}"; then
            WINLUX_SHELL_PATH=$(shell_path "$2") || exit 2
            export WINLUX_SHELL_PATH
        fi
        if test "$1" = settings && test "${WINLUX_LEGACY_SETTINGS:-0}" != 1; then
            exec /usr/bin/python3 /usr/bin/winlux-settings
        fi
        exec "$runtime" /opt/winlux/tests/gui_demo.exe ;;
    store|fonts|programs|taskschd|firewall|welcome|regedit|taskmgr|eventviewer|msinfo32)
        export WINLUX_SHELL_APP=$1
        # Bureau natif : « Installer ou désinstaller des programmes » est la page
        # Applications installées des Paramètres, filtrée sur Windows, avec les
        # vraies icônes des .exe (#756). La fenêtre PE reste pour le shell PE.
        if test "$1" = programs && test "${WINLUX_LEGACY_SETTINGS:-0}" != 1 && test -x /usr/bin/winlux-installed-apps &&
           test -f /usr/bin/winlux-settings; then
            export WINLUX_INSTALLED_FILTER=windows
            exec /usr/bin/python3 /usr/bin/winlux-settings installed-apps
        fi
        # Lanceur d'une boutique (winlux-store-catalogs) : le Store n'affiche
        # que ses logiciels, sous son nom (« flatpak: Flathub »).
        if test "$1" = store && test -n "${2:-}"; then
            case "$2" in *[!a-z0-9:/-]*|[!a-z]*) exit 2 ;; esac
            case "${3:-}" in *[!A-Za-z0-9_]*) exit 2 ;; esac
            export WINLUX_STORE_SOURCE=$2
            WINLUX_STORE_TITLE=$(printf '%s' "${3:-}" | tr _ ' ')
            export WINLUX_STORE_TITLE
        fi
        # Dossier d'échange du Store propre au compte : partagé, l'index écrit
        # par un premier compte ne pouvait pas être remplacé par un second
        # (/run/winlux est « sticky ») et son Store restait vide.
        if test "$1" = store && test "$(id -u)" != 0; then
            uid=$(id -u)
            for dir in "/run/winlux/store-$uid" "${XDG_RUNTIME_DIR:-/nonexistent}/winlux-store" "/tmp/winlux-store-$uid"; do
                case "$dir" in *[!A-Za-z0-9/_.-]*|/nonexistent/*) continue ;; esac
                mkdir -p -m 700 "$dir" 2>/dev/null || true
                if test -d "$dir" && test -O "$dir" && test -w "$dir" && test ! -L "$dir"; then
                    export WINLUX_STORE_RUN="$dir"
                    break
                fi
            done
        fi
        exec "$runtime" /opt/winlux/tests/gui_demo.exe ;;
    notepad)
        # Bloc-notes du shell PE, seul et dans sa fenêtre (#1027), avec un
        # fichier facultatif. « editor » reste l'éditeur de la session native.
        export WINLUX_SHELL_APP=notepad
        if test -n "${2:-}"; then
            WINLUX_SHELL_PATH=$(shell_path "$2") || exit 2
            export WINLUX_SHELL_PATH
        fi
        exec "$runtime" /opt/winlux/tests/gui_demo.exe ;;
    photos)
        # Visionneuse d'images du shell PE, fichier facultatif (remplace
        # Ristretto, #799). WINLUX_SHELL_APP donne l'icône de sa fenêtre.
        export WINLUX_SHELL_APP=photos
        if test -n "${2:-}"; then
            image=$(shell_path "$2") || exit 2
            exec "$runtime" /opt/winlux/tests/imageviewer.exe "$image"
        fi
        exec "$runtime" /opt/winlux/tests/imageviewer.exe ;;
    # « editor » : ancien nom de l'éditeur de la session native, désormais le
    # Bloc-notes de Winlux (Mousepad retiré, #799).
    editor) shift; exec "$0" notepad "$@" ;;
    *) echo 'Application Winlux inconnue' >&2; exit 2 ;;
esac
