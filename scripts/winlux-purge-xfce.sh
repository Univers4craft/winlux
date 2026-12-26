#!/bin/sh
# Programmes d'XFCE restés après la mise à jour d'un système installé avec
# XFCE (v0.2.22 et avant, #1443) : retirés une fois, avec leur configuration.
#
# winlux-desktop ne déclare plus de Conflicts (dpkg refusait alors la mise à
# jour de ces systèmes) mais une préférence APT de priorité -1 sur ces
# programmes : APT ne les installe plus, ni ne les met à jour. Restés en
# place, ils ne recevraient plus de correctif de sécurité. L'init lance ce
# script en arrière-plan, en basse priorité, à chaque démarrage tant qu'il en
# reste ; il ne fait rien sur un système qui n'en a pas. APT est interrogé à
# blanc : si le retrait emportait autre chose qu'un paquet d'XFCE (un
# logiciel de l'utilisateur qui en dépend), rien n'est retiré.
set -u
pin=${WINLUX_XFCE_PIN:-/etc/apt/preferences.d/90winlux-no-xfce}
test -r "$pin" || exit 0
blocked=$(sed -n 's/^Package: //p' "$pin")
test -n "$blocked" || exit 0
# shellcheck disable=SC2086 # une liste de noms de paquets
installed=$(dpkg-query -W -f '${Package} ${db:Status-Status}\n' $blocked 2>/dev/null | awk '$2 == "installed" { print $1 }')
test -n "$installed" || exit 0
# Même liste que XFCE_REMOVABLE (winlux-update-apt.py).
xfce='^(xfce4[a-z0-9.+-]*|xfdesktop4[a-z0-9.+-]*|xfconf|xfwm4[a-z0-9.+-]*|thunar[a-z0-9.+-]*|tumbler[a-z0-9.+-]*|exo-utils|mousepad|ristretto|lib(exo|garcon|thunarx|tumbler|xfce4|xfconf|mousepad)[a-z0-9.+-]*)(:amd64)?$'
# shellcheck disable=SC2086
plan=$(LC_ALL=C apt-get -s purge $installed) || { echo "XFCE : simulation refusée par APT, rien n'est retiré"; exit 1; }
others=$(printf '%s\n' "$plan" | awk '/^(Remv|Purg) / { print $2 }' | grep -Ev "$xfce" || true)
if test -n "$others"; then
    echo "XFCE gardé : son retrait emporterait aussi $(echo $others)"
    exit 0
fi
echo "XFCE : retrait de $(echo $installed)"
# shellcheck disable=SC2086
DEBIAN_FRONTEND=noninteractive apt-get purge -y $installed
