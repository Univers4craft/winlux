# Migration plan: from the Ubuntu base to the Winlux base

Status: phase 0 proposal, **decisions of 21 December 2026 recorded** below. It turns the external 15-phase roadmap into a
plan that fits Winlux as it is: no systemd, X11, .deb/APT, existing folders.
Task identifiers refer to `WINLUX_CORE_ROADMAP.md`.

## Principles

1. **The current system keeps shipping.** The Ubuntu base stays the release
   base until the Winlux base passes the exit criteria of phase 14. Both are
   built side by side by the CI.
2. **Replace from the bottom, one layer at a time**, each with its own test
   gate: toolchain → kernel → minimal boot → packages → hardware → runtime →
   desktop → installer → updates.
3. **Build what makes Winlux, borrow the rest until we can maintain it.**
   Weekly security tracking for ~600 source packages is the real cost, not
   the first build (see option B below).
4. **Nothing is reported as working without a real boot or test.** Every
   task closes with its proof (log, CI run, VM capture).
5. Machine rule: one VM at a time, only on damien-pc; heavy builds run in the
   CI queue, not alongside the benches.

## The central choice: where the ordinary packages come from (decision D1)

| Option | What it means | Effort to reach 1.0 | Effort every week after | Independence |
|---|---|---|---|---|
| **A. Debian as upstream** | switch the APT base from Ubuntu to Debian stable (no Canonical archive, no Ubuntu patches); our kernel and our core packages on top | small (weeks) | low: Debian security team does the CVE work | from Ubuntu: total; from Debian: none for ordinary packages |
| **B. Hybrid (recommended)** | our own archive. We build from source: kernel, toolchain, BusyBox, init pieces, udev/libsystemd, Xorg/Mesa stack, Openbox, NetworkManager, PipeWire, our runtime and shell (~60-100 source packages). The other ~500 are rebuilt **from Debian sources** in our factory, signed by us, and follow Debian's security fixes | medium (months) | medium: rebuild when Debian publishes a fix; only our ~100 need our own CVE watch | complete for everything that defines Winlux; Debian remains a *source* supplier, never a runtime dependency |
| **C. Fully our own** | our own recipes for all ~600 source packages from upstream tarballs (LFS-style) | very large (a year or more) | high: a security team of our own | complete |

The external roadmap asks for C. Our recommendation is **B now, with C as a
direction**: each package moves from "rebuilt Debian source" to "our recipe"
when we have a reason (a patch, a performance gain, a security need). This
is the "keep an upstream base for ordinary packages" path already raised
with damien.

Why Debian rather than Ubuntu as the source supplier: same .deb format and
tools (dpkg/APT are Debian's), no Canonical patches or branding to strip, no
Snap, a community security team, and source packages under the same licences.
The 437 Ubuntu-patched versions go back to their Debian version; the few
Ubuntu-only packages (language packs, Netplan, keyring) disappear.

## Steps

### Step 1: toolchain and build isolation (phase 1)
Bootstrap Binutils, GCC, glibc, Linux headers and Rust from verified upstream
tarballs in `core/toolchain/`, inside an isolated container on the CI. Output:
a minimal root that can compile itself. Ubuntu may remain the **build host**;
nothing from it lands in the output (checked by comparing every file of the
output against our recipes). Gate: the toolchain rebuilds itself and
`cargo build -p winlux` works with it.

### Step 2: the Winlux kernel (phase 2)
Upstream Linux LTS with a Winlux config. Method: start from upstream
`x86_64_defconfig` and enable, as modules, the drivers listed in
`scripts/hardware-modules.list`, `hardware-module-dirs.list` and
`hardware-essentials.list`, plus what the init loads by name (virtio, HID,
storage, `dm_crypt`…). Compare `lsmod` from real machines (portable, damien-pc,
ProBook) against our config. Sign with a Winlux key. Package as
`winlux-kernel` exactly as today, so `build-live-iso.sh` changes only its input.
Gate: the **current Ubuntu-based ISO** boots with our kernel instead of
Ubuntu's, in one VM, and passes the existing boot tests. This is the first
visible win and the lowest-risk swap.

### Step 3: minimal system without Ubuntu (phase 3)
A root built only from our archive: BusyBox/coreutils, bash, util-linux, kmod,
udev (D3), dbus, our init and shim, NetworkManager, OpenSSH client. `os-release`
says Winlux. Gate: boots to a console with storage, network and USB, in the VM.

### Step 4: our archive and factory (phases 4 and 5)
Repository layout, signing key kept off the CI runners (D4), channels
`stable`/`testing`/`dev`, SBOM per image, source archive for the GPL offer.
The command interface the external roadmap describes (`winlux install / remove
/ update / rollback / repair / doctor`) wraps APT and `winlux-ab`; the store
and Settings already do most of it. Forgejo CI builds the recipes; a version
and CVE watcher opens issues on Forgejo.

### Step 5: hardware stack (phase 6)
Mesa, Vulkan, VA-API, PipeWire, BlueZ, firmware from `linux-firmware.git`,
NVIDIA through DKMS signed with our MOK key (`winlux-drivers` keeps its
"signed" and "dkms" paths, the "signed" one now meaning ours).

### Step 6: runtime, desktop, installer (phases 7, 8, 9)
Rebuild, then re-test: the runtime's unit and VM suites, the Windows programs
that work today (compatibility list), the shell, the installer on BIOS, UEFI
and UEFI-32. Code changes expected: host checks, archive URLs,
`base=ubuntu-resolute` in manifests, Ubuntu package names in
`winlux-drivers.py`, `build-openbox.sh` source, language packs.

### Step 7: updates and the switch for existing users (phase 10)
The base change is delivered as one A/B update: the new slot is written from
the new image, the user's `/etc/winlux`, accounts and `/home` are carried
over, the old slot stays bootable. Decision D7 decides whether we support
in-place migration or only fresh installs.

### Step 8: hardening, performance, tests, switch (phases 11-14)
Hardening flags from step 4 on; measurements against
`BASELINE_BENCHMARKS.md`; the full matrix; Ubuntu leaves `master` only when
phase 14's criteria hold.

## Decisions (damien, 21 December 2026)

Goal restated by damien: Winlux becomes a genuinely independent Linux
distribution, not a derivative of Ubuntu or Debian. Debian and upstream
projects may be used as **verified sources**; no Ubuntu or Debian binary
repository may be needed by the final system.

| Id | Decision | Status |
|---|---|---|
| D1 | **Hybrid (option B).** Strategic components built and maintained by us; the others rebuilt from verified upstream or Debian sources, in our infrastructure, served from our repositories, versions and dependencies controlled by Winlux, signed by Winlux. dpkg, APT and the .deb format are kept; no new package manager. Automated watch of Debian, Ubuntu and upstream security updates. The 437 Ubuntu-patched packages are reviewed **one by one** (keep, replace or drop each patch; never drop blindly: some fix vulnerabilities or hardware) | decided |
| D2 | **Progressive Secure Boot.** Short term: Winlux signing infrastructure, manual key enrolment (MOK) documented, boot with Secure Boot off supported, the current Ubuntu-based Secure Boot left intact. Medium term: our own GRUB, kernel and needed modules signed, full chain of trust, key revocation and rotation, private keys outside ordinary CI runners. Long term: a Winlux shim, its documentation and audit, the official shim review, a signature recognised by UEFI firmware if accepted. Never blocks the other work | decided |
| D3 | **Keep systemd's udev**; our init stays the official init. No rewrite, no fork without a technical reason. Analyse why BlueZ, PipeWire and polkit pull the `systemd` package and whether fewer components can be installed without hurting function, security or maintenance. Removing the `systemd` package is not a priority while it never runs as PID 1 | decided |
| D4 | Where the archive and the private keys live | **partly decided**: private keys outside ordinary CI runners (D2). Still open: which machine or token holds the primary key, and where the public repository is hosted |
| D5 | Display | **decided 21/12 (19:15 UTC)**: Winlux's own display server (compositor), written by us, speaking the public Wayland protocol, with Xwayland for X11 programs. Built on a proven open-source compositor library rather than from zero (rule: no reinventing). Xorg stays the shipped default until the new server is proven on the bench and on real machines; the Windows runtime gets a Wayland back end |
| D6 | **AppArmor kept** at first; compatibility to check with our init, our kernel and the Windows runtime; confinement profiles for Windows executables developed progressively; no SELinux without a demonstrated benefit. Note: today the image ships `libapparmor1` only, no `apparmor` userspace and no profiles; the Ubuntu kernel has the AppArmor LSM. So "keep" means: enable it in our kernel and add the userspace and profiles | decided |
| D7 | **Progressive migration** of current installations: personal data, installed applications and settings kept, Ubuntu packages replaced progressively, dependencies checked, restore on failure. No promise of migration without reinstallation until it has been demonstrated | decided |
| D8 | Naming | **decided 21/12**: the system is "Winlux" and the kernel is named Winlux too (`winlux-kernel`, release suffix `-winlux`); no "Winlux Core" name. Numbering of the base: not discussed, the current versions continue |

### Order of work (damien, 21/12)

1. Finish the phase 0 baseline measurements (CORE-0.6).
2. Update the roadmap with the decisions.
3. Check D1-D8 and report those still open (D4, D5).
4. Create the experimental branch.
5. Kernel build.
6. Kernel .deb packages (image, modules, headers).
7. Boot test with our init and initramfs.
8. Windows runtime check.
9. Performance and compatibility versus the Ubuntu kernel.
10. Independent build environment.
11. Vulnerability watch infrastructure.
12. Progressive rebuild of the system packages.

Standing rules: master is never broken, no feature removed, no silent
regression, no unnecessary fork, no reinvented open source component, no phase
closed without proof, a successful build is not a working system, tests are
never bent to pass, Windows compatibility stays the priority, every important
decision is written down. The transition stays progressive, measurable and
reversible.

### Experimental branch

`core/main` on the Forgejo holds the base work. It is merged from `master`
regularly and only merged back into `master` in pieces that do not change the
shipped image (documents, scripts that nothing calls yet), or behind an
explicit build option, until phase 14.

## Contradictions with the external roadmap (our line applies)

| External roadmap | Winlux line |
|---|---|
| systemd as init/services, systemd-boot as an option | our init, our `systemctl` shim, GRUB only |
| Wayland + XWayland, X11 in transition | X11 only |
| "DEB or RPM, to be evaluated" | .deb with dpkg/APT, already used everywhere |
| new top-level folders (`runtime/`, `desktop/`, `installer/`, `updater/`, `packages/dependency-resolver`) | current layout; new `core/` folder only; APT's resolver |
| Btrfs snapshots *or* A/B | A/B slots already exist (`winlux-ab.py`); Btrfs not adopted |
| Independent numbering 0.1 → 1.0 | D8 |
| `winlux install/remove/…` package CLI as a new tool | thin wrapper over APT and `winlux-ab`, the store stays the main interface |
| Public ProtonDB-like database | already partly done: compatibility list and `store-windows-valides.json`; extend rather than rebuild |

Points of agreement worth keeping: Linux LTS kernel, glibc, GCC/LLVM/Rust,
udev, Mesa, PipeWire/WirePlumber, NetworkManager, BlueZ, linux-firmware,
signed and restorable updates, reproducible builds, security from the start,
no regression accepted, and the agent rules (they match ours).
