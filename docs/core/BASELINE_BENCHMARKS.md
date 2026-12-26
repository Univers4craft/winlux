# Baseline measurements before the base migration (phase 0)

The first sections repeat figures recorded before the audit, with their
source. Section "Measured on 21 December 2026" holds the CORE-0.6 run
(approved by damien), done once in a VM with `core/bench/measure-baseline.sh`;
its protocol is in `core/bench/README.md` and the raw outputs in
`docs/core/baseline-2026-12-21/`. Phase 12 and CORE-2.9 rerun the same script.

## Boot time

From `docs/PERFORMANCES.md` (the init writes each stage to
`/run/winlux/boot-times`; `winlux --boot-time` reports them).

| Date | Machine | Measure | Value |
|---|---|---|---|
| 31/10/2026 | KVM VM, i5-1235U, 4 vCPU, BIOS | median of 3 boots to `WINLUX_DESKTOP_READY`, before / after #155 | 53.0 s → **40.3 s** |
| 31/10/2026 | same | stages after the kernel (session 3.4 s, Xorg 1.9 s, system check 1.2 s, drivers 1.1 s) | 9.4 s |
| 11/2026 | damien's libvirt VM, v0.2.13 installed, 4 vCPU, 4 GB | full desktop, including 8 s GRUB menu and ~4 s kernel messages | 21 s |
| 11/2026 | same | kernel → desktop | **7.6 s** |
| 11/2026 | same | first boot after installation (apps installed during boot) | 105 s (since moved after the desktop, `nice 19`) |
| 11/2026 | bench VM, installed account with autologin, "visible desktop" | after iterations 14-15 | **48.5 s** (from 71.3 s) |

The two families of figures do not measure the same thing (`desktop` stage
versus visible `xfdesktop` window, live versus installed); keep that in mind
when comparing. No measurement on real NVMe hardware is recorded.

## ISO size

| Build | Bytes | Approx. |
|---|---:|---:|
| v0.2.18 release notes | — | "about 1.3 GB" |
| v0.2.21 (published) | 1 438 087 168 | 1.34 GiB |
| master build of 18/12/2026 17:07 | 1 456 678 912 | 1.36 GiB |
| "clean" builds of the OS bench, 18-21/12/2026 (`winlux-os-propre4…7`) | 1 165 4xx xxx | 1.09 GiB |

Sizes read from the files in `/home/damien/wlx-vm/` and
`/mnt/stockage/wlx-banc/isos-partage/`. The root is a squashfs with xz
(`build-live-root.sh`), kept under GitHub's 2 GiB asset limit.

## Installed size

| Item | Value | Source |
|---|---:|---|
| APT base, all packages | 2 122 MiB | `dependency-inventory.json` |
| of which firmware and microcode | ~464 MiB | idem |
| of which Mesa/LLVM (`libllvm22`, `mesa-vulkan-drivers`, `mesa-libgallium`) | 324 MiB | idem |
| Winlux runtime binary | ~150 MB (with debug info, `debug = 1`) | `banc-usage` notes |

## Measured on 21 December 2026 (CORE-0.6)

Installed v0.2.22 on the Ubuntu base, kernel `7.0.0-48-generic`, VM q35 with
4 vCPU and 4096 MiB, no swap (full conditions: `core/bench/README.md`).

### Boot (kernel start to the `desktop` stage, firmware and GRUB excluded)

| Boot | Total | init | recovery | drivers | hardware | services | xorg | session | desktop |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 4 260 ms | 1 500 | 430 | 710 | 80 | 50 | 1 390 | 40 | 60 |
| 2 | 4 110 ms | 1 300 | 400 | 870 | 100 | 50 | 1 280 | 50 | 60 |
| 3 | 3 960 ms | 930 | 380 | 680 | 80 | 40 | 1 740 | 50 | 60 |
| **Median** | **4 110 ms** | | | | | | | | |

The account has a password, so the session then waits at the lock screen;
the time to type it is not counted.

### Memory, CPU, processes, disk

| Measure | At rest (first run, 3 min after login) | After launching the timed apps once |
|---|---:|---:|
| RAM used (`MemTotal - MemAvailable`) | **863 MiB** | 945 MiB |
| Available | 3 040 MiB | 2 958 MiB |
| Free | 2 637 MiB | 2 543 MiB |
| Page cache (`Cached`) + buffers | 583 + 30 MiB | 595 + 30 MiB |
| Shared memory | 18 MiB | 19 MiB |
| CPU busy, 60 s window, 4 vCPU | **1.29 %** | 1.25 % (a middle run: 1.35 %) |
| Processes | 234 (116 kernel threads, 118 user space) | 225 (107 + 118) |
| Root user-space processes | 29 | 29 |
| Root file system used | 3 126 MiB | — |
| dpkg packages / installed size | 911 / 2 352 MiB | — |

Largest resident processes at rest: Xorg 140 MiB, Thunar 86 MiB,
xfsettingsd 83 MiB, Start menu 72 MiB, snapping helper 57 MiB, xfdesktop
56 MiB, clipboard 54 MiB, notifications 48 MiB, xfce4-panel 38 MiB,
nm-applet 37 MiB, then five panel plugin wrappers of ~33 MiB each.

CPU at rest, per process over 60 s (100 ticks = 1 CPU second):
`winlux-tray` ~40 ticks (0.7 % of one CPU), panel plugin wrappers ~60 ticks
together, Xorg ~17, three `glycin-svg` image loaders ~25 together. This idle
activity is the known Forgejo issue #381 (panel monitors redecoding SVG
icons), updated with these figures; it is part of the reference, not
corrected here.

Daemons running as system users: `winlux` (5: power, firewall, volumes,
tasks, game mode), `winlux-root`, `winlux-power`, `winlux-system-services`,
`winlux-network`, `winlux-certificates`, NetworkManager, wpa_supplicant,
systemd-udevd, dbus-daemon, polkitd, avahi-daemon (2), cupsd, udisksd,
upowerd, Xorg. No systemd, no logind.

### Launch and runtime (third run, 3 repetitions, 10 ms resolution)

| Program | Time to a visible window |
|---|---|
| Mousepad (Linux, GTK) | 420, 420, 340 ms |
| Thunar (Linux, GTK) | 220, 230, 260 ms |
| `gui_demo.exe` (Windows, Winlux runtime) | 220, 190, 170 ms |
| `calc.exe` (Windows, Winlux runtime) | 230, 230, 230 ms |

| Windows console program | Wall time, process start to exit |
|---|---|
| `hello.exe` (64-bit) | 10 ms ×3 |
| `hello32.exe` (32-bit, with its test environment) | 30 ms ×3 |
| `crt_suite.exe` | 10 ms ×3 |

### Not measured yet

Boot on real NVMe hardware, firmware and GRUB time, idle power use, network
and storage throughput, graphics, long runs under load. They belong to phase
12 (CORE-12.2) and the hardware passes of phase 13.

## Application responsiveness (Windows runtime)

From `docs/PERFORMANCES.md` (#2889), external probe `testc/latence`:

| Measure | Value |
|---|---|
| First pixel, `winlux sonde.exe` | 24 ms |
| First pixel under Openbox | 33 ms |
| First pixel through `winlux-open` (after #2889) | 38 ms |
| Key → pixel | 0.7 ms |
| Click → pixel | 0.8 ms |

These depend on the runtime and X11, not on Ubuntu; they are the regression
guard for phase 7.
