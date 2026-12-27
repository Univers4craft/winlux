# Forgejo #1272 : le fond choisi dans Paramètres est écrit dans
# wallpaper.json (bureau natif, écran de verrouillage), même sans xfconf.
step "Fond d'écran gardé dans wallpaper.json, sans xfconf (#1272)" python3 -B scripts/test-personalize-wallpaper-json.py
