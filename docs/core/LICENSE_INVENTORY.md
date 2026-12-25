# Licence inventory of the Winlux base (phase 0)

Source: the copyright files (`/usr/share/doc/<package>/copyright`) of the 909
packages of the APT base of 21 December 2026, read by
`scripts/core-inventory.py`. Each package's licences and class are in
`dependency-inventory.json` (`licenses`, `license_class`). This is a first,
mechanical pass to plan the work. It is not legal advice, and every package
we rebuild ourselves gets its licence checked again from its upstream source.

## Winlux's own code

- Winlux (runtime, shell, scripts): **GPL-3.0-or-later** (`LICENSE`,
  `runtime/Cargo.toml`).
- Rust crates compiled into `winlux`: `libc`, `png`, `x11rb` and their
  dependencies, MIT or Apache-2.0 (`NOTICES`).
- Fonts, sounds, icons, wallpapers: made by us or under a free licence
  (`NOTICES`, `docs/IDENTITE-VISUELLE.md`); no Microsoft material
  (`AGENTS.md`, brand section).

## Base packages by licence class

A package is classed by the most demanding licence found in its copyright
file. Most packages carry several licences (for instance GPL-2+ for the tools,
LGPL for the library, permissive for bundled code).

| Class | Packages | Meaning for an independent Winlux |
|---|---:|---|
| Strong copyleft (GPL, AGPL) | 577 | redistribution of binaries requires the corresponding source (or a written offer) for each version we ship |
| Weak copyleft (LGPL, MPL) | 95 | source of the library itself; linking from GPL-3 Winlux is fine |
| Permissive (MIT, BSD, ISC, Apache, zlib, public domain…) | 187 | keep the copyright notices |
| Non-free firmware and microcode | 16 | redistributable binary blobs, each under its vendor's terms; no source exists |
| To verify | 34 | copyright file missing in the image (the doc folder is a symlink to another package's, e.g. `libstdc++6`, `cpp-15`, `parted`, `kmod`, `xfdesktop4`) or a licence name the script does not normalise (X.Org libraries, `fontconfig`) |

Most frequent licence names (a package counts once per name): GPL-2.0 (427),
LGPL-2.x (341), MIT (263), GPL-3.0 (207), BSD-3-Clause (201), Public domain
(125), Apache-2.0 (112), BSD-2-Clause (103), MIT/X11-style (101), ISC (96),
LGPL-3.0 (76), CC0 (62), Zlib (44), BSL-1.0 (37), GFDL (37), MPL-2.0 (26),
OFL-1.1 (16), AGPL-3.0 (7). The full count is in
`dependency-inventory.json` (`summary.license_families`).

### Non-free firmware (16 packages)

`amd64-microcode`, `intel-microcode`, `firmware-sof-signed` and the 13
`linux-firmware-*` packages (AMD, Intel, NVIDIA, Qualcomm, MediaTek, Realtek,
Broadcom, Marvell, misc). About 464 MiB installed. They are needed for Wi-Fi,
GPUs, sound and CPU fixes on real hardware. Upstream `linux-firmware.git`
documents each blob's licence in its `WHENCE` file; an independent Winlux
ships them from that tree with the matching licence texts, and states it on
the download page.

### Points to settle before we redistribute our own builds

1. **GPL source offer.** Today `scripts/list-gpl-sources.py` lists the Ubuntu
   source packages of the image, and Ubuntu's archive hosts the sources.
   Once we build packages ourselves, *we* must host the exact sources of
   every binary we ship, for as long as the GPL requires (3 years for a
   written offer). Plan a source archive next to the package repository.
2. **Kernel.** GPL-2.0-only. Our kernel config and patches are published with
   the source tarball of each kernel we ship.
3. **NVIDIA proprietary driver.** Not redistributable in a modified form and
   not in the image today: installed on demand from the vendor or the
   archive (`winlux-drivers`). Keep it that way: never in the ISO.
4. **GRUB and GPL-3 with Secure Boot.** GRUB is GPL-3.0; signing it is
   allowed, and users keep the ability to enrol their own keys (MOK).
   `docs/SECURE-BOOT.md` already documents personal keys.
5. **Codecs.** `ffmpeg` and its libraries are built by Ubuntu without the
   non-free options (LGPL/GPL build). Our own build must keep the same
   configuration (`--enable-gpl`, no `--enable-nonfree`), and patent-encumbered
   encoders stay out unless a lawyer says otherwise.
6. **Fonts.** OFL fonts (Cascadia, Liberation, Carlito, Caladea, DejaVu, WQY)
   can be bundled but not sold alone; keep their licence files.
7. **Branding.** Ubuntu's trademark policy is why `winlux-brand-image.sh`
   replaces names and logos today; a Winlux-built base removes the question.
8. **"To verify" list** (34 packages): read each upstream licence when the
   package enters our build recipes.

## Compilable from source

Every one of the 909 packages comes from a Debian-format source package that
Ubuntu publishes, and from an upstream project with public sources: nothing in
the base is binary-only except the 16 firmware and microcode packages. The
`buildable_from_source` field of the inventory is `true` for the 893 others;
the practical question is the build effort, which `MIGRATION_PLAN.md`
addresses.
