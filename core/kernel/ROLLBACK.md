# Going back to the previous kernel (CORE-2.10, design)

State on 22/12/2026: an installed Winlux boots one kernel, `/boot/vmlinuz`,
from every GRUB entry ("Winlux Desktop", "diagnostic", "secours";
`scripts/winlux-installer.py`). Its modules come from the `winlux-kernel`
package made by `scripts/stage-apt-root.py`. A kernel update replaces both:
if the new kernel does not boot, only the recovery entry and a reinstall
are left. The Winlux kernel must not ship to users before this is fixed.

## Design

1. **Keep one previous kernel.** The kernel package's `postinst` moves the
   running `/boot/vmlinuz` to `/boot/vmlinuz.previous` (with its initramfs
   when the system has one) and keeps `/lib/modules/<previous release>`.
   Older ones are removed: two kernels at most on disk (~250 MB).
2. **GRUB entry only when it exists.** The installer writes
   `if [ -f /boot/vmlinuz.previous ]; then menuentry "Winlux (previous
   kernel)" … fi`, `--unrestricted` like the others, same command line.
3. **Automatic fallback once.** The new kernel is booted with GRUB's
   `next_entry`/`saved_entry` pair: `postinst` sets "boot the new kernel
   once"; the init marks the boot good when the desktop stage is reached
   (`/run/winlux/boot-times` already records it) and only then makes the
   new kernel the default. A failed boot (panic, reset, power off before
   the desktop) comes back on the previous kernel at the next start.
4. **Updates.** `winlux-update-apt.py` already refuses a partial update;
   the kernel package is installed last, so a failure leaves the old one.
5. **Proof before shipping** (CORE-2.10 done only when shown in a VM):
   install the Winlux kernel over the Ubuntu one, boot it; install a kernel
   that panics on purpose (`panic=1` and a missing root driver), check that
   the second boot lands on the previous kernel with the desktop.

## Until then (testers)

On the experimental ISO built by the Release workflow on `core/main`, the
Winlux kernel is the only kernel. To go back, boot the regular Winlux ISO
of the same version: the system on disk is untouched by the live session.
