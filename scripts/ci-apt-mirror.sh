#!/bin/sh
# Release CI (#1329) : choisit le miroir Ubuntu le plus rapide pour apt.
# Chaque miroir télécharge le même petit index ; le plus rapide remplace
# azure.archive.ubuntu.com dans les sources. Si aucun ne répond, les
# sources restent telles quelles (miroir Azure de secours).
set -u
suite=$(. /etc/os-release && echo "$VERSION_CODENAME")
best= best_speed=0
for m in http://archive.ubuntu.com/ubuntu http://mirrors.edge.kernel.org/ubuntu http://azure.archive.ubuntu.com/ubuntu; do
    speed=$(curl -s -o /dev/null -m 20 -w '%{speed_download}' "$m/dists/$suite/main/binary-amd64/Packages.xz" 2>/dev/null || echo 0)
    speed=${speed%.*}
    echo "miroir $m : ${speed:-0} o/s"
    if [ "${speed:-0}" -gt "$best_speed" ]; then best=$m best_speed=$speed; fi
done
if [ -z "$best" ]; then
    echo "aucun miroir n'a répondu : sources inchangées"
    exit 0
fi
echo "miroir retenu : $best"
for f in /etc/apt/sources.list.d/*.sources /etc/apt/sources.list; do
    [ -f "$f" ] || continue
    sudo sed -i "s#http://azure.archive.ubuntu.com/ubuntu#$best#g" "$f"
done
