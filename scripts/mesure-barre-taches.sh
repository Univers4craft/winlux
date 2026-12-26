#!/bin/sh
# Mesure, dans une vraie session Winlux, ce que coûte la barre des tâches au repos.
# À lancer par le testeur, dans un terminal de la session, sans argument :
#   sh /usr/lib/winlux/mesure-barre-taches.sh   (ou scripts/mesure-barre-taches.sh)
# Affiche : la barre (winlux-taskbar) vivante ou non, le temps moyen d'un
# calcul de la ligne d'état par /usr/bin/winlux-tray, et le temps processeur
# consommé par la barre sur 60 secondes.
set -u
lecteur=${WINLUX_TRAY_READER:-/usr/bin/winlux-tray}
n=${MESURE_TOURS:-10}

ms() { date +%s%N | cut -c1-13; }

pid=$(pgrep -u "$(id -u)" -f -n '/usr/bin/winlux-taskbar' 2>/dev/null || true)
if [ -n "$pid" ]; then
    echo "Barre des tâches : vivante (pid $pid)"
else
    echo "Barre des tâches : absente"
fi

debut=$(ms); i=0
while [ "$i" -lt "$n" ]; do "$lecteur" status >/dev/null 2>&1; i=$((i + 1)); done
calcul=$(( ($(ms) - debut) * 1000 / n ))
echo "Calcul de la ligne d'état : $((calcul / 1000)),$(printf %03d $((calcul % 1000))) ms ($n tours)"

if [ -n "$pid" ]; then
    hz=$(getconf CLK_TCK)
    avant=$(awk '{print $14 + $15}' /proc/"$pid"/stat)
    sleep 60
    apres=$(awk '{print $14 + $15}' /proc/"$pid"/stat 2>/dev/null || echo "$avant")
    echo "Barre : $(( (apres - avant) * 1000 / hz )) ms de processeur en 60 s"
fi
