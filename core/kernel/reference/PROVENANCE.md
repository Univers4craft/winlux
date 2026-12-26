# Provenance of the reference kernel configuration

`ubuntu-7.0.0-44-generic.config` is the build configuration of the Ubuntu
kernel `7.0.0-44-generic` (upstream Linux 7.0.14), copied unchanged on
21 December 2026 from `/boot/config-7.0.0-44-generic` of the build machine
damien-pc.

| Field | Value |
|---|---|
| Installed by | Ubuntu package `linux-modules-7.0.0-44-generic`, version `7.0.0-44.44~24.04.1` |
| Source package | `linux-hwe-7.0` (Ubuntu kernel team), GPL-2.0 like the Linux kernel |
| SHA-256 | `d302f2fbed84b78593043047d7b736aa54aa4f53eeca1463b22e45bf7927cf88` |

Why this file: damien's decision of 21/12/2026 (point 5) takes the Ubuntu
configuration as the **hardware compatibility reference** for the first
Winlux kernel. The images shipped so far use the same `7.0.0-*-generic`
series (Ubuntu 26.04 build of the same kernel line), so it is the
configuration our users' hardware has been tested with.

Licence: a kernel `.config` is generated from the Kconfig files of the Linux
source tree and is distributed by Ubuntu inside its GPL-2.0 kernel source
package; it contains no code. Keeping it here, with this note, is compatible
with Winlux's GPL-3.0-or-later repository (the file itself stays under the
kernel's GPL-2.0 terms).

How it is used: `core/kernel/build.sh` copies it to `.config`, applies the
Winlux fragment `core/kernel/config/winlux.config` with the kernel's own
`scripts/kconfig/merge_config.sh`, then `make olddefconfig`. Options that do
not exist in the chosen LTS (Ubuntu-only `CONFIG_UBUNTU_*`, newer 7.x
drivers) are dropped by Kconfig and listed in the build's
`config-report.txt`.

Not used from Ubuntu: its kernel patches (CORE-2.3 lists them before any is
kept), its signing certificates (`debian/canonical-certs.pem`), its version
signature.

Follow-up: the image's own kernel comes from the Ubuntu 26.04 build of the
same series; when that configuration is at hand, compare both
(`diff` of `=y`/`=m` symbols) and record the result here.
