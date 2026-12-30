# Forgejo #1326 : le Terminal (et toute fenêtre sans icône à elle) montre
# dans la barre des tâches l'icône de son lanceur, pas le « X » générique.
step "Barre des tâches : icône du lanceur pour le Terminal (#1326)" xvfb-run -a -s "-screen 0 1366x768x24" /usr/bin/python3 -B scripts/test-taskbar-launcher-icon.py
