# Migration plan: from the Ubuntu base to the Winlux base

Status: **proposal** (phase 0). It turns the external 15-phase roadmap into a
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

## Decisions that belong to damien

| Id | Question | Recommendation |
|---|---|---|
| D1 | Source of ordinary packages: A (Debian), B (hybrid), C (all ours) | **B**, moving packages to C one by one |
| D2 | Secure Boot: our own shim through shim-review and Microsoft signing (months, public review, requires an organisation), MOK enrolment by the user, or Secure Boot off | keep Ubuntu's signed chain **only** until ours is signed; start shim-review early because it is slow |
| D3 | Device manager: udev from systemd sources, eudev, or libudev-zero + mdev | udev from systemd sources (best hardware support, no systemd PID 1) |
| D4 | Where the archive and the signing key live (Forgejo container 302, a public host, an offline key) | public mirror for packages, offline primary key, CI holds only a subkey |
| D5 | Wayland | not in this plan (X11 line); revisit only after 1.0 |
| D6 | Mandatory access control (AppArmor or SELinux) | AppArmor later, for services and for the Windows runtime sandbox |
| D7 | Existing installations: migrate in place by A/B update, or fresh install only | in-place A/B migration, with a fresh-install fallback |
| D8 | Separate numbering for the base (Core 0.1 … 1.0) as the external roadmap proposes | keep Winlux's version for users; the base gets an internal version in manifests only |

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
