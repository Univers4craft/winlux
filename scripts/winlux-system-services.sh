#!/bin/sh
# Services système de Winlux (root) : D-Bus système, polkit, udisks,
# NetworkManager, CUPS et Bluetooth. Winlux n'a pas systemd : l'init les
# démarre ici, une fois, avant le bureau. Le bureau lui-même (session Live
# en root, ou session du compte sur un système installé) ne lance que ce
# qui appartient à l'utilisateur.
set -eu
# Démons Python résidents lancés depuis leur bytecode en cache (#3107) : sans
# lui, chacun garde toute la session la mémoire de sa propre compilation.
py=
if test -x /usr/lib/winlux/winlux-python; then py=/usr/lib/winlux/winlux-python; fi
# L'init tourne en umask 077 : les services lancés ici (NetworkManager,
# polkit…) écriraient des fichiers illisibles par le compte du bureau, dont
# /etc/resolv.conf (aucun nom résolu depuis le compte, « connecté mais rien
# ne marche »).
umask 022
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/run/dbus/system_bus_socket
# Chargeurs d'images GTK (PNG, SVG) : sans ce cache, icônes et fenêtres GTK
# plantent. Régénéré seulement s'il manque ou si un chargeur a été installé
# depuis (paquet APT) ; écrit en root, lisible par tous les comptes.
pixbuf_dir=/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0
if ! test -s "$pixbuf_dir/loaders.cache" || test -n "$(find "$pixbuf_dir/loaders" -newer "$pixbuf_dir/loaders.cache" -print 2>/dev/null | head -n 1)"; then
    for query in /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders /usr/bin/gdk-pixbuf-query-loaders; do
        if test -x "$query"; then "$query" --update-cache; break; fi
    done
fi
chmod 644 "$pixbuf_dir/loaders.cache" 2>/dev/null || true
mkdir -p /run/winlux /var/lib/dbus
# Nom de la machine (#1372) : posé avant les services. avahi-daemon le lit
# une seule fois à son démarrage ; NetworkManager le posait quelques
# centaines de millisecondes trop tard et le PC s'annonçait « none.local »
# sur le réseau (imprimantes, partage, partage de proximité).
host_name_now=$(cat /proc/sys/kernel/hostname 2>/dev/null || true)
case "$host_name_now" in
    ''|'(none)'|localhost)
        host_name_file=
        if test -s /etc/hostname; then read -r host_name_file </etc/hostname || true; fi
        case "$host_name_file" in
            ''|-*|*[!A-Za-z0-9.-]*) ;;
            *) printf '%s\n' "$host_name_file" >/proc/sys/kernel/hostname 2>/dev/null || true ;;
        esac ;;
esac
# Fin du nom de la machine.
# SMBIOS (#1197) : le noyau ne laisse lire /sys/firmware/dmi/tables qu'à
# root ; GetSystemFirmwareTable('RSMB') le donne à tout programme sous
# Windows, donc une copie lisible par tous les comptes est posée ici.
if test -r /sys/firmware/dmi/tables/DMI; then
    mkdir -p /run/winlux/firmware
    chmod 755 /run/winlux/firmware
    for table in smbios_entry_point DMI; do
        cat "/sys/firmware/dmi/tables/$table" >"/run/winlux/firmware/$table" 2>/dev/null || true
        chmod 644 "/run/winlux/firmware/$table" 2>/dev/null || true
    done
fi
if ! test -e /var/run && ! test -L /var/run; then ln -s /run /var/run; fi
# Identité propre à chaque machine : l'image portait un machine-id et une clé
# TLS « snakeoil » communs à toutes les installations d'une même version
# (épreuve en VM du 19/12/2026). Une fois par système, au premier démarrage
# qui passe ici : le marqueur d'abord, pour ne jamais recommencer à chaque
# démarrage si /var est en lecture seule. La paire snakeoil n'est utilisée par
# aucun service de Winlux ; make-ssl-cert en refera une propre si un paquet
# qui en a besoin l'installe.
identity_marker=/var/lib/winlux/machine-identity
if ! test -e "$identity_marker" && mkdir -p /var/lib/winlux && : >"$identity_marker" 2>/dev/null; then
    rm -f /etc/machine-id /var/lib/dbus/machine-id
    find /etc/ssl/certs -maxdepth 1 -lname '*ssl-cert-snakeoil.pem' -delete 2>/dev/null || true
    rm -f /etc/ssl/private/ssl-cert-snakeoil.key /etc/ssl/certs/ssl-cert-snakeoil.pem
fi
/usr/bin/dbus-uuidgen --ensure=/etc/machine-id
chmod 644 /etc/machine-id
chmod 755 /var/lib/dbus
ln -sf /etc/machine-id /var/lib/dbus/machine-id
# Hardware services run on the system bus; applications use the session bus.
mkdir -p /run/dbus
chmod 755 /run/dbus
if ! test -S /run/dbus/system_bus_socket; then
    /usr/bin/dbus-daemon --system --fork >/run/winlux/system-bus.log 2>&1
fi
# Winlux uses its own init, so start hardware daemons directly instead of
# relying on systemd activation from the distribution's D-Bus service files.
wait_bus_name() {
    bus=$1; name=$2; service_pid=$3; service_log=$4
    for attempt in $(seq 1 150); do
        if /usr/bin/gdbus call "--$bus" --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner \
            --timeout 2 "$name" 2>/dev/null | grep -q true; then return 0; fi
        if ! kill -0 "$service_pid" 2>/dev/null; then
            echo "Service arrêté avant son enregistrement D-Bus : $name" >&2
            cat "$service_log" >&2
            return 1
        fi
        sleep 0.2
    done
    echo "Service D-Bus indisponible : $name ; journal : $service_log" >&2
    cat "$service_log" >&2
    return 1
}
# polkitd et udisksd démarrent en même temps ; on attend ensuite les deux.
polkit_pid=
udisks_pid=
# Règle polkit du réseau (comptes netdev) posée et lisible avant polkitd,
# resolv.conf lisible : sur le système installé comme en Live.
if test -x /usr/bin/winlux-network-perms; then /usr/bin/winlux-network-perms || true; fi
if test -x /usr/lib/polkit-1/polkitd; then
    /usr/lib/polkit-1/polkitd >/run/winlux/polkit.log 2>&1 &
    polkit_pid=$!
fi
if test -x /usr/libexec/udisks2/udisksd; then
    /usr/libexec/udisks2/udisksd --no-debug >/run/winlux/udisks.log 2>&1 &
    udisks_pid=$!
fi
# Batterie et secteur pour les applications Linux (#631) : Edge, Chromium,
# GTK et les lecteurs vidéo lisent UPower (DisplayDevice) ; sans systemd,
# personne ne l'activait.
if test -x /usr/libexec/upowerd; then
    mkdir -p /var/lib/upower
    /usr/libexec/upowerd >/run/winlux/upower.log 2>&1 &
fi
if test -n "$polkit_pid"; then wait_bus_name system org.freedesktop.PolicyKit1 "$polkit_pid" /run/winlux/polkit.log; fi
if test -n "$udisks_pid"; then wait_bus_name system org.freedesktop.UDisks2 "$udisks_pid" /run/winlux/udisks.log; fi
if test -x /usr/sbin/NetworkManager; then
    mkdir -p /etc/netplan /etc/NetworkManager/system-connections
    # Journaux du réseau (#457) : sans journald ni syslog, « wpa_supplicant -s »
    # et le journal par défaut de NetworkManager partaient dans le vide, et un
    # échec Wi-Fi ne laissait aucune trace. Fichiers dans /var/log/winlux,
    # gardés d'un démarrage à l'autre (.1 = démarrage précédent), lus par
    # « Signaler un problème » ; /run/winlux garde les anciens noms.
    netlog=/var/log/winlux
    mkdir -p "$netlog"
    chmod 755 "$netlog"
    for name in network-manager wpa-supplicant; do
        if test -s "$netlog/$name.log"; then mv -f "$netlog/$name.log" "$netlog/$name.1.log"; fi
        : >"$netlog/$name.log"
        chmod 644 "$netlog/$name.log"
        ln -sf "$netlog/$name.log" "/run/winlux/$name.log"
    done
    if test -x /usr/sbin/wpa_supplicant; then
        /usr/sbin/wpa_supplicant -u -t -f "$netlog/wpa-supplicant.log" >>"$netlog/wpa-supplicant.log" 2>&1 &
    fi
    # --debug : messages sur la sortie d'erreur (niveau INFO, inchangé).
    /usr/sbin/NetworkManager --no-daemon --debug >>"$netlog/network-manager.log" 2>&1 &
    # Taille bornée : au-delà de 4 Mio, copie en .1 puis remise à zéro (les deux
    # programmes écrivent en ajout, la remise à zéro est sûre).
    (
        while sleep 300; do
            for name in network-manager wpa-supplicant; do
                size=$(wc -c <"$netlog/$name.log" 2>/dev/null || echo 0)
                if test "$size" -gt 4194304; then
                    cp -f "$netlog/$name.log" "$netlog/$name.1.log" && : >"$netlog/$name.log"
                fi
            done
        done
    ) >/dev/null 2>&1 &
    network_pid=$!
    echo "$network_pid" >/run/winlux/network-manager.pid
    /usr/bin/winlux-network-watch "$network_pid" >/run/winlux/network-fallback.log 2>&1 &
fi
# Imprimantes (#622) : les administrateurs dans lpadmin, que CUPS exige pour
# « Rechercher » et « Ajouter » (lpinfo, lpadmin) faute de logind.
if test -x /usr/sbin/cupsd && test -x /usr/bin/winlux-accounts; then
    /usr/bin/winlux-accounts sync-printing >>/run/winlux/cups.log 2>&1 || true
fi
# Découverte réseau (#623) : sans avahi-daemon, aucune annonce mDNS n'est vue,
# les backends dnssd/driverless de CUPS ne trouvent aucune imprimante Wi-Fi
# (IPP Everywhere, AirPrint) et le partage annoncé par winlux-share reste
# invisible. systemd le lançait par activation ; ici, avant cupsd.
if test -x /usr/sbin/avahi-daemon && ! test -S /run/avahi-daemon/socket; then
    if grep -q '^avahi:' /etc/passwd; then
        mkdir -p /run/avahi-daemon
        /usr/sbin/avahi-daemon --no-rlimits >/run/winlux/avahi.log 2>&1 &
        echo "$!" >/run/winlux/avahi.pid
    else
        echo "avahi-daemon non lancé : compte avahi absent" >/run/winlux/avahi.log
    fi
fi
# Printing (#111): there is no systemd to socket-activate CUPS, start it here.
if test -x /usr/sbin/cupsd && ! test -S /run/cups/cups.sock; then
    mkdir -p /run/cups /var/spool/cups/tmp /var/cache/cups
    /usr/sbin/cupsd -f >>/run/winlux/cups.log 2>&1 &
fi
# Imprimante USB déjà branchée au démarrage (#165) : la règle udev ne voit
# que les branchements ; une passe, en arrière-plan, une fois CUPS prêt.
if test -x /usr/lib/winlux/winlux-printer-auto; then
    (setsid /usr/lib/winlux/winlux-printer-auto --boot >/dev/null 2>&1 &)
fi
# cups-browsed (s'il est livré) ajoute les imprimantes découvertes en mDNS.
if test -x /usr/sbin/cups-browsed && ! pgrep -x cups-browsed >/dev/null 2>&1; then
    /usr/sbin/cups-browsed >/run/winlux/cups-browsed.log 2>&1 &
fi
# Cartes à puce (#3486) : systemd lançait pcscd à la demande par son socket ;
# ici il tourne dès le démarrage (116 Ko) et suit les lecteurs branchés.
# Sans logind, polkit ne sait pas quelle session est active : la règle
# 50-winlux-pcsc.rules ouvre le lecteur aux seuls comptes du bureau (plugdev).
if test -x /usr/sbin/pcscd && ! test -S /run/pcscd/pcscd.comm; then
    /usr/sbin/pcscd --foreground >/run/winlux/pcscd.log 2>&1 &
fi
# Bluetooth : bluetoothd tourne même sans adaptateur au démarrage. Une clé
# Bluetooth branchée ensuite (ou un adaptateur que le firmware réveille tard)
# n'avait aucun démon et restait inutilisable jusqu'au redémarrage
# (Forgejo #168). Sans adaptateur, il attend sans rien faire.
# Nom vu par les téléphones et casques : celui du PC, pas « BlueZ 5.x »
# (Forgejo #169). BlueZ ne remplace pas %h : une copie de main.conf
# dans /run porte le nom du PC ; un nom choisi dans main.conf est gardé.
bt_conf=/etc/bluetooth/main.conf
if test -r "$bt_conf" && ! grep -q '^Name[[:space:]]*=' "$bt_conf"; then
    pc_name=$(hostname 2>/dev/null | cut -d. -f1 | tr -cd 'A-Za-z0-9-')
    case "$pc_name" in ""|localhost) pc_name=Winlux ;; esac
    sed "s/^#Name = BlueZ\$/Name = $pc_name/" "$bt_conf" >/run/winlux/bluetooth-main.conf && bt_conf=/run/winlux/bluetooth-main.conf
fi
for bluetooth in /usr/lib/bluetooth/bluetoothd /usr/libexec/bluetooth/bluetoothd; do
    if test -x "$bluetooth"; then "$bluetooth" -n -f "$bt_conf" >/run/winlux/bluetooth.log 2>&1 & break; fi
done
# Luminosité : sans rétroéclairage (PC de bureau), on cherche un écran réglable
# par son câble (DDC/CI). En arrière-plan : ddcutil met quelques secondes.
if test -x /usr/bin/winlux-brightness && test -x /usr/bin/ddcutil && \
        test -z "$(ls -A /sys/class/backlight/ 2>/dev/null)"; then
    /usr/bin/winlux-brightness detect-ddc >/run/winlux/brightness-ddc.log 2>&1 &
fi
# Heure : une date fausse fait refuser tous les certificats (sites, mises à
# jour, Wi-Fi d'entreprise). Le noyau a déjà lu l'horloge matérielle ; le
# démon la règle par SNTP dès que le réseau répond (désactivable dans
# Paramètres > Heure et langue), avant toute vérification TLS du bureau.
if test -x /usr/bin/winlux-certificates; then
    $py /usr/bin/winlux-certificates time-daemon >/run/winlux/time-sync.log 2>&1 &
fi
# Contrôle parental (#661) : temps d'écran, applications et sites bloqués des
# comptes surveillés. Un seul service (il le vérifie lui-même) ; journal hors
# du dossier collant /run/winlux, qu'un compte ne peut pas préparer (#633).
# Sans systemd, « supervise » le relance s'il s'arrête (#2247).
if test -x /usr/bin/winlux-parental && test "$(id -u)" = 0; then
    setsid $py /usr/bin/winlux-parental supervise >>/run/winlux-parental.log 2>&1 &
fi
