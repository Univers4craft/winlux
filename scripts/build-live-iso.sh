#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
out=${1:-"$root/build/winlux-live-test.iso"}
case "$out" in
    /*) ;;
    *) out="$root/$out" ;;
esac
work="$root/build/winlux-live-test"
stage="$work/initramfs-root"
apt_base=${WINLUX_APT_BASE:-"$root/build/apt-base/root.tar"}
if test "${WINLUX_LEGACY_BASE:-0}" != 1; then
    test -s "$apt_base" || { echo "Base APT native absente : préparez-la avec scripts/prepare-apt-base.py (--kernel et --kernel-release)." >&2; exit 1; }
    native_codename=$(. /etc/os-release; printf '%s\n' "${UBUNTU_CODENAME:-${VERSION_CODENAME:-}}")
    test "$native_codename" = resolute && test "$(dpkg --print-architecture)" = amd64 || {
        echo 'La construction APT native nécessite un hôte Ubuntu Resolute amd64 (ou dérivé compatible).' >&2
        exit 1
    }
fi
iso_root="$work/iso-root"
kernel=${WINLUX_KERNEL:-/boot/vmlinuz}
kernel_release=${WINLUX_KERNEL_RELEASE:-$(uname -r)}
# Modules of another kernel than the host's (Winlux kernel, CORE-2.7): the
# directory that holds lib/modules/$kernel_release, e.g. an extracted
# linux-image .deb. Empty: the host's /lib/modules, as before.
WINLUX_MODULES_ROOT=${WINLUX_MODULES_ROOT:-}
export WINLUX_MODULES_ROOT
WINLUX_HOST_MODULES=${WINLUX_HOST_MODULES:-$WINLUX_MODULES_ROOT/lib/modules}
export WINLUX_HOST_MODULES
virtio_dma_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/virtio/virtio_dma_buf.ko.zst"
virtio_gpu_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/gpu/drm/virtio/virtio-gpu.ko.zst"
virtio_input_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/virtio/virtio_input.ko.zst"
serio_raw_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/input/serio/serio_raw.ko.zst"
psmouse_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/input/mouse/psmouse.ko.zst"
hid_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/hid/hid.ko.zst"
usbhid_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/hid/usbhid/usbhid.ko.zst"
hid_generic_module="$WINLUX_HOST_MODULES/$kernel_release/kernel/drivers/hid/hid-generic.ko.zst"
fonts=${WINLUX_X11_FONTS:-/usr/share/fonts/X11/misc}
xkb=${WINLUX_XKB_DATA:-/usr/share/X11/xkb}
xorg=${WINLUX_XORG:-/usr/lib/xorg/Xorg}
xorg_modules=${WINLUX_XORG_MODULES:-/usr/lib/xorg/modules}
truetype_fonts=${WINLUX_TRUETYPE_FONTS:-/usr/share/fonts/truetype/dejavu}
xft_library=${WINLUX_XFT_LIBRARY:-$(ldconfig -p | awk '$1 == "libXft.so.2" { print $NF; exit }')}
cairo_library=${WINLUX_CAIRO_LIBRARY:-$(ldconfig -p | awk '$1 == "libcairo.so.2" { print $NF; exit }')}

for tool in cargo bash cpio depmod modprobe fakeroot find gzip grub-mkrescue grub-script-check ldd ldconfig sha256sum xorriso zstd mksquashfs; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "outil requis absent : $tool" >&2
        exit 1
    }
done
# Trois chemins d'amorçage : BIOS, UEFI 64 bits, et UEFI 32 bits pour les
# processeurs 64 bits sur micrologiciel 32 bits (tablettes Atom).
for platform in i386-pc x86_64-efi i386-efi; do
    test -d "/usr/lib/grub/$platform" || {
        echo "modules GRUB $platform absents (paquets grub-pc-bin, grub-efi-amd64-bin, grub-efi-ia32-bin)" >&2
        exit 1
    }
done
if ! test -r "$kernel"; then
    echo "noyau absent ou illisible : $kernel" >&2
    echo "indiquez un noyau lisible avec WINLUX_KERNEL=/chemin/vers/vmlinuz" >&2
    exit 1
fi
for path in /usr/bin/busybox /usr/bin/xrandr /usr/bin/curl /usr/bin/install /usr/bin/udevadm /usr/bin/Xvfb /usr/bin/xkbcomp "$xorg" "$xorg_modules" "$fonts" "$xkb" "$truetype_fonts" /usr/lib/udev/rules.d /etc/fonts /etc/ssl/certs/ca-certificates.crt; do
    test -e "$path" || { echo "fichier requis absent : $path" >&2; exit 1; }
done
test -r /usr/share/X11/xorg.conf.d/40-libinput.conf || { echo "configuration libinput Xorg absente" >&2; exit 1; }
test -r "$xft_library" || { echo "bibliothèque Xft absente : $xft_library" >&2; exit 1; }
test -r "$cairo_library" || { echo "bibliothèque Cairo absente : $cairo_library" >&2; exit 1; }
# A required driver is either a module file or built into the kernel
# (modules.builtin): the Winlux kernel builds virtio_dma_buf in, for one.
builtin_list="$WINLUX_HOST_MODULES/$kernel_release/modules.builtin"
kernel_has_module() {
    test -r "$1" && return 0
    test -r "$builtin_list" && grep -q "/$(basename "$1" .ko.zst).ko\$" "$builtin_list"
}
copy_early_module() {
    # Built-in drivers need no file: the init's insmod then fails quietly.
    if test -r "$1"; then zstd -q -d -c "$1" >"$2"; fi
}
for module in "$virtio_dma_module" "$virtio_gpu_module" "$virtio_input_module" "$serio_raw_module" "$psmouse_module" "$hid_module" "$usbhid_module" "$hid_generic_module"; do
    kernel_has_module "$module" || { echo "module noyau requis absent : $module" >&2; exit 1; }
done

mkdir -p "$root/build"
rm -rf "$work"
mkdir -p \
    "$stage/bin" "$stage/boot" "$stage/dev" "$stage/etc/winlux" "$stage/lib" "$stage/lib64" "$stage/sbin" \
    "$stage/lib/modules/$kernel_release" \
    "$stage/opt/winlux/scripts" "$stage/opt/winlux/tests" "$stage/proc" \
    "$stage/root/.local/share/winlux" "$stage/run" "$stage/sys" "$stage/tmp" \
    "$stage/usr/bin" "$stage/usr/lib" "$stage/usr/lib/systemd" "$stage/usr/lib/udev" "$stage/usr/lib/xorg" "$stage/usr/share/fonts/X11" \
    "$stage/usr/share/applications" "$stage/usr/share/fonts/truetype" \
    "$stage/usr/share/icons" "$stage/usr/share/pixmaps" \
    "$stage/usr/share/X11" "$stage/etc/fonts"

cd "$root"
cargo build --release -p winlux
# Une image doit dire de quel commit elle vient : sans lui, un rapport de
# plantage ne se relie plus aux sources (#398). WINLUX_COMMIT l'impose quand
# l'arbre n'est pas un dépôt git.
case "$("$root/target/release/winlux" --version 2>/dev/null)" in
    *"(commit inconnu)"*|"")
        echo "build: le commit de construction est inconnu (pas de dépôt git lisible). Relancez avec WINLUX_COMMIT=<commit>." >&2
        exit 1 ;;
esac
bash scripts/build-tests.sh

cp "$root/target/release/winlux" "$stage/usr/bin/winlux"
# BCL Winlux écrite en C# (étape 7 du moteur .NET) : seule la mscorlib.dll
# compilée entre dans l'ISO ; Roslyn et le runtime qui le fait tourner restent
# sur la machine de construction.
bash scripts/build-bcl.sh
install -D -m 644 "$root/build/bcl/mscorlib.dll" "$stage/opt/winlux/bcl/mscorlib.dll"
# Lecteurs réseau (FTP, SFTP, SMB, NFS, WebDAV, S3) : même binaire.
ln -sf winlux "$stage/usr/bin/winlux-drives"
cp "$root/scripts/winlux-update.sh" "$stage/usr/bin/winlux-update"
cp "$root/scripts/winlux-update-progress.py" "$stage/usr/bin/winlux-update-progress"
chmod 755 "$stage/usr/bin/winlux-update-progress"
cp "$root/scripts/winlux-control.sh" "$stage/usr/bin/winlux-control"
cp "$root/scripts/winlux-speak.sh" "$stage/usr/bin/winlux-speak"
chmod 755 "$stage/usr/bin/winlux-speak"
cp "$root/scripts/winlux-journal.sh" "$stage/usr/bin/winlux-journal"
cp "$root/scripts/winlux-restore.sh" "$stage/usr/bin/winlux-restore"
cp "$root/scripts/winlux-sysupdate.sh" "$stage/usr/bin/winlux-sysupdate"
chmod 755 "$stage/usr/bin/winlux-sysupdate"
cp "$root/scripts/winlux-efi-entry.sh" "$stage/usr/bin/winlux-efi-entry"
chmod 755 "$stage/usr/bin/winlux-efi-entry"
cp "$root/scripts/winlux-network.sh" "$stage/usr/bin/winlux-network"
cp "$root/scripts/winlux-bluetooth.sh" "$stage/usr/bin/winlux-bluetooth"
chmod 755 "$stage/usr/bin/winlux-bluetooth"
cp "$root/scripts/winlux-display.sh" "$stage/usr/bin/winlux-display"
chmod 755 "$stage/usr/bin/winlux-display"
mkdir -p "$stage/usr/lib/winlux/sleep.d"
cp "$root/scripts/winlux-sleep-display.sh" "$stage/usr/lib/winlux/sleep.d/10-display"
chmod 755 "$stage/usr/lib/winlux/sleep.d/10-display"
cp "$root/scripts/winlux-touchpad.sh" "$stage/usr/bin/winlux-touchpad"
chmod 755 "$stage/usr/bin/winlux-touchpad"
cp "$root/scripts/winlux-sleep-touchpad.sh" "$stage/usr/lib/winlux/sleep.d/20-touchpad"
chmod 755 "$stage/usr/lib/winlux/sleep.d/20-touchpad"
cp "$root/scripts/winlux-prime-run.sh" "$stage/usr/bin/winlux-prime-run"
chmod 755 "$stage/usr/bin/winlux-prime-run"
# Historique des fichiers, sessions multi-utilisateur, bureau à distance
cp "$root/scripts/winlux-backup.sh" "$stage/usr/bin/winlux-backup"
cp "$root/scripts/winlux-sessions.sh" "$stage/usr/bin/winlux-sessions"
cp "$root/scripts/winlux-xcookie.sh" "$stage/usr/bin/winlux-xcookie"
cp "$root/scripts/winlux-seat.py" "$stage/usr/bin/winlux-seat"
cp "$root/scripts/winlux-remote-config.sh" "$stage/usr/bin/winlux-remote-config"
cp "$root/target/release/winlux-remote" "$stage/usr/bin/winlux-remote"
cp "$root/target/release/winlux-fond-anime" "$stage/usr/bin/winlux-fond-anime"
chmod 755 "$stage/usr/bin/winlux-fond-anime"
chmod 755 "$stage/usr/bin/winlux-backup" "$stage/usr/bin/winlux-seat" "$stage/usr/bin/winlux-sessions" "$stage/usr/bin/winlux-xcookie" "$stage/usr/bin/winlux-remote-config" "$stage/usr/bin/winlux-remote"
# Partage de dossiers (Samba si présent) et transfert des réglages par fichier.
cp "$root/scripts/winlux-share.sh" "$stage/usr/bin/winlux-share"
cp "$root/scripts/winlux-transfer.sh" "$stage/usr/bin/winlux-transfer"
chmod 755 "$stage/usr/bin/winlux-share" "$stage/usr/bin/winlux-transfer"
mkdir -p "$stage/usr/share/winlux"
# Store de logiciels et gestionnaire de polices du shell.
# Lanceur (#3133) : la Boutique livrée est dans /usr/lib/winlux ; une version
# plus récente, signée et posée dans le compte depuis GitHub, la remplace.
cp "$root/scripts/winlux-store-lanceur.py" "$stage/usr/bin/winlux-store"
install -D -m 755 "$root/scripts/winlux-store.py" "$stage/usr/lib/winlux/winlux-store.py"
# Bytecode vérifié par empreinte : le lanceur ne recompile pas le Store
# (~34 ms) à chaque commande. Ignoré si la version de Python diffère.
python3 -c 'import py_compile, sys; py_compile.compile(sys.argv[1], doraise=True, invalidation_mode=py_compile.PycInvalidationMode.CHECKED_HASH)' \
    "$stage/usr/lib/winlux/winlux-store.py" || true
install -D -m 755 "$root/scripts/winlux-boutique-maj.py" "$stage/usr/lib/winlux/winlux-boutique-maj"
python3 -B "$root/scripts/build-store-bundle.py" livree "$stage/usr/share/winlux/boutique-livree.txt"
if test -f "$root/integration/native/keys/store-signing.pub"; then
    install -m 644 "$root/integration/native/keys/store-signing.pub" "$stage/usr/share/winlux/store-signing.pub"
fi
cp "$root/scripts/winlux-fonts.sh" "$stage/usr/bin/winlux-fonts"
cp "$root/integration/store-catalog.txt" "$stage/usr/share/winlux/store-catalog.txt"
# Catalogues ajoutés à la main par l'administrateur (aucun livré).
mkdir -p "$stage/etc/winlux/store-sources.d"
# Boutiques tierces proposées (docs/BOUTIQUES.md) : seulement leur description ;
# rien n'est téléchargé avant le choix de l'utilisateur, Flathub est proposé coché, décochable.
cp "$root/scripts/winlux-store-catalogs.py" "$stage/usr/bin/winlux-store-catalogs"
cp "$root/integration/store-catalogs.json" "$stage/usr/share/winlux/store-catalogs.json"
# Logiciels publiés pour Linux par leur éditeur (#1056) : seulement leur
# description ; téléchargés chez l'éditeur après confirmation, jamais dans l'ISO.
cp "$root/integration/store-editeurs.json" "$stage/usr/share/winlux/store-editeurs.json"
# Programmes .exe testés sur Winlux (#1515) : fiches épinglées, rien de téléchargé.
cp "$root/integration/store-windows-valides.json" "$stage/usr/share/winlux/store-windows-valides.json"
install -D -m 755 "$root/scripts/winlux-store-confirm.py" "$stage/usr/lib/winlux/winlux-store-confirm"
install -D -m 755 "$root/scripts/winlux-squirrel-update.py" "$stage/usr/lib/winlux/winlux-squirrel-update"
# Openbox de Winlux (#3064) : boutons Réduire et Agrandir selon le style Win32.
# Construit ici depuis la source Ubuntu vérifiée, sauf binaire fourni par
# WINLUX_OPENBOX. Jamais dans /usr/bin, qui reste à Ubuntu.
openbox_bin=${WINLUX_OPENBOX:-}
if test -z "$openbox_bin"; then
    sh "$root/scripts/build-openbox.sh" "$root/build/openbox"
    openbox_bin=$root/build/openbox/openbox
fi
install -D -m 755 "$openbox_bin" "$stage/usr/lib/winlux/openbox/openbox"
install -D -m 755 "$root/scripts/winlux-openbox.sh" "$stage/usr/lib/winlux/winlux-openbox"
install -m 755 "$root/scripts/winlux-store-repos.py" "$stage/usr/bin/winlux-store-repos"
chmod 755 "$stage/usr/bin/winlux-store" "$stage/usr/bin/winlux-fonts" "$stage/usr/bin/winlux-store-catalogs"
# Claude Code (#255) : « winlux-claude-code install » télécharge et vérifie
# claude.exe après le premier démarrage ; rien de lourd dans l'ISO.
if test -f "$root/scripts/winlux-claude-code.sh"; then
    install -m 755 "$root/scripts/winlux-claude-code.sh" "$stage/usr/bin/winlux-claude-code"
fi
cp "$root/scripts/winlux-dhcp-hook.sh" "$stage/usr/share/winlux/udhcpc.script"
cp "$root/integration/winlux-browser" "$stage/usr/bin/winlux-browser"
cp "$root/scripts/winlux-browsers.sh" "$stage/usr/bin/winlux-browsers"
chmod 755 "$stage/usr/bin/winlux-browsers"
cp "$root/integration/winlux-open" "$stage/usr/bin/winlux-open"
cp "$root/scripts/winlux-hardware.sh" "$stage/usr/bin/winlux-hardware"
cp "$root/scripts/winlux-firmware.sh" "$stage/usr/bin/winlux-firmware"
# Pilotes du matériel réel (cartes graphiques, NVIDIA, VA-API, microcode, fwupd).
install -m 755 "$root/scripts/winlux-drivers.py" "$stage/usr/bin/winlux-drivers"
install -m 755 "$root/scripts/winlux-hardware-check.py" "$stage/usr/bin/winlux-hardware-check"
install -m 755 "$root/scripts/winlux-rotation.py" "$stage/usr/bin/winlux-rotation"
chmod 755 "$stage/usr/bin/winlux-browser" "$stage/usr/bin/winlux-open" "$stage/usr/bin/winlux-control" "$stage/usr/bin/winlux-journal" "$stage/usr/bin/winlux-restore" "$stage/usr/bin/winlux-network" "$stage/usr/share/winlux/udhcpc.script" "$stage/usr/bin/winlux-hardware" "$stage/usr/bin/winlux-firmware"

# Installateur et outils associés
cp "$root/scripts/winlux-installer.py" "$stage/usr/bin/winlux-installer"
cp "$root/scripts/winlux-hw-detect.sh" "$stage/usr/bin/winlux-hw-detect"
cp "$root/scripts/winlux-first-boot.sh" "$stage/usr/bin/winlux-first-boot"
cp "$root/scripts/install.sh" "$stage/opt/winlux/scripts/install.sh"
cp "$root/scripts/winlux-grub-theme.sh" "$stage/opt/winlux/scripts/winlux-grub-theme.sh"
cp "$root/scripts/install-safety.sh" "$stage/opt/winlux/scripts/install-safety.sh"
mkdir -p "$stage/usr/share/winlux"
cp "$root/scripts/winlux-recovery.sh" "$stage/usr/share/winlux/winlux-recovery.sh"
# Réinitialiser ce PC, clé de secours, réparation du démarrage (#283).
install -m 755 "$root/scripts/winlux-reset.py" "$stage/usr/bin/winlux-reset"
# Mot de passe administrateur avant le terminal et la réinitialisation du menu de secours.
install -m 755 "$root/scripts/winlux-recovery-auth.py" "$stage/usr/bin/winlux-recovery-auth"
# Fichiers de comptes abîmés par un arrêt brutal : réparés par l'init.
install -m 755 "$root/scripts/winlux-accounts-repair.py" "$stage/usr/bin/winlux-accounts-repair"
# Écran de secours quand le bureau ne s'ouvre pas (au lieu d'un écran noir).
install -m 755 "$root/scripts/winlux-rescue-screen.py" "$stage/usr/bin/winlux-rescue-screen"
cp "$root/scripts/winlux_autoinstall.py" "$stage/usr/share/winlux/winlux_autoinstall.py"
cp "$root/scripts/winlux-secureboot.sh" "$stage/usr/bin/winlux-secureboot"
chmod 755 "$stage/usr/share/winlux/winlux-recovery.sh" "$stage/usr/bin/winlux-secureboot"
# The installer copies the signed boot chain to the target ESP from these paths.
if test "${WINLUX_SECUREBOOT:-0}" = 1; then
    mkdir -p "$stage/usr/lib/shim" "$stage/usr/lib/grub/x86_64-efi-signed"
    cp /usr/lib/shim/shimx64.efi.signed /usr/lib/shim/mmx64.efi "$stage/usr/lib/shim/"
    cp /usr/lib/grub/x86_64-efi-signed/*.efi.signed "$stage/usr/lib/grub/x86_64-efi-signed/"
fi
mkdir -p "$stage/usr/share/winlux/autoinstall"
cp "$root/integration/autoinstall/"*.yaml "$stage/usr/share/winlux/autoinstall/"
chmod 755 "$stage/usr/bin/winlux-installer" "$stage/usr/bin/winlux-hw-detect" "$stage/usr/bin/winlux-first-boot" "$stage/opt/winlux/scripts/install.sh"
mkdir -p "$stage/usr/lib/winlux/python"
for module in partitioner partition_ui screen benchmark profiles migrate; do
    cp "$root/scripts/winlux_$module.py" "$stage/usr/lib/winlux/python/winlux_$module.py"
done
for tool in benchmark:benchmark profile:profiles migrate:migrate; do
    printf '#!/bin/sh\nexec /usr/bin/python3 /usr/lib/winlux/python/winlux_%s.py "$@"\n' "${tool#*:}" >"$stage/usr/bin/winlux-${tool%%:*}"
    chmod 755 "$stage/usr/bin/winlux-${tool%%:*}"
done
cp "$root/integration/winlux-installer.desktop" "$stage/usr/share/applications/winlux-installer.desktop"
cp "$root/integration/winlux-migrate.desktop" "$stage/usr/share/applications/winlux-migrate.desktop"
mkdir -p "$stage/root/Bureau"
# Comme sur Ubuntu : le dossier de root n'est lisible que par root (mkdir -p
# le créait en 0755, lisible par tous les comptes du système installé).
chmod 700 "$stage/root"
cp "$root/integration/winlux-installer.desktop" "$stage/root/Bureau/winlux-installer.desktop"
mkdir -p "$stage/usr/share/winlux"
printf '%s\n' "${WINLUX_BUILD_VERSION:-$(cat "$root/VERSION")}" >"$stage/usr/share/winlux/version"
sh "$root/scripts/build-info.sh" "$(cat "$stage/usr/share/winlux/version")" system >"$stage/usr/share/winlux/BUILD-INFO"
printf 'system\n' >"$stage/usr/share/winlux/update-scope"
mkdir -p "$stage/usr/share/winlux/avatars"
cp "$root"/assets/avatars/avatar-*.svg "$stage/usr/share/winlux/avatars/"
# Identité visuelle : logo, fonds Winlux et thème GRUB repris par l'installateur.
mkdir -p "$stage/usr/share/winlux/brand" "$stage/usr/share/winlux/wallpapers"
cp "$root"/assets/brand/winlux-logo*.svg "$root"/assets/brand/winlux-logo-*.png "$stage/usr/share/winlux/brand/"
cp "$root"/assets/wallpapers/winlux-prisme-*.png "$stage/usr/share/winlux/wallpapers/"
cp "$root/assets/wallpapers/winlux-prisme-aurore.etoiles" "$stage/usr/share/winlux/wallpapers/"
sh "$root/scripts/winlux-grub-theme.sh" install "$root/assets/brand/grub" "$stage/usr/share/winlux/grub-theme"

# Fond d'écran : conversion PNG → BMP 24-bit non compressé pour le shell et
# l'écran de verrouillage. Seul un fond maison Prisme (render-brand.py) est
# livré : l'ancien « Fond ecran.png » évoquait le logo Windows (#590).
wallpaper_src="$root/assets/wallpapers/winlux-prisme-aurore.png"
if test -f "$wallpaper_src"; then
    if command -v convert >/dev/null 2>&1; then
        convert "$wallpaper_src" -filter Lanczos -resize '1920x1080^' -gravity center -extent 1920x1080 -type TrueColor BMP3:"$stage/usr/share/winlux/wallpaper.bmp"
    elif command -v ffmpeg >/dev/null 2>&1; then
        ffmpeg -hide_banner -loglevel error -i "$wallpaper_src" -vf 'scale=1920:1080:force_original_aspect_ratio=increase:flags=lanczos,crop=1920:1080,setsar=1' -frames:v 1 -pix_fmt bgr24 "$stage/usr/share/winlux/wallpaper.bmp"
    else
        echo 'fond PNG : ImageMagick (convert) ou ffmpeg requis' >&2
        exit 1
    fi
fi

cp "$root/scripts/test-runtime.sh" "$stage/opt/winlux/scripts/test-runtime.sh"
cp "$root/scripts/run-tls-suite.sh" "$stage/opt/winlux/scripts/run-tls-suite.sh"
cp "$root/scripts/test-terminal-guest.sh" "$stage/opt/winlux/scripts/test-terminal-guest.sh"
cp "$root/scripts/test-native-session-guest.py" "$stage/opt/winlux/scripts/test-native-session-guest.py"
cp "$root/scripts/test-apt-native-guest.py" "$stage/opt/winlux/scripts/test-apt-native-guest.py"
cp "$root/scripts/test-browsers-guest.sh" "$stage/opt/winlux/scripts/test-browsers-guest.sh"
cp "$root/scripts/test-runtime-parallel.sh" "$stage/opt/winlux/scripts/test-runtime-parallel.sh"
chmod 755 \
    "$stage/usr/bin/winlux" "$stage/usr/bin/winlux-update" \
    "$stage/opt/winlux/scripts/test-runtime.sh" \
    "$stage/opt/winlux/scripts/run-tls-suite.sh" \
    "$stage/opt/winlux/scripts/test-runtime-parallel.sh"
for name in hello exitcode p1_suite dll_import dll_deps ntdll_exports register_wait fil_etranger taches_compte chromium_compat cabinet_lz delay_import findfiles crt_suite gui_suite controls_suite gui_demo explorer_regression imageviewer voicerecorder power_api audio_suite d3d_suite gl_vk_suite system32_suite tls_suite print_suite winpaths uac_suite comctl_suite bars_suite commdlg_suite menu_suite calc palette_suite libelle_vide_suite cadre_menu_suite periph_probe noms_unicode pile_garde; do
    cp "$root/target/x86_64-pc-windows-msvc/release/$name.exe" "$stage/opt/winlux/tests/$name.exe"
done
# Calculatrice (calculatrice, chronomètre, minuteur, réveil) au menu Démarrer
# (#3047) : à côté du lecteur multimédia, avec les applications de Winlux.
install -D -m 644 "$root/target/x86_64-pc-windows-msvc/release/calc.exe" "$stage/opt/winlux/apps/calc.exe"
cp "$root/target/x86_64-pc-windows-msvc/release/testdll.dll" "$stage/opt/winlux/tests/testdll.dll"
cp "$root/target/x86_64-pc-windows-msvc/release/testdll2.dll" "$stage/opt/winlux/tests/testdll2.dll"
# Tests C MinGW, dont games_suite (fonctions des vrais jeux, msvcrt et UCRT),
# quand le compilateur MinGW-w64 est présent sur la machine de construction.
if command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    sh "$root/scripts/build-mingw-tests.sh"
    for name in mingw_suite games_suite games_suite_ucrt; do
        cp "$root/target/mingw/$name.exe" "$stage/opt/winlux/tests/$name.exe"
    done
fi
# Programmes 32 bits (#232) : COM, contrôles et boîtes communes en x86.
if command -v i686-w64-mingw32-gcc >/dev/null 2>&1; then
    sh "$root/testc/wow32/build.sh" "$root/target/mingw"
    for name in com32 dlg32; do
        if test -f "$root/target/mingw/$name.exe"; then
            cp "$root/target/mingw/$name.exe" "$stage/opt/winlux/tests/$name.exe"
        fi
    done
fi

# Programmes Windows 32 bits de test (#232) : construits par clang sans
# CRT, quand clang, lld-link et llvm-dlltool sont là.
if command -v clang >/dev/null 2>&1 && command -v lld-link >/dev/null 2>&1 \
    && command -v llvm-dlltool >/dev/null 2>&1; then
    sh "$root/testc/wow32/build.sh" "$root/target/mingw"
    for name in hello32 seh32 gui32; do
        cp "$root/target/mingw/$name.exe" "$stage/opt/winlux/tests/$name.exe"
    done
fi

# Dossier personnel de la session live (C: dans Winlux) : dossiers usuels,
# un mot de bienvenue et un .exe d'exemple à ouvrir depuis l'Explorer.
for folder in Bureau Documents Images Musique "Téléchargements" "Vidéos"; do
    mkdir -p "$stage/root/$folder"
done
cat >"$stage/root/Documents/Bienvenue dans Winlux.txt" <<'WELCOME'
Bienvenue dans Winlux !

- Explorer (icône dossier de la barre des tâches) parcourt vos fichiers :
  C: est votre dossier personnel Linux, Z: la racine du système.
- Double-cliquez sur un .exe pour le lancer directement dans Winlux.
- Onglets : Ctrl+T, double volet : F3, recherche : Ctrl+F.
WELCOME
cp "$root/target/x86_64-pc-windows-msvc/release/hello.exe" "$stage/root/Téléchargements/Bonjour.exe"

copy_shared_libraries() {
    binary=$1
    ldd "$binary" | awk '$2 == "=>" && $3 ~ /^\// { print $3 } $1 ~ /^\// { print $1 }' | sort -u |
    while IFS= read -r lib; do
        test -n "$lib" || continue
        destination="$stage$lib"
        mkdir -p "$(dirname -- "$destination")"
        cp -L "$lib" "$destination"
    done
}

cp /usr/bin/busybox "$stage/bin/busybox"
chmod 755 "$stage/bin/busybox"
ln -s busybox "$stage/bin/sh"
ln -s busybox "$stage/bin/true"
ln -s ../../bin/busybox "$stage/usr/bin/dirname"
ln -s ../../bin/busybox "$stage/usr/bin/mktemp"
ln -s ../../bin/busybox "$stage/usr/bin/timeout"
for applet in awk basename cat chmod chown cmp cp cut date env find grep head id ip ipcalc kill killall ln ls mkdir modprobe mount mountpoint mv od printf ps pwd readlink reboot poweroff rm rmdir sed sha256sum sleep sort stat sync tar tee touch tr truncate umount uname wc xargs; do
    ln -s ../../bin/busybox "$stage/usr/bin/$applet"
done
ln -s ../bin/busybox "$stage/sbin/modprobe"
cp /bin/bash "$stage/bin/bash"
cp /usr/bin/curl "$stage/usr/bin/curl"
cp /usr/bin/install "$stage/usr/bin/install"
cp /usr/bin/udevadm "$stage/usr/bin/udevadm"
ln -s ../../bin/udevadm "$stage/usr/lib/systemd/systemd-udevd"
cp -a /usr/lib/udev/rules.d "$stage/usr/lib/udev/rules.d"
cp /usr/bin/Xvfb "$stage/usr/bin/Xvfb"
cp /usr/bin/xkbcomp "$stage/usr/bin/xkbcomp"
cp /usr/bin/xrandr "$stage/usr/bin/xrandr"
cp "$xorg" "$stage/usr/bin/Xorg"
copy_early_module "$virtio_dma_module" "$stage/lib/modules/$kernel_release/virtio_dma_buf.ko"
copy_early_module "$virtio_gpu_module" "$stage/lib/modules/$kernel_release/virtio-gpu.ko"
copy_early_module "$virtio_input_module" "$stage/lib/modules/$kernel_release/virtio-input.ko"
copy_early_module "$serio_raw_module" "$stage/lib/modules/$kernel_release/serio-raw.ko"
copy_early_module "$psmouse_module" "$stage/lib/modules/$kernel_release/psmouse.ko"
copy_early_module "$hid_module" "$stage/lib/modules/$kernel_release/hid.ko"
copy_early_module "$usbhid_module" "$stage/lib/modules/$kernel_release/usbhid.ko"
copy_early_module "$hid_generic_module" "$stage/lib/modules/$kernel_release/hid-generic.ko"
chmod 755 "$stage/usr/bin/Xvfb" "$stage/usr/bin/xkbcomp" "$stage/usr/bin/xrandr" "$stage/usr/bin/Xorg"
copy_shared_libraries "$root/target/release/winlux"
copy_shared_libraries "$root/target/release/winlux-remote"
copy_shared_libraries "$root/target/release/winlux-fond-anime"
sh "$root/scripts/copy-audio-libraries.sh" "$stage"
sh "$root/scripts/stage-media.sh" "$stage" "$root"
copy_shared_libraries /usr/bin/Xvfb
copy_shared_libraries /usr/bin/xkbcomp
copy_shared_libraries /usr/bin/xrandr
copy_shared_libraries /usr/bin/curl
# Enregistrement d'écran (Win+Maj+R) : encodeur ffmpeg du système, facultatif.
ffmpeg_bin=${WINLUX_FFMPEG:-$(command -v ffmpeg || true)}
if test -n "$ffmpeg_bin" && test -x "$ffmpeg_bin"; then
    cp "$ffmpeg_bin" "$stage/usr/bin/ffmpeg"
    chmod 755 "$stage/usr/bin/ffmpeg"
    copy_shared_libraries "$ffmpeg_bin"
else
    echo "ffmpeg absent : l'enregistrement vidéo de l'écran sera indisponible dans l'ISO" >&2
fi
copy_shared_libraries /usr/bin/install
copy_shared_libraries /usr/bin/udevadm
copy_shared_libraries /bin/bash
copy_shared_libraries "$xorg"
for utility in setxkbmap xinput amixer fc-list fc-cache; do
    if command -v "$utility" >/dev/null 2>&1; then
        cp "$(command -v "$utility")" "$stage/usr/bin/$utility"
        copy_shared_libraries "$(command -v "$utility")"
    fi
done
if test -d /usr/share/alsa; then
    mkdir -p "$stage/usr/share/alsa"
    # Base ALSA mixer profiles cover the emulated cards. Machine-specific UCM
    # profiles are not used by this VM and need a separate hardware package.
    for profile in alsa.conf cards pcm; do
        if test -e "/usr/share/alsa/$profile"; then cp -a "/usr/share/alsa/$profile" "$stage/usr/share/alsa/$profile"; fi
    done
fi
# Keep normal module names and dependency metadata so udev/modprobe can bind
# network, audio and common input devices instead of relying on host drivers.
# Display drivers of the usual VM adapters (QEMU std VGA, QXL, VMware and
# VirtualBox VMSVGA): without a DRM device the modesetting driver of Xorg has
# nothing to drive and the desktop never appears (virtio-gpu is loaded apart).
# nls_utf8: FAT and exFAT USB keys are mounted with iocharset=utf8 (volumes.rs);
# without it every such key failed with "IO charset utf8 not found". usb_storage
# and uas give USB keys their /dev/sdX even where the kernel builds them as modules.
# Matériel réel : scripts/hardware-modules.list (cartes graphiques, Wi-Fi,
# Ethernet, Bluetooth, son, pavés tactiles, capteurs). udev ne les charge que
# si le matériel est là.
hardware_modules=$(sed 's/#.*//' "$root/scripts/hardware-modules.list" | tr '\n' ' ')
for driver in virtio_net e1000 e1000e r8169 virtio_input hid_generic usbhid psmouse snd_hda_intel snd_intel8x0 snd_virtio vfat nls_cp437 nls_ascii nls_iso8859_1 nls_utf8 usb_storage uas bochs qxl vmwgfx cifs nfs nfsv3 nfsv4 $hardware_modules; do
    modprobe ${WINLUX_MODULES_ROOT:+-d "$WINLUX_MODULES_ROOT"} -S "$kernel_release" --show-depends "$driver" 2>/dev/null | while read -r directive module rest; do
        test "$directive" = insmod || continue
        destination="$stage${module#"$WINLUX_MODULES_ROOT"}"
        destination="${destination%.zst}"
        mkdir -p "$(dirname -- "$destination")"
        case "$module" in *.zst) zstd -q -d -c "$module" >"$destination" ;; *) cp "$module" "$destination" ;; esac
    done
done
# Son : tous les pilotes ALSA/ASoC et SoundWire. Les cartes des portables
# récents (SOF, AMD ACP) chargent leur pilote de machine et leurs codecs par
# leur nom au démarrage de la carte, sans dépendance déclarée : sans eux, la
# carte ne se crée pas et PipeWire n'offre qu'une sortie factice.
# Wi-Fi : la pile 802.11 entière, tous les pilotes Wi-Fi (PCIe, USB, SDIO des
# tablettes, staging dont r8723bs des Bay Trail/Cherry Trail) et la crypto du
# noyau. mac80211 demande ccm(aes) par son nom pour poser la clé CCMP de tout
# réseau WPA2/WPA3 (cmac : trames de gestion protégées, michael_mic : TKIP,
# gcm/ghash : GCMP) ; sans ces modules la poignée de main échouait et le mot
# de passe Wi-Fi semblait refusé (v0.2.17, PC de damien). brcmfmac charge de
# même ses modules « vendeur » (cyw, wcc, bca) par leur nom.
# Pare-feu et partage de connexion : netfilter entier (nf_tables, NAT,
# conntrack), pont et veth ; sans eux winlux-firewall ne faisait rien
# (« Unable to initialize Netlink socket ») et aucun NAT n'était possible.
# Partage de connexion d'un téléphone : USB (cdc_ether, rndis_host, cdc_ncm,
# ipheth pour l'iPhone) et Bluetooth (bnep) sont dans drivers/net/usb et
# net/bluetooth.
for directory in sound drivers/soundwire crypto arch/x86/crypto lib/crypto net/wireless net/mac80211 drivers/net/wireless drivers/staging net/netfilter net/ipv4/netfilter net/ipv6/netfilter net/bridge drivers/net/usb net/bluetooth; do
    test -d "$WINLUX_HOST_MODULES/$kernel_release/kernel/$directory" || continue
    find "$WINLUX_HOST_MODULES/$kernel_release/kernel/$directory" -name '*.ko*' | while read -r module; do
        destination="$stage${module#"$WINLUX_MODULES_ROOT"}"
        destination="${destination%.zst}"
        test -e "$destination" && continue
        mkdir -p "$(dirname -- "$destination")"
        case "$module" in *.zst) zstd -q -d -c "$module" >"$destination" ;; *) cp "$module" "$destination" ;; esac
    done
done
sh "$root/scripts/stage-storage-tools.sh" "$stage" "$kernel_release"
# Matériel réel : dossiers entiers de pilotes (stockage, Ethernet, USB,
# Bluetooth, pavés et écrans tactiles, capteurs, portables, webcams, systèmes
# de fichiers, pare-feu…), dépendances comprises, compressés comme chez Ubuntu.
# Politique et coût : docs/MATERIEL.md ; contrôle : check-image-hardware.py.
python3 "$root/scripts/stage-kernel-modules.py" "$stage" "$kernel_release" "$root/scripts/hardware-module-dirs.list"
depmod -b "$stage" "$kernel_release" 2>/dev/null
for metadata in modules.builtin modules.builtin.modinfo; do
    if test -f "$WINLUX_HOST_MODULES/$kernel_release/$metadata"; then cp "$WINLUX_HOST_MODULES/$kernel_release/$metadata" "$stage/lib/modules/$kernel_release/$metadata"; fi
done
cat >"$stage/etc/passwd" <<'PASSWD'
root:x:0:0:Winlux:/root:/bin/sh
PASSWD
cat >"$stage/etc/group" <<'GROUP'
root:x:0:
audio:x:29:root
video:x:44:root
input:x:109:root
GROUP
cat >"$stage/etc/mdev.conf" <<'MDEV'
null 0:0 0666
zero 0:0 0666
full 0:0 0666
random 0:0 0666
urandom 0:0 0666
ptmx 0:0 0666
tty 0:0 0666
MDEV
cat >"$stage/etc/winlux/input.conf" <<'INPUT'
XKB_LAYOUT=fr
TAP_TO_CLICK=1
INPUT
cat >"$stage/etc/winlux/preferences.conf" <<'PREFS'
TASKBAR_ALIGN=left
THEME=dark
PREFS
cat >"$stage/etc/winlux/users.conf" <<'USERS'
root:root:winlux
USERS
cp -L "$kernel" "$stage/boot/vmlinuz"
printf '%s\n' "$kernel_release" >"$stage/usr/share/winlux/kernel-version"
# A visible, usable terminal is mandatory for desktop and console applications.
sh "$root/scripts/stage-terminal.sh" "$stage"
# Boîte d'erreur minimale pour les lancements sans bureau Linux complet.
if command -v xmessage >/dev/null 2>&1; then
    cp "$(command -v xmessage)" "$stage/usr/bin/xmessage"
    chmod 755 "$stage/usr/bin/xmessage"
    copy_shared_libraries "$(command -v xmessage)"
fi
# Aucun navigateur n'est intégré à l'ISO : l'utilisateur choisit le sien.
# Microsoft Edge et Google Chrome ne pourraient de toute façon pas l'être :
# leurs licences interdisent de les redistribuer (Edge : « you will not ... share,
# publish, distribute, or lend the Software », section 2.8 f). Ils se
# téléchargent chez leur éditeur, sur le PC, à la demande de l'utilisateur.
if [ -n "${WINLUX_EDGE_DEB:-}" ]; then
    echo "WINLUX_EDGE_DEB refusé : Edge ne peut pas être redistribué dans l'ISO" >&2
    exit 1
fi
# Aucun navigateur dans l'image : seulement les outils et bibliothèques qui
# font tourner celui que l'utilisateur choisira (stage-browser-packages.sh
# refuse tout paquet de navigateur).
browser_packages=${WINLUX_BROWSER_PACKAGES:-"$root/build/browser-packages"}
mkdir -p "$browser_packages"
sh "$root/scripts/stage-browser-packages.sh" "$stage" "$browser_packages"
# Téléchargement du navigateur choisi chez son éditeur (index HTTPS, SHA-256).
install -D -m 755 "$root/scripts/prepare-browser-packages.py" "$stage/usr/lib/winlux/winlux-browser-fetch"
mkdir -p "$stage$(dirname -- "$xft_library")"
cp -L "$xft_library" "$stage$xft_library"
copy_shared_libraries "$xft_library"
mkdir -p "$stage$(dirname -- "$cairo_library")"
cp -L "$cairo_library" "$stage$cairo_library"
copy_shared_libraries "$cairo_library"
cp -a "$xorg_modules" "$stage/usr/lib/xorg/modules"
find "$xorg_modules" -type f -name '*.so' | while IFS= read -r module; do
    copy_shared_libraries "$module"
done
cp -a "$fonts" "$stage/usr/share/fonts/X11/misc"
cp -a "$xkb" "$stage/usr/share/X11/xkb"
mkdir -p "$stage/usr/share/X11/xorg.conf.d"
cp /usr/share/X11/xorg.conf.d/40-libinput.conf "$stage/usr/share/X11/xorg.conf.d/40-libinput.conf"
# Données de libinput (quirks) : sans elles, les périphériques de pointage
# absolus comme la tablette virtio sont mal reconnus.
if test -d /usr/share/libinput; then
    mkdir -p "$stage/usr/share"
    cp -a /usr/share/libinput "$stage/usr/share/libinput"
fi
# Curseur logiciel : il est dessiné dans l'image de l'écran, donc toujours
# visible dans une VM, alors que le curseur matériel virtio-gpu dépend de
# l'affichage de l'hôte (QEMU GTK, SPICE, VNC…).
# Curseur logiciel : configuration de base pour VM. Sur matériel réel,
# winlux-hardware remplace ce fichier par une configuration GPU appropriée.
cat >"$stage/usr/share/X11/xorg.conf.d/20-winlux-display.conf" <<'XCONF'
Section "Device"
    Identifier "Winlux display"
    Driver "modesetting"
    Option "SWcursor" "on"
EndSection
XCONF
cp -a "$truetype_fonts" "$stage/usr/share/fonts/truetype/dejavu"
cp -a /etc/fonts/. "$stage/etc/fonts/"
mkdir -p "$stage/etc/ssl/certs"
cp /etc/ssl/certs/ca-certificates.crt "$stage/etc/ssl/certs/ca-certificates.crt"
if test -d /usr/share/fontconfig; then
    cp -a /usr/share/fontconfig "$stage/usr/share/fontconfig"
fi
# Supply standard command locations too: third-party launchers may use
# /bin/readlink or /bin/cat rather than looking them up in PATH.
for applet in $(/usr/bin/busybox --list); do
    case "$applet" in '['|'[[') continue ;; esac
    if ! test -e "$stage/usr/bin/$applet"; then ln -s ../../bin/busybox "$stage/usr/bin/$applet"; fi
    if ! test -e "$stage/bin/$applet"; then ln -s busybox "$stage/bin/$applet"; fi
done

# Le shell ne copie que les icônes réellement utilisées dans la préversion VM.
for icon in preferences-desktop distributor-logo-linux-mint; do
    source=$(find -L /usr/share/icons /usr/share/pixmaps -type f -name "$icon.png" 2>/dev/null | \
        awk 'NR == 1 { fallback=$0 } /\/256(@2x)?\// { print; found=1; exit } /\/128(@2x)?\// { candidate=$0 } END { if (!found) print candidate ? candidate : fallback }' | head -1)
    if test -n "$source"; then
        cp "$source" "$stage/usr/share/pixmaps/$icon.png"
    fi
done
# --- Intégration binfmt/MIME/.desktop (tâches 9-10) ---
# Configuration binfmt : le noyau lance automatiquement winlux pour les .exe MZ.
mkdir -p "$stage/etc/binfmt.d"
cp "$root/integration/winlux-binfmt.conf" "$stage/etc/binfmt.d/winlux.conf"
# Manettes lisibles par hid.dll (#271) : /dev/hidraw* des fabricants de jeu.
mkdir -p "$stage/etc/udev/rules.d"
# Dans /usr/lib, pas /etc : une mise à jour ne livre jamais /etc, et un
# système installé avant l'ajout d'une règle ne l'aurait jamais reçue (#396).
mkdir -p "$stage/usr/lib/udev/rules.d"
cp "$root/integration/70-winlux-manettes.rules" "$stage/usr/lib/udev/rules.d/70-winlux-manettes.rules"
# Logiciels d'éclairage, claviers, souris et casques (#1522) : fabricants listés.
mkdir -p "$stage/usr/lib/udev/rules.d"
cp "$root/integration/71-winlux-eclairage.rules" "$stage/usr/lib/udev/rules.d/71-winlux-eclairage.rules"
# Claviers réservés à root (#1383) : aucun compte ne lit les touches des autres.
cp "$root/integration/72-winlux-clavier-prive.rules" "$stage/usr/lib/udev/rules.d/72-winlux-clavier-prive.rules"
# Interface clavier des nœuds hidraw ouverts par 70 et 71 : à root (#1385).
cp "$root/integration/73-winlux-hid-clavier-prive.rules" "$stage/usr/lib/udev/rules.d/73-winlux-hid-clavier-prive.rules"
mkdir -p "$stage/usr/lib/winlux"
cp "$root/scripts/winlux-hid-clavier.py" "$stage/usr/lib/winlux/winlux-hid-clavier"
chmod 755 "$stage/usr/lib/winlux/winlux-hid-clavier"
# Siège (#230) : appareils branchés pendant la session, au compte à l'écran.
# Dans /usr/lib : la mise à jour ne livre jamais /etc (#396).
cp "$root/integration/72-winlux-siege.rules" "$stage/usr/lib/udev/rules.d/72-winlux-siege.rules"
# Siège (#336) : son, webcam et carte graphique branchés pendant la session.
cp "$root/integration/73-winlux-siege-media.rules" "$stage/usr/lib/udev/rules.d/73-winlux-siege-media.rules"
# Type MIME pour les .exe.
mkdir -p "$stage/usr/share/mime/packages"
cp "$root/integration/x-ms-dos-executable.xml" "$stage/usr/share/mime/packages/winlux.xml"
# .desktop pour ouvrir les .exe depuis un gestionnaire de fichiers.
cp "$root/integration/winlux.desktop" "$stage/usr/share/applications/winlux.desktop"
cp "$root/integration/winlux-browser.desktop" "$stage/usr/share/applications/winlux-browser.desktop"
# Xsession et .desktop pour les display managers (installation sur disque).
cp "$root/scripts/xsession-winlux" "$stage/usr/share/winlux/xsession-winlux"
# Session pour un gestionnaire de connexion : dans xsessions, jamais dans les
# applications (Démarrer montait un lanceur « Winlux Desktop » cassé, #635).
mkdir -p "$stage/usr/share/xsessions"
cp "$root/scripts/winlux-session.desktop" "$stage/usr/share/xsessions/winlux.desktop"
rm -f "$stage/usr/share/applications/winlux-session.desktop"
chmod 755 "$stage/usr/share/winlux/xsession-winlux"
# Thème : polices DejaVu déjà copiées ; on s'assure que fontconfig est à jour
# et qu'aucune dépendance propriétaire n'est requise (pas de Segoe UI, pas de
# polices Microsoft). Le runtime traduit les noms de police Windows vers DejaVu.
if command -v fc-cache >/dev/null 2>&1; then
    fc-cache -f "$stage/usr/share/fonts" 2>/dev/null || true
fi
sh "$root/scripts/stage-desktop-components.sh" "$stage"
# Wi-Fi chiffré : la construction échoue si ce qui l'a cassé en v0.2.17 manque.
sh "$root/scripts/check-image-wifi.sh" "$stage" "$kernel_release"
sh "$root/scripts/check-image-session.sh" "$stage"

cat >"$stage/init" <<'INIT'
#!/bin/sh
PATH=/bin:/usr/bin:/sbin:/usr/sbin
HOME=/root
XKB_CONFIG_ROOT=/usr/share/X11/xkb
export PATH HOME XKB_CONFIG_ROOT
umask 077

/bin/busybox mount -t proc proc /proc 2>/dev/null || true
/bin/busybox mount -t sysfs sysfs /sys 2>/dev/null || true
# cgroup v2 (#2142) : sans lui le pare-feu abandonne ses règles sortantes par
# application (« socket cgroupv2 ») et /sys/fs/cgroup reste un dossier vide.
# Monté une seule fois : /init se relance après une mise à jour A/B.
if test -d /sys/fs/cgroup && ! /bin/busybox grep -q ' /sys/fs/cgroup cgroup2 ' /proc/mounts; then
    /bin/busybox mount -t cgroup2 cgroup2 /sys/fs/cgroup 2>/dev/null || true
fi
# Variables UEFI (efibootmgr, entrée « Winlux » de l'installateur) : sans
# efivarfs, efibootmgr répond « EFI variables are not supported ». Échoue
# sans bruit au démarrage BIOS ou si les services UEFI sont coupés.
if test -d /sys/firmware/efi/efivars && ! /bin/busybox grep -q ' /sys/firmware/efi/efivars ' /proc/mounts; then
    /bin/busybox mount -t efivarfs efivarfs /sys/firmware/efi/efivars 2>/dev/null || true
fi
/bin/busybox mount -t devtmpfs devtmpfs /dev 2>/dev/null || true
/bin/busybox chmod 666 /dev/null /dev/zero /dev/random /dev/urandom
/bin/busybox ln -sf /proc/self/fd /dev/fd
/bin/busybox ln -sf /proc/self/fd/0 /dev/stdin
/bin/busybox ln -sf /proc/self/fd/1 /dev/stdout
/bin/busybox ln -sf /proc/self/fd/2 /dev/stderr
/bin/busybox mkdir -p /dev/shm /dev/pts
# Dossiers en mémoire partagés (#1351) : sans limite, un compte standard
# remplissait /run (1777 pour /run/winlux) ou /tmp à lui seul, prenait la
# moitié de la RAM et plus aucune session ne s'ouvrait (écran noir) jusqu'au
# redémarrage. Quota par compte (tmpfs usrquota) : root n'y est pas soumis.
# Noyau sans quota tmpfs : montage d'avant, sans limite.
mem_kib=$(/bin/busybox awk '/^MemTotal:/ {print $2}' /proc/meminfo 2>/dev/null)
quarter_kib=$(( ${mem_kib:-2097152} / 4 ))
tmpfs_quota() {
    # $1 dossier, $2 mode, $3 limite par compte en Kio ; vrai si monté.
    /bin/busybox mount -t tmpfs -o "mode=$2,usrquota,usrquota_block_hardlimit=$3k,usrquota_inode_hardlimit=200000" tmpfs "$1" 2>/dev/null ||
        /bin/busybox mount -t tmpfs -o "mode=$2" tmpfs "$1" 2>/dev/null
}
tmpfs_quota /dev/shm 1777 "$quarter_kib" || true
/bin/busybox mount -t devpts devpts /dev/pts 2>/dev/null || true
/bin/busybox awk '$2 == "/run" {mounted=1} END {exit !mounted}' /proc/mounts || tmpfs_quota /run 0755 65536
tmpfs_quota /tmp 1777 "$quarter_kib" || true
/bin/busybox mkdir -p /run/winlux
# Mises à jour A/B (#31) : la version préparée dans /.winlux-ab/b remplace
# celle-ci, ou la réserve revient (essai jamais validé, retour demandé), avant
# que quoi que ce soit ne tourne. Code 10 : /init a changé, on le relance.
if test -f /.winlux-ab/state && test -x /usr/bin/winlux; then
    /usr/bin/winlux --ab-boot >>/run/winlux/ab-boot.log 2>&1
    if test $? = 10; then
        /bin/busybox umount /tmp /dev/pts /dev/shm 2>/dev/null || true
        exec /init
    fi
fi
# Temps de démarrage : chaque étape note l'instant écoulé depuis l'allumage du
# noyau (Paramètres > Processeur, `winlux --boot-time`).
boot_mark() {
    read -r boot_uptime boot_idle </proc/uptime 2>/dev/null || return 0
    echo "$1 $boot_uptime" >>/run/winlux/boot-times
}
# Demande déposée dans /run/winlux, ouvert en écriture à tous les comptes
# (#238) : lue seulement si root ou le compte du bureau ($2) l'a écrite.
# Celle d'un autre compte est effacée sans suite ; sinon n'importe quel
# compte fermait la session ouverte, applications comprises.
run_request() {
    request_file=/run/winlux/$1
    test -f "$request_file" && ! test -L "$request_file" || return 0
    request_owner=$(/bin/busybox stat -c %u "$request_file" 2>/dev/null)
    if test "$request_owner" != 0 && test "$request_owner" != "${2:-0}"; then
        /bin/busybox rm -f "$request_file"
        return 0
    fi
    /bin/busybox cat "$request_file" 2>/dev/null
}
/bin/busybox rm -f /run/winlux/boot-times /run/winlux/boot-recorded
boot_mark init
# Bureau ou démarrage en échec (#234) : jamais de shell root sans mot de passe
# sur /dev/console (le port série quand console=ttyS0 vient en dernier). Le
# shell de dépannage ne s'ouvre qu'avec winlux.debug=1 ajouté à la main dans
# GRUB, et dans les démarrages d'essai de la CI. Sinon l'écran de secours dit
# quoi faire (Redémarrer, Éteindre) au lieu d'un écran figé, et s'il n'y a pas
# d'écran graphique, un message reste sur la console.
failure_stop() {
    if /bin/busybox grep -qwE 'winlux\.(debug|smoke|native-smoke)=1' /proc/cmdline; then
        /bin/sh
        return
    fi
    # Session live après une installation réussie (#1637) : le média est
    # retiré, comme la page de fin le demande, et tout ce qui vient de lui
    # (bureau, installateur) plante au premier accès, avant même d'envoyer
    # le signal de « Redémarrer maintenant ». La marque vient de
    # l'installateur (root) dans le dossier de root seul : redémarrage ici,
    # avec la copie de BusyBox en mémoire, plutôt qu'un écran figé.
    if test -n "${power_live:-}" && test -f /run/winlux-init/install-done && \
        ! test -L /run/winlux-init/install-done; then
        echo 'Winlux : installation terminée, redémarrage.'
        safe_power reboot
    fi
    while :; do
        if test -x /usr/bin/winlux-rescue-screen && test -n "${xorg_pid:-}" && \
            /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; then
            # En arrière-plan puis wait : un signal à l'init (Redémarrer,
            # Éteindre) n'est traité qu'après la commande au premier plan, et
            # l'écran de secours reste ouvert pendant l'arrêt.
            DISPLAY=:0 /usr/bin/winlux-rescue-screen "$@" >>/run/winlux/rescue-screen.log 2>&1 &
            wait $! || { /bin/busybox sleep 5 & wait $!; }
        else
            echo 'Winlux ne peut pas continuer. Redémarrez ; si cela revient, choisissez « Winlux secours » dans le menu de démarrage.'
            /bin/busybox sleep 3600 &
            wait $!
        fi
    done </dev/null
}
# « Redémarrer sur le menu de secours » (Paramètres > Récupération) ne vaut
# que pour un démarrage, même si l'on a choisi le bureau dans le menu GRUB.
/bin/busybox rm -f /boot/winlux-next-recovery 2>/dev/null || true
# Écran Prisme dans le framebuffer jusqu'à l'arrivée du bureau (#170).
if /bin/busybox grep -qw 'winlux.interactive=1' /proc/cmdline && ! /bin/busybox grep -qw 'winlux.check-iso=1' /proc/cmdline && test -e /dev/fb0 && test -x /usr/bin/winlux; then
    /usr/bin/winlux --boot-splash >/run/winlux/boot-splash.log 2>&1 &
fi
safe_power() {
    # Session live (#941) : le système vient du squashfs de la clé ou de
    # l'ISO, que l'installateur demande de retirer avant « Redémarrer
    # maintenant ». Tout ce qui suit tourne donc avec la copie de BusyBox
    # en mémoire (faite au démarrage), et rien n'attend un programme du
    # média : la machine restait figée sur l'écran Prisme, sans un message.
    # Copie choisie au démarrage seulement (variable de l'init, jamais un
    # fichier qu'un compte pourrait poser) ; sinon celle du système.
    bb=${power_bb:-/bin/busybox}
    # Mise à jour en cours ? Demandé en arrière-plan, 5 s au plus. Sans
    # réponse : en session live (média retiré), l'arrêt continue ; sur un
    # système installé, il est différé, comme pendant une mise à jour.
    /usr/bin/winlux-update --busy >/dev/null 2>&1 &
    busy_pid=$!
    busy_wait=0
    while kill -0 "$busy_pid" 2>/dev/null && test "$busy_wait" -lt 50; do
        "$bb" sleep 0.1
        busy_wait=$((busy_wait + 1))
    done
    if kill -0 "$busy_pid" 2>/dev/null; then
        if test -z "${power_live:-}"; then
            echo 'Installation en cours : arrêt/redémarrage différé. Réessayez après la fin.'
            return
        fi
    elif wait "$busy_pid"; then
        echo 'Installation en cours : arrêt/redémarrage différé. Réessayez après la fin.'
        return
    fi
    # Garde-fou : si l'écriture des disques, le remontage ou l'appel au noyau
    # restent bloqués (session live juste après une installation : la
    # machine restait sur le logo et il fallait forcer l'arrêt), le noyau
    # termine lui-même au bout de 25 s : synchronisation, disques en lecture
    # seule, puis redémarrage (b) ou arrêt (o).
    sysrq_key=b
    test "$1" = poweroff && sysrq_key=o
    (
        # Survit au « kill -TERM -1 » qui suit : l'ignorance passe à son sleep.
        trap '' TERM
        "$bb" sleep 25
        echo "Winlux : arrêt forcé par le noyau ($1)"
        echo s >/proc/sysrq-trigger
        "$bb" sleep 2
        echo u >/proc/sysrq-trigger
        "$bb" sleep 1
        echo "$sysrq_key" >/proc/sysrq-trigger
    ) &
    power_watchdog=$!
    # L'affichage part en premier (#2270) : un « kill -TERM -1 » commun
    # terminait l'écran de verrouillage (un script GTK, aussitôt mort) avant
    # Xorg et les applications, et le bureau déverrouillé restait visible
    # jusqu'à l'extinction. Xorg arrêté, plus rien de la session ne s'affiche ;
    # au bout de 3 s il est tué. Règle de sécurité Winlux : une session
    # verrouillée ne montre jamais son contenu, même pendant un arrêt.
    xorg_pids=$("$bb" pidof Xorg 2>/dev/null || true)
    if test -n "$xorg_pids"; then
        echo "Winlux : arrêt de l'affichage ($1)"
        # shellcheck disable=SC2086
        "$bb" kill -TERM $xorg_pids 2>/dev/null || true
        xorg_wait=0
        while test "$xorg_wait" -lt 30; do
            xorg_alive=
            for xorg_pid in $xorg_pids; do
                # Un Xorg zombie (sorti, pas encore récupéré) n'affiche plus rien.
                # Lu par read (interne) : un awk par tour faisait durer les
                # 30 tours de 0,1 s plus de 5 s (#383).
                xorg_state=
                if { read -r xorg_stat <"/proc/$xorg_pid/stat"; } 2>/dev/null; then
                    xorg_stat=${xorg_stat##*) }
                    xorg_state=${xorg_stat%% *}
                fi
                test -n "$xorg_state" && test "$xorg_state" != Z && xorg_alive=1
            done
            test -z "$xorg_alive" && break
            "$bb" sleep 0.1
            xorg_wait=$((xorg_wait + 1))
        done
        # shellcheck disable=SC2086
        test -n "$xorg_alive" && "$bb" kill -KILL $xorg_pids 2>/dev/null
    fi
    # Ask remaining background services to terminate before flushing disks.
    echo "Winlux : arrêt des programmes ($1)"
    "$bb" kill -TERM -1 2>/dev/null || true
    # Les programmes ont jusqu'à 5 s pour partir, mais on n'attend plus les
    # 5 s entières quand ils sont déjà sortis (#383) : on regarde toutes les
    # 0,1 s s'il reste un processus, hors init, garde-fou, threads du noyau
    # (parent 0 ou 2) et zombies. Lecture par read, sans fork.
    power_wait=0
    while test "$power_wait" -lt 50; do
        power_left=
        for power_proc in /proc/[0-9]*; do
            power_pid=${power_proc##*/}
            case "$power_pid" in 1|"$$"|"$power_watchdog") continue ;; esac
            { read -r power_stat <"$power_proc/stat"; } 2>/dev/null || continue
            power_stat=${power_stat##*) }
            power_state=${power_stat%% *}
            power_ppid=${power_stat#* }
            power_ppid=${power_ppid%% *}
            case "$power_ppid" in 0|2|"$power_watchdog") continue ;; esac
            test "$power_state" = Z && continue
            power_left=1
            break
        done
        test -z "$power_left" && break
        "$bb" sleep 0.1
        power_wait=$((power_wait + 1))
    done
    echo "Winlux : écriture des disques"
    "$bb" sync
    "$bb" mount -o remount,ro / 2>/dev/null || true
    echo "Winlux : $1"
    "$bb" "$1" -f
}
trap 'safe_power poweroff' USR2
trap 'safe_power reboot' TERM
# Recovery uses static BusyBox before loading drivers/shared user services.
# umask 022 : les fichiers posés par dpkg et les caches restent lisibles.
while ! (umask 022; /usr/bin/winlux-update --boot) >/run/winlux/boot-update.log 2>&1; do
    echo 'Récupération système impossible. Bureau bloqué, journal : /run/winlux/boot-update.log'
    if /bin/busybox grep -qw 'winlux.native-smoke=1' /proc/cmdline; then
        /bin/busybox cat /run/winlux/boot-update.log
        /bin/busybox mkdir -p /var/lib/winlux
        /bin/busybox cp /run/winlux/boot-update.log /var/lib/winlux/native-boot-failure.log
        echo 'WINLUX_NATIVE_EXIT=1'
        /bin/busybox sync
        /bin/busybox poweroff -f
    fi
    failure_stop /run/winlux/boot-update.log
done
boot_mark recovery
# Anciennes copies de nos règles udev dans /etc (installations d'avant #396) :
# à nom égal, /etc l'emporte sur /usr/lib et masquerait toute version livrée
# par une mise à jour. Retirées seulement si c'est bien notre fichier
# (première ligne « # Winlux (#… »), jamais une règle écrite à la main.
for rule in 70-winlux-manettes.rules 71-winlux-eclairage.rules 72-winlux-clavier-prive.rules 73-winlux-hid-clavier-prive.rules; do
    if test -f "/etc/udev/rules.d/$rule" && test -f "/usr/lib/udev/rules.d/$rule" \
        && /bin/busybox head -n 1 "/etc/udev/rules.d/$rule" | /bin/busybox grep -q '^# Winlux (#'; then
        /bin/busybox rm -f "/etc/udev/rules.d/$rule"
    fi
done
/usr/lib/systemd/systemd-udevd --daemon 2>/dev/null || true
kernel_modules=/lib/modules/$(/bin/busybox uname -r)
/bin/busybox insmod "$kernel_modules"/virtio_dma_buf.ko 2>/dev/null || true
/bin/busybox insmod "$kernel_modules"/virtio-gpu.ko 2>/dev/null || true
/bin/busybox insmod "$kernel_modules"/virtio-input.ko 2>/dev/null || true
/bin/busybox insmod "$kernel_modules"/hid.ko 2>/dev/null || true
/bin/busybox insmod "$kernel_modules"/usbhid.ko 2>/dev/null || true
/bin/busybox insmod "$kernel_modules"/hid-generic.ko 2>/dev/null || true
/bin/busybox insmod "$kernel_modules"/serio-raw.ko 2>/dev/null || true
/bin/busybox insmod "$kernel_modules"/psmouse.ko 2>/dev/null || true
# Pilotes des cartes PCI présentes, d'après leur modalias, au lieu de 13
# modprobe à l'aveugle. Seuls ceux dont l'affichage dépend précèdent Xorg :
# cartes de stockage (0x01), réseau (0x02) et graphiques (0x03), puis les
# événements udev des écrans, des entrées et des disques. Le reste (son,
# USB, Bluetooth, capteurs, CUDA…) se charge pendant que Xorg démarre :
# sur le PC de référence, Xorg attendait 4,7 s de pilotes dont il ne se
# sert pas (#3415). /run/winlux/pilotes.done marque la fin ; les
# services système et la session l'attendent (wait_drivers). La suite (droits
# des périphériques, inventaire, services des paquets) est enchaînée par un
# tube nommé, sans boucle d'attente qui réveille la machine.
pci_modalias() {
    for pci_dev in /sys/bus/pci/devices/*; do
        read -r pci_class 2>/dev/null <"$pci_dev/class" || continue
        case "$pci_class" in
            0x01*|0x02*|0x03*) test "$1" = affichage && /bin/busybox cat "$pci_dev/modalias" 2>/dev/null ;;
            *) test "$1" = reste && /bin/busybox cat "$pci_dev/modalias" 2>/dev/null ;;
        esac
    done
}
/bin/busybox rm -f /run/winlux/pilotes.done /run/winlux/udev.done /run/winlux/pilotes.fifo
/bin/busybox mkfifo -m 600 /run/winlux/pilotes.fifo
if test -x /usr/sbin/modprobe; then
    pci_modalias affichage | /bin/busybox xargs /usr/sbin/modprobe -a -b -q 2>/dev/null || true
    /usr/bin/udevadm trigger --action=add --subsystem-match=drm --subsystem-match=graphics \
        --subsystem-match=input --subsystem-match=block 2>/dev/null || true
    /usr/bin/udevadm settle --timeout=3 2>/dev/null || true
    (
        pci_modalias reste | /bin/busybox xargs /usr/sbin/modprobe -a -b -q 2>/dev/null || true
        /bin/busybox mdev -s 2>/dev/null || true
        /usr/bin/udevadm trigger --action=add 2>/dev/null || true
        /usr/bin/udevadm settle --timeout=3 2>/dev/null || true
        read -r udev_uptime udev_idle </proc/uptime 2>/dev/null
        echo "${udev_uptime:-?}" >/run/winlux/udev.done
        # Bloque sans rien consommer jusqu'à ce que la suite lise le tube.
        echo pret >/run/winlux/pilotes.fifo
    ) &
else
    for driver in virtio_net e1000 e1000e r8169 igb igc snd_hda_intel snd_intel8x0 snd_hda_codec_realtek snd_usb_audio bochs qxl vmwgfx; do /bin/busybox modprobe "$driver" 2>/dev/null || true; done
    /bin/busybox mdev -s 2>/dev/null || true
    /usr/bin/udevadm trigger --action=add 2>/dev/null || true
    /usr/bin/udevadm settle --timeout=3 2>/dev/null || true
    echo 0 >/run/winlux/udev.done
    (echo pret >/run/winlux/pilotes.fifo) &
fi
# Fin du chargement des pilotes, droits des périphériques compris : au plus
# 30 s, puis on continue (un pilote bloqué n'empêche pas d'ouvrir la session).
wait_drivers() {
    drivers_wait=0
    while ! test -e /run/winlux/pilotes.done && test "$drivers_wait" -lt 300; do
        /bin/busybox sleep 0.1
        drivers_wait=$((drivers_wait + 1))
    done
    test -e /run/winlux/pilotes.done || echo "Winlux : pilotes pas prêts après 30 s, on continue" >&2
}
boot_mark drivers
# Partitions supplémentaires choisies à l'installation (/home, swap…).
if test -s /etc/fstab; then
    if test -x /usr/bin/mount; then /usr/bin/mount -a 2>/dev/null || true
    else /bin/busybox mount -a 2>/dev/null || true; fi
    /sbin/swapon -a 2>/dev/null || /bin/busybox swapon -a 2>/dev/null || true
fi
# Compression de la mémoire (zram) des petites machines (#242) : réglage
# ZRAM=auto|on|off de /etc/winlux/memory.conf, auto par défaut (sous 3 Gio).
if test -x /usr/bin/winlux-memory; then
    PATH=/usr/sbin:/usr/bin:/sbin:/bin /usr/bin/winlux-memory apply >/dev/null 2>&1 || true
fi
# Système installé : le bureau s'ouvre sous le compte créé à l'installation,
# plus en root. Seuls les services système restent en root ; le bureau passe
# par le relais winlux-root pour ce qui touche au système. winlux.root-session=1
# (ligne du noyau) rouvre l'ancien bureau root pour un dépannage.
# Comptes perdus ou à moitié créés après une coupure (octets nuls dans
# /etc/passwd, verrous orphelins) : réparés avant de chercher le compte.
if test -s /etc/winlux/install-config.json && test -x /usr/bin/winlux-accounts-repair; then
    /usr/bin/winlux-accounts-repair >/run/winlux/accounts-repair.log 2>&1 || true
fi
# Fuseau jamais choisi (installateur ≤ v0.2.18 : « timezone » vide, système
# resté en UTC, une heure de retard à Paris) : celui de la langue installée.
# Système installé (install-config.json présent, même vide : #433) sans
# fuseau : celui de sa langue, d'après /etc/default/locale.
# Session live (#1220) : pas de fichier d'installation, horloge en UTC ; le
# fuseau de la langue de la session vaut mieux, l'installateur le change
# ensuite si on en choisit un autre.
live_session=
/bin/busybox grep -q ' /run/winlux/live/lower ' /proc/mounts 2>/dev/null && live_session=1
# BusyBox en mémoire pour l'arrêt (#941) : le média de la session live peut
# être retiré avant « Redémarrer maintenant ». Dans un dossier de root seul
# (/run est à root, 0755), jamais dans /run/winlux ouvert à tous.
power_bb=
power_live=
if test -n "$live_session"; then
    power_live=1
    /bin/busybox rm -rf /run/winlux-init
    if /bin/busybox mkdir -m 0700 /run/winlux-init && \
        /bin/busybox cp /bin/busybox /run/winlux-init/busybox && /bin/busybox chmod 0700 /run/winlux-init/busybox; then
        power_bb=/run/winlux-init/busybox
    fi
fi
if { test -e /etc/winlux/install-config.json || test -n "$live_session"; } && ! test -s /etc/timezone; then
    tz_locale=$(/bin/busybox sed -n 's/^LANG=\([a-zA-Z_]*\).*/\1/p' /etc/default/locale 2>/dev/null | /bin/busybox head -n 1)
    # La session live démarre en français quand la locale n'est pas fixée (plus bas).
    test -z "$tz_locale" && test -n "$live_session" && tz_locale=fr_FR
    case "$tz_locale" in
        fr_BE) tz=Europe/Brussels ;; fr_CH|de_CH) tz=Europe/Zurich ;; fr_CA|en_CA) tz=America/Toronto ;;
        fr_LU) tz=Europe/Luxembourg ;; fr*) tz=Europe/Paris ;; de_AT) tz=Europe/Vienna ;; de*) tz=Europe/Berlin ;;
        es_MX) tz=America/Mexico_City ;; es*) tz=Europe/Madrid ;; en_US) tz=America/New_York ;; en*) tz=Europe/London ;;
        it*) tz=Europe/Rome ;; pt_BR) tz=America/Sao_Paulo ;; pt*) tz=Europe/Lisbon ;; *) tz= ;;
    esac
    if test -n "$tz" && test -f "/usr/share/zoneinfo/$tz"; then
        /bin/busybox ln -sfn "/usr/share/zoneinfo/$tz" /etc/localtime
        echo "$tz" >/etc/timezone
        /bin/busybox chmod 644 /etc/timezone
    fi
fi
# policy-rc.d de construction resté dans les systèmes installés en v0.2.18 :
# retiré, sinon aucun service d'un paquet installé ensuite ne démarre.
if test -f /usr/sbin/policy-rc.d && test "$(/bin/busybox cat /usr/sbin/policy-rc.d)" = "$(printf '#!/bin/sh\nexit 101')"; then
    /bin/busybox rm -f /usr/sbin/policy-rc.d
fi
desktop_user=
# Connexion automatique seulement sur un choix explicite (#2134) : sans la
# clé, le mot de passe est demandé, comme sous Windows.
desktop_autologin=0
if test -s /etc/winlux/install-config.json && ! /bin/busybox grep -qw 'winlux.root-session=1' /proc/cmdline; then
    desktop_user=$(/bin/busybox sed -n 's/^[[:space:]]*"username":[[:space:]]*"\([a-z_][a-z0-9_.-]*\)".*/\1/p' /etc/winlux/install-config.json | /bin/busybox head -n 1)
    if test -n "$desktop_user" && ! /bin/busybox awk -F: -v u="$desktop_user" '$1 == u && $3 >= 1000 && $3 < 60000 { found=1 } END { exit !found }' /etc/passwd; then
        desktop_user=
    fi
    if /bin/busybox grep -q '"autologin":[[:space:]]*true' /etc/winlux/install-config.json; then desktop_autologin=1; fi
fi
if test -n "$desktop_user"; then
    # Fichiers d'état et réglages lisibles par le bureau (il n'est plus root).
    umask 022
    /bin/busybox chmod -R a+rX /run/winlux 2>/dev/null || true
    /bin/busybox rm -f /etc/winlux/live-session
    # Comptes de l'écran de verrouillage et des partages : les vrais comptes,
    # sans mot de passe en clair (« shadow » : vérifié par winlux-root).
    /bin/busybox awk -F: 'NR == FNR { if ($1 == "sudo" || $1 == "wheel" || $1 == "admin") { n = split($4, m, ","); for (i = 1; i <= n; i++) admin[m[i]] = 1 } next }
        $3 >= 1000 && $3 < 60000 && $1 != "winlux-web" && $7 !~ /(nologin|false)$/ { print $1 ":" (($1 in admin) ? "root" : "user") ":shadow" }' \
        /etc/group /etc/passwd >/etc/winlux/users.conf.new 2>/dev/null || true
    if /bin/busybox grep -q "^$desktop_user:" /etc/winlux/users.conf.new 2>/dev/null; then
        /bin/busybox chmod 644 /etc/winlux/users.conf.new
        /bin/busybox mv /etc/winlux/users.conf.new /etc/winlux/users.conf
    else
        /bin/busybox rm -f /etc/winlux/users.conf.new
    fi
    /bin/busybox chmod 755 /etc/winlux
    # Anciennes installations : caches MIME et état des mises à jour écrits
    # en umask 077 quand tout tournait en root.
    /bin/busybox chmod -R go+rX /usr/share/mime 2>/dev/null || true
    /bin/busybox chmod go+r /usr/share/applications/mimeinfo.cache 2>/dev/null || true
    /bin/busybox chmod go+rx /var/lib/winlux 2>/dev/null || true
    for conf in locale.conf input.conf preferences.conf cpu.conf overlay.conf lock.conf privacy.conf power.conf display.conf \
        settings.conf update.conf firewall.conf volumes.conf sysupdate.conf report.conf browser.conf remote.conf \
        profile.json install-config.json recommended-apps.txt benchmark.json hardware-report.txt; do
        if test -f "/etc/winlux/$conf"; then /bin/busybox chmod 644 "/etc/winlux/$conf"; fi
    done
fi
# Cache des polices du système (#462) : un programme root lancé plus haut, en
# umask 077, qui trouve le cache périmé (mise à jour, disque plein au
# démarrage précédent) le réécrit en 0600 ; aucun compte ne le lit plus et
# les textes s'affichent en carrés. Rendu lisible à chaque démarrage.
if test -d /var/cache/fontconfig; then
    /bin/busybox chmod 755 /var/cache/fontconfig 2>/dev/null || true
    /bin/busybox find /var/cache/fontconfig -maxdepth 1 -type f -name '*.cache-*' -exec /bin/busybox chmod 644 {} + 2>/dev/null || true
fi
# Seule la partie utile à l'affichage (pilote GPU, configuration Xorg)
# précède Xorg ; le reste de l'inventaire, le contrôle des firmwares et le
# profil d'utilisation (sysctl, gouverneur CPU, E/S) suivent en arrière-plan.
/usr/bin/winlux-hardware display >/dev/null 2>&1 || true
# Inventaire du son, du Wi-Fi, du Bluetooth…, une fois leurs pilotes chargés
# (lancé par la suite des pilotes, plus bas).
hardware_rest() {
    /usr/bin/winlux-hardware rest >/dev/null 2>&1 || true
    /usr/bin/winlux-firmware >/dev/null 2>&1 || true
    # Système installé : microcode et pilotes suivis à chaque démarrage, puis
    # au premier démarrage les pilotes recommandés (NVIDIA, pilotes complets
    # du noyau, VA-API, microcode), réseau venu et en basse priorité.
    if test -x /usr/bin/winlux-drivers && test -f /etc/winlux/install-config.json; then
        /usr/bin/winlux-drivers boot >/run/winlux/drivers-boot.log 2>&1 || true
        if test ! -e /var/lib/winlux/drivers/auto.done; then
            low=; test -x /usr/bin/nice && low='/usr/bin/nice -n 19'
            $low /usr/bin/winlux-drivers auto >>/var/log/winlux-drivers.log 2>&1 || true
        fi
    fi
    if test -x /usr/bin/winlux-profile && test -f /etc/winlux/profile.json; then
        /usr/bin/winlux-profile --apply-boot >/run/winlux/profile.log 2>&1 || true
    fi
}
boot_mark hardware
/bin/busybox chmod 666 /dev/null /dev/zero /dev/random /dev/urandom /dev/ptmx /dev/tty
# Droits des périphériques, une fois tous les pilotes chargés (lancé plus bas,
# en arrière-plan, après les comptes : le groupe kvm touche /etc/group).
device_access() {
echo "Winlux input devices detected:"
/bin/busybox cat /proc/bus/input/devices 2>/dev/null || true
/bin/busybox mdev -s 2>/dev/null || true
# Existing installations retain /etc, including an older mdev configuration.
/bin/busybox chmod 666 /dev/null /dev/zero /dev/random /dev/urandom /dev/ptmx /dev/tty
# mdev -s recrée /dev/fuse en 0660 root:root, et udev ne réapplique pas sa
# règle static_node (0666) : sans ce droit, les AppImage téléchargées ne se
# montent pas sous le compte de l'utilisateur (#395).
test -c /dev/fuse && /bin/busybox chmod 0666 /dev/fuse
# Bureau sous le compte : mdev -s remet les périphériques en root:root 660
# et il n'y a pas de logind pour donner l'accès au siège. Les groupes audio,
# video et input n'ont plus aucun compte (#230, #336) : seul le compte à
# l'écran reçoit son, carte graphique, webcam et manettes, par l'ACL que
# pose winlux-seat.
if test -n "$desktop_user"; then
    for node in /dev/snd/*; do test -c "$node" && /bin/busybox chgrp audio "$node" && /bin/busybox chmod 660 "$node"; done 2>/dev/null
    for node in /dev/dri/card* /dev/video* /dev/media*; do test -c "$node" && /bin/busybox chgrp video "$node" && /bin/busybox chmod 660 "$node"; done 2>/dev/null
    for node in /dev/dri/renderD* /dev/kfd; do test -c "$node" && /bin/busybox chmod 666 "$node"; done 2>/dev/null
    # Claviers exceptés (#1383) : à root seul, sinon tout compte lirait les
    # touches tapées dans les autres sessions (règle udev 72 au branchement).
    # Ouvert au groupe seulement ce qui est reconnu souris, pavé, tablette,
    # écran tactile, capteur ou manette, et pas clavier ; dans le doute
    # (udev muet, appareil inconnu), root seul.
    for node in /dev/input/js* /dev/input/event*; do
        test -c "$node" || continue
        props=$(/usr/bin/udevadm info -q property -n "$node" 2>/dev/null)
        open=
        case "$node" in /dev/input/js*) open=1 ;; esac
        case "$props" in *ID_INPUT_JOYSTICK=1*) open=1 ;; *ID_INPUT_KEYBOARD=1*) ;;
            *ID_INPUT_MOUSE=1*|*ID_INPUT_TOUCHPAD=1*|*ID_INPUT_TABLET=1*|*ID_INPUT_TOUCHSCREEN=1*|*ID_INPUT_ACCELEROMETER=1*) open=1 ;;
        esac
        if test -n "$open"; then
            /bin/busybox chgrp input "$node" && /bin/busybox chmod 660 "$node"
        else
            /bin/busybox chown root:root "$node" && /bin/busybox chmod 600 "$node"
        fi
    done 2>/dev/null
fi
# Virtualisation (#2069) : /dev/kvm et /dev/net/tun au groupe kvm en 0660,
# jamais au monde. Le groupe est créé s'il manque, et le compte du bureau
# (l'administrateur de l'installation) y entre une seule fois : un retrait
# fait ensuite par l'administrateur est respecté, et les autres comptes,
# dont ceux du contrôle parental, n'y sont pas mis d'office.
if test -n "$desktop_user" && { test -c /dev/kvm || test -c /dev/net/tun; }; then
    if ! /bin/busybox grep -q '^kvm:' /etc/group; then
        kvm_gid=999
        while /bin/busybox awk -F: -v n="$kvm_gid" '$3 == n { found=1 } END { exit !found }' /etc/group; do kvm_gid=$((kvm_gid - 1)); done
        echo "kvm:x:$kvm_gid:" >>/etc/group
        if test -f /etc/gshadow && ! /bin/busybox grep -q '^kvm:' /etc/gshadow; then echo 'kvm:!::' >>/etc/gshadow; fi
    fi
    if ! test -e /etc/winlux/kvm-compte-ajoute; then
        /bin/busybox awk -F: -v OFS=: -v u="$desktop_user" '
            $1 == "kvm" { n = split($4, m, ","); f = 0; for (i = 1; i <= n; i++) if (m[i] == u) f = 1; if (!f) $4 = ($4 == "" ? u : $4 "," u) }
            { print }' /etc/group >/etc/group.winlux-kvm &&
            /bin/busybox cat /etc/group.winlux-kvm >/etc/group &&
            /bin/busybox mkdir -p /etc/winlux && /bin/busybox touch /etc/winlux/kvm-compte-ajoute
        /bin/busybox rm -f /etc/group.winlux-kvm
    fi
    for node in /dev/kvm /dev/net/tun; do test -c "$node" && /bin/busybox chgrp kvm "$node" && /bin/busybox chmod 660 "$node"; done 2>/dev/null
fi
}
# Enregistrer binfmt pour les .exe (MZ) : « ./programme.exe » dans un
# terminal lance winlux. Une règle par écriture et sans les commentaires du
# fichier : le noyau refusait tout le bloc, donc rien n'était enregistré en
# Live (#214). Le système de fichiers est peut-être déjà monté.
# binfmt : début
binfmt=/proc/sys/fs/binfmt_misc
binfmt_conf=/etc/binfmt.d/winlux.conf
test -e "$binfmt/register" || /bin/busybox mount -t binfmt_misc binfmt_misc "$binfmt" 2>/dev/null || true
if test -e "$binfmt/register" && test -r "$binfmt_conf"; then
    /bin/busybox grep '^:' "$binfmt_conf" | while IFS= read -r rule; do
        rule_name=${rule#:}
        rule_name=${rule_name%%:*}
        test -e "$binfmt/$rule_name" || printf '%s\n' "$rule" > "$binfmt/register" 2>/dev/null || true
    done
fi
# binfmt : fin
/bin/busybox mkdir -p /tmp/.X11-unix /run /root/.local/share/winlux
/bin/busybox chmod 1777 /tmp
/bin/busybox rm -f /tmp/.X0-lock /tmp/.X11-unix/X0
/bin/busybox ip link set lo up
/bin/busybox mkdir -p /run/winlux /etc/winlux
test -n "$desktop_user" || /bin/busybox touch /etc/winlux/live-session
# Session live comprise (#67) : un compte créé en cours de route y crée
# lui-même son journal-<uid> (journal.rs, ensure) ; /run/winlux restait
# 0755 à root en live, et ses plantages n'avaient aucun journal.
{
    # Dossier d'état partagé : chacun y écrit ses fichiers, personne ne
    # touche à ceux des autres (sticky), root ne suit pas les liens d'autrui.
    /bin/busybox chmod 1777 /run/winlux
    # Journal Winlux (#633) : un dossier par compte, à lui seul (0700),
    # créé ici avant toute session pour qu'aucun autre compte ne puisse le
    # réserver. Les .exe du compte y écrivent winlux.log, crash.log et les
    # propositions de signalement ; les démons root gardent
    # /run/winlux/journal (0755). Avant, un journal 1777 aux fichiers 0666
    # laissait n'importe quel compte effacer ou falsifier les plantages
    # d'un autre, que winlux-report envoie sur GitHub.
    # Marqueurs de verrouillage (un par écran) : dossier collant à root,
    # créé ici, pour qu'aucun compte n'en soit propriétaire et ne puisse
    # effacer ou remplacer les marqueurs des autres (#1301).
    /bin/busybox rm -rf /run/winlux/lock
    /bin/busybox mkdir -m 1777 /run/winlux/lock
    # Registre des lecteurs de root (#1606) : à root seul, créé avant toute
    # session pour qu'aucun compte ne puisse en réserver le nom.
    /bin/busybox rm -rf /run/winlux/root
    /bin/busybox mkdir -m 0755 /run/winlux/root
    /bin/busybox chown 0:0 /run/winlux/root
    /bin/busybox mkdir -p /run/winlux/journal
    /bin/busybox chown 0:0 /run/winlux/journal
    /bin/busybox chmod 0755 /run/winlux/journal
    /bin/busybox awk -F: '$3 >= 1000 && $3 < 60000 { print $3 ":" $4 }' /etc/passwd 2>/dev/null |
        while IFS=: read -r journal_uid journal_gid; do
            journal_dir=/run/winlux/journal-$journal_uid
            /bin/busybox rm -rf "$journal_dir"
            /bin/busybox mkdir -m 0700 "$journal_dir" &&
                /bin/busybox chown "$journal_uid:$journal_gid" "$journal_dir"
        done
    echo 1 >/proc/sys/fs/protected_symlinks 2>/dev/null || true
    echo 1 >/proc/sys/fs/protected_hardlinks 2>/dev/null || true
    # /run/winlux reste collant (1777) pour les dossiers par compte
    # (store-, control-, tray-, journal-<uid>) : un fichier qu'un compte y
    # crée à l'avance ne peut plus être ouvert par root ni par un autre
    # compte (#633), comme /tmp sur les distributions courantes.
    echo 2 >/proc/sys/fs/protected_regular 2>/dev/null || true
    echo 2 >/proc/sys/fs/protected_fifos 2>/dev/null || true
}
# Plantage d'une application Linux du bureau (#57) : le noyau passe chaque
# vidage mémoire à winlux-core, qui le note dans le journal du compte et
# ouvre la boîte de signalement dans sa session. Aucun vidage n'est gardé.
if test -x /usr/lib/winlux/winlux-core && test -w /proc/sys/kernel/core_pattern; then
    echo '|/usr/lib/winlux/winlux-core %P %u %s %t %d %E' >/proc/sys/kernel/core_pattern 2>/dev/null || true
fi
# Anti-gel mémoire (#2132) : sans swap, un programme qui dévore la RAM
# chassait du cache les pages de code du bureau, relues en boucle depuis le
# disque, et tout se figeait plusieurs minutes (seule la souris bougeait).
# Le noyau (MGLRU) garde désormais en mémoire tout ce qui a servi dans la
# dernière seconde ; s'il ne le peut plus, il tue tout de suite le plus gros
# consommateur au lieu de laisser la machine s'effondrer. 1000 ms est la
# valeur conseillée par la documentation du noyau (multigen_lru.rst).
if test -w /sys/kernel/mm/lru_gen/min_ttl_ms; then
    echo y >/sys/kernel/mm/lru_gen/enabled 2>/dev/null || true
    echo 1000 >/sys/kernel/mm/lru_gen/min_ttl_ms 2>/dev/null || true
fi
# Alimentation : profil, luminosite, veille sur inactivite, capot, bouton
# d'alimentation et batterie critique. Remplace logind/upower, sans systemd.
/usr/bin/winlux --power daemon >/run/winlux/power-daemon.log 2>&1 &
if ! /bin/busybox grep -q '^winlux-web:' /etc/passwd; then
    browser_uid=1001
    while /bin/busybox awk -F: -v n="$browser_uid" '$3 == n { found=1 } END { exit !found }' /etc/passwd /etc/group; do
        browser_uid=$((browser_uid + 1))
    done
    browser_gid=$(/bin/busybox awk -F: '$1 == "winlux-web" { print $3; exit }' /etc/group)
    if test -z "$browser_gid"; then
        browser_gid=$browser_uid
        printf 'winlux-web:x:%s:\n' "$browser_gid" >> /etc/group
    fi
    printf 'winlux-web:!:%s:%s:Winlux browser:/home/winlux-web:/bin/sh\n' "$browser_uid" "$browser_gid" >> /etc/passwd
fi
/bin/busybox mkdir -p /home/winlux-web
/bin/busybox chmod 755 /home
/bin/busybox chown winlux-web:winlux-web /home/winlux-web
/bin/busybox chmod 700 /home/winlux-web
# Dossiers personnels (#1722) : jamais inscriptibles par le groupe ni par les
# autres. Un installeur .exe avait ouvert l'un d'eux en drwx-w--w- (C:\ est
# le dossier personnel) ; un dossier ouvert ainsi est remis en 0700 à chaque
# démarrage, y compris sur un système déjà installé. Un dossier qui
# n'appartient pas au compte, ou un lien symbolique, n'est pas touché.
/bin/busybox awk -F: '$3 >= 1000 && $3 < 60000 { print $3 ":" $6 }' /etc/passwd 2>/dev/null |
    while IFS=: read -r home_uid home_dir; do
        case "$home_dir" in /home/?*) ;; *) continue ;; esac
        case "$home_dir" in *..*) continue ;; esac
        test -d "$home_dir" && ! test -L "$home_dir" || continue
        test "$(/bin/busybox stat -c %u "$home_dir")" = "$home_uid" || continue
        home_mode=$(/bin/busybox stat -c %a "$home_dir")
        if test $((0$home_mode & 022)) -ne 0; then
            /bin/busybox chmod 700 "$home_dir" &&
                echo "Winlux : dossier personnel $home_dir en $home_mode, remis en 700 (#1722)"
        fi
    done
# Comptes à jour (winlux-web, réparation) : les droits des périphériques
# suivent la fin du chargement des pilotes.
(
    read -r drivers_ready </run/winlux/pilotes.fifo
    device_access
    /bin/busybox touch /run/winlux/pilotes.done
    hardware_rest &
    # Services des paquets APT et réseau sans NetworkManager : après les
    # pilotes (USB, Wi-Fi en clé…), sans retenir l'affichage.
    if test -x /usr/bin/systemctl; then /usr/bin/systemctl --boot-start; fi
    if ! test -x /usr/sbin/NetworkManager; then /usr/bin/winlux-network start & fi
    wait
) &
# Démarrages de test (sans bureau) : tous les pilotes d'abord, comme avant
# #3415, pour que les tests ne partagent pas la machine avec udev.
/bin/busybox grep -qw 'winlux.interactive=1' /proc/cmdline || wait_drivers
# Aucun navigateur à installer au démarrage : l'utilisateur choisit le sien.
browser_setup_pid=
echo "WINLUX_SYSTEM_VERSION=$(/bin/busybox cat /usr/share/winlux/version)"
/bin/busybox awk '$2 == "/" { print "WINLUX_ROOT_MODE=" $3 }' /proc/mounts
# BusyBox poweroff/reboot signal PID 1. A shell init must handle those signals
# explicitly so the graphical power button really shuts down the guest.
# Démarrer les services systemd activés par les paquets APT.
# (lancés par la suite des pilotes, plus haut : #3415)
# Services maison : pare-feu (nftables, journal des blocages, alertes) et
# planificateur de tâches (déclencheurs horaires, démarrage, événements).
/usr/bin/winlux --firewall daemon >>/run/winlux/firewall.log 2>&1 &
# Disques branchés (clé USB, NTFS d'un Windows) : montage avec une lettre.
/usr/bin/winlux --volumes daemon >>/run/winlux/volumes.log 2>&1 &
/usr/bin/winlux --tasks daemon >>/run/winlux/tasks.log 2>&1 &
# Mode jeu : processeur et mémoire pour le jeu tant qu'il tourne.
/usr/bin/winlux --gamemode daemon >>/run/winlux/gamemode.log 2>&1 &
boot_mark services
# Paquets demandés par un fichier de réponse : installés une fois, dès que le
# réseau répond, mais seulement après l'arrivée du bureau et en basse priorité
# (le premier démarrage restait sinon plus d'une minute sur un écran noir).
if test -s /etc/winlux/first-boot-packages && test -x /usr/bin/apt-get; then
    /bin/busybox mkdir -p /var/log
    (
        if /bin/busybox grep -qw 'winlux.interactive=1' /proc/cmdline; then
            for attempt in $(/bin/busybox seq 1 300); do
                test -e /run/winlux/boot-recorded && break
                /bin/busybox sleep 1
            done
            /bin/busybox sleep 10
        fi
        low=
        if test -x /usr/bin/nice; then low='/usr/bin/nice -n 19'; fi
        if test -x /usr/bin/ionice; then low="$low /usr/bin/ionice -c 3"; fi
        for attempt in $(/bin/busybox seq 1 60); do
            /bin/busybox ip route | /bin/busybox grep -q '^default ' && break
            /bin/busybox sleep 5
        done
        packages=$(/bin/busybox grep -E '^[a-z0-9][a-z0-9+.-]+$' /etc/winlux/first-boot-packages | /bin/busybox tr '\n' ' ')
        # Notification sur le bureau du compte quand il n'est plus root.
        notice_as=
        if test -n "$desktop_user"; then
            notice_uid=$(/bin/busybox awk -F: -v u="$desktop_user" '$1 == u { print $3; exit }' /etc/passwd)
            notice_gid=$(/bin/busybox awk -F: -v u="$desktop_user" '$1 == u { print $4; exit }' /etc/passwd)
            notice_as="/usr/bin/setpriv --reuid=$notice_uid --regid=$notice_gid --init-groups /usr/bin/env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$notice_uid/bus"
        fi
        $notice_as /usr/bin/winlux-first-boot-notice start $packages 2>/dev/null || true
        # D'autres apt-get update démarrent aussi au premier démarrage (catalogues
        # du Store, pilotes) : apt-get update n'attend pas le verrou des listes,
        # même avec DPkg::Lock::Timeout. On réessaie quelques minutes avant de
        # reporter au démarrage suivant (#1486).
        installed=
        for attempt in $(/bin/busybox seq 1 10); do
            if $low /usr/bin/apt-get update && DEBIAN_FRONTEND=noninteractive $low /usr/bin/apt-get -o DPkg::Lock::Timeout=300 install -y $packages; then
                installed=1
                break
            fi
            /bin/busybox sleep 30
        done
        if test -n "$installed"; then
            /bin/busybox mv /etc/winlux/first-boot-packages /etc/winlux/first-boot-packages.done
            $notice_as /usr/bin/winlux-first-boot-notice done 2>/dev/null || true
        else
            $notice_as /usr/bin/winlux-first-boot-notice failed 2>/dev/null || true
        fi
    ) >>/var/log/winlux-first-boot-packages.log 2>&1 &
fi
# Programmes d'XFCE restés après la mise à jour d'un système installé avec
# XFCE (#1443) : retirés en arrière-plan, après l'arrivée du bureau et en
# basse priorité. Le script ne fait rien quand il n'y en a pas.
if test -x /usr/share/winlux/purge-xfce && test -x /usr/bin/apt-get && test "${live_session:-}" != 1; then
    /bin/busybox mkdir -p /var/log
    (
        for attempt in $(/bin/busybox seq 1 300); do
            test -e /run/winlux/boot-recorded && break
            /bin/busybox sleep 1
        done
        low=
        if test -x /usr/bin/nice; then low='/usr/bin/nice -n 19'; fi
        if test -x /usr/bin/ionice; then low="$low /usr/bin/ionice -c 3"; fi
        $low /usr/share/winlux/purge-xfce
    ) >>/var/log/winlux-purge-xfce.log 2>&1 &
fi
# Navigateur choisi à l'installation ou au premier démarrage : téléchargé sur
# le site officiel de son éditeur, vérifié et installé dès que le réseau
# répond, en basse priorité. Sans réseau, il est retenté au démarrage suivant
# (aucun navigateur n'est fourni dans l'image : docs/BROWSERS.md).
if test -s /etc/winlux/first-boot-browser; then
    (
        choice=$(/bin/busybox sed -n '1p' /etc/winlux/first-boot-browser)
        case "$choice" in brave|chrome|edge|firefox|opera|operagx|tor|vivaldi) ;; *) exit 0 ;; esac
        for attempt in $(/bin/busybox seq 1 120); do
            /bin/busybox ip route | /bin/busybox grep -q '^default ' && break
            /bin/busybox sleep 5
        done
        low=
        if test -x /usr/bin/nice; then low='/usr/bin/nice -n 10'; fi
        if $low /usr/bin/winlux-browsers --default "$choice"; then
            /bin/busybox mv /etc/winlux/first-boot-browser /etc/winlux/first-boot-browser.done
        fi
    ) >>/var/log/winlux-first-boot-browser.log 2>&1 &
fi
# Navigateurs demandés hors ligne depuis Paramètres > Navigateurs : installés
# dès que le réseau répond (winlux-browsers les retire de la liste ensuite).
if test -s /etc/winlux/browser-install-pending; then
    (
        for attempt in $(/bin/busybox seq 1 120); do
            /bin/busybox ip route | /bin/busybox grep -q '^default ' && break
            /bin/busybox sleep 5
        done
        low=
        if test -x /usr/bin/nice; then low='/usr/bin/nice -n 10'; fi
        for choice in $(/bin/busybox grep -E '^(brave|chrome|edge|firefox|opera|operagx|tor|vivaldi)$' /etc/winlux/browser-install-pending); do
            $low /usr/bin/winlux-browsers --install "$choice" || true
        done
    ) >>/var/log/winlux-first-boot-browser.log 2>&1 &
fi
# Boutiques de logiciels choisies (installateur, premier démarrage) : ajoutées
# au Store dès que le réseau répond ; sans réseau, retentées au démarrage
# suivant (docs/BOUTIQUES.md).
if test -s /etc/winlux/store-catalogs-pending && test -x /usr/bin/winlux-store-catalogs; then
    (
        for attempt in $(/bin/busybox seq 1 120); do
            /bin/busybox ip route | /bin/busybox grep -q '^default ' && break
            /bin/busybox sleep 5
        done
        low=
        if test -x /usr/bin/nice; then low='/usr/bin/nice -n 10'; fi
        $low /usr/bin/winlux-store-catalogs --resume || true
    ) >>/var/log/winlux-store-catalogs.log 2>&1 &
fi
if test -n "$browser_setup_pid" && /bin/busybox grep -qwE 'winlux\.(native|browser)-smoke=1' /proc/cmdline; then
    # Les tests de navigateurs ont besoin d'Edge déjà installé.
    wait "$browser_setup_pid" 2>/dev/null || true
fi
if /bin/busybox grep -qw 'winlux.native-smoke=1' /proc/cmdline; then
    result=0
    /usr/bin/python3 /opt/winlux/scripts/test-native-session-guest.py || result=$?
    echo "WINLUX_NATIVE_EXIT=$result"
    if test "$result" != 0; then
        /bin/busybox mkdir -p /var/lib/winlux/session-logs
        /bin/busybox cp /run/winlux/*.log /var/lib/winlux/session-logs/ 2>/dev/null || true
        /bin/busybox cat /run/winlux/native-session.log /run/winlux/window-manager.log /run/winlux/panel.log /run/winlux/screensaver.log /var/lib/winlux/native-programs.log 2>/dev/null || true
    fi
    for service in catalogue panel screensaver window-manager; do
        if test -f "/run/winlux/$service.pid"; then /bin/busybox kill "$(/bin/busybox cat "/run/winlux/$service.pid")" 2>/dev/null || true; fi
    done
    /bin/busybox killall winlux-desktop-shell winlux-taskbar xterm winlux msedge chrome firefox dconf-service 2>/dev/null || true
    /bin/busybox sleep 1
    /bin/busybox killall Xvfb 2>/dev/null || true
    /bin/busybox sync
    /bin/busybox mount -o remount,ro / 2>/dev/null || true
    /bin/busybox poweroff -f
    while :; do /bin/busybox sleep 2; done
fi
if /bin/busybox grep -qw 'winlux.browser-smoke=1' /proc/cmdline; then
    result=0
    /bin/sh /opt/winlux/scripts/test-browsers-guest.sh || result=$?
    echo "WINLUX_BROWSERS_RESULT=$result"
    if test "$result" != 0; then
        /bin/busybox cat /tmp/*-dom.log /tmp/firefox-render.log /run/winlux/browser-setup.log 2>/dev/null || true
    fi
    /bin/busybox sync
    /bin/busybox poweroff -f
    while :; do /bin/busybox sleep 2; done
fi
if /bin/busybox grep -qw 'winlux.smoke=1' /proc/cmdline; then
    # An explicit diagnostic boot, only used with a disposable test disk.
    for attempt in $(/bin/busybox seq 1 20); do
        /bin/busybox ip route | /bin/busybox grep -q '^default ' && break
        /bin/busybox sleep 1
    done
    /bin/busybox ip -4 addr
    /bin/busybox ip route
    /bin/busybox cat /etc/resolv.conf 2>/dev/null || true
    network_status=1
    if /usr/bin/curl --fail --silent --show-error --connect-timeout 10 --max-time 20 https://api.github.com/ >/run/winlux/network-probe.json; then network_status=0; fi
    echo "WINLUX_NETWORK_HTTPS_EXIT=$network_status"
    count=$(/bin/busybox cat /etc/winlux/smoke-count 2>/dev/null || echo 0)
    case "$count" in ''|*[!0-9]*) count=0 ;; esac
    count=$((count + 1))
    echo "$count" >/etc/winlux/smoke-count
    echo "WINLUX_PERSISTENCE_COUNT=$count"
    /usr/bin/winlux-control status
    /bin/busybox cat /run/winlux/control.txt
    /bin/busybox sync
    /bin/busybox poweroff -f
    while :; do /bin/busybox sleep 2; done
fi
# Mode jeu en cours : seulement le drapeau posé par le démon root. Un
# gamemode.active créé par un compte (dossier collant) suspendait mises à
# jour et historique des fichiers pour tout le monde (#643).
gamemode_active() {
    test -f /run/winlux/gamemode.active && test ! -L /run/winlux/gamemode.active &&
        test "$(/bin/busybox stat -c %u /run/winlux/gamemode.active 2>/dev/null)" = 0
}
# Session live (clé USB) : pas de mise à jour automatique. Tout est en RAM :
# « apt-get update » y posait ~280 Mio de listes et de caches au bout de
# 30 min, et sur 1,5 Go l'installateur ne pouvait plus s'ouvrir (#1248).
if /bin/busybox grep -q ' /run/winlux/live/lower ' /proc/mounts; then
    echo "mises à jour automatiques : coupées en session live"
else
# Entrée UEFI « Winlux » effacée par le micrologiciel : remise en place (#1360).
/usr/bin/winlux-efi-entry repair >>/run/winlux/efi-entry.log 2>&1 &
(
    while :; do
        # Pas de mise à jour automatique pendant une partie (mode jeu).
        while gamemode_active; do /bin/busybox sleep 30; done
        /usr/bin/winlux-update --auto-run >>/run/winlux/auto-update.log 2>&1 || true
        /usr/bin/winlux-sysupdate --tick >>/run/winlux/sysupdate-auto.log 2>&1 || true
        /bin/busybox sleep 1800
    done
) &
fi
(
    # Historique des fichiers : chaque utilisateur selon sa fréquence.
    while :; do
        while gamemode_active; do /bin/busybox sleep 30; done
        /usr/bin/winlux-backup auto-run >>/run/winlux/backup-auto.log 2>&1 || true
        /bin/busybox sleep 60
    done
) &
# TRIM des SSD et eMMC (#1219) : rien ne rendait les blocs libres au disque
# (pas de systemd, pas de « discard » au montage, plus de TRIM au formatage :
# #1218). Une fois par semaine, un quart d'heure après le démarrage, au plus
# bas niveau de priorité, sur le système installé seulement, jamais pendant
# une partie. fstrim -a saute les systèmes de fichiers sans TRIM.
if test -e /etc/winlux/install-config.json && test -x /usr/sbin/fstrim; then
    (
        fstrim_stamp=/var/lib/winlux/fstrim.stamp
        /bin/busybox sleep 900
        while :; do
            while gamemode_active; do /bin/busybox sleep 30; done
            fstrim_now=$(/bin/busybox date +%s)
            fstrim_last=$(/bin/busybox cat "$fstrim_stamp" 2>/dev/null)
            case "$fstrim_last" in ''|*[!0-9]*) fstrim_last=0 ;; esac
            # Horloge revenue en arrière (pile du BIOS) : la semaine repart d'ici.
            test "$fstrim_last" -gt "$fstrim_now" && fstrim_last=0
            if test $((fstrim_now - fstrim_last)) -ge 604800; then
                /bin/busybox mkdir -p /var/lib/winlux
                {
                    /bin/busybox date
                    /bin/busybox nice -n 19 /usr/sbin/fstrim -a -v
                } >>/var/log/winlux-fstrim.log 2>&1
                echo "$fstrim_now" >"$fstrim_stamp"
            fi
            /bin/busybox sleep 21600
        done
    ) &
fi

if /bin/busybox grep -qw 'winlux.interactive=1' /proc/cmdline; then
    echo "Winlux desktop preview: starting Xorg"
    /bin/busybox touch /run/winlux/splash.stop
    # Xorg doit ouvrir sa propre session pour prendre son terminal virtuel
    # comme terminal de contrôle et gérer les changements de VT (rendre
    # l'affichage au serveur X d'un autre compte, « Changer d'utilisateur »).
    # Lancé directement par l'init (pid 1, groupe 0), il se fait chef de
    # groupe puis échoue sur setsid (« setsid failed: Operation not
    # permitted ») : le second Xorg trouvait alors l'affichage pris
    # (« drmSetMaster: Device or resource busy ») et l'écran restait noir.
    # Un petit parent chef de sa propre session lui permet de réussir.
    # Bus D-Bus système avant Xorg : sinon « (EE) dbus-core: error connecting
    # to system bus » à chaque démarrage. Quelques millisecondes ; si le compte
    # messagebus manque encore (premier démarrage), winlux-system-services le
    # lance plus tard comme avant.
    if test -x /usr/bin/dbus-daemon && ! test -S /run/dbus/system_bus_socket && /bin/busybox grep -q '^messagebus:' /etc/passwd; then
        /bin/busybox mkdir -p /run/dbus /var/lib/dbus
        /bin/busybox chmod 755 /run/dbus
        /usr/bin/dbus-uuidgen --ensure=/etc/machine-id 2>/dev/null || true
        /bin/busybox chmod 644 /etc/machine-id 2>/dev/null || true
        /usr/bin/dbus-daemon --system --fork >/run/winlux/system-bus.log 2>&1 || true
    fi
    xorg_args=':0 -background none -noreset -nolisten tcp -logfile /tmp/Xorg.0.log'
    # Écran protégé par un jeton (#71) : sans -auth, Xorg acceptait tout
    # processus local, et un compte d'une autre session pouvait voir les
    # fenêtres de :0 et lire ce qui s'y tapait. Le jeton reste à root ; root
    # s'autorise ensuite par son identité (xhost +si:localuser:root), le
    # compte du bureau aussi, et personne d'autre.
    if test -x /usr/bin/winlux-xcookie && /usr/bin/winlux-xcookie /run/winlux-x/X0.auth; then
        xorg_args="$xorg_args -auth /run/winlux-x/X0.auth"
        export XAUTHORITY=/run/winlux-x/X0.auth
    fi
    xorg_start() {
        if command -v setsid >/dev/null 2>&1; then
            # Xorg est épargné par le tueur du noyau (#2132) : seul Xorg, car un
            # réglage posé sur la session passerait à toutes ses applications.
            # shellcheck disable=SC2016
            setsid /bin/sh -c 'trap "kill \$x 2>/dev/null" TERM INT HUP; echo -900 >/proc/self/oom_score_adj 2>/dev/null; /usr/bin/Xorg "$@" & x=$!; wait "$x"' winlux-xorg $xorg_args >/tmp/xorg-console.log 2>&1 &
        else
            # shellcheck disable=SC2086
            /usr/bin/Xorg $xorg_args >/tmp/xorg-console.log 2>&1 &
        fi
        xorg_pid=$!
    }
    # Attendre que Xorg réponde (au plus 10 s) au lieu d'une pause fixe de 3 s.
    xorg_wait() {
        for attempt in $(/bin/busybox seq 1 100); do
            if test -S /tmp/.X11-unix/X0; then
                ! test -x /usr/bin/xrandr && break
                DISPLAY=:0 /usr/bin/xrandr --query >/dev/null 2>&1 && break
            fi
            /bin/busybox kill -0 "$xorg_pid" 2>/dev/null || break
            /bin/busybox sleep 0.1
        done
    }
    # Affichage impossible (#3148) : plus de console root sans mot de passe
    # sur un système installé. Un message dit quoi faire, sur l'écran et la
    # console ; l'init reste à l'écoute (sleep & wait) pour que le bouton
    # d'alimentation éteigne proprement. La session live garde son shell.
    display_unavailable() {
        if test -e /etc/winlux/live-session; then /bin/sh; return; fi
        unavailable_lang=$(/bin/busybox sed -n 's/^LANG=\([a-z][a-z]\).*/\1/p' /etc/default/locale 2>/dev/null | /bin/busybox head -n 1)
        case "$unavailable_lang" in
            en) unavailable_text="Winlux could not start the display.
Press the power button briefly to shut down. At the next start, choose « Winlux secours » (key S) in the boot menu, then « Restore the previous version ».
Log: /run/winlux/xorg-secours" ;;
            de) unavailable_text="Winlux konnte die Anzeige nicht starten.
Drücken Sie kurz den Netzschalter, um auszuschalten. Wählen Sie beim nächsten Start im Startmenü « Winlux secours » (Taste S) und dann « Vorherige Version wiederherstellen ».
Protokoll: /run/winlux/xorg-secours" ;;
            es) unavailable_text="Winlux no pudo iniciar la pantalla.
Pulse brevemente el botón de encendido para apagar. En el próximo inicio, elija « Winlux secours » (tecla S) en el menú de inicio y luego « Restaurar la versión anterior ».
Registro: /run/winlux/xorg-secours" ;;
            *) unavailable_text="Winlux n'a pas pu démarrer l'affichage.
Appuyez brièvement sur le bouton d'alimentation pour éteindre. Au démarrage suivant, choisissez « Winlux secours » (touche S) dans le menu de démarrage, puis « Restaurer le point de restauration précédent ».
Journal : /run/winlux/xorg-secours" ;;
        esac
        /bin/busybox chvt 1 2>/dev/null || true
        while :; do
            printf '\033[2J\033[H%s\n' "$unavailable_text" >/dev/tty1 2>/dev/null || true
            echo "WINLUX_DISPLAY_UNAVAILABLE"
            /bin/busybox sleep 3600 &
            wait "$!"
        done
    }
    # Xorg sorti au démarrage (#3148) : seconde tentative sans la configuration
    # générée par Winlux (winlux-hardware : *-winlux-*.conf), Xorg choisissant
    # lui-même son pilote (modesetting, sinon fbdev). Les fichiers écartés et
    # le premier journal restent dans /run/winlux/xorg-secours ; winlux-hardware
    # les réécrit au démarrage suivant. Les fichiers des paquets ne bougent pas.
    xorg_recover() {
        /bin/busybox cat /tmp/Xorg.0.log /tmp/xorg-console.log >&2
        /usr/bin/winlux-update --boot-failed >>/run/winlux/boot-update.log 2>&1 || true
        /bin/busybox mkdir -p /run/winlux/xorg-secours
        /bin/busybox cp /tmp/Xorg.0.log /run/winlux/xorg-secours/Xorg.premier-essai.log 2>/dev/null || true
        for xorg_conf in /usr/share/X11/xorg.conf.d/*-winlux-*.conf /etc/X11/xorg.conf.d/*-winlux-*.conf; do
            test -f "$xorg_conf" && /bin/busybox mv "$xorg_conf" /run/winlux/xorg-secours/
        done
        echo "Winlux : Xorg n'a pas démarré, seconde tentative avec l'affichage générique (#3148)"
        /bin/busybox rm -f /tmp/.X0-lock /tmp/.X11-unix/X0
        xorg_start
        xorg_wait
        if /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; then
            boot_mark xorg-secours
            return 0
        fi
        /bin/busybox cat /tmp/Xorg.0.log /tmp/xorg-console.log >&2
        /bin/busybox cp /tmp/Xorg.0.log /run/winlux/xorg-secours/Xorg.second-essai.log 2>/dev/null || true
        display_unavailable
    }
    # Session du compte qui ne tient pas (#3148) : l'écran de secours au lieu
    # d'une console root, tant que l'affichage vit.
    session_failed() {
        /usr/bin/winlux-update --boot-failed >>/run/winlux/boot-update.log 2>&1 || true
        while /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; do
            if test -x /usr/bin/winlux-rescue-screen; then
                NO_AT_BRIDGE=1 /usr/bin/winlux-rescue-screen >>/run/winlux/rescue-screen.log 2>&1 &
                wait "$!"
            fi
            /bin/busybox sleep 2 &
            wait "$!"
        done
        display_unavailable
    }
    xorg_start
    # Bus D-Bus, polkit, udisks, réseau, impression et son n'ont pas besoin de
    # l'écran : ils démarrent pendant que Xorg s'initialise.
    # Système installé : seuls les services système (root) ; le son et le bus
    # de session appartiennent au bureau du compte.
    (
        if test -d /usr/lib/locale/fr_FR.utf8; then LANG=fr_FR.UTF-8; else LANG=C.UTF-8; fi
        export LANG DISPLAY=:0 XDG_RUNTIME_DIR=/run/user/0
        # Bluetooth, son, réseau : détectés une fois leurs pilotes chargés.
        wait_drivers
        if test -n "$desktop_user"; then
            if /usr/bin/winlux-system-services; then
                /bin/busybox touch /run/winlux/session-early.done
            else
                /bin/busybox touch /run/winlux/session-early.failed
            fi
            exit 0
        fi
        exec /usr/bin/winlux-native-session --early
    ) >/run/winlux/native-early.log 2>&1 &
    echo "$!" >/run/winlux/session-early.pid
    xorg_wait
    boot_mark xorg
    # Root autorisé par son identité : ses services et relais joignent :0
    # même lancés sans XAUTHORITY.
    DISPLAY=:0 /usr/bin/xhost +si:localuser:root >/dev/null 2>&1 || true
    echo "Winlux Xorg input probe:"
    /bin/busybox grep -Ei 'libinput|input device|mouse|keyboard|error|cursor|config' /tmp/Xorg.0.log 2>/dev/null || true
    if ! /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; then
        xorg_recover
    fi
    export DISPLAY=:0 XDG_CURRENT_DESKTOP=Winlux XDG_SESSION_DESKTOP=winlux QT_QPA_PLATFORMTHEME="${QT_QPA_PLATFORMTHEME:-gtk3}"
    # Type des documents pour xdg-open (winlux-mimetype, #1439).
    export PATH="/usr/lib/winlux/xdg:$PATH"
    export XDG_CONFIG_DIRS=/etc/xdg
    export XDG_DATA_DIRS="$HOME/.local/share/flatpak/exports/share:/var/lib/flatpak/exports/share:/usr/local/share:/usr/share"
    export WINLUX_NATIVE_SHELL=1
    # Proxy commun aux applis Windows et Linux (écrit par Winlux).
    if test -r /etc/winlux/proxy.env; then . /etc/winlux/proxy.env; fi
    if test -d /usr/lib/locale/fr_FR.utf8; then export LANG=fr_FR.UTF-8; else export LANG=C.UTF-8; fi
    if test -n "$desktop_user"; then
        # Services système en root, puis les deux relais root du bureau :
        # winlux-power (arrêt, redémarrage) et winlux-root (réglages système,
        # Boutique, mises à jour, volumes, partages, mots de passe).
        early_pid=$(/bin/busybox cat /run/winlux/session-early.pid 2>/dev/null || true)
        while ! test -e /run/winlux/session-early.done && ! test -e /run/winlux/session-early.failed && \
            /bin/busybox kill -0 "$early_pid" 2>/dev/null; do
            /bin/busybox sleep 0.05
        done
        if ! test -e /run/winlux/session-early.done; then
            # Lancement anticipé absent ou en échec : une seconde tentative ici.
            /bin/busybox cat /run/winlux/native-early.log >&2 2>/dev/null || true
            /usr/bin/winlux-system-services >/run/winlux/system-services.log 2>&1 || \
                /bin/busybox cat /run/winlux/system-services.log >&2
        fi
        (setsid /usr/bin/winlux-power serve >/run/winlux/power-serve.log 2>&1 &)
        (setsid /usr/bin/winlux-root serve >/run/winlux/root-relay.log 2>&1 &)
    elif wait_drivers && export XDG_RUNTIME_DIR=/run/user/0 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/winlux/session-bus && \
        ! /usr/bin/winlux-native-session >/run/winlux/native-session.log 2>&1; then
        /bin/busybox cat /run/winlux/native-session.log >&2
        # Une version tout juste installée qui n'ouvre pas le bureau est
        # remplacée par la précédente, puis la machine redémarre.
        /usr/bin/winlux-update --boot-failed >>/run/winlux/boot-update.log 2>&1 || true
        # Sinon un écran lisible dit quoi faire, au lieu d'un écran noir.
        failure_stop
    fi
    boot_mark session
    # Bureau ouvert et stable pendant une minute : la mise à jour est validée.
    # Avec un compte (#1283), c'est la session du compte qui doit tenir une
    # minute (boucle de session plus bas), pas seulement Xorg : une session
    # qui meurt toutes les 30 s validait la version cassée.
    if test -z "$desktop_user"; then
        (
            /bin/busybox sleep 60
            if /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; then
                /usr/bin/winlux-update --confirm-boot >>/run/winlux/boot-update.log 2>&1 || true
            fi
        ) &
    fi
    # Bureau à distance : relancé au démarrage s'il était activé.
    DISPLAY=:0 /usr/bin/winlux-remote-config ensure >/dev/null 2>&1 &
    # Dossiers partagés : serveur relancé s'il y a des partages actifs.
    /usr/bin/winlux-share ensure >/dev/null 2>&1 &
    # Tâches planifiées « à l'ouverture de session ».
    /usr/bin/winlux --tasks fire logon >>/run/winlux/tasks.log 2>&1 &
    # Relevé d'état en basse priorité : il ne prend jamais le pas sur le
    # bureau ni sur les applications, au démarrage comme après.
    status_nice=
    if test -x /usr/bin/nice; then status_nice='/usr/bin/nice -n 10'; fi
    # Session du compte : son bureau publie lui-même l'état et suit les écrans.
    if test -z "$desktop_user"; then
    # Relevé à l'ouverture, puis seulement à la demande d'une fenêtre qui
    # le lit (Paramètres, bureau PE) : un bureau immobile ne lance plus
    # rien toutes les 3 s (#3126). Fichiers dans /run (à root), jamais dans
    # /run/winlux collant où un compte pourrait poser un lien.
    (
        DISPLAY=:0 WINLUX_CONTROL_PERIODIC=1 $status_nice /usr/bin/winlux-control status 2>/dev/null || true
        : >/run/winlux-control-demande-servie 2>/dev/null || true
        while /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; do
            /bin/busybox sleep 3
            test /run/winlux-control-demande -nt /run/winlux-control-demande-servie || continue
            : >/run/winlux-control-demande-servie 2>/dev/null || true
            DISPLAY=:0 WINLUX_CONTROL_PERIODIC=1 $status_nice /usr/bin/winlux-control status 2>/dev/null || true
        done
    ) &
    # Écrans : branchement à chaud, capot et taille de la fenêtre VM (QEMU
    # annonce un nouveau mode préféré) sont suivis par le runtime.
    (
        while /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; do
            DISPLAY=:0 /usr/bin/winlux-display watch 2>>/run/winlux/display.log || true
            /bin/busybox sleep 1
        done
    ) &
    fi
    if /bin/busybox grep -qw 'winlux.debug=1' /proc/cmdline; then
        (
            while /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; do
                modes=$(DISPLAY=:0 /usr/bin/xrandr --current 2>/dev/null | /bin/busybox grep -E '[*+]' | /bin/busybox tr -s ' ' | /bin/busybox tr '\n' ';')
                if test "$modes" != "${last_modes:-}"; then echo "Winlux xrandr: $modes"; last_modes=$modes; fi
                /bin/busybox sleep 1
            done
        ) &
    fi
    if test -n "$desktop_user"; then
        user_uid=$(/bin/busybox awk -F: -v u="$desktop_user" '$1 == u { print $3; exit }' /etc/passwd)
        user_gid=$(/bin/busybox awk -F: -v u="$desktop_user" '$1 == u { print $4; exit }' /etc/passwd)
        user_home=$(/bin/busybox awk -F: -v u="$desktop_user" '$1 == u { print $6; exit }' /etc/passwd)
        test -n "$user_home" || user_home=/home/$desktop_user
        /bin/busybox mkdir -p "/run/user/$user_uid" "/run/winlux/session-$desktop_user" "$user_home"
        /bin/busybox chown "$user_uid:$user_gid" "/run/user/$user_uid" "/run/winlux/session-$desktop_user"
        /bin/busybox chmod 700 "/run/user/$user_uid"
        DISPLAY=:0 /usr/bin/xhost "+si:localuser:$desktop_user" >/dev/null 2>&1 || true
        # Bureau ouvert sur :0 : arrêt et changement d'utilisateur le connaissent.
        DISPLAY=:0 /usr/bin/winlux-sessions register "$desktop_user" >/dev/null 2>&1 || true
        lock_at_start=0
        test "$desktop_autologin" = 1 || lock_at_start=1
        quick_exits=0
        # Version à l'essai (mise à jour A/B ou APT pas encore validée) : une
        # session qui ne tient pas une minute compte comme un échec (#1283).
        # Un noyau à l'essai posé seul (#1478) se valide de la même façon.
        update_trial=0
        if test -e /var/lib/winlux/update-trial || /bin/busybox grep -qx 'state=trial' /.winlux-ab/state 2>/dev/null \
                || /bin/busybox grep -q '^wlx_try_set=-' /boot/grub/winlux-kernel.env 2>/dev/null; then
            update_trial=1
        fi
        session_limits=
        test -x /usr/bin/prlimit && session_limits='/usr/bin/prlimit --rtprio=20 --nice=31'
        while /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; do
            session_started=$(/bin/busybox date +%s)
            logged_off=0
            # setsid : la session a son groupe de processus, arrêté d'un bloc.
            # prlimit : priorité temps réel (20) et nice jusqu'à -11 pour
            # PipeWire, sans RTKit (pas de systemd) : le son ne grésille plus
            # sous charge et « RTKit error » ne remplit plus les journaux.
            setsid /usr/bin/env -u DBUS_SESSION_BUS_ADDRESS -u XDG_RUNTIME_DIR -u MAIL -u XAUTHORITY \
                HOME="$user_home" USER="$desktop_user" LOGNAME="$desktop_user" SHELL=/bin/bash \
                XDG_RUNTIME_DIR="/run/user/$user_uid" WINLUX_SESSION_USER="$desktop_user" \
                WINLUX_PRIMARY_SESSION=1 WINLUX_LOCK_AT_START="$lock_at_start" \
                WINLUX_SESSION_LOGS="/run/winlux/session-$desktop_user" \
                $session_limits \
                /usr/bin/setpriv --reuid="$user_uid" --regid="$user_gid" --init-groups \
                /usr/bin/winlux-user-session >>"/run/winlux/session-$desktop_user.log" 2>&1 &
            session_pid=$!
            lock_at_start=0
            # Siège (#230) : clavier, souris et manettes au seul compte à
            # l'écran, retirés quand sa session se ferme ou passe derrière.
            seat_vt=
            echo "WINLUX_DESKTOP_READY user=$desktop_user pid=$session_pid"
            if ! test -e /run/winlux/boot-recorded; then
                boot_mark desktop
                /usr/bin/winlux --boot-time record 2>/dev/null || true
                echo "WINLUX_BOOT_PHASES=$(/usr/bin/winlux --boot-time | /bin/busybox sed -n 's/^boot_phases=//p')"
            fi
            # Un tour par seconde, en commandes internes du shell (kill, test) :
            # pour un bureau immobile il ne reste qu'un processus, le sleep, qui fait
            # aussi récolter les orphelins par l'init. run_request (propriétaire du
            # fichier vérifié) n'est appelé que si une demande existe.
            while kill -0 "$session_pid" 2>/dev/null; do
                request=; test -f /run/winlux/session-action && request=$(run_request session-action "$user_uid")
                update=; test -f /run/winlux/update-action && update=$(run_request update-action)
                # « Se déconnecter » (#1564) : la session se ferme, applications
                # comprises, et la suivante s'ouvre sur l'écran de connexion.
                if test "$request" = logoff-session; then
                    /bin/busybox rm -f /run/winlux/session-action
                    lock_at_start=1
                    logged_off=1
                    /bin/busybox kill -TERM "-$session_pid" 2>/dev/null || /bin/busybox kill "$session_pid" 2>/dev/null || true
                    /bin/busybox sleep 2
                    /bin/busybox kill -KILL "-$session_pid" 2>/dev/null || true
                    break
                fi
                if test "$request" = restart-session && ! /usr/bin/winlux-update --busy; then
                    /bin/busybox rm -f /run/winlux/session-action
                    if test "$update" = restart-session; then /bin/busybox rm -f /run/winlux/update-action; fi
                    /bin/busybox kill -TERM "-$session_pid" 2>/dev/null || /bin/busybox kill "$session_pid" 2>/dev/null || true
                    /bin/busybox sleep 2
                    /bin/busybox kill -KILL "-$session_pid" 2>/dev/null || true
                    break
                fi
                if test "$update_trial" = 1 && test $(( $(/bin/busybox date +%s) - session_started )) -ge 60; then
                    update_trial=0
                    (/usr/bin/winlux-update --confirm-boot >>/run/winlux/boot-update.log 2>&1 || true) &
                fi
                # Changement de terminal (autre compte, Ctrl+Alt+Fn) : le siège
                # suit la session au premier plan.
                # Lu par read, commande interne : pas de cat à chaque tour (#3312).
                active_vt=; read -r active_vt </sys/class/tty/tty0/active 2>/dev/null || :
                if test "$active_vt" != "$seat_vt"; then
                    seat_vt=$active_vt
                    DISPLAY=:0 /usr/bin/winlux-sessions list >/dev/null 2>&1 || true
                fi
                # Micro ou webcam reçus après coup par un compte en arrière-plan
                # (descripteur en transit pendant le changement, #336) :
                # contrôle toutes les 3 secondes.
                seat_tick=$(( ${seat_tick:-0} + 1 ))
                if test $((seat_tick % 3)) = 0 && test -x /usr/bin/winlux-seat; then
                    /usr/bin/winlux-seat watch >/dev/null 2>&1 || true
                fi
                /bin/busybox sleep 1
            done
            wait "$session_pid" 2>/dev/null || true
            test -x /usr/bin/winlux-seat && /usr/bin/winlux-seat revoke >/dev/null 2>&1 || true
            # Un bureau qui ne tient pas : après trois échecs rapides, une
            # version tout juste installée est remplacée par la précédente.
            # Une déconnexion demandée n'est pas un échec (#1564).
            if test "$logged_off" = 1; then
                quick_exits=0
            elif test $(( $(/bin/busybox date +%s) - session_started )) -lt 20 || \
                { test "$update_trial" = 1 && test $(( $(/bin/busybox date +%s) - session_started )) -lt 60; }; then
                quick_exits=$((quick_exits + 1))
                if test "$quick_exits" -ge 3; then
                    /bin/busybox tail -n 40 "/run/winlux/session-$desktop_user.log" >&2
                    session_failed
                fi
            else
                quick_exits=0
            fi
            /bin/busybox sleep 1
        done
        # Affichage perdu pendant la session (#3148) : pas de console root.
        display_unavailable
    fi
    while /bin/busybox kill -0 "$xorg_pid" 2>/dev/null; do
        taskbar_align=$(/bin/busybox sed -n 's/^TASKBAR_ALIGN=//p' /etc/winlux/preferences.conf 2>/dev/null)
        desktop_theme=$(/bin/busybox sed -n 's/^THEME=//p' /etc/winlux/preferences.conf 2>/dev/null)
        # Échelle du bureau : la plus grande demandée parmi les écrans
        # allumés (densité réelle ou réglage par écran), les autres écrans
        # sont réduits par RandR.
        ui_scale=$(DISPLAY=:0 /usr/bin/winlux-display session-scale 2>/dev/null)
        case "$ui_scale" in 1|1.25|1.5|1.75|2|2.5|3) ;; *) ui_scale=1 ;; esac
        input_diag=
        if /bin/busybox grep -qw 'winlux.debug=1' /proc/cmdline; then input_diag=1; fi
        tray_battery=0
        tray_battery_present=0
        for capacity in /sys/class/power_supply/*/capacity; do
            # Batterie de la machine, quel que soit son nom ; pas celle d'une souris (scope Device).
            test "$(/bin/busybox cat "${capacity%/capacity}/type" 2>/dev/null)" = Battery || continue
            test "$(/bin/busybox cat "${capacity%/capacity}/scope" 2>/dev/null)" = Device && continue
            if test -r "$capacity"; then tray_battery=$(/bin/busybox cat "$capacity"); tray_battery_present=1; break; fi
        done
        tray_network=0
        for state in /sys/class/net/*/operstate; do
            if test -r "$state" && test "$(/bin/busybox cat "$state")" = up; then tray_network=1; break; fi
        done
        export WINLUX_UI_SCALE="$ui_scale" WINLUX_THEME="$desktop_theme"
        # Bureau de Winlux (#799).
        /usr/bin/winlux-desktop-shell >/run/winlux/desktop.log 2>&1 &
        desktop_pid=$!
        # Bureau relancé (plantage, redémarrage de session) : picom gardait
        # alors toutes les fenêtres noires ; une remise à zéro les repeint.
        if test -n "${desktop_started:-}"; then (/bin/busybox sleep 2; /bin/busybox killall -USR1 picom 2>/dev/null) & fi
        desktop_started=1
        # Clavier et pavé tactile appliqués pendant que le bureau se dessine
        # (le pavé seul prenait plusieurs secondes avant le fond d'écran).
        keyboard_layout=$(/bin/busybox sed -n 's/^XKB_LAYOUT=//p' /etc/winlux/input.conf 2>/dev/null)
        case "$keyboard_layout" in fr|us|de|es|gb|it|pt|be|br|ch|ca) DISPLAY=:0 /usr/bin/setxkbmap "$keyboard_layout" >/dev/null 2>&1 & ;; esac
        # Pavé tactile : toucher-clic, deux doigts, défilement naturel, vitesse.
        DISPLAY=:0 /usr/bin/winlux-touchpad apply >/dev/null 2>&1 &
        echo "WINLUX_DESKTOP_READY pid=$desktop_pid"
        if ! test -e /run/winlux/boot-recorded; then
            boot_mark desktop
            /usr/bin/winlux --boot-time record 2>/dev/null || true
            echo "WINLUX_BOOT_PHASES=$(/usr/bin/winlux --boot-time | /bin/busybox sed -n 's/^boot_phases=//p')"
        fi
        # Un tour par seconde, en commandes internes du shell (kill, test) :
        # pour un bureau immobile il ne reste qu'un processus, le sleep, qui fait
        # aussi récolter les orphelins par l'init. run_request (propriétaire du
        # fichier vérifié) n'est appelé que si une demande existe.
        while kill -0 "$desktop_pid" 2>/dev/null; do
            request=; test -f /run/winlux/session-action && request=$(run_request session-action)
            update=; test -f /run/winlux/update-action && update=$(run_request update-action)
            if test "$request" = restart-session && ! /usr/bin/winlux-update --busy; then
                /bin/busybox rm -f /run/winlux/session-action
                if test "$update" = restart-session; then /bin/busybox rm -f /run/winlux/update-action; fi
                /bin/busybox kill "$desktop_pid" 2>/dev/null || true
                break
            fi
            /bin/busybox sleep 1
        done
        wait "$desktop_pid" 2>/dev/null || true
        /bin/busybox sleep 1
    done
    failure_stop
fi

echo "Winlux live test: headless PE suite"
WINLUX_BIN=/usr/bin/winlux \
WINLUX_TESTDIR=/opt/winlux/tests \
    /bin/sh /opt/winlux/scripts/test-runtime.sh
sequential_status=$?
echo "WINLUX_LIVE_SEQUENTIAL_EXIT=$sequential_status"

echo "Winlux live test: parallel PE suite"
# QEMU sans accélération (TCG, 2 vCPU) : dix exécutables à la fois
# dépassent les 30 s prévus pour une machine réelle.
WINLUX_BIN=/usr/bin/winlux \
WINLUX_TESTDIR=/opt/winlux/tests \
WINLUX_TEST_TIMEOUT=120 \
    /bin/sh /opt/winlux/scripts/test-runtime-parallel.sh
parallel_status=$?
echo "WINLUX_LIVE_PARALLEL_EXIT=$parallel_status"

echo "Winlux live test: Xvfb GUI rendering"
/usr/bin/Xvfb :99 -ac -screen 0 1920x1080x24 -nolisten tcp \
    -fp /usr/share/fonts/X11/misc,built-ins >/tmp/xvfb.log 2>&1 &
xvfb_pid=$!
/bin/busybox sleep 1
x11_status=1
terminal_status=1
if /bin/busybox kill -0 "$xvfb_pid" 2>/dev/null; then
    DISPLAY=:99 /bin/sh /opt/winlux/scripts/test-terminal-guest.sh
    terminal_status=$?
    if test "$terminal_status" != 0; then /bin/busybox cat /tmp/winlux-terminal.log >&2; fi
    DISPLAY=:99 WINLUX_TEST=salut WINLUX_CAPTURE_TEST=1 WINLUX_DIB_TEST=1 \
        /usr/bin/winlux /opt/winlux/tests/gui_demo.exe
    x11_status=$?
else
    /bin/busybox cat /tmp/xvfb.log >&2
fi
/bin/busybox kill "$xvfb_pid" 2>/dev/null || true
echo "WINLUX_LIVE_X11_EXIT=$x11_status"

result=0
if [ "$sequential_status" -ne 0 ] || \
   [ "$parallel_status" -ne 0 ] || \
   [ "$x11_status" -ne 0 ] || [ "$terminal_status" -ne 0 ]; then
    result=1
fi
echo "WINLUX_LIVE_RESULT=$result"
/bin/busybox sync
/bin/busybox poweroff -f
while :; do /bin/busybox sleep 2; done
INIT
chmod 755 "$stage/init"
"$root/scripts/source-fingerprint.sh" >"$stage/usr/share/winlux/source-fingerprint"
if test "${WINLUX_LEGACY_BASE:-0}" != 1; then
    # Notices, licence GPL et licences des bibliothèques Rust dans le paquet
    # winlux-desktop (#33) ; échoue si NOTICES oublie une bibliothèque.
    python3 "$root/scripts/stage-notices.py" "$stage"
    python3 "$root/scripts/stage-apt-root.py" "$stage" "$apt_base" --package "$root/build/winlux-desktop.deb"
    # Nom et logos Winlux à la place de ceux d'Ubuntu (politique de Canonical).
    sh "$root/scripts/winlux-brand-image.sh" "$stage"
    # Offre de sources GPL : liste exacte des paquets sources de l'image,
    # dans l'image et à côté de l'ISO (publiée avec chaque version).
    mkdir -p "$stage/usr/share/doc/winlux"
    python3 "$root/scripts/list-gpl-sources.py" "$stage" "$stage/usr/share/doc/winlux/sources-gpl.tsv"
    test -s "$stage/usr/share/doc/winlux/sources-gpl.tsv" || { echo 'sources-gpl.tsv vide' >&2; exit 1; }
    cp "$stage/usr/share/doc/winlux/sources-gpl.tsv" "$root/build/sources-gpl.tsv"
fi
# Aucun logiciel d'éditeur tiers non redistribuable dans l'image publiée.
sh "$root/scripts/check-image-redistributable.sh" "$stage"
# Pilotes et firmwares essentiels des PC réels dans l'image finale : la
# construction échoue si l'un d'eux disparaît (scripts/hardware-essentials.list).
python3 "$root/scripts/check-image-hardware.py" "$stage" "$kernel_release"
# Samba et wsdd ne démarrent jamais seuls : winlux-share lance smbd et wsdd
# uniquement quand l'utilisateur partage un dossier (pas de nmbd ni d'AD DC).
for unit in smbd nmbd samba samba-ad-dc wsdd; do
    rm -f "$stage/etc/winlux/services-enabled/$unit.service"
    if test -e "$stage/usr/lib/systemd/system/$unit.service" || test -e "$stage/lib/systemd/system/$unit.service"; then
        mkdir -p "$stage/etc/systemd/system"
        ln -sfn /dev/null "$stage/etc/systemd/system/$unit.service"
    fi
done

# policy-rc.d (« exit 101 ») ne sert qu'à la construction (prepare-apt-base) :
# laissé dans l'image, il empêchait tout service d'un paquet installé plus
# tard (Boutique, pilotes) de démarrer. L'installateur pose le sien le temps
# de son chroot et le retire.
if test -f "$stage/usr/sbin/policy-rc.d" && test "$(cat "$stage/usr/sbin/policy-rc.d")" = "$(printf '#!/bin/sh\nexit 101')"; then
    rm -f "$stage/usr/sbin/policy-rc.d"
fi
# Le résolveur de QEMU (10.0.2.3) ne sert qu'à la VM de prepare-apt-base :
# figé dans l'image, il était faux sur tout vrai réseau (#214).
if grep -qs '10\.0\.2\.3' "$stage/etc/resolv.conf"; then
    echo "resolv.conf de l'image figé sur le résolveur de QEMU : refaites la base APT." >&2
    exit 1
fi
mkdir -p "$iso_root/boot/grub"
cp -L "$kernel" "$iso_root/boot/vmlinuz"
sh "$root/scripts/build-live-root.sh" "$stage" "$iso_root" "$kernel_release"
# Thème GRUB Winlux (logo Prisme) ; repli texte si la police manque.
sh "$root/scripts/winlux-grub-theme.sh" install "$root/assets/brand/grub" "$iso_root/boot/grub/themes/winlux"
cat >"$iso_root/boot/grub/grub.cfg" <<'GRUB'
set default=1
# UEFI 32 bits (mode mixte) : no5lvl, pagination à 4 niveaux. Avec LA57, le noyau
# 64 bits plante dans les services UEFI ; sans eux, aucune entrée de démarrage (#2747).
set winlux_efi_args=
if [ "${grub_platform}-${grub_cpu}" = "efi-i386" ]; then
    set winlux_efi_args=no5lvl
    # mem=4G : en mode mixte, le noyau 7.0 passe au micrologiciel 32 bits des
    # adresses tronquées à 32 bits ; avec de la mémoire au-delà de 4 Gio, les
    # variables UEFI échouent (INVALID_PARAMETER) et l'installateur ne crée pas
    # l'entrée de démarrage. Sur la clé seulement : le système installé garde
    # toute sa mémoire, son entrée étant déjà créée (Forgejo #90). Sans RAM au-delà
    # de 4 Gio, le noyau ne peut pas non plus y être placé au hasard (panique, #673).
    set winlux_efi_args="$winlux_efi_args mem=4G"
    # Pilote vidéo GRUB obligatoire même en menu texte : sans lui, « no suitable
    # video mode found / Booting in blind mode » et le noyau n’a aucun écran (#1852).
    insmod efi_gop
    # Pas d'efi_uga : le paquet grub-efi-ia32-bin d'Ubuntu ne le fournit plus (#2957).
    set gfxpayload=keep
fi
# 5 s : le temps de lire le menu et d'appuyer sur une flèche sur un vrai PC.
set timeout=5
set timeout_style=menu
set winlux_term=console
# UEFI 32 bits : le terminal graphique de GRUB fait planter le noyau 64 bits
# au démarrage (mode mixte, vérifié sous QEMU) ; menu en texte.
if [ "${grub_platform}-${grub_cpu}" = "efi-i386" ]; then
    set winlux_term=console
elif loadfont /boot/grub/themes/winlux/unicode.pf2; then
    insmod all_video
    insmod gfxterm
    insmod png
    set gfxmode=auto
    if terminal_output gfxterm; then
        set theme=/boot/grub/themes/winlux/theme.txt
        set winlux_term=gfxterm
    fi
fi
# Terminal série seulement dans une machine virtuelle (QEMU/KVM, où les tests
# lisent et pilotent le menu par le port série). Sur un vrai PC, un port série
# sans rien au bout, ou celui que l'UEFI expose, ralentit la lecture du
# clavier : les flèches ne déplaçaient plus la sélection sur un portable.
set winlux_vendor=
smbios --type 1 --get-string 4 --set winlux_vendor
if [ "$winlux_vendor" = "QEMU" ]; then
    if serial --unit=0 --speed=115200; then
        terminal_input serial console
        terminal_output serial $winlux_term
    fi
fi
# Installation Winlux sur un disque : cherchée une fois, avant le menu. Une
# recherche ratée à l'intérieur d'une entrée fait attendre GRUB 10 s sur
# « Press any key to continue » à chaque démarrage live.
set winlux_root=
search --no-floppy --label WINLUX_ROOT --set=winlux_root
menuentry "Winlux diagnostic (headless + Xvfb)" --hotkey=d {
    # Diagnostic de #3199 (panique rare en UEFI 32 bits) : carte mémoire EFI et
    # journal du noyau complets, sur cette seule entrée, celle que la CI démarre.
    # À retirer d'un bloc une fois le diagnostic fini.
    linux /boot/vmlinuz console=ttyS0,115200n8 rootfstype=ramfs rdinit=/init panic=1 loglevel=7 efi=debug $winlux_efi_args
    initrd /boot/winlux-initramfs.cpio.gz
}
function winlux_live {
    linux /boot/vmlinuz console=tty1 console=ttyS0,115200n8 rootfstype=ramfs rdinit=/init panic=1 quiet loglevel=3 vt.global_cursor_default=0 winlux.interactive=1 $winlux_efi_args
    initrd /boot/winlux-initramfs.cpio.gz
}
# La clé démarre toujours SON live : « Winlux Desktop » ne regarde jamais les
# disques. Avant la v0.2.18, il chargeait le noyau et la racine d'un Winlux
# déjà installé (étiquette WINLUX_ROOT) : impossible alors de réparer ou de
# réinstaller depuis la clé une machine où Winlux était installé.
menuentry "Winlux Desktop" {
    winlux_live
}
menuentry "Installer Winlux sur le disque" --hotkey=i {
    winlux_live
}
# Système déjà installé sur ce PC : entrée à part, jamais par défaut.
if test -n "$winlux_root" -a -f "($winlux_root)/boot/vmlinuz"; then
    menuentry "Démarrer le Winlux installé sur ce PC" --hotkey=h {
        if test -f "($winlux_root)/boot/winlux-split-root"; then
            linux "($winlux_root)/boot/vmlinuz" root=LABEL=WINLUX_ROOT rw rootfstype=ext4 init=/init console=tty1 console=ttyS0,115200n8 panic=1 quiet loglevel=3 vt.global_cursor_default=0 winlux.interactive=1 $winlux_efi_args
            initrd "($winlux_root)/boot/winlux-initramfs.cpio.gz"
        else
            linux "($winlux_root)/boot/vmlinuz" root=LABEL=WINLUX_ROOT rw rootfstype=ext4 init=/init console=tty1 console=ttyS0,115200n8 panic=1 quiet loglevel=3 vt.global_cursor_default=0 winlux.interactive=1 $winlux_efi_args
        fi
    }
fi
menuentry "Winlux Recovery (secours)" --hotkey=r {
    if search --no-floppy --label WINLUX_ROOT --set=winlux_root; then
        if test -f "($winlux_root)/boot/winlux-split-root"; then
            linux "($winlux_root)/boot/vmlinuz" root=LABEL=WINLUX_ROOT rw rootfstype=ext4 init=/init console=tty1 console=ttyS0,115200n8 panic=1 loglevel=3 winlux.recovery=1 $winlux_efi_args
            initrd "($winlux_root)/boot/winlux-initramfs.cpio.gz"
        else
            linux /boot/vmlinuz root=LABEL=WINLUX_ROOT rw rootfstype=ext4 console=tty1 console=ttyS0,115200n8 panic=1 loglevel=3 winlux.recovery=1 $winlux_efi_args
            initrd /boot/winlux-initramfs.cpio.gz
        fi
    else
        echo "Aucune installation Winlux (WINLUX_ROOT) trouvée sur les disques."
        echo "Le mode récupération répare un système installé."
        sleep 6
    fi
}
menuentry "Vérifier l'intégrité du média puis démarrer" --hotkey=v {
    linux /boot/vmlinuz console=tty1 console=ttyS0,115200n8 rootfstype=ramfs rdinit=/init panic=1 loglevel=3 vt.global_cursor_default=0 winlux.check-iso=1 winlux.interactive=1 $winlux_efi_args
    initrd /boot/winlux-initramfs.cpio.gz
}
menuentry "Winlux persistent network diagnostic" --hotkey=s {
    search --no-floppy --label WINLUX_ROOT --set=winlux_root
    if test -f "($winlux_root)/boot/winlux-split-root"; then
        linux "($winlux_root)/boot/vmlinuz" root=LABEL=WINLUX_ROOT rw rootfstype=ext4 init=/init console=ttyS0,115200n8 panic=1 loglevel=3 winlux.smoke=1 $winlux_efi_args
        initrd "($winlux_root)/boot/winlux-initramfs.cpio.gz"
    else
        linux "($winlux_root)/boot/vmlinuz" root=/dev/vda rw rootfstype=ext4 init=/init console=ttyS0,115200n8 panic=1 loglevel=3 winlux.smoke=1 $winlux_efi_args
    fi
}
GRUB
grub-script-check "$iso_root/boot/grub/grub.cfg"
# Garde-fou : les entrées live de la clé ne doivent jamais résoudre sur un
# disque installé (étiquette WINLUX_ROOT), sinon la clé ne sert plus à réparer.
for entry in "Winlux Desktop" "Installer Winlux sur le disque"; do
    if awk -v title="menuentry \"$entry\"" 'index($0, title) == 1 { inside = 1 }
        inside && /winlux_root|WINLUX_ROOT/ { bad = 1 }
        inside && /^}/ { inside = 0 }
        END { exit !bad }' "$iso_root/boot/grub/grub.cfg"; then
        echo "grub.cfg : l'entrée « $entry » peut démarrer un disque installé" >&2
        exit 1
    fi
done

# Answer file for unattended installs, if supplied: the installer finds it at the medium root.
if test -n "${WINLUX_AUTOINSTALL:-}"; then
    case "$WINLUX_AUTOINSTALL" in *.json) answer=winlux-autoinstall.json ;; *) answer=winlux-autoinstall.yaml ;; esac
    cp "$WINLUX_AUTOINSTALL" "$iso_root/$answer"
fi

secureboot=${WINLUX_SECUREBOOT:-0}
if test "$secureboot" = 1; then
    sh "$root/scripts/winlux-secureboot.sh" prepare-iso "$iso_root" "Winlux $(cat "$stage/usr/share/winlux/version")"
fi

# Per-file manifest checked at boot by the "Vérifier l'intégrité" entry.
(cd "$iso_root" && find . -type f ! -name winlux.sha256 ! -path './boot/grub/efi.img' -print | sed 's|^\./||' | LC_ALL=C sort | xargs -d '\n' sha256sum) >"$work/winlux.sha256"
mv "$work/winlux.sha256" "$iso_root/winlux.sha256"

mkdir -p "$(dirname -- "$out")"
if test "$secureboot" = 1; then
    sh "$root/scripts/winlux-secureboot.sh" make-iso "$iso_root" "$out"
else
    grub-mkrescue -o "$out" "$iso_root"
fi
sh "$root/scripts/check-iso-boot-paths.sh" "$out"
sha256sum "$out" >"$out.sha256"
echo "ISO live créée : $out"
echo "Somme SHA-256 : $out.sha256"
