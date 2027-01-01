# Caractère sans touche dans la disposition : VK_PACKET et son WM_CHAR, pour
# les programmes qui, comme PuTTY, ne traduisent que VK_PACKET (#928).
if command -v xvfb-run >/dev/null 2>&1 && command -v xdotool >/dev/null 2>&1; then
    step "é sans touche dans la disposition reçu en VK_PACKET (Xvfb, #928)" xvfb-run -a -s '-screen 0 1280x800x24' sh scripts/test-clavier-putty.sh
else
    skip "é sans touche dans la disposition reçu en VK_PACKET (Xvfb, #928)" "xvfb-run ou xdotool absent"
fi
