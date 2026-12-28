# Fenêtre qui apparaît sous un pointeur immobile : WM_MOUSEMOVE avec la
# position du pointeur (OpenTTD 15.3 ignorait ses premiers clics sans lui).
if command -v xvfb-run >/dev/null 2>&1 && command -v xdotool >/dev/null 2>&1 && command -v xwininfo >/dev/null 2>&1; then
    step "WM_MOUSEMOVE quand une fenêtre apparaît sous le pointeur (Xvfb)" xvfb-run -a -s '-screen 0 1280x800x24' sh scripts/test-souris-apparition.sh
else
    skip "WM_MOUSEMOVE quand une fenêtre apparaît sous le pointeur (Xvfb)" "xvfb-run, xdotool ou xwininfo absent"
fi
