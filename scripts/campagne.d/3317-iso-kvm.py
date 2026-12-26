# #3317 : le test QEMU de l'ISO live prend KVM quand le runner l'offre
# (depuis #979, dans tous les modes ; WINLUX_QEMU_ACCEL force l'un ou l'autre).
_t_3317 = (SCRIPTS / "test-live-iso-qemu.sh").read_text(encoding="utf-8")
ok('-accel "$accel"' in _t_3317 and "test -w /dev/kvm" in _t_3317,
   "Test QEMU de l'ISO : KVM si disponible (#3317, #979)")
_g_3317 = (SCRIPTS / "test-terminal-guest.sh").read_text(encoding="utf-8")
ok("WINLUX_LIVE_TERMINAL_TIME=$label" in _g_3317,
   "Test live : durée de chaque terminal sur le port série (#3317)")
_r_3317 = (SCRIPTS.parent / ".github/workflows/release.yml").read_text(encoding="utf-8")
ok("- scripts/test-live-iso-qemu.sh" in _r_3317 and "- scripts/test-terminal-guest.sh" in _r_3317,
   "Release relancée quand le test QEMU de l'ISO ou le test terminal change (#3317)")
