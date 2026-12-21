# Baseline measurements before the base migration (phase 0)

Rule for this phase: **no new measurement**. Every figure below was already
recorded, with its source. Where nothing was ever measured, the table says so
instead of guessing. Phase 12 compares the independent base against this page.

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

## RAM and CPU at rest

| Measure | Status |
|---|---|
| RAM used at rest after boot (installed, desktop idle) | **never measured** |
| CPU at rest | not measured as a percentage; v0.2.22 removed the idle wake-ups of the taskbar, clock, screensaver, firewall, notifications and Explorer (#3129 … #3419) |
| Live session | needs ~6 GB in the bench VM because the live root lives in RAM (OBS bench notes) — not a resting figure |

The roadmap target "< 1 GB RAM at rest" therefore has no reference point yet.
Task `CORE-0.6` in `WINLUX_CORE_ROADMAP.md` measures it once on the current
Ubuntu base (installed system, one VM, after the machine is free), with the
same script that phase 12 will reuse: `free -m`, `/proc/meminfo`
(`MemTotal - MemAvailable`) and the top resident processes, 2 minutes after
`WINLUX_DESKTOP_READY`.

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
