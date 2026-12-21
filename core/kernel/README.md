# Winlux kernel (`winlux-kernel`, experimental)

Upstream Linux, built by Winlux from kernel.org sources. Roadmap tasks
CORE-2.1 to CORE-2.13 in `docs/core/WINLUX_CORE_ROADMAP.md`. Lives on the
Forgejo branch `core/main` only; the shipped image still uses Ubuntu's kernel.

| File | Role |
|---|---|
| `kernel.env` | version (6.18 LTS line), Winlux revision, pinned signer fingerprints |
| `reference/` | Ubuntu 7.0 kernel configuration used as the hardware reference, with its provenance |
| `config/winlux.config` | the only deliberate differences from the reference, each with its reason |
| `build.sh` | download, signature check, configuration, `make bindeb-pkg`, checks |
| `config-report.py` | what Kconfig kept, dropped or added compared with the reference |
| `check-modules.py` | drivers the initramfs and the essential-hardware list need, present or not (fails the build if one is missing) |
| `Dockerfile` | Debian build environment: the host distribution plays no part |
| `.github/workflows/kernel.yml` | Forgejo job on the 302 runner, started by hand |

## Build

On the Forgejo, run the "Kernel" workflow on `core/main` (Actions, or the
API `POST /repos/damien/winlux/actions/workflows/kernel.yml/dispatches`).
Never on damien's desktop machines: it uses 16 CPUs and up to 10 GB of RAM.
The packages and reports stay in `~/winlux-kernel/<run>-<commit>/` on the
302 (five most recent builds kept).

Output: `linux-image-<version>-winlux_<version>-<rev>_amd64.deb` (kernel and
signed, zstd-compressed modules), `linux-headers-…deb`, `linux-libc-dev…deb`,
the final `.config`, `config-report.txt`, `modules-report.txt`,
`SOURCE-SHA256`, `SHA256SUMS`.

## Checks done at build time

1. The tarball's `.sign` signature (over the uncompressed tar) must be valid
   and made by one of the pinned primary keys (Greg Kroah-Hartman for
   stable/longterm, Linus Torvalds for mainline), keys fetched from
   kernel.org's WKD.
2. Every line of `config/winlux.config` must survive `olddefconfig`
   (otherwise `config-report.py` fails).
3. All 30 drivers the boot initramfs loads and all 134 "module" lines of
   `scripts/hardware-essentials.list` must be present (built in or module).

A successful build only proves that the kernel compiles and carries these
drivers. Booting, hardware and the Windows runtime are proved by CORE-2.7 to
CORE-2.9, in a VM and then on real machines.

## Known gaps of the first build

- Modules are signed with a key generated for each build: DKMS modules
  (NVIDIA) cannot be signed with it, and Secure Boot with lockdown will not
  accept an unsigned third-party module. CORE-2.11 and CORE-2.12.
- No Rust and no BTF debug information (see the fragment). BPF tools that
  need BTF will not work on this kernel until CORE-1.x pins the toolchain.
- 6.18 is older than the 7.0 Ubuntu kernel shipped today: hardware added in
  7.x is listed in `config-report.txt` ("enabled in the reference, not in the
  final config"). CORE-2.1 compares with the next longterm line once
  kernel.org names it.
- Boot test (CORE-2.7): `scripts/build-live-iso.sh` takes another kernel with
  `WINLUX_KERNEL=<vmlinuz> WINLUX_KERNEL_RELEASE=<release>
  WINLUX_MODULES_ROOT=<extracted linux-image .deb>` (the directory holding
  `lib/modules/<release>`); unset, it uses the host's kernel as before. The
  installed system's kernel package (`stage-apt-root.py`) is not switched yet.
