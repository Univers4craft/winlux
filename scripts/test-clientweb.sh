#!/bin/sh
# Réseau du .NET intégré (#733) : le témoin bcl/temoins/ClientWeb.cs contre
# un serveur HTTP et un serveur FTP locaux, écrits ici. HTTP : corps POST,
# cookie, redirection suivie avec ses cookies, authentification Basic après un défi 401. FTP (RFC 959, mode
# passif) : STOR, SIZE, RNFR/RNTO, RETR, DELE, refus de connexion. Les deux
# serveurs ne servent que 127.0.0.1, et le FTP n'écrit que dans un dossier
# temporaire.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
winlux=${WINLUX_BIN:-$root/target/release/winlux}
temoins=$root/build/bcl-temoins
test -x "$winlux" || { echo "runtime absent : test sauté"; exit 0; }
test -f "$temoins/ClientWeb.exe" || { echo "lancer scripts/build-bcl.sh --temoins d'abord : test sauté"; exit 0; }
command -v python3 >/dev/null || { echo "python3 absent : test sauté"; exit 0; }
command -v curl >/dev/null || { echo "curl absent (WinHTTP s'en sert) : test sauté"; exit 0; }
unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY all_proxy ALL_PROXY no_proxy NO_PROXY

work=$(mktemp -d)
pid=
trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; rm -rf "$work"' EXIT
mkdir "$work/ftp"
cat >"$work/serveurs.py" <<'PY'
import base64, http.server, os, socket, socketserver, sys, threading

RACINE = sys.argv[1]

class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a):
        pass
    def repondre(self, code, corps, entetes=()):
        b = corps.encode()
        self.send_response(code)
        for k, v in entetes:
            self.send_header(k, v)
        self.send_header("Content-Length", str(len(b)))
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.end_headers()
        self.wfile.write(b)
    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        corps = self.rfile.read(n).decode()
        if self.path == "/echo":
            self.repondre(200, "POST %s %s" % (corps, self.headers.get("X-Essai", "")))
        else:
            self.repondre(404, "")
    def do_GET(self):
        if self.path == "/saut":
            self.repondre(302, "", [("Location", "/cible"), ("Set-Cookie", "saut=1; Path=/")])
        elif self.path == "/cible":
            self.repondre(200, self.headers.get("Cookie", ""))
        elif self.path == "/ailleurs":
            # Saut vers une autre origine (localhost au lieu de 127.0.0.1).
            self.repondre(302, "", [("Location", "http://localhost:%d/montre" % self.server.server_address[1])])
        elif self.path == "/montre":
            self.repondre(200, "auth=%s cookie=%s" % (self.headers.get("Authorization", ""), self.headers.get("Cookie", "")))
        elif self.path == "/cookie":
            self.repondre(200, "ok", [("Set-Cookie", "session=7; Path=/; HttpOnly")])
        elif self.path == "/prive":
            a = self.headers.get("Authorization", "")
            if a == "Basic " + base64.b64encode(b"ana:s3cret").decode():
                self.repondre(200, "bienvenue ana")
            else:
                self.repondre(401, "", [("WWW-Authenticate", 'Basic realm="essai"')])
        else:
            self.repondre(404, "")

def nom_sur(arg):
    n = os.path.basename(arg.strip().lstrip("/"))
    if not n or n in (".", ".."):
        raise ValueError
    return os.path.join(RACINE, n)

class F(socketserver.StreamRequestHandler):
    def dire(self, ligne):
        self.wfile.write((ligne + "\r\n").encode())
    def handle(self):
        self.dire("220-Serveur d'essai Winlux")
        self.dire("220 pret")
        utilisateur, connecte, pasv, renommer = None, False, None, None
        while True:
            l = self.rfile.readline()
            if not l:
                return
            cmd, _, arg = l.decode().rstrip("\r\n").partition(" ")
            cmd = cmd.upper()
            if cmd == "USER":
                utilisateur = arg
                self.dire("331 mot de passe")
            elif cmd == "PASS":
                connecte = utilisateur == "ana" and arg == "s3cret"
                self.dire("230 connecte" if connecte else "530 refuse")
            elif cmd == "QUIT":
                self.dire("221 au revoir")
                return
            elif not connecte:
                self.dire("530 non connecte")
            elif cmd == "TYPE":
                self.dire("200 type")
            elif cmd in ("PASV", "EPSV"):
                pasv = socket.socket()
                pasv.bind(("127.0.0.1", 0))
                pasv.listen(1)
                p = pasv.getsockname()[1]
                if cmd == "PASV":
                    self.dire("227 passif (127,0,0,1,%d,%d)" % (p >> 8, p & 255))
                else:
                    self.dire("229 passif (|||%d|)" % p)
            elif cmd in ("RETR", "STOR", "NLST"):
                try:
                    chemin = nom_sur(arg) if cmd != "NLST" else None
                except ValueError:
                    self.dire("553 nom refuse")
                    continue
                if cmd == "RETR" and not os.path.isfile(chemin):
                    self.dire("550 absent")
                    continue
                self.dire("150 ouverture")
                d, _ = pasv.accept()
                pasv.close()
                if cmd == "RETR":
                    with open(chemin, "rb") as f:
                        d.sendall(f.read())
                elif cmd == "NLST":
                    d.sendall("".join(n + "\r\n" for n in sorted(os.listdir(RACINE))).encode())
                else:
                    with open(chemin, "wb") as f:
                        while True:
                            b = d.recv(65536)
                            if not b:
                                break
                            f.write(b)
                d.close()
                self.dire("226 fini")
            elif cmd in ("SIZE", "MDTM", "DELE", "RNFR", "RNTO"):
                try:
                    chemin = nom_sur(arg)
                except ValueError:
                    self.dire("553 nom refuse")
                    continue
                if cmd == "RNTO":
                    os.rename(renommer, chemin)
                    self.dire("250 renomme")
                elif not os.path.isfile(chemin):
                    self.dire("550 absent")
                elif cmd == "SIZE":
                    self.dire("213 %d" % os.path.getsize(chemin))
                elif cmd == "MDTM":
                    self.dire("213 20261221143005")
                elif cmd == "DELE":
                    os.remove(chemin)
                    self.dire("250 supprime")
                else:
                    renommer = chemin
                    self.dire("350 attente")
            else:
                print("FTP inconnu :", cmd, file=sys.stderr, flush=True)
                self.dire("502 inconnu")

class FS(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

hs = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
fs = FS(("127.0.0.1", 0), F)
threading.Thread(target=fs.serve_forever, daemon=True).start()
print(hs.server_address[1], fs.server_address[1], flush=True)
hs.serve_forever()
PY
python3 -I "$work/serveurs.py" "$work/ftp" >"$work/ports" &
pid=$!
i=0
while [ ! -s "$work/ports" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
read -r http ftp <"$work/ports" || true
test -n "${ftp:-}" || { echo "ÉCHEC : les serveurs locaux n'ont pas démarré"; exit 1; }

set +e
(cd "$temoins" && WINLUX_BCL_DIR="$root/build/bcl" PULSE_SERVER=unix:/nonexistent \
    WINLUX_TEMOIN_HTTP="http://127.0.0.1:$http" WINLUX_TEMOIN_FTP="ftp://127.0.0.1:$ftp" \
    timeout 120 env -u DISPLAY "$winlux" ClientWeb.exe)
code=$?
set -e
if [ "$code" != 200 ]; then
    echo "ÉCHEC : témoin ClientWeb, code $code (200 attendu)"
    exit 1
fi
echo "ok : prises, WebClient HTTP et FtpWebRequest contre 127.0.0.1 (#733)"
