# Architecture of the independent Winlux base

Status: proposal (phase 0), updated with damien's decisions of 21 December 2026. Nothing here is built yet. It starts from
Winlux as it runs today (see `DEPENDENCY_AUDIT.md`) and keeps the project's
standing decisions:

- **No systemd.** PID 1 stays our init; root actions go through
  `winlux-power serve` and `winlux-root`; `systemctl` stays our shim.
- **X11 stays the display server.** The external roadmap plans Wayland with
  X11 "in transition"; our line is one graphical stack, X11, which the runtime
  and the shell are written for (`x11rb`, Openbox, xfce4-panel, XTEST,
  XScreenSaver). Wayland is not part of this plan (decision D5 in
  `MIGRATION_PLAN.md` if damien wants to reopen it).
- **Debian package format (.deb) with dpkg and APT** for the system, plus the
  store's existing sources (Flatpak, AppImage, publishers' packages). No new
  package format.
- **Existing folder layout kept.** New base material goes in a new `core/`
  folder; nothing that works moves.
- No Wine or Proton, ever; Linux applications stay native.

"Winlux" is the name of the whole system. In file paths the new base is
called `core` only because it needs a folder name.

## Layers

```
 7  Applications          Windows programs (.exe, .msi)      Linux applications (APT, Flatpak, AppImage)
 6  Desktop               Winlux shell: Start, taskbar, Explorer, Settings, store, lock screen
                          on Openbox (our build), xfce4-panel, xfdesktop, picom, GTK 3
 5  Compatibility engine  winlux runtime (Rust, glibc + dlopen), BCL, PE loader, Win32/NT, COM, DirectX
 4  Base services         our init (PID 1) · winlux-systemctl shim · udev · D-Bus · polkit
                          NetworkManager · BlueZ · PipeWire/WirePlumber · CUPS · Xorg · Mesa
 3  Packages and updates  dpkg + APT on the Winlux archive · winlux-desktop / winlux-kernel
                          A/B slots (winlux-ab) · signed manifests · recovery
 2  Kernel                upstream Linux LTS, Winlux configuration, signed by Winlux
 1  Boot                  GRUB (BIOS, UEFI 64, UEFI 32) · shim (decision D2) · our initramfs
 0  Hardware              x86-64 Intel/AMD, firmware from linux-firmware.git
```

## Component choices

| Need | Today (Ubuntu base) | Independent base | Why |
|---|---|---|---|
| Kernel | Ubuntu `linux-image-generic` copied from the build host | upstream **Linux LTS** from kernel.org, our config in `core/kernel/`, modules compressed the same way (`.ko.zst`) | removes the main binary dependency; LTS = 2+ years of upstream fixes |
| Boot loader | GRUB from the Ubuntu archive, Canonical-signed for Secure Boot | GRUB built from GNU sources; Secure Boot per decision D2 | GRUB already handles BIOS, UEFI 64 and 32-bit tablets; systemd-boot is ruled out with systemd and is UEFI-only |
| Initramfs | ours: static BusyBox + `winlux-live-init.sh` | same, BusyBox and `cryptsetup` built by us (statically where possible) | already independent of Ubuntu's tools |
| PID 1 | `/init` shell script (stages `recovery`, `drivers`, `hardware`, `services`, `xorg`, `session`, `desktop`) | same script, split into `/usr/lib/winlux/init.d/NN-stage` files so each stage can be tested and replaced; services supervised (restart on crash) by a small supervisor in the `winlux` binary | keeps the boot we already measured and tuned; adds the one thing it lacks, supervision |
| Service definitions | unit files of Debian packages, started by `winlux-systemctl` | unchanged: the shim keeps reading `[Service]` sections, so upstream packages need no per-package init scripts | 55 packages ship units; rewriting them as scripts would be endless |
| Device manager | systemd's `udevd` + BusyBox `mdev` | **systemd's udev kept** (D3, decided 21/12/2026), built from the systemd source tree; systemd never runs as PID 1 | libinput, Xorg, BlueZ, NetworkManager link `libudev` |
| `libsystemd` | `libsystemd0` (38 reverse dependencies) | build it from the same source tree as a plain library, or build those packages with systemd support off | a library does not start systemd; removing it means patching 38 packages |
| Seats and sessions | none: init `chgrp`s devices to the desktop account; polkit without seat tracking | **seatd** (MIT, tiny) for device access, plus elogind only if polkit/UDisks need session state | keeps "no logind daemon" unless a real need appears |
| IPC | dbus-daemon | dbus-daemon (not dbus-broker, which expects systemd) | |
| Network | NetworkManager (Ubuntu build, pulls Netplan) | NetworkManager built without systemd session tracking and without Netplan | Netplan is Ubuntu-only |
| Audio | PipeWire + WirePlumber, started by the session | unchanged, without RTKit (already the case) | |
| Graphics | Xorg, Mesa, libinput, picom | same upstream projects, our build | X11 line |
| Logs | files in `/run/winlux` and `/var/log`, `winlux-journal` | unchanged; add rotation in the supervisor | no journald |
| Time, hostname, locale | files written by the installer and Settings | unchanged | no `timedated`/`localed` needed |
| Package manager | dpkg/APT on `archive.ubuntu.com` | dpkg/APT on **our** signed archive (D1 decided: hybrid, no Ubuntu or Debian binary repository; hosting still open, D4) | the store, updates, A/B slots and drivers already speak APT |
| Updates | `winlux-update-apt.py`, A/B slots, manifest `base=ubuntu-resolute` | same engine, manifest `base=winlux-core-N`; a base change is one A/B update | keeps restore and rollback |
| Security | nftables firewall (ours), per-app permissions, UAC | add: hardened build flags (PIE, RELRO, stack protector, `_FORTIFY_SOURCE=3`) in every recipe; **AppArmor** (D6, decided): LSM in our kernel, userspace and profiles, Windows executables first | |
| C library and compilers | Ubuntu glibc 2.4x, GCC 15 | upstream glibc, GCC, Binutils, Rust from source, bootstrapped in `core/toolchain/` | the runtime only needs glibc + libgcc |
| Identity | `os-release` says Ubuntu (`ID_LIKE`), logos diverted | `NAME=Winlux`, `ID=winlux`, `ID_LIKE=debian` (keeps third-party .deb installers working) | |

## Boot sequence (unchanged in shape)

1. Firmware → GRUB (→ shim when Secure Boot) → Winlux kernel + our initramfs.
2. Initramfs: modules for storage, LUKS unlock, mount the root (squashfs
   overlay in live, ext4 when installed), `switch_root` to `/init`.
3. `/init` stages: `recovery` (`winlux-update --boot`), `drivers` (udev,
   modalias), fstab and swap, accounts repair, `hardware` (display first),
   `services` (shim starts enabled units; firewall, volumes, tasks, game mode
   daemons), `xorg`, `session` (`winlux-power serve` as root,
   `winlux-user-session` as the account), `desktop`.
4. Supervisor (new) watches the long-running services and the root relays;
   power-off and reboot keep the current `safe_power` path.

## Folder layout

Existing folders stay where they are (`runtime/`, `scripts/`, `integration/`,
`installation/`, `theme/`, `docs/`, `ci/`). New material only:

```
core/
  toolchain/    bootstrap recipes: binutils, gcc, glibc, linux headers, rust
  kernel/       config fragments, patches (minimal), build and signing scripts
  recipes/      one folder per source package we build (debian/ directory + upstream tarball hash)
  repo/         archive layout, signing configuration (no private key in git)
  rootfs/       package lists for the minimal, desktop and full images
docs/core/      these documents
```

The external roadmap proposes separate top-level `runtime/`, `desktop/`,
`installer/`, `updater/` trees and a `packages/dependency-resolver`; we keep
our current layout and APT's resolver instead (contradiction flagged).

## What does not change

The Windows runtime, the shell, the installer's user flow, the update and
recovery UX, the store, and the project rules (clean room, branding, English
public docs). The change is underneath: who builds the binaries and who signs
them.

What pulls the `systemd` package in, and how it could be removed later: `SYSTEMD_PULL_IN.md`.
