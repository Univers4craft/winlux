# Forgejo #1684 : PropertySheetW ouvre une vraie feuille de propriétés (cadre,
# onglets, pages, Appliquer et OK cliqués sous Xvfb avec openbox).
if command -v xvfb-run >/dev/null 2>&1 && command -v openbox >/dev/null 2>&1 && command -v xdotool >/dev/null 2>&1; then
    step "Feuille de propriétés : pages, onglets, Appliquer et OK (Forgejo #1684)" xvfb-run -a -s '-screen 0 1280x800x24' sh scripts/test-feuille-proprietes.sh
else
    skip "Feuille de propriétés : pages, onglets, Appliquer et OK (Forgejo #1684)" "xvfb-run, openbox ou xdotool absent"
fi
