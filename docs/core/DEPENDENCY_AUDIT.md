# Winlux base system: Ubuntu/Debian dependency audit (phase 0)

Audit date: 21 December 2026. Scope: Forgejo `master` at `fa7b03fab`, and the
APT base built from it on 21 December 2026
(`/home/damien/wlx-iso-propre/src2/build/apt-base/root.tar`). Nothing was
built, booted or compiled for this audit: the figures come from the package
database of that existing base, from the repository, and from measurements
already recorded in `docs/PERFORMANCES.md`.

Companion documents in this folder:

| File | Content |
|---|---|
| `DEPENDENCY_AUDIT.md` | this audit: what Winlux takes from Ubuntu, and where |
| `dependency-inventory.json` | one line per installed package: version, source, role, licences, dependencies, maintainer scripts, systemd units |
| `LICENSE_INVENTORY.md` | licence families and the points to settle before redistributing our own builds |
| `BASELINE_BENCHMARKS.md` | reference figures (boot, ISO size, RAM) and what has never been measured |
| `ARCHITECTURE.md` | proposed architecture of the independent Winlux base, without systemd |
| `MIGRATION_PLAN.md` | how to get there step by step, with the decisions that belong to damien |
| `WINLUX_CORE_ROADMAP.md` | the 15 phases split into identified tasks |

The inventory is regenerated with `scripts/core-inventory.py` (usage in its
header): it only reads files extracted from an existing `root.tar`.

## 1. Summary

Winlux today is **Ubuntu 26.04.1 LTS ("Resolute") plus Winlux**. The Linux
kernel itself is not Ubuntu's property, but the kernel binary we ship *is*
Ubuntu's build of it, copied from the build machine. Everything below the
Winlux runtime and shell comes from Ubuntu's archive:

| Measure | Value |
|---|---|
| Installed packages in the APT base | **909** (from **588** source packages) |
| Installed size | **2 122 MiB** |
| Packages Winlux asks for by name (`prepare-apt-base.py`) | 150 (the rest are dependencies) |
| Packages the desktop strictly needs (closure of `DESKTOP_REQUIRED`) | 591 |
| Versions carrying an Ubuntu patch (`…ubuntu…` in the version) | **437** (48 %) |
| Packages with Debian maintainer scripts | 189 |
| Packages shipping systemd units | 55 (one of them is `systemd` itself, 150+ units) |
| Packages that exist only in Ubuntu | 18 (`ubuntu-keyring`, 16 `language-pack-*`, plus Ubuntu's `gnome-keyring` packaging) and `netplan.io` pulled by NetworkManager |
| Kernel | Ubuntu `linux-image-generic` of the build host, repackaged as `winlux-kernel` |
| Secure Boot chain | Ubuntu's `shim-signed` and `grub-efi-amd64-signed` (Canonical keys) |

What is **already ours** and does not depend on Ubuntu:

- PID 1: the `/init` shell script written by `scripts/build-live-iso.sh`
  (the live initramfs `scripts/winlux-live-init.sh` switches to it). No
  systemd runs: `systemctl` is our shim `scripts/winlux-systemctl.sh`, which
  reads unit files and starts the services that packages enabled.
- The boot initramfs (`scripts/build-live-root.sh`): static BusyBox, our init,
  our module list. No `initramfs-tools`, no `dracut`.
- Power, sessions, lock screen, firewall, volumes, scheduler, game mode, update
  engine (A/B slots, `winlux-ab.py`), installer, recovery: our code.
- The Windows runtime `winlux` (Rust, about 630 000 lines in `runtime/src`):
  linked only against `libc.so.6`, `libm.so.6` and `libgcc_s.so.1`; every other
  library is opened at run time with `dlopen` (section 4).

## 2. The APT base

Built by `scripts/prepare-apt-base.py`:

1. Downloads `ubuntu-base-26.04.1-base-amd64.tar.gz` from `cdimage.ubuntu.com`
   (SHA-256 pinned in the script).
2. Boots it in a throw-away QEMU VM with the **build host's kernel**.
3. Installs the package list with APT from `archive.ubuntu.com` and
   `security.ubuntu.com` (`resolute`, `-updates`, `-security`; main, universe,
   multiverse, restricted), signed by `ubuntu-keyring`.
4. Writes `/usr/share/winlux/apt-base` = `ubuntu-resolute` and tars the root.

`scripts/prepare-desktop-packages.py` reads the build host's `/etc/os-release`
and refuses to run unless it finds an Ubuntu codename; `scripts/build-live-iso.sh`
refuses any host other than Ubuntu Resolute amd64.

### Packages by role

Roles are assigned by name patterns in `scripts/core-inventory.py`; they are a
reading aid, not a packaging fact.

| Role | Packages | MiB | Examples |
|---|---:|---:|---|
| Kernel, firmware, microcode, udev | 21 | 475 | `linux-firmware-*` (13 split packages, Ubuntu naming), `intel-microcode`, `amd64-microcode`, `firmware-sof-signed`, `udev`, `kmod` |
| Graphics and X11 | 113 | 406 | `xserver-xorg-core`, Mesa (`libllvm22` alone is 143 MiB, `mesa-vulkan-drivers` 133 MiB), `picom`, `xscreensaver` |
| Base runtime (C library, shells, core tools, Python, Perl) | 146 | 178 | `libc6`, `bash`, `rust-coreutils` and `gnu-coreutils`, `python3` 3.14, `perl` |
| Other libraries | 191 | 170 | codecs, image and text libraries |
| Desktop toolkits | 109 | 169 | GTK 3, GLib, Pango, Cairo, Qt 5 and 6 core, fonts, icon themes |
| Audio and video | 62 | 157 | PipeWire, WirePlumber, ALSA, `ffmpeg` and its libraries, `espeak-ng` |
| Other tools | 91 | 142 | `ghostscript`, `poppler-utils`, `man-db`, `netplan.io`, Perl modules |
| Desktop applications | 44 | 126 | `openbox`, `xfce4-panel`, `xfdesktop4`, `thunar`, `mousepad`, `gvfs`, `udisks2`, `upower`, language packs |
| Network | 35 | 118 | NetworkManager, `wpasupplicant`, OpenVPN, BlueZ, OpenSSH client, `rclone` (61 MiB) |
| Services and session plumbing | 57 | 95 | `dbus`, `polkitd`, `systemd`, `cups`, `samba`, `avahi-daemon`, `nftables`, `sudo` |
| Boot and installation tools | 23 | 57 | GRUB (BIOS, EFI 64 and 32 bits), `parted`, `e2fsprogs`, `cryptsetup-bin`, `ntfs-3g`, `xorriso`, `busybox-static` |
| Package management | 17 | 29 | `apt`, `dpkg`, `debconf`, `ubuntu-keyring`, `flatpak` |

Most depended-upon packages: `libc6` (712 reverse dependencies),
`libglib2.0-0t64` (163), `libx11-6` (72), `zlib1g` (65), `libgcc-s1` (60),
`libstdc++6` (58), **`libsystemd0` (38)**, `libgtk-3-0t64` (35).

## 3. systemd inside a system that does not run it

Winlux never starts systemd, but the base contains it:

- The **`systemd` package (259.9-0ubuntu0.1) is installed**, pulled by
  `bluez`, `pipewire`, `polkitd`, `network-manager-openvpn`, `netplan.io`,
  `udev` and `libpam-systemd`. `systemd-sysv` is installed too (via
  `libpam-systemd`, required by `polkitd`). Our init does not exec
  `/sbin/init`, so they sit unused, but they cost space and updates.
- **`udev` is systemd's udev**: our init starts
  `/usr/lib/systemd/systemd-udevd --daemon` and calls `udevadm`. `libudev1`
  (20 reverse dependencies: libinput, Xorg, BlueZ, NetworkManager…) comes from
  the same source package.
- **`libsystemd0`** is linked by 38 packages (APT, D-Bus, CUPS, Avahi,
  NetworkManager, PipeWire, polkit, GNOME Keyring, GVFS, Flatpak…). It is a
  library: it does not need systemd running, it degrades to "no systemd"
  at run time.
- **No logind**: devices are handed to the desktop account by `chgrp`/`chmod`
  in the init (sound, DRM, input, video); polkit decisions run without a seat
  tracker; `xscreensaver-systemd` crashed without logind and is diverted (#634).
- 55 packages ship units; our shim starts those enabled. The full list is in
  `dependency-inventory.json` (`summary.systemd_units`).

## 4. The Windows runtime (`winlux`)

Linked libraries (ELF `NEEDED`): `libc.so.6`, `libm.so.6`, `libgcc_s.so.1`,
and the loader `/lib64/ld-linux-x86-64.so.2`. That is the whole hard link
surface: glibc ABI and the GCC runtime.

Crates (`runtime/Cargo.toml`): `libc`, `png`, `x11rb` (pure Rust X11 protocol).

Libraries opened with `dlopen` when a feature needs them (absent library =
feature off, not a crash): `libX11.so.6`, `libGL.so.1`, `libvulkan.so.1`,
`libcairo.so.2`, `libXft.so.2`, `libfontconfig.so.1`, `libasound.so.2`,
`libpulse-simple.so.0`, `libva.so.2`, `libva-drm.so.2`, `libssl.so.3`,
`libcrypto.so.3`, `libmpg123.so.0`, `libfaad.so.2`, and NVIDIA's
`libcuda.so.1`, `libnvcuvid.so.1`, `libnvidia-ml.so.1`. The media engine also
runs `ffmpeg`/`ffprobe` as processes.

Nothing in the runtime is Ubuntu-specific: these are upstream sonames. The
runtime moves to any glibc x86-64 base by recompiling (phase 7 is mostly
re-testing, not porting).

## 5. Ubuntu-specific paths, commands and assumptions in our code

Counts over `scripts/`, `integration/`, `installation/`, `runtime/src`,
`.github/` and `ci/`, test scripts excluded:

| Assumption | Where (main files) | Weight |
|---|---|---|
| Build host must be Ubuntu Resolute amd64 | `build-live-iso.sh`, `prepare-desktop-packages.py`, `release.yml` | blocking for phase 1 |
| `archive.ubuntu.com` / `security.ubuntu.com` / `cdimage.ubuntu.com` | `prepare-apt-base.py`, `prepare-desktop-packages.py`, `build-openbox.sh` (Openbox source from Ubuntu's pool) | blocking |
| Kernel = host `linux-image-generic`, modules in `/lib/modules/<release>` as `.ko.zst` | `release.yml`, `build-live-iso.sh` (hard-coded `.ko.zst` paths), `stage-apt-root.py` (`winlux-kernel` *Provides* `linux-image-<release>`) | blocking |
| NVIDIA via Ubuntu's prebuilt signed modules `linux-modules-nvidia-<branch>-<release>` or `nvidia-dkms`; kernel modules via `linux-modules-<release>` | `winlux-drivers.py` | high |
| Secure Boot: Canonical-signed shim and GRUB (`/EFI/ubuntu` prefix) | `winlux-secureboot.sh`, `docs/SECURE-BOOT.md` | high |
| APT/dpkg as the system's package manager | 118 files mention APT, 78 dpkg: store, updates (`winlux-update-apt.py`, manifest `base=ubuntu-resolute`), A/B slots (`winlux-ab.py`), drivers, installed apps, restore, first boot | high (but dpkg/APT are Debian tools, not Ubuntu's) |
| Ubuntu identity files kept for tools (`ID_LIKE`, `UBUNTU_CODENAME`), logos replaced with `dpkg-divert` | `winlux-brand-image.sh` | medium |
| Translations from `language-pack-*` (`/usr/share/locale-langpack`) | `prepare-apt-base.py` | medium |
| Debian multiarch paths `/usr/lib/x86_64-linux-gnu` | 15 files (`stage-desktop-components.sh`, `winlux-system-services.sh`, `winlux-browsers.sh`…) | low (Debian layout, keep it) |
| NetworkManager "unmanaged" default from Netplan | `integration/native/network/90-winlux.conf` | low |
| Snap | `winlux-store.py`, `winlux-installed-apps.py` read snaps **if** `snapd` is installed; `snapd` is **not** in the image | none |
| Ubuntu `24.04` container for the Forgejo CI | `ci/forgejo/Dockerfile` | CI only |

No Launchpad PPA, no Ubuntu Pro, no `apport`, no `motd` services, no
`update-notifier`, no AppArmor profiles shipped (only `libapparmor1` as a
library), no `snapd` in the image.

## 6. Build, ISO and installer scripts

| Script | What it takes from Ubuntu |
|---|---|
| `prepare-apt-base.py` | Ubuntu Base tarball, Ubuntu archive, host kernel and BusyBox for the build VM |
| `prepare-desktop-packages.py` | host APT pointed at the Ubuntu archive with Ubuntu's keyring |
| `build-live-iso.sh` | host kernel and modules, host GRUB platforms (`/usr/lib/grub/*`), host Xorg paths for the legacy mode, Ubuntu host check |
| `build-live-root.sh` | BusyBox and `cryptsetup` from the native root (Ubuntu binaries), host `modprobe` against the kernel tree |
| `stage-apt-root.py` | merges our files as the protected `winlux-desktop` package; wraps the kernel as `winlux-kernel` |
| `build-openbox.sh` | Openbox `3.6.1-12ubuntu3` source from Ubuntu's pool (our patch for #3064 on top) |
| `winlux-installer.py` | `unsquashfs`, `parted`, `mkfs.*`, `cryptsetup`, `grub-install`, `efibootmgr`, `ntfsresize`, `chroot` (all upstream tools, packaged by Ubuntu) |
| `winlux-secureboot.sh` | Ubuntu's signed shim and GRUB |
| `.github/workflows/release.yml` | `ubuntu-26.04` runner, `linux-image-generic` installed on the runner |

## 7. Desktop and services

The desktop is our shell (Rust and Python/GTK 3 tools: 80 Python and 51 shell
`winlux-*` programs) on top of upstream components: Xorg, Openbox (our build),
`xfce4-panel`, `xfdesktop4`, Thunar, `picom`, `xscreensaver`, GTK 3 through
PyGObject (`gir1.2-gtk-3.0` in 57 programs, WebKit2 4.1 for WebView2, on
demand). Services started by our init or the shim: udev, D-Bus, polkit,
NetworkManager, wpa_supplicant, BlueZ, PipeWire/WirePlumber, CUPS, Avahi,
Samba/wsdd (on demand), `irqbalance`, UPower, UDisks2.

None of these are Ubuntu projects. All are buildable from upstream sources;
what we depend on is Ubuntu's **build, patches, integration and security
updates** of them.

## 8. Dependency graph (by role)

Edges are counted from `Depends`/`Pre-Depends` between roles (inside a role
not shown). Full package-level edges are in `dependency-inventory.json`.

```mermaid
graph TD
  RT[Winlux runtime: glibc, libgcc only + dlopen] --> BASE
  SHELL[Winlux shell and tools: Python 3, GTK 3, Xfce panel, Openbox] --> DT
  SHELL --> GFX
  DT[Desktop toolkits 109] -->|117| GFX[Graphics and X11 113]
  DT -->|112| BASE[Base runtime 146: glibc, bash, coreutils, Python, Perl]
  APPS[Desktop apps 44] -->|100| DT
  APPS -->|76| GFX
  APPS -->|17| PKG[Package management 17: apt, dpkg, flatpak]
  GFX -->|153| BASE
  AV[Audio and video 62] -->|89| BASE
  AV -->|49| GFX
  NET[Network 35] -->|117| BASE
  NET -->|19| SVC[Services 57: dbus, polkit, systemd pkg, cups]
  SVC -->|127| BASE
  BOOT[Boot and install 23: GRUB, parted, cryptsetup] -->|54| BASE
  PKG -->|60| BASE
  HW[Kernel, firmware, udev 21] --> BASE
  KERNEL[Ubuntu kernel build, host copy] -.-> HW
  SB[Canonical-signed shim and GRUB] -.-> KERNEL
```

## 9. What actually blocks independence

1. **The kernel binary** (Ubuntu build copied from the build host). Without
   it nothing boots. Replacement: our own build of upstream Linux (phase 2).
2. **Secure Boot.** Today it works only because Microsoft signed Canonical's
   shim, which trusts Canonical's GRUB and kernels. An independent Winlux
   needs its own shim reviewed by the shim-review board and signed by
   Microsoft's UEFI CA, or users enrol our key by hand (MOK), or Secure Boot
   stays off. This is the only blocker that is not purely engineering.
3. **The package archive and its security updates.** 909 binary packages,
   588 sources, 437 with Ubuntu patches. Rebuilding is possible; *tracking
   CVEs for them every week* is the real long-term cost.
4. **The build host requirement** (Ubuntu Resolute only) and the CI images.
5. **udev and libsystemd.** Not blockers for "no systemd" (we already run
   without it), but their only upstream is the systemd source tree; a base
   built by us must choose: build udev/libsystemd from systemd sources, or
   switch to eudev / libudev-zero (decision in `MIGRATION_PLAN.md`).
6. **NVIDIA drivers**: today Ubuntu prebuilds and signs them per kernel. Our
   kernel means our own DKMS-style build and signature.

Not blocking: APT/dpkg (Debian tools, they keep working on any archive we
host), Snap (not used), the runtime (glibc only), our init and initramfs.

## 10. Migration risks

| Risk | Impact | Mitigation |
|---|---|---|
| Security updates fall behind on hundreds of packages | high | rebuild only what we change; take the rest from an upstream base until our factory tracks CVEs (MIGRATION_PLAN option B) |
| Secure Boot lost on retail PCs | high | keep Ubuntu's chain until our shim is signed; document MOK enrolment |
| Hardware regressions with our kernel config (Wi-Fi, sound, suspend) | high | start from a full modular config, compare `lsmod` on the test machines, keep the Ubuntu kernel as a fallback boot entry |
| NVIDIA users lose the driver | high | DKMS path already exists in `winlux-drivers.py`; sign modules with our MOK key |
| Existing installations cannot migrate (dpkg database tied to Ubuntu versions) | high | A/B update to a new base with a migration step, or new installation; decide before phase 10 |
| Translations disappear (language packs are Ubuntu-only) | medium | build `.mo` files from upstream projects directly |
| Regressions in Windows programs | high | phase 7 re-runs the existing suites and VM benches on the new base before anything ships |
| Licence obligations on our own builds (GPL source offers, firmware terms) | medium | `LICENSE_INVENTORY.md`, `scripts/list-gpl-sources.py` already exists |
| One machine for CI, VMs and development | medium | follow the existing rule: one VM at a time, on damien-pc only |
