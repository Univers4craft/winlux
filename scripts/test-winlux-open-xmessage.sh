#!/bin/sh
# #63 : dernier recours de winlux-open, xmessage reçoit un texte Latin-1
# lisible et le titre « Winlux » ; une boîte qui échoue laisse passer la suivante.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
for tool in iconv tr cat od; do ln -s "$(command -v $tool)" "$tmp/bin/$tool"; done
cat >"$tmp/bin/notify-send" <<'S'
#!/bin/sh
exit 1
S
cat >"$tmp/bin/xmessage" <<'S'
#!/bin/sh
for a in "$@"; do printf '%s\n' "$a"; done >"$XMSG_OUT"
S
chmod +x "$tmp/bin/notify-send" "$tmp/bin/xmessage"
sed -n '/^show_message() {/,/^}/p' "$here/integration/winlux-open" >"$tmp/fn.sh"
grep -q xmessage "$tmp/fn.sh"
cat >"$tmp/run.sh" <<S
gtk_message() { return 1; }
. "$tmp/fn.sh"
show_message "« Essai » ne peut pas encore fonctionner avec Winlux : élément manquant"
S
XMSG_OUT="$tmp/out" DISPLAY=:99 PATH="$tmp/bin" /bin/sh "$tmp/run.sh"
test -s "$tmp/out" || { echo "ÉCHEC : xmessage n'a pas été appelé après l'échec de notify-send"; exit 1; }
grep -qx -- -title "$tmp/out" && grep -qx Winlux "$tmp/out" || { echo "ÉCHEC : titre Winlux absent"; cat "$tmp/out"; exit 1; }
# « é » en Latin-1 = octet 0xE9 (351 en octal), jamais la paire UTF-8 0xC3 0xA9.
od -An -c "$tmp/out" | grep -q '351' || { echo "ÉCHEC : é pas en Latin-1"; od -c "$tmp/out"; exit 1; }
if od -An -tx1 "$tmp/out" | grep -q 'c3 a9'; then echo "ÉCHEC : UTF-8 brut passé à xmessage"; exit 1; fi
echo "ok #63 : xmessage reçoit un texte Latin-1, titre Winlux, après l'échec de notify-send"
