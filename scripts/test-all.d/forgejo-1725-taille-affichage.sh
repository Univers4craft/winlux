# Forgejo #1725 : pas de WM_SIZE à la taille extérieure quand le gestionnaire
# de fenêtres prend une fenêtre en charge (vraie fenêtre sous Xvfb, openbox).
if command -v xvfb-run >/dev/null 2>&1 && command -v openbox >/dev/null 2>&1; then
    step "Aucun WM_SIZE à la taille extérieure à l'affichage sous openbox (Forgejo #1725)" xvfb-run -a -s '-screen 0 1280x800x24' sh scripts/test-taille-affichage.sh
else
    skip "Aucun WM_SIZE à la taille extérieure à l'affichage sous openbox (Forgejo #1725)" "xvfb-run ou openbox absent"
fi
