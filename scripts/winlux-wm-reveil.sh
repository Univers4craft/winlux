#!/bin/sh
# Réveil du gestionnaire de fenêtres pendant son démarrage (#3190).
#
# Openbox 3.6 (celui d'Ubuntu, repli de la session) lit les événements X dans
# sa propre file pendant qu'il démarre, et sa boucle ne regarde ensuite que
# la file de Xlib : une fenêtre affichée entre la prise de l'écran (ce que
# guette « wmctrl -m ») et la fin de son démarrage n'est traitée qu'au
# prochain événement X qu'il reçoit, jamais sur un écran au repos. Ce script,
# lancé avec le gestionnaire, réécrit une propriété de la fenêtre racine
# toutes les 50 ms : chaque écriture est un événement pour lui, et une
# fenêtre ainsi retenue s'affiche en moins de 50 ms. Après la réponse de
# « wmctrl -m », il continue 3 s au rythme de 50 ms, puis jusqu'à 20 s toutes
# les 250 ms : sur une machine chargée, le gestionnaire peut mettre plusieurs
# secondes à finir de démarrer, et un arrêt à 3 s laissait la fenêtre retenue
# pour toujours. 60 s au plus, puis la propriété est retirée.
# Indépendant du gestionnaire : sans effet sur un gestionnaire sans ce défaut.
#
#     winlux-wm-reveil [PID du gestionnaire]
wm_pid=${1:-}
apres=0   # tours depuis la réponse de « wmctrl -m »
i=0
while test "$i" -lt 1200 && test "$apres" -lt 128; do
    if test -n "$wm_pid" && ! kill -0 "$wm_pid" 2>/dev/null; then break; fi
    xprop -root -f _WINLUX_REVEIL_WM 32c -set _WINLUX_REVEIL_WM "$i" 2>/dev/null || break
    if test "$apres" -gt 0 || wmctrl -m >/dev/null 2>&1; then apres=$((apres + 1)); fi
    # 60 tours de 50 ms (3 s), puis 68 de 250 ms (17 s).
    if test "$apres" -gt 60; then sleep 0.25; else sleep 0.05; fi
    i=$((i + 1))
done
xprop -root -remove _WINLUX_REVEIL_WM 2>/dev/null || true
