# Forgejo #1355 : sans python3-xlib (absent de l'ISO), les icônes du bureau
# évitent la barre des tâches sur les quatre bords.
step "Icônes du bureau hors de la barre des tâches, sur chaque bord, sans python3-xlib (#1355)" python3 -B scripts/test-desktop-icons-workarea.py
