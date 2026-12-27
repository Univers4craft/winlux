# #1327 : Stockage et nettoyage automatique, désactivé par défaut, ne retire que
# les temporaires, la Corbeille et les Téléchargements choisis, jamais un lien suivi.
if command -v xvfb-run >/dev/null 2>&1 && python3 -c 'import gi' 2>/dev/null; then
    step "Nettoyage automatique du disque (#1327)" env -u DISPLAY xvfb-run -a python3 -B scripts/test-storage.py
else
    step "Nettoyage automatique du disque, sans la page (#1327)" env -u DISPLAY python3 -B scripts/test-storage.py
fi
