# Winlux base measurements

`measure-baseline.sh` records the reference figures of an installed Winlux
(CORE-0.6) and is rerun unchanged on the Winlux kernel (CORE-2.9) and on the
independent base (phase 12), so the numbers compare.

## Protocol

Machine and VM (21/12/2026 reference):

| Item | Value |
|---|---|
| Host | damien-pc, Intel i5-1235U, KVM, nothing else heavy running (CI reduced to one job, no other VM) |
| VM | QEMU `q35`, `-cpu host`, 4 vCPU, 4096 MiB, no swap, UEFI (OVMF 4M), `virtio-vga` 1600x900, virtio disk and network, `intel-hda` with a null audio backend, USB tablet and keyboard |
| Disk | qcow2 overlay on an installed system (`/home/damien/wlx-vm/os/a/disk.qcow2`: v0.2.22 installed by autoinstall, account `testeur`, French, password at login) |
| Script | `core/bench/measure-baseline.sh 60 3` (60 s idle window, 3 repetitions) |

Steps:

1. Boot. The init prints `WINLUX_BOOT_MS` and `WINLUX_BOOT_PHASES` on the
   serial console: kernel start to the `desktop` stage (firmware and GRUB are
   not counted). Three boots, all kept.
2. Log in at the lock screen, open the Terminal from the search box, start
   the bench relay loop (`/home/damien/wlx-vm/os/srv.py`), and wait until
   the session is at least 3 minutes old.
3. Run the script once "at rest" (first run after login), then again after
   the applications have been launched once (warm caches).
4. Power off with ACPI, keep the serial logs and the outputs in
   `docs/core/baseline-<date>/`.

What the script measures: memory from `/proc/meminfo` (used =
`MemTotal - MemAvailable`), CPU busy share from `/proc/stat` over the idle
window with the per-process ticks, processes and daemons, disk use and dpkg
size, time from launch to a new visible window (`xdotool`, then the window is
closed), wall time of Windows console programs from `/opt/winlux/tests`.

Known limits: timers have 10 ms resolution (`/proc/uptime`: the image's
`date` is rust-coreutils and ignores `%3N`); the relay's terminal stays open
during the idle window; window timing stops when the window is mapped, not
when it has finished painting.
