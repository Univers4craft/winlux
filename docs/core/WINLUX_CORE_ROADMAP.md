# Winlux base roadmap

Tracking file for the independent Winlux base. Each task has an identifier
`CORE-<phase>.<n>`. A task is checked only with its proof (CI run, log, VM
capture, PR). Progress per phase = checked tasks / tasks of the phase, nothing
else. Plan and decisions: `MIGRATION_PLAN.md`; target: `ARCHITECTURE.md`.

Standing decisions: no systemd as init, X11, .deb with dpkg/APT, existing folders kept
(new material in `core/`). Decisions of 21/12/2026: D1 hybrid, D2 progressive
Secure Boot, D3 systemd's udev, D6 AppArmor, D7 progressive migration; D4, D5
and D8 still open (`MIGRATION_PLAN.md`). Experimental work lives on the Forgejo
branch `core/main`; `master` is never broken.

Effort is given in weeks of work at the project's current pace (agents plus
damien's reviews, one machine for CI and VMs). It is an estimate before any
prototype, with a wide range on purpose. Totals assume option B (hybrid) for
D1; option C roughly doubles phases 4, 5 and 11 and adds a permanent cost.

| Phase | Title | Tasks | Done | Effort (weeks) |
|---|---|---:|---:|---|
| 0 | Audit | 7 | 7 | done 21/12/2026 |
| 1 | Toolchain and isolated build | 8 | 0 | 4-8 |
| 2 | Winlux kernel | 13 | 0 | 4-7 (shim review runs in parallel, months) |
| 3 | Minimal system | 9 | 0 | 3-5 |
| 4 | Packages and archive | 11 | 1 | 6-12 (the 437 patch reviews) |
| 5 | Build factory and security watch | 12 | 0 | 5-9, then ongoing |
| 6 | Hardware | 7 | 0 | 4-8 |
| 7 | Windows runtime on the new base | 5 | 0 | 2-4 |
| 8 | Desktop on the new base | 5 | 0 | 2-4 |
| 9 | Installer | 5 | 0 | 2-4 |
| 10 | Transactional updates and migration | 7 | 1 | 3-6 |
| 11 | Security and hardening | 9 | 1 | 4-7, then ongoing |
| 12 | Performance | 4 | 0 | 2-3 |
| 13 | Tests and matrix | 5 | 0 | 3-5 |
| 14 | Independence switch | 4 | 0 | 1-2 |
| | **Total to a first independent release** | | | **45-84 weeks of work (about 10 to 19 months)**, less where phases overlap; then a permanent security workload |

## Phase 0: audit

- [x] CORE-0.1 Inventory of the APT base packages, roles, dependencies, maintainer scripts and units (`dependency-inventory.json`, `scripts/core-inventory.py`)
- [x] CORE-0.2 Runtime link and `dlopen` surface (`DEPENDENCY_AUDIT.md` §4)
- [x] CORE-0.3 Ubuntu-specific paths, commands and scripts (`DEPENDENCY_AUDIT.md` §5-7)
- [x] CORE-0.4 Licence inventory (`LICENSE_INVENTORY.md`)
- [x] CORE-0.5 Baseline from existing measurements (`BASELINE_BENCHMARKS.md`)
- [x] CORE-0.6 Measure on the current installed system, in one VM (approved by damien 21/12): RAM used at rest, available and cache memory, CPU at rest, boot to desktop, processes and services running, disk used, launch time of Windows and Linux applications, runtime performance; conditions written down so phase 12 repeats them (`core/bench/`). Done 21/12/2026: `BASELINE_BENCHMARKS.md`, raw outputs in `docs/core/baseline-2026-12-21/`
- [x] CORE-0.7 Architecture without systemd, migration plan, decisions D1-D8, contradictions with the external roadmap

## Phase 1: toolchain and isolated build

- [ ] CORE-1.1 `core/toolchain/`: pinned upstream tarballs (URL, SHA-256, signature check) for Binutils, GCC, glibc, Linux headers, Rust/LLVM
- [ ] CORE-1.2 Cross then native bootstrap in an isolated container (no host libraries in the output)
- [ ] CORE-1.3 Hardened default flags (PIE, RELRO, stack protector, `_FORTIFY_SOURCE=3`, CET where supported)
- [ ] CORE-1.4 Output audit: every file of the toolchain root traced to a recipe
- [ ] CORE-1.5 `cargo build --release -p winlux` and the MinGW test builds with the new toolchain
- [ ] CORE-1.6 Reproducibility check: two builds, same hashes (`SOURCE_DATE_EPOCH`)
- [ ] CORE-1.7 Build environment independent of the host: container or chroot from our own root, so the host distribution never decides the libraries, packages or kernel shipped
- [ ] CORE-1.8 The build runs on Ubuntu, Debian, Linux Mint, Fedora and Winlux hosts (CI matrix), and finally Winlux rebuilds Winlux

## Phase 2: Winlux kernel

- [ ] CORE-2.1 `core/kernel/`: maintained LTS branch chosen, sources fetched from kernel.org and their signatures checked (kernel.org PGP keys, `sha256sums.asc`)
- [ ] CORE-2.2 Ubuntu kernel config used as the compatibility reference, after checking its provenance and licence (it ships in Ubuntu's GPL-2.0 kernel source package); Winlux config = that reference minus Ubuntu-only options, plus our needs, kept as fragments
- [ ] CORE-2.3 Ubuntu kernel patches ("SAUCE" and backports) listed; keep only those a measured need justifies (AppArmor and hardware ones first)
- [ ] CORE-2.4 Config checked against `lsmod` of the real machines (portable, damien-pc, ProBook 6450b): Intel, AMD, NVIDIA (nouveau + DKMS), KVM, USB, NVMe, SATA, Wi-Fi, Bluetooth, security options (AppArmor LSM, lockdown, module signing)
- [ ] CORE-2.5 Forgejo CI job on the 302 building the kernel (never on damien's PCs), artefacts kept
- [ ] CORE-2.6 Our .deb packages: kernel image, modules, headers; `winlux-kernel` stays compatible with `stage-apt-root.py` and the init (`.ko.zst`, `kernel-version`)
- [ ] CORE-2.7 Boot test of the **current** Ubuntu-based image with our kernel, our init and initramfs, in one VM; existing boot tests green
  - 27/12/2026 (damien's go-ahead): the ISO is built on the Winlux kernel on every GitHub Release run, not only on core/main. release.yml takes the newest green kernel.yml run whose `core/kernel` tree matches the checkout, and fails if there is none. Forgejo runs still build on Ubuntu's kernel, with a warning, because they cannot reach GitHub's artifacts.
- [ ] CORE-2.8 Windows runtime suites and VM benches green on our kernel
- [ ] CORE-2.9 Performance and hardware comparison with the Ubuntu kernel (same protocol as CORE-0.6)
  - 23/12/2026 first pass in a VM: [KERNEL_AB_2026-12-23.md](KERNEL_AB_2026-12-23.md). Same RAM, boot 0.6–3 s slower in the `init` phase, launch times blurred by a loaded host; module BTF bloat found (#1156). To redo on kernel v3 and a quiet host.
  - 26/12/2026 kernel v3 on a quiet host: [KERNEL_AB_2026-12-26.md](KERNEL_AB_2026-12-26.md). Same RAM (16 MiB less), same launch and run times; over 10 alternating boots each, the desktop comes 160 ms later at the median, all of it in the X server start (#1433).
  - Still to do: hardware comparison on real PCs.
- [ ] CORE-2.10 Rollback: previous kernel kept as a GRUB entry, documented restore procedure
  - 25/12/2026: on master for installed PCs (#182, PR 1361): a new kernel is tried once by GRUB and promoted at the desktop, and the previous one stays in the menu. Still to do: the encrypted install (LUKS, AZERTY) on the update bench.
- [ ] CORE-2.11 Signing infrastructure (D2 short term): Winlux keys, kernel and modules signed, MOK enrolment documented; Secure Boot off still boots; the Ubuntu-based Secure Boot path untouched
- [ ] CORE-2.12 NVIDIA via DKMS against our kernel, modules signed with our key
- [ ] CORE-2.13 Automatic detection of new LTS releases and kernel security fixes (opens Forgejo issues)

## Phase 3: minimal system

- [ ] CORE-3.1 Decision D3 (udev) taken; udev and libudev built
- [ ] CORE-3.2 Minimal package set (`core/rootfs/minimal.list`): BusyBox, coreutils, bash, util-linux, kmod, udev, dbus, e2fsprogs, cryptsetup, kbd
- [ ] CORE-3.3 Our init split into `/usr/lib/winlux/init.d/` stages with tests per stage
- [ ] CORE-3.4 Service supervisor in `winlux` (restart, logs, rotation), `winlux-systemctl` delegating to it
- [ ] CORE-3.5 Initramfs from our BusyBox and cryptsetup (static), `check-initramfs-baseline.sh` still green
- [ ] CORE-3.6 Identity: `os-release` `NAME=Winlux`, `ID=winlux`, `ID_LIKE=debian`; `winlux-brand-image.sh` reduced accordingly
- [ ] CORE-3.7 Network at console level (NetworkManager without Netplan, DHCP fallback `winlux-network`)
- [ ] CORE-3.8 Gate: boot to a console with storage, USB and network, nothing from Ubuntu in the root
- [ ] CORE-3.9 Why BlueZ, PipeWire and polkit pull the `systemd` package (D3): what can be left out without hurting function, security or maintenance

## Phase 4: packages and archive

- [x] CORE-4.1 Decision D1 taken (hybrid, 21/12/2026)
- [ ] CORE-4.1b List of packages built and maintained by us versus rebuilt from verified upstream or Debian sources
- [ ] CORE-4.2 Recipe format in `core/recipes/` (Debian source package + pinned upstream hash + our patches)
- [ ] CORE-4.3 Archive layout and channels `stable` / `testing` / `dev`
- [ ] CORE-4.4 Decision D4 taken; signing keys created (offline primary, CI subkey), `winlux-archive-keyring` package
- [ ] CORE-4.5 Source archive for the GPL offer; `list-gpl-sources.py` pointed at it
- [ ] CORE-4.6 SBOM (SPDX) per image
- [ ] CORE-4.7 `winlux install/remove/search/update/rollback/repair/doctor` wrapper over APT and `winlux-ab`
- [ ] CORE-4.8 Store, updates and drivers read the Winlux archive (no `ubuntu` URL left)
- [ ] CORE-4.9 Review of the 437 Ubuntu-patched packages, one by one: each patch kept, replaced or dropped with its reason (security and hardware fixes never dropped blindly)
- [ ] CORE-4.10 Proof that the final system needs no Ubuntu or Debian binary repository

## Phase 5: build factory and security watch

- [ ] CORE-5.1 Forgejo CI job per recipe, isolated builds, artefact cache
- [ ] CORE-5.2 Image builds (live ISO, update bundle) from the archive only
- [ ] CORE-5.3 Upstream version and CVE watch opening Forgejo issues (`urgence:1/2/3`)
- [ ] CORE-5.4 Promotion `dev → testing → stable` only after green tests
- [ ] CORE-5.5 Build logs and provenance kept per release
- [ ] CORE-5.6 Build host independence: `build-live-iso.sh` no longer requires Ubuntu Resolute
- [ ] CORE-5.7 Load limits on the three CI machines respected (one VM, damien-pc only; heavy builds on the 302)
- [ ] CORE-5.8 Source project register: the 588 sources mapped to their upstream projects and versions
- [ ] CORE-5.9 CVE watch: NVD/OSV, Debian security tracker and DSAs, Ubuntu USNs; decides whether our version is affected
- [ ] CORE-5.10 Fix pipeline: candidate patch, rebuild, non-regression tests, publication after human review for anything critical (agents prepare, they do not publish alone)
- [ ] CORE-5.11 SBOM maintained per release; register of unfixed vulnerabilities with compensating measures
- [ ] CORE-5.12 Critical fixes shipped as out-of-band updates, not held for the next Winlux version

## Phase 6: hardware

- [ ] CORE-6.1 Mesa, libdrm, Vulkan loader, VA-API built; GPU tests on Intel and AMD
- [ ] CORE-6.2 Firmware packages from `linux-firmware.git` with `WHENCE` licences
- [ ] CORE-6.3 PipeWire, WirePlumber, ALSA UCM, SOF firmware; sound on the real portable
- [ ] CORE-6.4 BlueZ, NetworkManager, wpa_supplicant, regulatory database
- [ ] CORE-6.5 Laptop features: backlight, battery, suspend, touchpad, touch screen (existing tests)
- [ ] CORE-6.6 Printers (CUPS, ipp-usb, Avahi), webcams, game controllers, lighting rules
- [ ] CORE-6.7 Profiles desktop / laptop / handheld kept in `winlux-hardware`

## Phase 7: Windows runtime on the new base

- [ ] CORE-7.1 Runtime and BCL built with our toolchain; `cargo test -p winlux` green
- [ ] CORE-7.2 `scripts/test-all.sh` green on the new base
- [ ] CORE-7.3 VM benches (usage, robustness, OS) re-run; every program of the compatibility list re-tested
- [ ] CORE-7.4 `dlopen` libraries present with the same sonames (§4 of the audit)
- [ ] CORE-7.5 Windows program sandbox reviewed (namespaces, seccomp) with phase 11

## Phase 8: desktop on the new base

- [ ] CORE-8.1 Openbox built from upstream source with our patch (no Ubuntu pool)
- [ ] CORE-8.2 Xorg, xfce4-panel, xfdesktop, Thunar, picom, GTK 3 and PyGObject built
- [ ] CORE-8.3 Translations without Ubuntu language packs (fr, en, es, de)
- [ ] CORE-8.4 Shell tests and capture comparisons green; visual identity unchanged
- [ ] CORE-8.5 Store sources (APT on our archive, Flatpak, AppImage, publishers) working

## Phase 9: installer

- [ ] CORE-9.1 Installer tools from our archive (parted, mkfs, cryptsetup, GRUB, efibootmgr, ntfsresize)
- [ ] CORE-9.2 BIOS, UEFI 64, UEFI 32 installs in the VM; LUKS2; dual boot with Windows
- [ ] CORE-9.3 Secure Boot path per D2
- [ ] CORE-9.4 Offline install and drivers on first boot
- [ ] CORE-9.5 Install on a real machine (external SSD first)

## Phase 10: transactional updates and migration

- [ ] CORE-10.1 Manifests `base=winlux-core-N`; signature checks unchanged
- [ ] CORE-10.2 A/B update from the Ubuntu base to the Winlux base, `/etc/winlux`, accounts and `/home` carried over
- [ ] CORE-10.3 Automatic rollback when the new slot fails to reach the desktop
- [ ] CORE-10.4 Power cut during update (existing robustness tests)
- [ ] CORE-10.5 Previous kernel kept and bootable
- [x] CORE-10.6 Decision D7 taken (progressive migration, 21/12/2026)
- [ ] CORE-10.7 Migration demonstrated on real installations before any promise of "no reinstallation": data, applications and settings kept, Ubuntu packages replaced step by step, restore on failure

## Phase 11: security and hardening

- [ ] CORE-11.1 Hardening flags verified on every binary (`checksec`-style check in CI)
- [ ] CORE-11.2 Kernel hardening options reviewed (lockdown with Secure Boot, `kptr_restrict`, …)
- [x] CORE-11.3 Decision D6 taken (AppArmor kept, 21/12/2026)
- [ ] CORE-11.3b AppArmor userspace and LSM working with our init, our kernel and the runtime
- [ ] CORE-11.3c Confinement profiles for Windows executables, then for services
- [ ] CORE-11.4 Service isolation (users, capabilities) in the supervisor
- [ ] CORE-11.5 Fuzzing and robustness corpus (`runtime/src/robustesse/`) in CI
- [ ] CORE-11.6 Review of `unsafe` Rust blocks in the runtime
- [ ] CORE-11.7 Security advisory process (CVE watch → fix → stable)

## Phase 12: performance

- [ ] CORE-12.1 Same measurements as `BASELINE_BENCHMARKS.md` on the new base
- [ ] CORE-12.2 RAM and CPU at rest (script of CORE-0.6), boot on NVMe hardware
- [ ] CORE-12.3 ISO and installed size; runtime latency probe
- [ ] CORE-12.4 No regression versus the Ubuntu base, or a written reason

## Phase 13: tests and matrix

- [ ] CORE-13.1 Matrix in CI: 1-40 vCPU, 2-32 GB, BIOS/UEFI, SATA/NVMe (VMs, one at a time)
- [ ] CORE-13.2 Real hardware passes (portable, ProBook, damien-pc, veldra-pc)
- [ ] CORE-13.3 Install, update, restore, long-duration tests
- [ ] CORE-13.4 Windows and Linux application compatibility (distinguish "starts" and "usable")
- [ ] CORE-13.5 Public compatibility list extended from `store-windows-valides.json`

## Phase 14: independence switch

- [ ] CORE-14.1 Exit criteria all met: boots, builds, installs, updates and restores on its own; desktop and runtime working; critical tests green; performance acceptable; security validated; licences respected; CVE process running
- [ ] CORE-14.2 Release notes and migration guide
- [ ] CORE-14.3 Ubuntu build path removed from `master` after one release where both bases are built
- [ ] CORE-14.4 GitHub update when damien says so

## Display server (D5, decided 21/12/2026)

Winlux's own display server speaking the Wayland protocol, replacing Xorg
progressively. Scheduled after the kernel steps (CORE-2.x). Estimate, to be
refined after the prototype: 16-30 weeks.

- [ ] CORE-D.1 Choose the compositor library (Smithay favoured: Rust, MIT) and write the design note
- [ ] CORE-D.2 Prototype in a VM: outputs, input, windows, Xwayland
- [ ] CORE-D.3 Wayland back end for the Windows runtime (today X11)
- [ ] CORE-D.4 Winlux desktop programs (taskbar, Start menu, notifications, snapping) on Wayland
- [ ] CORE-D.5 Boot option "Winlux display (test)", Xorg stays the default
- [ ] CORE-D.6 Measure against the CORE-0.6 baseline; real machines (Intel, AMD, NVIDIA)
- [ ] CORE-D.7 Default display once proven; Xorg kept as fallback for one release
