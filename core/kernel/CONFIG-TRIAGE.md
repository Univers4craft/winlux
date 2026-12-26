# Ubuntu 7.0 options absent from the Winlux 6.18 kernel (triage, 22/12/2026)

`config-report.txt` of the first green build (Kernel run 51053066776, Linux
6.18.70) lists 184 options enabled in the Ubuntu 7.0 reference that the
final configuration does not have. Sorted:

| Group | Options (examples) | Effect for Winlux users | Action |
|---|---|---|---|
| Hardware added in 7.x | ASUS_ARMOURY, AYANEO_EC, UNIWILL_LAPTOP, RTW89_8852AU/CU (USB Wi-Fi), SND_SOC_SOF_NOVALAKE, HID_RAPOO, DELL_DW5826E_RESET, VIDEO_AMD_ISP4_CAPTURE, new sensors, LEDs, regulators, DSA switches | Recent gaming handhelds, some 2026 laptops, two USB Wi-Fi adapters and Nova Lake audio are not supported by 6.18 | Follow the next longterm line (CORE-2.13); list in the release notes of the Winlux kernel |
| Needs debug information (BTF) | SCHED_CLASS_EXT, IO_URING_BPF, NET_SCH_BPF, PROBE_EVENTS_BTF_ARGS, DEBUG_INFO_BTF_MODULES | No sched_ext schedulers (gaming), no BPF tracing with types | Turn BTF on once build time is measured with it (needs `dwarves`, about +30 % build) |
| Rust in the kernel | RUST_*, RUSTC_HAS_*, RUST_FW_LOADER_ABSTRACTIONS | Nothing today on x86 desktops | Later, with a pinned toolchain (CORE-1.x) |
| Renamed or folded into always-on in 7.x | NFS_V4_1/4_2 family, TRANSPARENT_HUGEPAGE_*_NEVER, CRYPTO_LIB_*, IOMMU_PT_*, GENERIC_PT | **NFS 4.1 and 4.2 clients were off**: NAS shares mounted as NFS 4.1+ would fail | NFS_V4_1 and NFS_V4_2 forced on in the fragment; the rest is internal |
| Value not accepted upstream | ANDROID_BINDER_IPC=m, ANDROID_BINDERFS=m (Ubuntu patch) | No Android app containers | Built in by the fragment |
| Ubuntu-only | UBUNTU_HOST, UBUNTU_ODM_DRIVERS, LOCK_DOWN_IN_SECURE_BOOT | Lockdown is not switched on automatically under Secure Boot | Lockdown decision in CORE-2.3 / D2 |
| New 7.x infrastructure | LIVEUPDATE, KEXEC_HANDOVER, PCI_TSM, PCI_IDE, TSM, CXL_ATL, XE_VFIO_PCI, VFIO_PCI_DMABUF | Servers and confidential computing; nothing for desktops | None |

Lesson: `config-report.py` compares names, so an option that 7.0 no longer
names (because it became unconditional) but 6.18 still asks for is set to
its 6.18 default without being reported. The NFS case was found by hand;
the next step is to diff the final configuration against a 6.18-era
Ubuntu configuration as well.
