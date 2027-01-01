# Forgejo #1056 : fenêtre sans cadre à légende dessinée (SDL, Steam) : le
# cadre du gestionnaire part, une seule barre de titre (Xvfb + openbox).
if command -v xvfb-run >/dev/null 2>&1 && command -v openbox >/dev/null 2>&1 && command -v xwininfo >/dev/null 2>&1 && command -v xprop >/dev/null 2>&1; then
    step "Légende SDL sous openbox : cadre du gestionnaire retiré (Forgejo #1056)" xvfb-run -a -s '-screen 0 1280x800x24' sh scripts/test-legende-sdl.sh
else
    skip "Légende SDL sous openbox : cadre du gestionnaire retiré (Forgejo #1056)" "xvfb-run, openbox, xwininfo ou xprop absent"
fi
