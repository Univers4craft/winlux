# Infobulle en mode suivi (TTF_TRACK), montrée par TTM_TRACKACTIVATE (#938).
if command -v xvfb-run >/dev/null 2>&1; then
    step "infobulle suivie affichée par TTM_TRACKACTIVATE (Xvfb, #938)" xvfb-run -a -s '-screen 0 1280x800x24' sh scripts/test-infobulle-suivie.sh
else
    skip "infobulle suivie affichée par TTM_TRACKACTIVATE (Xvfb, #938)" "xvfb-run absent"
fi
