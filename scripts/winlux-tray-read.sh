#!/bin/sh
# /usr/bin/winlux-tray : lignes d'état de la barre et icônes cachées de la
# zone de notification (winlux-tray overflow), calculées par
# /usr/lib/winlux/winlux-tray. La barre de Winlux charge ce module
# directement ; le service résident et ses sorties en cache, faits pour les
# greffons genmon de xfce4-panel, sont partis avec XFCE (#1152).
tray=${WINLUX_TRAY_PROGRAM:-/usr/lib/winlux/winlux-tray}
exec "$tray" "$@"
