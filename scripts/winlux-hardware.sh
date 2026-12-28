#!/bin/sh
# Détection et configuration automatique du matériel au démarrage.
# Appelé par init après le montage des systèmes de fichiers virtuels.
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH

WINLUX_HW_LOG=${WINLUX_HW_LOG:-/run/winlux/hardware.log}
mkdir -p "$(dirname "$WINLUX_HW_LOG")" /run/winlux/hw

# Horodatage = secondes depuis l'allumage, lu sans lancer de processus
# (un `date` par ligne coûtait cher au démarrage).
log() {
    read -r log_uptime log_idle </proc/uptime 2>/dev/null || log_uptime=?
    printf '[%ss] %s\n' "$log_uptime" "$*" >>"$WINLUX_HW_LOG"
}
# Lecture d'un petit fichier (sysfs, /run/winlux/hw) sans lancer `cat` :
# hw_read FICHIER [DÉFAUT] ; résultat dans $hw_value.
hw_read() {
    hw_value=
    { read -r hw_value <"$1"; } 2>/dev/null || true
    test -n "$hw_value" || hw_value=${2:-}
}
# Le winlux-prime-run livré avec Winlux choisit le GPU via le runtime
# (adresse PCI exacte, NVIDIA ou Mesa) : ne pas le remplacer.
prime_run_is_runtime() { grep -q -- "--gpu-env" /usr/bin/winlux-prime-run 2>/dev/null; }
log "Début de la détection matérielle"

# --- Chargement des modules de base ---
load_module() {
    modprobe "$1" 2>/dev/null && log "Module chargé : $1" || true
}

# Pilotes du matériel réellement présent : l'init a déjà lancé udev
# (trigger + settle), qui charge chaque pilote d'après le modalias du
# périphérique. Ce passage rattrape seulement ce qu'udev aurait manqué, en un
# seul appel à modprobe. Auparavant, une soixantaine de pilotes (Wi-Fi,
# Ethernet, son, stockage…) étaient chargés à l'aveugle, puis udev rejouait
# tous les événements avec jusqu'à 10 s d'attente : c'était l'étape la plus
# longue du démarrage.
coldplug_modules() {
    find /sys/devices -name modalias -type f 2>/dev/null | xargs cat 2>/dev/null | sort -u >/run/winlux/hw/modaliases || true
    if test -s /run/winlux/hw/modaliases; then
        xargs modprobe -a -b -q </run/winlux/hw/modaliases 2>/dev/null || true
    fi
    log "Pilotes du matériel présent chargés ($(wc -l </run/winlux/hw/modaliases 2>/dev/null || echo 0) modalias)"
}

# --- Énumération PCI ---
enumerate_pci() {
    if command -v lspci >/dev/null 2>&1; then
        lspci -nn 2>/dev/null >/run/winlux/hw/lspci.txt || true
        log "Énumération PCI terminée (lspci)"
    elif test -d /sys/bus/pci/devices; then
        for dev in /sys/bus/pci/devices/*; do
            test -d "$dev" || continue
            vendor=$(cat "$dev/vendor" 2>/dev/null || echo "????")
            device=$(cat "$dev/device" 2>/dev/null || echo "????")
            class=$(cat "$dev/class" 2>/dev/null || echo "??????")
            printf '%s %s %s %s\n' "$(basename "$dev")" "$vendor" "$device" "$class"
        done >/run/winlux/hw/pci-devices.txt
        log "Énumération PCI terminée (sysfs)"
    fi
}

# --- Machine virtuelle ---
# Le nom de l'hyperviseur va dans /run/winlux/hw/virtual-machine (fichier
# absent sur un vrai PC). Les cartes graphiques émulées ne comptent pas comme
# GPU : le curseur logiciel et le rendu OpenGL logiciel restent actifs, au
# lieu d'un curseur matériel invisible ou décalé et d'un GL sans accélération.
detect_virtual_machine() {
    dmi=/sys/class/dmi/id
    identity=
    for field in sys_vendor product_name board_vendor; do
        hw_read "$dmi/$field"; identity="$identity$hw_value "
    done
    vm=
    case "$identity" in
        *QEMU*|*Bochs*|*KVM*) vm=qemu ;;
        *innotek*|*VirtualBox*) vm=virtualbox ;;
        *VMware*) vm=vmware ;;
        *Microsoft\ Corporation*Virtual\ Machine*) vm=hyperv ;;
        *Xen*) vm=xen ;;
        *Parallels*) vm=parallels ;;
    esac
    if test -z "$vm" && grep -qw hypervisor /proc/cpuinfo 2>/dev/null; then vm=other; fi
    rm -f /run/winlux/hw/virtual-machine
    if test -n "$vm"; then
        printf '%s\n' "$vm" >/run/winlux/hw/virtual-machine
        log "Machine virtuelle détectée : $vm"
    fi
}

# Adaptateurs d'affichage émulés : QEMU/Bochs, virtio, QXL, VMware SVGA,
# VirtualBox, Hyper-V ; Cirrus seulement s'il est dans une VM.
virtual_display() {
    case "$1" in
        0x1234|0x1af4|0x1b36|0x15ad|0x80ee|0x1414) return 0 ;;
        0x1013) test -s /run/winlux/hw/virtual-machine ;;
        *) return 1 ;;
    esac
}

# --- Détection GPU ---
detect_gpu() {
    gpu_count=0
    virtual_gpu_count=0
    has_nvidia=0
    has_amd=0
    has_intel=0
    nvidia_ids=""
    amd_ids=""
    intel_ids=""

    for dev in /sys/bus/pci/devices/*; do
        test -d "$dev" || continue
        hw_read "$dev/class" 0x000000; class=$hw_value
        case "$class" in
            0x030000|0x030200|0x038000)
                hw_read "$dev/vendor" 0x0000; vendor=$hw_value
                hw_read "$dev/device" 0x0000; device_id=$hw_value
                if virtual_display "$vendor"; then
                    virtual_gpu_count=$((virtual_gpu_count + 1))
                    log "Affichage virtuel détecté : $(basename "$dev") [$vendor:$device_id]"
                    continue
                fi
                gpu_count=$((gpu_count + 1))
                case "$vendor" in
                    0x10de)
                        has_nvidia=1
                        nvidia_ids="$nvidia_ids ${vendor}:${device_id}"
                        log "GPU NVIDIA détecté : $(basename "$dev") [$vendor:$device_id]"
                        ;;
                    0x1002)
                        has_amd=1
                        amd_ids="$amd_ids ${vendor}:${device_id}"
                        log "GPU AMD détecté : $(basename "$dev") [$vendor:$device_id]"
                        ;;
                    0x8086)
                        has_intel=1
                        intel_ids="$intel_ids ${vendor}:${device_id}"
                        log "GPU Intel détecté : $(basename "$dev") [$vendor:$device_id]"
                        ;;
                    *)
                        log "GPU inconnu détecté : $(basename "$dev") [$vendor:$device_id]"
                        ;;
                esac
                ;;
        esac
    done

    printf '%s\n' "$gpu_count" >/run/winlux/hw/gpu-count
    printf '%s\n' "$virtual_gpu_count" >/run/winlux/hw/virtual-gpu-count
    printf '%s\n' "$has_nvidia" >/run/winlux/hw/has-nvidia
    printf '%s\n' "$has_amd" >/run/winlux/hw/has-amd
    printf '%s\n' "$has_intel" >/run/winlux/hw/has-intel
    log "Total GPU détectés : $gpu_count (NVIDIA=$has_nvidia, AMD=$has_amd, Intel=$has_intel)"
}

# --- Configuration GPU ---
configure_gpu() {
    hw_read /run/winlux/hw/has-nvidia 0; has_nvidia=$hw_value
    hw_read /run/winlux/hw/has-amd 0; has_amd=$hw_value
    hw_read /run/winlux/hw/has-intel 0; has_intel=$hw_value
    hw_read /run/winlux/hw/gpu-count 0; gpu_count=$hw_value

    # NVIDIA : le pilote propriétaire (Paramètres > Matériel et pilotes) s'il
    # est installé pour ce noyau, sinon nouveau (libre). Les deux ne doivent
    # jamais être chargés ensemble.
    if test "$has_nvidia" = 1; then
        nvidia_module=
        if command -v modinfo >/dev/null 2>&1; then nvidia_module=$(modinfo -F filename nvidia 2>/dev/null || true); fi
        if test -z "$nvidia_module" && test -d /lib/modules/"$(uname -r)"/kernel/drivers/gpu/drm/nouveau; then
            load_module nouveau
            log "Driver nouveau chargé pour GPU NVIDIA"
        fi
        if test -n "$nvidia_module" || test -f /usr/bin/nvidia-smi || test -d /lib/modules/"$(uname -r)"/updates/dkms; then
            for m in nvidia nvidia_modeset nvidia_uvm nvidia_drm; do
                load_module "$m"
            done
            if test -c /dev/nvidiactl; then
                log "Driver NVIDIA propriétaire actif"
                printf 'nvidia\n' >/run/winlux/hw/nvidia-driver
            else
                log "Driver NVIDIA propriétaire absent, nouveau utilisé"
                printf 'nouveau\n' >/run/winlux/hw/nvidia-driver
            fi
        else
            printf 'nouveau\n' >/run/winlux/hw/nvidia-driver
        fi
    fi

    # AMD : amdgpu (moderne) puis radeon (ancien)
    if test "$has_amd" = 1; then
        load_module amdgpu
        if test -d /sys/module/amdgpu; then
            log "Driver amdgpu chargé pour GPU AMD"
            printf 'amdgpu\n' >/run/winlux/hw/amd-driver
        else
            load_module radeon
            log "Driver radeon chargé pour GPU AMD (ancien)"
            printf 'radeon\n' >/run/winlux/hw/amd-driver
        fi
    fi

    # Intel : i915
    if test "$has_intel" = 1; then
        load_module i915
        log "Driver i915 chargé pour GPU Intel"
        printf 'i915\n' >/run/winlux/hw/intel-driver
    fi

    # Fallback modesetting si aucun GPU dédié
    if test "$gpu_count" = 0; then
        log "Aucun GPU PCI détecté, mode logiciel (modesetting/swrast)"
        printf 'modesetting\n' >/run/winlux/hw/gpu-driver
    fi

    # Configuration multi-GPU / switchable graphics
    if test "$gpu_count" -gt 1; then
        configure_multi_gpu
    fi
}

# --- Multi-GPU (Optimus/PRIME, switchable) ---
configure_multi_gpu() {
    hw_read /run/winlux/hw/has-nvidia 0; has_nvidia=$hw_value
    hw_read /run/winlux/hw/has-intel 0; has_intel=$hw_value
    hw_read /run/winlux/hw/has-amd 0; has_amd=$hw_value
    hw_read /run/winlux/hw/gpu-count 0; gpu_count=$hw_value

    log "Configuration multi-GPU ($gpu_count GPU)"
    printf '%s\n' "$gpu_count" >/run/winlux/hw/multi-gpu

    # NVIDIA Optimus (Intel + NVIDIA laptop)
    if test "$has_nvidia" = 1 && test "$has_intel" = 1; then
        log "Configuration Optimus détectée (Intel + NVIDIA)"
        printf 'optimus\n' >/run/winlux/hw/gpu-mode

        # PRIME offload : Intel pour le bureau, NVIDIA à la demande
        if test -d /sys/module/nvidia_drm; then
            load_module nvidia_drm
            printf 'prime-offload\n' >/run/winlux/hw/prime-mode
            log "PRIME offload activé (nvidia_drm)"
        else
            printf 'prime-nouveau\n' >/run/winlux/hw/prime-mode
            log "PRIME via nouveau (pas de nvidia_drm)"
        fi

        # Créer le script d'offload GPU pour les applications, sauf si la
        # version Winlux (qui interroge le runtime) est déjà installée.
        mkdir -p /usr/bin
        if prime_run_is_runtime; then
            log "winlux-prime-run du runtime conservé"
        else
        cat >/usr/bin/winlux-prime-run <<'PRIME'
#!/bin/sh
# Lance une application sur le GPU dédié (PRIME offload).
export __NV_PRIME_RENDER_OFFLOAD=1
export __NV_PRIME_RENDER_OFFLOAD_PROVIDER=NVIDIA-G0
export __GLX_VENDOR_LIBRARY_NAME=nvidia
export __VK_LAYER_NV_optimus=NVIDIA_only
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/nvidia_icd.json
exec "$@"
PRIME
        chmod 755 /usr/bin/winlux-prime-run
        log "Script winlux-prime-run créé"
        fi
    fi

    # AMD switchable (Intel + AMD ou AMD + AMD)
    if test "$has_amd" = 1 && test "$has_intel" = 1; then
        log "Configuration switchable AMD détectée (Intel + AMD)"
        printf 'switchable-amd\n' >/run/winlux/hw/gpu-mode

        mkdir -p /usr/bin
        if prime_run_is_runtime; then
            log "winlux-prime-run du runtime conservé"
        else
        cat >/usr/bin/winlux-prime-run <<'PRIME'
#!/bin/sh
# Lance une application sur le GPU AMD dédié (DRI_PRIME).
export DRI_PRIME=1
exec "$@"
PRIME
        chmod 755 /usr/bin/winlux-prime-run
        log "Script winlux-prime-run créé (DRI_PRIME AMD)"
        fi
    fi

    # Multi-GPU identique (SLI/CrossFire style)
    if test "$has_nvidia" = 1 && test "$has_intel" = 0 && test "$has_amd" = 0; then
        nvidia_count=0
        for dev in /sys/bus/pci/devices/*; do
            test -d "$dev" || continue
            hw_read "$dev/vendor" 0x0000; vendor=$hw_value
            hw_read "$dev/class" 0x000000; class=$hw_value
            case "$class" in 0x030000|0x030200) test "$vendor" = "0x10de" && nvidia_count=$((nvidia_count + 1)) ;; esac
        done
        if test "$nvidia_count" -gt 1; then
            log "Multi-GPU NVIDIA détecté ($nvidia_count cartes)"
            printf 'multi-nvidia\n' >/run/winlux/hw/gpu-mode
        fi
    fi
    if test "$has_amd" = 1 && test "$has_intel" = 0 && test "$has_nvidia" = 0; then
        amd_count=0
        for dev in /sys/bus/pci/devices/*; do
            test -d "$dev" || continue
            hw_read "$dev/vendor" 0x0000; vendor=$hw_value
            hw_read "$dev/class" 0x000000; class=$hw_value
            case "$class" in 0x030000|0x030200) test "$vendor" = "0x1002" && amd_count=$((amd_count + 1)) ;; esac
        done
        if test "$amd_count" -gt 1; then
            log "Multi-GPU AMD détecté ($amd_count cartes)"
            printf 'multi-amd\n' >/run/winlux/hw/gpu-mode
        fi
    fi
}

# --- Génération de xorg.conf dynamique ---
generate_xorg_config() {
    hw_read /run/winlux/hw/has-nvidia 0; has_nvidia=$hw_value
    hw_read /run/winlux/hw/has-amd 0; has_amd=$hw_value
    hw_read /run/winlux/hw/has-intel 0; has_intel=$hw_value
    hw_read /run/winlux/hw/gpu-mode ''; gpu_mode=$hw_value
    hw_read /run/winlux/hw/nvidia-driver ''; nvidia_driver=$hw_value

    conf_dir=/usr/share/X11/xorg.conf.d
    mkdir -p "$conf_dir"

    # Supprimer l'ancien config modesetting statique (uniquement si on a un vrai GPU)
    hw_read /run/winlux/hw/gpu-count 0; gpu_count=$hw_value
    if test "$gpu_count" -gt 0; then
        rm -f "$conf_dir/20-winlux-display.conf"
    else
        # Affichage virtuel ou simple framebuffer : sans nœud de rendu
        # (/dev/dri/renderD*), il n'y a pas d'accélération 3D et Xorg créait
        # un contexte OpenGL logiciel (llvmpipe) pour finalement refuser
        # glamor, ce qui retardait l'écran à chaque démarrage. Avec un nœud de
        # rendu (virgl, VMware 3D), glamor reste tenté.
        accel=
        if ! ls /dev/dri/renderD* >/dev/null 2>&1; then
            accel='    Option "AccelMethod" "none"
'
            log "Affichage sans accélération 3D : glamor désactivé"
        fi
        display_conf="Section \"Device\"
    Identifier \"Winlux display\"
    Driver \"modesetting\"
    Option \"SWcursor\" \"on\"
${accel}EndSection"
        if ! printf '%s\n' "$display_conf" | cmp -s - "$conf_dir/20-winlux-display.conf"; then
            printf '%s\n' "$display_conf" >"$conf_dir/20-winlux-display.conf"
        fi
    fi

    # Configuration NVIDIA
    if test "$has_nvidia" = 1; then
        if test "$nvidia_driver" = "nvidia"; then
            cat >"$conf_dir/20-winlux-nvidia.conf" <<'EOF'
Section "Device"
    Identifier "Winlux NVIDIA"
    Driver "nvidia"
    Option "NoLogo" "true"
EndSection
EOF
            log "Xorg configuré avec driver nvidia"
        else
            cat >"$conf_dir/20-winlux-nouveau.conf" <<'EOF'
Section "Device"
    Identifier "Winlux Nouveau"
    Driver "modesetting"
EndSection
EOF
            log "Xorg configuré avec modesetting (nouveau)"
        fi
    fi

    # PRIME offload Xorg (Intel + NVIDIA)
    if test "$gpu_mode" = "optimus" && test "$nvidia_driver" = "nvidia"; then
        cat >"$conf_dir/21-winlux-prime.conf" <<'EOF'
Section "ServerLayout"
    Identifier "Winlux PRIME"
    Screen 0 "Intel"
    Option "AllowNVIDIAGPUScreens"
EndSection

Section "Device"
    Identifier "Intel GPU"
    Driver "modesetting"
    BusID "PCI:0:2:0"
EndSection

Section "Screen"
    Identifier "Intel"
    Device "Intel GPU"
EndSection

Section "Device"
    Identifier "NVIDIA GPU"
    Driver "nvidia"
EndSection
EOF
        log "Xorg PRIME offload configuré"
    fi

    # Configuration AMD
    if test "$has_amd" = 1 && test "$has_nvidia" = 0; then
        cat >"$conf_dir/20-winlux-amd.conf" <<'EOF'
Section "Device"
    Identifier "Winlux AMD"
    Driver "modesetting"
    Option "TearFree" "true"
EndSection
EOF
        log "Xorg configuré pour AMD (modesetting + TearFree)"
    fi

    # Configuration Intel seul
    if test "$has_intel" = 1 && test "$has_nvidia" = 0 && test "$has_amd" = 0; then
        cat >"$conf_dir/20-winlux-intel.conf" <<'EOF'
Section "Device"
    Identifier "Winlux Intel"
    Driver "modesetting"
    Option "TearFree" "true"
EndSection
EOF
        log "Xorg configuré pour Intel (modesetting + TearFree)"
    fi
}

# --- Détection CPU / multi-CPU ---
detect_cpu() {
    cpu_count=$(grep -c '^processor' /proc/cpuinfo 2>/dev/null || echo 1)
    physical_count=$(grep 'physical id' /proc/cpuinfo 2>/dev/null | sort -u | wc -l)
    test "$physical_count" -gt 0 || physical_count=1
    cores_per_socket=$(grep 'cpu cores' /proc/cpuinfo 2>/dev/null | head -1 | awk -F: '{gsub(/[[:space:]]/, "", $2); print $2}')
    test -n "$cores_per_socket" || cores_per_socket=1
    threads_per_core=$((cpu_count / (physical_count * cores_per_socket)))
    test "$threads_per_core" -gt 0 || threads_per_core=1

    printf '%s\n' "$cpu_count" >/run/winlux/hw/cpu-threads
    printf '%s\n' "$physical_count" >/run/winlux/hw/cpu-sockets
    printf '%s\n' "$cores_per_socket" >/run/winlux/hw/cpu-cores-per-socket

    log "CPU : $physical_count socket(s), $cores_per_socket coeur(s)/socket, $cpu_count thread(s) total"

    # NUMA
    if test -d /sys/devices/system/node; then
        numa_nodes=$(ls -d /sys/devices/system/node/node* 2>/dev/null | wc -l)
        printf '%s\n' "$numa_nodes" >/run/winlux/hw/numa-nodes
        log "NUMA : $numa_nodes noeud(s)"

        for node_dir in /sys/devices/system/node/node*; do
            test -d "$node_dir" || continue
            node_id=$(basename "$node_dir" | sed 's/node//')
            cpulist=$(cat "$node_dir/cpulist" 2>/dev/null || echo "?")
            meminfo=$(awk '/MemTotal/ {print $4 " " $5}' "$node_dir/meminfo" 2>/dev/null || echo "? kB")
            log "  Noeud $node_id : CPUs=$cpulist, Mémoire=$meminfo"
        done
    fi

    # Fonctionnalités CPU
    flags=$(grep -m1 '^flags' /proc/cpuinfo 2>/dev/null | cut -d: -f2)
    features=""
    for f in sse3 ssse3 sse4_1 sse4_2 avx avx2 avx512f aes rdrand; do
        case " $flags " in *" $f "*) features="$features $f" ;; esac
    done
    printf '%s\n' "$features" >/run/winlux/hw/cpu-features
    log "Fonctionnalités CPU :$features"
}

# --- Configuration multi-CPU / SMP ---
configure_smp() {
    physical_count=$(cat /run/winlux/hw/cpu-sockets 2>/dev/null || echo 1)
    cpu_count=$(cat /run/winlux/hw/cpu-threads 2>/dev/null || echo 1)

    if test "$physical_count" -gt 1; then
        log "Système multi-socket détecté ($physical_count sockets)"

        # Activer irqbalance si disponible
        if command -v irqbalance >/dev/null 2>&1; then
            irqbalance --oneshot 2>/dev/null || true
            irqbalance --daemon 2>/dev/null || true
            log "irqbalance démarré pour multi-CPU"
        fi

        # Configurer le scheduler pour multi-socket
        if test -f /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor; then
            for gov in /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor; do
                test -w "$gov" && echo performance >"$gov" 2>/dev/null || true
            done
            log "Governor CPU réglé sur performance (multi-socket)"
        fi
    fi

    # Toujours activer le scheduler bandwidth pour les systèmes SMP
    if test "$cpu_count" -gt 1; then
        if test -w /proc/sys/kernel/sched_autogroup_enabled; then
            echo 1 >/proc/sys/kernel/sched_autogroup_enabled
            log "Autogroup scheduler activé"
        fi
    fi
}

# --- Réseau : Wi-Fi ---
detect_wifi() {
    wifi_found=0
    for dev in /sys/class/net/*; do
        test -d "$dev/wireless" || test -d "$dev/phy80211" || continue
        wifi_found=1
        iface=$(basename "$dev")
        log "Interface Wi-Fi détectée : $iface"
    done

    # Une carte Wi-Fi PCI (classe 0x0280) dont l'interface n'est pas encore
    # créée (firmware en cours de chargement) : la laisser apparaître, 3 s au plus.
    wifi_pci=0
    if test "$wifi_found" = 0; then
        for dev in /sys/bus/pci/devices/*; do
            case "$(cat "$dev/class" 2>/dev/null)" in 0x0280*) wifi_pci=1; break ;; esac
        done
    fi
    if test "$wifi_pci" = 1; then
        for attempt in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
            for dev in /sys/class/net/*; do
                if test -d "$dev/wireless" || test -d "$dev/phy80211"; then break 2; fi
            done
            sleep 0.2
        done
    fi
    # Re-scanner après chargement des modules
    if test "$wifi_found" = 0; then
        for dev in /sys/class/net/*; do
            test -d "$dev/wireless" || test -d "$dev/phy80211" || continue
            wifi_found=1
            iface=$(basename "$dev")
            log "Interface Wi-Fi détectée après chargement modules : $iface"
        done
    fi

    printf '%s\n' "$wifi_found" >/run/winlux/hw/has-wifi
    if test "$wifi_found" = 1; then
        # Firmware : demander à udev de charger les firmwares manquants
        if command -v udevadm >/dev/null 2>&1; then
            udevadm trigger --subsystem-match=net --action=add 2>/dev/null || true
            udevadm settle --timeout=5 2>/dev/null || true
        fi
    fi
}

# --- Réseau : Ethernet ---
detect_ethernet() {
    log "Pilotes Ethernet : chargés par udev selon le matériel présent"
}

# --- Bluetooth ---
detect_bluetooth() {
    bt_found=0
    if test -d /sys/class/bluetooth && test -n "$(ls -A /sys/class/bluetooth/ 2>/dev/null)"; then
        bt_found=1
        for adapter in /sys/class/bluetooth/*; do
            log "Adaptateur Bluetooth détecté : $(basename "$adapter")"
        done
    fi
    if test "$bt_found" = 1; then
        # Protocoles réseau et série Bluetooth, utiles seulement avec un adaptateur.
        for m in bnep rfcomm; do load_module "$m"; done
    fi
    printf '%s\n' "$bt_found" >/run/winlux/hw/has-bluetooth
}

# --- Audio ---
detect_audio() {
    audio_found=0
    if test -d /proc/asound && test -n "$(ls /proc/asound/card* 2>/dev/null)"; then
        audio_found=1
        for card in /proc/asound/card*; do
            test -d "$card" || continue
            name=$(cat "$card/id" 2>/dev/null || echo "inconnu")
            log "Carte audio détectée : $name"
        done
    fi
    printf '%s\n' "$audio_found" >/run/winlux/hw/has-audio

    # PipeWire ou PulseAudio
    if command -v pipewire >/dev/null 2>&1; then
        printf 'pipewire\n' >/run/winlux/hw/audio-server
        log "Serveur audio : PipeWire"
    elif command -v pulseaudio >/dev/null 2>&1; then
        printf 'pulseaudio\n' >/run/winlux/hw/audio-server
        log "Serveur audio : PulseAudio"
    else
        printf 'alsa\n' >/run/winlux/hw/audio-server
        log "Serveur audio : ALSA direct"
    fi
}

# --- Périphériques d'entrée ---
# Écran tactile : le noyau pose INPUT_PROP_DIRECT (0x01, donc le bit de valeur 2
# de « properties » ; 0x00 est INPUT_PROP_POINTER, celui des pavés tactiles)
# sur tout périphérique qui pointe directement sur l'écran, avec des axes
# absolus ABS_X (bit 0) ou ABS_MT_POSITION_X (bit 53) dans « capabilities/abs ».
# Le nom (« silead_ts », « Goodix Capacitive TouchScreen »…) ne sert qu'en
# secours (#1935). is_touchscreen DOSSIER_DEVICE ; vrai si écran tactile.
is_touchscreen() {
    ts_props=$(cat "$1/properties" 2>/dev/null || echo 0)
    ts_abs=$(cat "$1/capabilities/abs" 2>/dev/null || echo 0)
    ts_props=${ts_props##* }
    ts_abs=${ts_abs##* }
    case "$ts_props$ts_abs" in *[!0-9a-fA-F]*|"") ts_props=0; ts_abs=0 ;; esac
    if test $(( (0x$ts_props >> 1) & 1 )) -eq 1 && test $(( (0x$ts_abs & 1) | ((0x$ts_abs >> 53) & 1) )) -eq 1; then
        return 0
    fi
    case "$(cat "$1/name" 2>/dev/null || echo "")" in
        *[Tt]ouch[Ss]creen*|*[Dd]igitizer*) return 0 ;;
    esac
    return 1
}

# Pavé tactile : INPUT_PROP_POINTER (bit 0 de « properties ») et
# BTN_TOOL_FINGER (touche 0x145 = 325, bit 5 du 6e mot de 64 bits en partant
# de la droite dans « capabilities/key »). Le nom ne sert qu'en secours, et
# jamais pour un écran tactile : un écran ELAN s'appelle « ELAN2514:00
# 04F3:2A1C », sans suffixe (#3485). is_touchpad DOSSIER_DEVICE.
is_touchpad() {
    is_touchscreen "$1" && return 1
    tp_props=$(cat "$1/properties" 2>/dev/null || echo 0)
    tp_props=${tp_props##* }
    tp_keys=$(cat "$1/capabilities/key" 2>/dev/null || echo 0)
    case "$tp_props$tp_keys" in *[!0-9a-fA-F\ ]*|"") tp_props=0; tp_keys=0 ;; esac
    # shellcheck disable=SC2086
    set -- $tp_keys
    tp_word=0
    if test $# -ge 6; then eval "tp_word=\${$(($# - 5))}"; fi
    if test $(( 0x$tp_props & 1 )) -eq 1 && test $(( (0x$tp_word >> 5) & 1 )) -eq 1; then
        return 0
    fi
    case "$(cat "$1/name" 2>/dev/null || echo "")" in
        *[Tt]ouchpad*|*[Tt]rackpad*|*[Cc]lickpad*|*Synaptics*|*Cypress*|*ALPS*) return 0 ;;
    esac
    return 1
}

detect_input() {
    # Touchpad (i2c_hid_acpi, hid_multitouch : chargés d'après le modalias)
    touchpad_found=0
    for dev in /sys/class/input/event*; do
        test -d "$dev/device" || continue
        if is_touchpad "$dev/device"; then
            touchpad_found=1
            log "Touchpad détecté : $(cat "$dev/device/name" 2>/dev/null || echo "?")"
        fi
    done
    printf '%s\n' "$touchpad_found" >/run/winlux/hw/has-touchpad

    # Écran tactile
    touch_found=0
    for dev in /sys/class/input/event*; do
        test -d "$dev/device" || continue
        if is_touchscreen "$dev/device"; then
            touch_found=1
            log "Écran tactile détecté : $(cat "$dev/device/name" 2>/dev/null || echo "?")"
        fi
    done
    printf '%s\n' "$touch_found" >/run/winlux/hw/has-touchscreen
}

# --- Webcam ---
detect_webcam() {
    webcam_found=0
    for dev in /sys/class/video4linux/video*; do
        test -d "$dev" || continue
        name=$(cat "$dev/name" 2>/dev/null || echo "")
        case "$name" in ""|*[Mm]etadata*) continue ;; esac
        webcam_found=1
        log "Webcam détectée : $name"
    done
    printf '%s\n' "$webcam_found" >/run/winlux/hw/has-webcam
}

# --- Lecteur d'empreintes ---
detect_fingerprint() {
    fp_found=0
    if command -v fprintd-list >/dev/null 2>&1; then
        fp_found=1
        log "Service d'empreintes digitales disponible (fprintd)"
    fi
    # Vérifier les périphériques USB connus
    for dev in /sys/bus/usb/devices/*/idVendor; do
        test -r "$dev" || continue
        vendor=$(cat "$dev")
        case "$vendor" in
            138a|06cb|04f3|1c7a|27c6|2808)
                fp_found=1
                log "Lecteur d'empreintes USB détecté (vendor=$vendor)"
                ;;
        esac
    done
    printf '%s\n' "$fp_found" >/run/winlux/hw/has-fingerprint
}

# --- Batterie et alimentation ---
detect_power() {
    battery_found=0
    for bat in /sys/class/power_supply/*; do
        test -d "$bat" || continue
        # Toute batterie de la machine, quel que soit son nom (BAT0, CMB0,
        # axp288_fuel_gauge…), mais pas celle d'une souris ou d'une manette (scope Device).
        test "$(cat "$bat/type" 2>/dev/null)" = Battery || continue
        test "$(cat "$bat/scope" 2>/dev/null)" = Device && continue
        battery_found=1
        status=$(cat "$bat/status" 2>/dev/null || echo "inconnu")
        capacity=$(cat "$bat/capacity" 2>/dev/null || echo "?")
        log "Batterie détectée : $(basename "$bat"), état=$status, capacité=${capacity}%"
    done
    printf '%s\n' "$battery_found" >/run/winlux/hw/has-battery

    # Gestion thermique
    if test -d /sys/class/thermal; then
        for zone in /sys/class/thermal/thermal_zone*; do
            test -d "$zone" || continue
            type=$(cat "$zone/type" 2>/dev/null || echo "inconnu")
            temp=$(cat "$zone/temp" 2>/dev/null || echo 0)
            temp_c=$((temp / 1000))
            log "Zone thermique : $type = ${temp_c}°C"
        done
    fi
}

# --- Stockage ---
detect_storage() {
    for disk in /sys/block/sd* /sys/block/nvme* /sys/block/mmcblk*; do
        test -d "$disk" || continue
        name=$(basename "$disk")
        model=$(cat "$disk/device/model" 2>/dev/null | tr -d '[:space:]' || echo "inconnu")
        size_sectors=$(cat "$disk/size" 2>/dev/null || echo 0)
        size_gb=$((size_sectors * 512 / 1073741824))
        rotational=$(cat "$disk/queue/rotational" 2>/dev/null || echo "?")
        case "$rotational" in 0) type="SSD" ;; 1) type="HDD" ;; *) type="inconnu" ;; esac
        log "Stockage : $name ($model), ${size_gb} Gio, type=$type"
    done
}

# --- Firmware ---
load_firmware() {
    if test -d /lib/firmware; then
        # Le noyau lit lui-même /lib/firmware quand un pilote le demande :
        # rejouer tous les événements udev (jusqu'à 10 s) n'apportait rien.
        log "Répertoire firmware disponible : /lib/firmware"
    else
        log "ATTENTION : /lib/firmware absent — certains périphériques peuvent ne pas fonctionner"
    fi
}

# --- Rapport final ---
hardware_summary() {
    log "=== Résumé matériel ==="
    log "GPU : $(cat /run/winlux/hw/gpu-count 2>/dev/null || echo 0) carte(s)"
    test -s /run/winlux/hw/virtual-machine && log "  Machine virtuelle : $(cat /run/winlux/hw/virtual-machine) ($(cat /run/winlux/hw/virtual-gpu-count 2>/dev/null || echo 0) affichage(s) virtuel(s), curseur logiciel)"
    test "$(cat /run/winlux/hw/has-nvidia 2>/dev/null)" = 1 && log "  NVIDIA (driver=$(cat /run/winlux/hw/nvidia-driver 2>/dev/null || echo ?))"
    test "$(cat /run/winlux/hw/has-amd 2>/dev/null)" = 1 && log "  AMD (driver=$(cat /run/winlux/hw/amd-driver 2>/dev/null || echo ?))"
    test "$(cat /run/winlux/hw/has-intel 2>/dev/null)" = 1 && log "  Intel (driver=$(cat /run/winlux/hw/intel-driver 2>/dev/null || echo ?))"
    test "$(cat /run/winlux/hw/gpu-count 2>/dev/null || echo 0)" -gt 1 && log "  Mode GPU : $(cat /run/winlux/hw/gpu-mode 2>/dev/null || echo standard)"
    log "CPU : $(cat /run/winlux/hw/cpu-sockets 2>/dev/null || echo 1) socket(s), $(cat /run/winlux/hw/cpu-threads 2>/dev/null || echo ?) thread(s)"
    test "$(cat /run/winlux/hw/numa-nodes 2>/dev/null || echo 0)" -gt 1 && log "  NUMA : $(cat /run/winlux/hw/numa-nodes) noeud(s)"
    log "Wi-Fi : $(test "$(cat /run/winlux/hw/has-wifi 2>/dev/null)" = 1 && echo oui || echo non)"
    log "Bluetooth : $(test "$(cat /run/winlux/hw/has-bluetooth 2>/dev/null)" = 1 && echo oui || echo non)"
    log "Audio : $(test "$(cat /run/winlux/hw/has-audio 2>/dev/null)" = 1 && echo oui || echo non) ($(cat /run/winlux/hw/audio-server 2>/dev/null || echo ?))"
    log "Touchpad : $(test "$(cat /run/winlux/hw/has-touchpad 2>/dev/null)" = 1 && echo oui || echo non)"
    log "Batterie : $(test "$(cat /run/winlux/hw/has-battery 2>/dev/null)" = 1 && echo oui || echo non)"
    log "=== Fin du résumé ==="
}

# --- Exécution principale ---
# Partie utile à l'affichage (pilote GPU et configuration Xorg), lancée par
# l'init avant Xorg ; le reste de l'inventaire part en arrière-plan.
#   winlux-hardware display | winlux-hardware rest | winlux-hardware (tout)
display_part() {
    detect_virtual_machine
    detect_gpu
    configure_gpu
    generate_xorg_config
    log "Affichage prêt"
}
rest_part() {
    coldplug_modules
    enumerate_pci
    detect_cpu
    configure_smp
    detect_wifi
    detect_ethernet
    detect_bluetooth
    detect_audio
    detect_input
    detect_webcam
    detect_fingerprint
    detect_power
    detect_storage
    load_firmware
    hardware_summary
    log "Détection matérielle terminée"
}

case "${1:-all}" in
    display) display_part ;;
    rest) rest_part ;;
    all) display_part; rest_part ;;
    *) echo "usage : winlux-hardware [display|rest]" >&2; exit 2 ;;
esac
