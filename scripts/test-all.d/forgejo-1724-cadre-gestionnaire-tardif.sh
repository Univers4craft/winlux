# Forgejo #1724 : cadre remesuré quand le gestionnaire de fenêtres démarre
# après le programme (vraie fenêtre sous Xvfb, openbox lancé en cours de route).
if command -v xvfb-run >/dev/null 2>&1 && command -v openbox >/dev/null 2>&1; then
    step "Cadre du gestionnaire appris quand openbox démarre après le programme (Forgejo #1724)" xvfb-run -a -s '-screen 0 1280x800x24' sh scripts/test-cadre-gestionnaire-tardif.sh
else
    skip "Cadre du gestionnaire appris quand openbox démarre après le programme (Forgejo #1724)" "xvfb-run ou openbox absent"
fi
