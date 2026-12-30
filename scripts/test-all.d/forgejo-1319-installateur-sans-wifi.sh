# Forgejo #1319 : PC sans carte Wi-Fi, la page Réseau de l'installateur ne
# propose ni liste de réseaux, ni mot de passe, ni « Se connecter ».
step "Installateur sans Wi-Fi : page Réseau sans liste ni mot de passe (#1319)" python3 -B scripts/test-installer-no-wifi.py
