#!/usr/bin/env python3
"""Download a coherent native desktop dependency set without installing on host."""
import pathlib
import re
import shutil
import subprocess
import sys

# Firmwares (#1430) : les paquets de linux-firmware un par un, sans ceux
# qu'aucun PC ne porte : commutateurs de centre de données (Mellanox Spectrum,
# Marvell Prestera), cartes réseau et de stockage de serveurs (Netronome,
# QLogic) et puces Qualcomm ARM de téléphones et de cartes (qualcomm-misc),
# environ 230 Mo. Le Wi-Fi et le Bluetooth Qualcomm et Atheros restent
# (qualcomm-wireless), comme tout le reste du métapaquet.
LINUX_FIRMWARE = ["linux-firmware-amd-graphics", "linux-firmware-amd-misc",
                  "linux-firmware-broadcom-wireless", "linux-firmware-intel-graphics",
                  "linux-firmware-intel-misc", "linux-firmware-intel-wireless",
                  "linux-firmware-marvell-wireless", "linux-firmware-mediatek",
                  "linux-firmware-misc", "linux-firmware-nvidia-graphics",
                  "linux-firmware-qualcomm-graphics", "linux-firmware-qualcomm-wireless",
                  "linux-firmware-realtek"]
PACKAGES = ["openbox", "xscreensaver", "xscreensaver-gl", "wmctrl", "xdotool",
            "dbus-x11", "adwaita-icon-theme", "libgl1-mesa-dri", "xdg-utils",
            "python3-minimal", "alsa-utils", "librsvg2-common",
            "x11-utils", "x11-xserver-utils", "locales", "libglib2.0-bin",
            "libgdk-pixbuf2.0-bin", "desktop-file-utils", "shared-mime-info", "x11-apps",
            "python3-gi", "gir1.2-gtk-3.0", "gir1.2-wnck-3.0", "python3-xlib", "network-manager", "network-manager-gnome",
            "bluez", "blueman", "brightnessctl",
            # Interrupteurs radio (rfkill unblock dans winlux-bluetooth, #604).
            "rfkill",
            # Trousseau de secrets (libsecret : Claude, navigateurs, mail),
            # ouvert à la connexion par winlux-keyring (#1488).
            "gnome-keyring",
            # glxinfo : moteur de rendu OpenGL dans le rapport de bug (#610).
            "mesa-utils",
            # Bus d'accessibilité org.a11y.Bus : lecteurs d'écran, Narrateur,
            # clavier visuel (#615).
            "at-spi2-core",
            # Batterie et secteur pour les applications Linux (UPower, #631).
            "upower",
            # Luminosité des écrans de bureau par leur câble (DDC/CI, winlux-brightness).
            "ddcutil", "flatpak", "gvfs", "gvfs-backends",
            # « Disques » (gnome-disk-utility) n'est plus préinstallé (#1430) : la
            # Boutique le propose toujours.
            "udisks2",
            "xsettingsd", "policykit-1-gnome", "pkexec", "wpasupplicant",
            "pciutils", "usbutils", *LINUX_FIRMWARE, "mesa-vulkan-drivers",
            # Polices aux métriques d'Arial, Times New Roman et Courier New :
            # les fenêtres des .exe gardent leur mise en page.
            "fonts-liberation",
            # Métriques de Calibri et Cambria, polices par défaut des
            # documents Office (Carlito : OFL 1.1, Caladea : Apache 2.0).
            "fonts-crosextra-carlito", "fonts-crosextra-caladea",
            # Cascadia Code et Mono : polices de Windows 11 publiées par
            # Microsoft sous OFL 1.1, donc livrables telles quelles.
            "fonts-cascadia-code",
            # Chinois, japonais et coréen : un .exe qui en affiche (lien
            # « 支持台灣獨立 » de Notepad++) a ses glyphes par repli de police
            # au lieu de carrés, comme la liaison de polices de Windows (#745).
            "fonts-wqy-microhei",
            "libgl1", "libglx-mesa0", "irqbalance",
            # Lecteurs réseau montés comme disques (winlux-drives).
            "fuse3", "sshfs", "cifs-utils", "nfs-common", "rclone",
            # AppImage : leur lanceur charge libfuse.so.2 (FUSE 2) pour se
            # monter ; sans elle, une AppImage téléchargée ne démarre pas (#395).
            "libfuse2t64",
            # Partage de dossiers vers Windows et Mac (winlux-share) : serveur
            # SMB standard et annonce WS-Discovery pour le panneau Réseau.
            "samba", "wsdd",
            # Voix du Narrateur (Parametres > Accessibilite).
            "espeak-ng",
            # Impression : CUPS (pont IPP de winspool), filtres PDF et IPP-over-USB.
            "cups", "cups-filters", "ipp-usb",
            # Cartes à puce (#3486) : lecteurs CCID (carte d'identité, carte de
            # santé, jetons de signature) pour les navigateurs et OpenSC.
            "pcscd", "libccid",
            # Imprimantes Wi-Fi (IPP Everywhere, AirPrint) annoncées en mDNS (#623).
            "avahi-daemon",
            # Son : PipeWire (un flux par .exe, volume par application) et pactl.
            "pipewire", "pipewire-pulse", "pipewire-alsa", "wireplumber", "pulseaudio-utils",
            # Son des portables récents : firmware Sound Open Firmware (Intel
            # depuis 2019, AMD) et profils UCM qui décrivent haut-parleurs,
            # prise casque et micros numériques à PipeWire.
            "firmware-sof-signed", "alsa-ucm-conf",
            # Wi-Fi : base de réglementation (regulatory.db). Sans elle le pays
            # reste « monde » : canaux 12-13 et une partie du 5 GHz bloqués, une
            # box sur le canal 12 ou 13 est invisible.
            "wireless-regdb",
            # VPN et point d'accès sans fil mobile (#660) : greffon OpenVPN de
            # NetworkManager (WireGuard y est intégré), dnsmasq pour les adresses
            # des appareils du point d'accès, nft pour la traduction d'adresses,
            # iw pour les cartes capables de point d'accès.
            "network-manager-openvpn", "openvpn", "dnsmasq-base", "nftables", "iw",
            # Certificats : magasin Mozilla, update-ca-certificates (openssl) et
            # certutil pour les navigateurs NSS (winlux-certificates).
            "ca-certificates", "openssl", "libnss3-tools",
            # Écran de verrouillage (winlux-lock) : crypt() des mots de passe, inactivité X11.
            "libcrypt1", "libxss1", "python3-gi-cairo",
            # Compositeur : déplacements sans traînées, ombres et coins arrondis.
            "picom",
            # Capture d'écran (winlux-capture, #3046) : xclip garde l'image au
            # presse-papiers après la fermeture de l'outil (≈ 1 Mo, jusqu'au
            # copier suivant), au lieu d'un processus Python resté ouvert.
            "xclip"]

def main():
    work = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "build/desktop-components").resolve()
    work.mkdir(parents=True, exist_ok=True)
    for directory in ["state/lists/partial", "cache/archives/partial", "log"]:
        (work / directory).mkdir(parents=True, exist_ok=True)
    release = dict(line.split("=", 1) for line in pathlib.Path("/etc/os-release").read_text().splitlines() if "=" in line)
    suite = release.get("UBUNTU_CODENAME", release.get("VERSION_CODENAME", "")).strip('"')
    if not re.fullmatch(r"[a-z]+", suite):
        raise RuntimeError("An Ubuntu archive codename is required")
    # Only Ubuntu archives, not unrelated third-party host repositories.
    sources = work / "sources.list"
    sources.write_text("".join(f"deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg arch=amd64] {base} {name} main universe multiverse\n"
                               for base, name in [("https://archive.ubuntu.com/ubuntu", suite),
                                                  ("https://archive.ubuntu.com/ubuntu", suite + "-updates"),
                                                  ("https://security.ubuntu.com/ubuntu", suite + "-security")]))
    options = ["-o", "Debug::NoLocking=1", "-o", f"Dir::State={work / 'state'}",
               "-o", "Dir::State::status=/dev/null", "-o", f"Dir::Cache={work / 'cache'}",
               "-o", f"Dir::Log={work / 'log'}", "-o", "Acquire::Retries=2",
               "-o", f"Dir::Etc::sourcelist={sources}", "-o", "Dir::Etc::sourceparts=-"]
    subprocess.run(["apt-get", *options, "update"], check=True)
    plan = subprocess.check_output(["apt-get", *options, "--simulate", "--no-install-recommends", "install", *PACKAGES], text=True)
    selected = {(name.split(":", 1)[0], version) for name, version in
                re.findall(r"^Inst (\S+) (?:\[[^\]]*\] )?\((\S+)", plan, re.MULTILINE)}
    if not selected: raise RuntimeError("Empty native desktop dependency plan")
    subprocess.run(["apt-get", *options, "--download-only", "--yes",
                    "--no-install-recommends", "install", *PACKAGES], check=True)
    root = work / "root"
    if root.exists():
        if not (work / ".winlux-components").is_file():
            raise RuntimeError("Refusing to replace an unmarked component root")
        shutil.rmtree(root)
    root.mkdir()
    (work / ".winlux-components").touch()
    for package in sorted((work / "cache/archives").glob("*.deb")):
        metadata = subprocess.check_output(["dpkg-deb", "-f", str(package), "Package", "Version"], text=True)
        fields = dict(line.split(": ", 1) for line in metadata.splitlines() if ": " in line)
        if (fields.get("Package"), fields.get("Version")) not in selected: continue
        subprocess.run(["dpkg-deb", "-x", str(package), str(root)], check=True)
    print(f"Native desktop payload ready: {root}")

if __name__ == "__main__":
    main()
