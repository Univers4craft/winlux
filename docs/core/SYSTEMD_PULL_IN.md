# Why the systemd package is installed (D3 analysis, 21/12/2026)

Decision D3: Winlux keeps systemd's `udev`; our init stays PID 1; removing
the `systemd` package is not a priority. This page records exactly what
pulls the package in, so the cost of removing it later is known.

Source: `var/lib/dpkg/status` of the APT base built on 21/12/2026
(Ubuntu Resolute, systemd 259.9-0ubuntu0.1).

## Who depends on `systemd`

| Package | Dependency on systemd | What it really needs |
|---|---|---|
| `bluez` | `systemd \| systemd-standalone-sysusers \| systemd-sysusers`, `udev` | only `systemd-sysusers` (creates its system users at install) |
| `pipewire` | `systemd \| systemd-standalone-sysusers \| systemd-sysusers` | only `systemd-sysusers` |
| `polkitd` | `systemd \| systemd-standalone-sysusers \| systemd-sysusers`, `libsystemd0` | `systemd-sysusers`, and the library (kept anyway) |
| `network-manager-openvpn` | `systemd \| systemd-standalone-sysusers \| systemd-sysusers` | only `systemd-sysusers` |
| `udev` | `libsystemd-shared (=)`, `systemd \| …-sysusers` | the shared library and `systemd-sysusers` |
| `netplan.io`, `netplan-generator` | `systemd (>= 258~)`, `udev` | the real package: netplan generates systemd-networkd/NetworkManager files. Pulled only by `network-manager` (Ubuntu's packaging) |
| `libpam-systemd` | `systemd (=)`, `systemd-sysv` | logind's PAM module; nothing depends on it, it comes in as a Recommends. Useless without logind, which never runs |
| `systemd-sysv` | `systemd (=)` | provides `/usr/sbin/init`, `halt`, `poweroff`, `reboot`, `shutdown` as systemd links; comes in only with `libpam-systemd` |

## Findings

1. BlueZ, PipeWire, Polkit and the OpenVPN plugin do **not** need systemd:
   they accept `systemd-standalone-sysusers`, a small package that only
   creates system users and groups. No code of theirs requires systemd to
   run (they already run on Winlux without it).
2. The only hard dependency is `netplan.io`, and it exists because Ubuntu's
   `network-manager` depends on it. A Winlux rebuild of `network-manager`
   (phase 4, D1 hybrid) without that dependency removes it.
3. `libpam-systemd` + `systemd-sysv` are dead weight (807 KiB) and a risk:
   `systemd-sysv` owns `/usr/sbin/init`, `reboot`, `poweroff`, which our
   init and our shim replace. Dropping them from the image is the first
   cheap step (CORE-4.x), once the image build stops installing
   Recommends for them.
4. `udev` stays (D3). It needs `libsystemd-shared` but not the `systemd`
   package itself once `systemd-standalone-sysusers` satisfies its last
   alternative.

Order if the package is removed one day: drop `libpam-systemd` and
`systemd-sysv`; rebuild `network-manager` without `netplan.io`; install
`systemd-standalone-sysusers`; check that `apt` keeps `systemd` out. To be
checked first: that `systemd-standalone-sysusers` is built for Resolute and
that no maintainer script calls `systemctl` beyond what our shim handles.
