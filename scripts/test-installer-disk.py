#!/usr/bin/python3
"""Installer partitioning on slow or busy disks (HP ProBook 6450b).

Without a disk: subprocess is mocked. Checks that a parted call has more than
30 s, that a timeout or a failure is explained in the installer's language with
the tool's own message, that every partition of the disk is released (umount,
swapoff) before it is rewritten, that the whole table is written by a single
parted call, and that the error page offers « Réessayer ».
With DISPLAY (xvfb-run), also drives the real error page and its Retry button.
"""
import importlib.util
import os
import subprocess
import sys
import tempfile
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
os.environ["WINLUX_OSK_ROOT"] = tempfile.mkdtemp(prefix="winlux-disk-root-")
spec = importlib.util.spec_from_file_location("installer", os.path.join(HERE, "winlux-installer.py"))
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)
real_detect_disks = installer.detect_disks
installer.detect_disks = lambda: []

fails = 0


def ok(cond, msg):
    global fails
    print(("OK   " if cond else "ÉCHEC ") + msg)
    fails += 0 if cond else 1


installer.TRANSLATIONS  # noqa: B018

# 0. The compressed swap (zram) is never offered as a disk (#1787).
lsblk_vm = ('{"blockdevices":[{"name":"zram0","size":2576351232,"model":null,"tran":null,"type":"disk",'
            '"ro":false,"serial":null,"rota":false},{"name":"vda","size":17179869184,"model":null,'
            '"tran":"virtio","type":"disk","ro":false,"serial":null,"rota":true}]}')
with mock.patch.object(installer, "live_medium_disk", return_value=None), \
        mock.patch("subprocess.check_output", return_value=lsblk_vm):
    found = real_detect_disks()
ok([d["path"] for d in found] == ["/dev/vda"], f"zram0 écarté, seul /dev/vda proposé ({[d['path'] for d in found]})")
import winlux_autoinstall  # noqa: E402
ok(winlux_autoinstall.resolve_disk("auto", found) == found[0], "disk: auto choisit /dev/vda")
os.environ.pop("LANG", None)

# 1. Timeout: long enough for an old disk, then a French message with dmesg lines.
ok(installer.DISK_TOOL_TIMEOUT >= 120, f"délai de parted assez long ({installer.DISK_TOOL_TIMEOUT} s)")
seen = {}


def slow(argv, **kw):
    if argv[0] == "dmesg":
        return subprocess.CompletedProcess(argv, 0, stdout="[ 12.0] ata1.00: failed command: WRITE FPDMA QUEUED\n"
                                                  "[ 13.0] usb 1-1: new device\n"
                                                  "[ 14.0] sd 0:0:0:0: [sda] tag#3 timing out command\n")
    seen["timeout"] = kw.get("timeout")
    raise subprocess.TimeoutExpired(argv, kw.get("timeout"))


with mock.patch("subprocess.run", side_effect=slow):
    try:
        installer.run_disk_tool(["parted", "-s", "/dev/sda", "--", "mklabel", "gpt"], "/dev/sda")
        ok(False, "dépassement signalé")
    except installer.DiskError as e:
        text = str(e)
        ok("n'a pas répondu à temps" in text and "/dev/sda" in text, "dépassement expliqué en français")
        ok("timed out" not in text, "pas de message brut en anglais")
        ok("ata1.00: failed command" in text and "[sda] tag#3" in text, "lignes du noyau sur le disque jointes")
        ok("usb 1-1" not in text, "lignes du noyau sans rapport écartées")
ok(seen.get("timeout") == installer.DISK_TOOL_TIMEOUT, "délai transmis à subprocess")

# 2. Failure: parted's own stderr is shown, with a hint when the disk is in use.
for busy_fr in ("Erreur: Au moins une partition de /dev/sda est en cours d’utilisation.",
                "wipefs: erreur : /dev/sda : échec d'initialisation de l'analyse: Périphérique ou ressource occupé"):
    with mock.patch("subprocess.run", side_effect=subprocess.CalledProcessError(1, ["parted"], stderr=busy_fr)):
        try:
            installer.run_disk_tool(["parted"], "/dev/sda")
        except installer.DiskError as e:
            ok("encore utilisée" in str(e), f"disque occupé reconnu en français : {busy_fr[:40]}")
busy = ("Error: Partition(s) 1 on /dev/sda have been written, but we have been unable to inform the kernel "
        "of the change, probably because it/they are in use.")
with mock.patch("subprocess.run", side_effect=subprocess.CalledProcessError(1, ["parted"], output="", stderr=busy)):
    try:
        installer.run_disk_tool(["parted", "-s", "/dev/sda", "--", "mklabel", "gpt"], "/dev/sda")
        ok(False, "échec signalé")
    except installer.DiskError as e:
        text = str(e)
        ok("a échoué (code 1)" in text, "échec de parted en français avec son code")
        ok("unable to inform the kernel" in text, "message de parted affiché")
        ok("encore utilisée" in text and "Réessayer" in text, "conseil disque occupé + Réessayer")

err = subprocess.CalledProcessError(1, ["parted", "-s", "/dev/sda"], stderr="Error: boom")
ok("a échoué" in installer.command_failure_text(err) and "boom" in installer.command_failure_text(err),
   "échec générique : commande entière et sortie d'erreur")

# 3. release_disk: umount, swapoff, then refuses clearly if something still holds the disk.
calls = []
uses = [[("/dev/sda1", "/run/winlux/win-import/sda1"), ("/dev/sda2", "swap")], [], []]
with mock.patch.object(installer, "disk_uses", side_effect=lambda d: uses.pop(0)), \
        mock.patch("subprocess.run", side_effect=lambda a, **k: calls.append(a) or
                   subprocess.CompletedProcess(a, 0)):
    installer.release_disk("/dev/sda")
ok(["umount", "/run/winlux/win-import/sda1"] in calls, "partition montée démontée")
ok(["swapoff", "/dev/sda2"] in calls, "swap du disque coupé")
with mock.patch.object(installer, "disk_uses", return_value=[("/dev/sda1", "/media/x")]), \
        mock.patch("subprocess.run", return_value=subprocess.CompletedProcess([], 1)):
    try:
        installer.release_disk("/dev/sda")
        ok(False, "disque occupé refusé")
    except installer.DiskError as e:
        ok("/dev/sda1 : /media/x" in str(e) and "encore utilisé" in str(e), "disque occupé : ce qui le tient est nommé")

# 4. Whole disk: one parted call for the table, after release_disk.
order = []
fake = mock.Mock()
with mock.patch.object(installer, "release_disk", side_effect=lambda d: order.append("release")), \
        mock.patch.object(installer, "run_disk_tool", side_effect=lambda a, d, **k: order.append(a)), \
        mock.patch.object(installer, "reread_partitions"), \
        mock.patch.object(installer, "wait_for_block", side_effect=lambda p, **k: p):
    layout = installer.InstallerApp.partition_full_disk(fake, "/dev/sda", False)
parted = [a for a in order if a != "release" and a[0] == "parted"]
ok(order[0] == "release", "disque libéré avant wipefs")
ok(len(parted) == 1 and "mklabel" in parted[0] and parted[0].count("mkpart") == 3, "table écrite en un seul parted")
ok(layout["root"] == "/dev/sda3" and layout["esp"] == "/dev/sda2", "partitions attendues")

# 4b. The reason follows the language chosen in the installer (Italian here),
# even when the tool itself only speaks English.
installer.tr._lang = "it_IT"
io = "Error: Input/output error during write on /dev/sda"
with mock.patch("subprocess.run", side_effect=subprocess.CalledProcessError(1, ["parted"], stderr=io)):
    try:
        installer.run_disk_tool(["parted", "-s", "/dev/sda", "--", "mklabel", "gpt"], "/dev/sda")
    except installer.DiskError as e:
        text = str(e)
        ok("non è riuscito" in text and "potrebbe essere danneggiato" in text, "raison en italien")
        ok("Dettagli tecnici" in text and io in text, "message de l'outil rangé dans les détails techniques")
with mock.patch("subprocess.run", side_effect=slow):
    try:
        installer.run_disk_tool(["parted"], "/dev/sda")
    except installer.DiskError as e:
        ok("non ha risposto in tempo" in str(e), "dépassement en italien")
installer.tr._lang = "fr_FR"
src = open(os.path.join(HERE, "winlux-installer.py"), encoding="utf-8").read()
ok('os.environ["LANGUAGE"] = f"{tr._lang}:{tr._lang[:2]}"' in src, "outils lancés dans la langue choisie")

# 4c. A disk too small for the system is refused before anything is erased,
# and a full disk during the copy is named as such (#1225).
system = 3144456192  # live system of the 23/12/2026 ISO, measured with du
need = installer.required_disk_bytes(system)
ok(4 * 1024**3 < need < 8 * 1024**3, f"taille minimale raisonnable ({need // 1024**2} Mio)")
ok(installer.required_disk_bytes(system, luks=True) > need, "le chiffrement demande la partition /boot en plus")
ok(installer.required_disk_bytes(0) == 0, "taille inconnue : pas de refus")


class Small:
    config = {"luks_enabled": False}
    system_size = system


small = {"path": "/dev/sda", "size": 3 * 1024**3}
large = {"path": "/dev/sda", "size": 8 * 1024**3}
installer.tr._lang = "it_IT"
text = installer.InstallerApp.disk_too_small_text(Small(), small)
ok(text is not None and "troppo piccolo" in text and "non è stato cancellato nulla" in text,
   "disque de 3 Go refusé, en italien")
ok(installer.InstallerApp.disk_too_small_text(Small(), large) is None, "disque de 8 Go accepté")
full = subprocess.CalledProcessError(1, ["cp", "-a", "/run/winlux/live/lower/.", "/target/"],
                                     stderr="cp: error writing '/target/usr/lib/libz3.so.4': No space left on device\n")
text = installer.command_failure_text(full)
ok("Il disco è pieno" in text and "No space left" in text, "disque plein expliqué, détail de cp joint")
installer.tr._lang = "fr_FR"
with mock.patch("subprocess.run", return_value=subprocess.CompletedProcess([], 0, stdout="3144456192\t/x\n")):
    ok(installer.system_size_bytes(HERE) == 3144456192, "taille du système lue avec du")
ok('stderr=subprocess.PIPE, text=True, errors="replace")' in src, "erreurs de cp gardées pour la page d'erreur")

# 4d. Sizes in the chosen language (#1227).
installer.tr._lang = "fr_FR"
ok(installer.human_size(3 * 1024**3) == "3,0 Go", "taille en français : 3,0 Go")
installer.tr._lang = "en_US"
ok(installer.human_size(3 * 1024**3) == "3.0 GB", "taille en anglais : 3.0 GB")
installer.tr._lang = "it_IT"
ok(installer.human_size(5.7 * 1024**3) == "5,7 GB", "taille en italien : 5,7 GB")
ok(installer.human_size(None) == "?", "taille inconnue")
installer.tr._lang = "fr_FR"

# 4e. Dual-boot and manual mode need sfdisk; the image ships it (#1229).
import runpy  # noqa: E402
packages = runpy.run_path(os.path.join(HERE, "prepare-apt-base.py"), run_name="winlux_test")["PACKAGES"]
for tool, package in (("parted", "parted"), ("sfdisk", "fdisk"), ("wipefs", "util-linux"),
                      ("ntfsresize", "ntfs-3g"), ("mkfs.ext4", "e2fsprogs"), ("mkfs.fat", "dosfstools"),
                      ("efibootmgr", "efibootmgr")):
    ok(package in packages, f"l'image contient {tool} (paquet {package})")
ok(installer.DUALBOOT_TOOLS == ("ntfsresize", "sfdisk"), "le dual-boot vérifie ntfsresize et sfdisk")
with mock.patch("shutil.which", side_effect=lambda t: None if t == "sfdisk" else "/usr/sbin/" + t):
    ok(installer.missing_tools(installer.DUALBOOT_TOOLS) == ["sfdisk"], "sfdisk manquant repéré")
    import winlux_partitioner as wp  # noqa: E402
    windows = '{"blockdevices":[{"name":"sda","children":[{"name":"sda1","fstype":"vfat"},{"name":"sda3","fstype":"ntfs"}]}]}'

    def no_sfdisk(argv, **kw):
        if argv[0] == "sfdisk":
            raise FileNotFoundError(2, "No such file", "sfdisk")
        return subprocess.CompletedProcess(argv, 0, stdout=windows)
    with mock.patch("subprocess.run", side_effect=no_sfdisk):
        ok(wp.read_disk("/dev/sda", 64 * 1024**3) is None, "table illisible : pas d'« espace libre » sur un disque Windows")
installer.tr._lang = "it_IT"
ok("sfdisk" in installer.tr("part_dualboot_tools", tools="sfdisk") and "Windows non verrà modificato"
   in installer.tr("part_dualboot_tools", tools="sfdisk"), "dual-boot refusé, raison en italien")
installer.tr._lang = "fr_FR"
ok('return tr("err_tool_missing"' in src, "programme absent : phrase traduite")
ok('"scroll-event", self._scroll_page_not_scale' in src, "la molette fait défiler la page, pas le curseur")

# 4f. Import page: « 1 fichier », plural from 2 (#1234).
ok(installer.tr("import_desktop", count=1, size="8,0 o", files=installer.tr("import_files_one", count=1))
   == "Fichiers du Bureau (1 fichier, 8,0 o)", "import : 1 fichier au singulier")
ok("3 fichiers" in installer.tr("import_documents", count=3, size="1 Mo",
                                files=installer.tr("import_files_many", count=3)), "import : pluriel à partir de 2")
ok(src.count('"import_files_one" if count == 1 else "import_files_many"') == 1, "la page d'import choisit la forme")
# 4g. Dual-boot: the firmware entry is named Winlux, not GRUB (#1233).
ok('efi_args = ["--bootloader-id=winlux", "--no-nvram"]' in src
   and "efi_boot_entry(layout[\"esp\"], shared_loader)" in src, "dual-boot : entrée UEFI « Winlux »")

# 4h. Every failure gets our own sentence, never a raw Python message (#1238).
import errno  # noqa: E402
import time  # noqa: E402
import re  # noqa: E402
installer.ERROR_LOG = os.path.join(tempfile.mkdtemp(prefix="winlux-err-"), "errors.log")
installer.tr._lang = "it_IT"
cases = {
    "pieno": OSError(errno.ENOSPC, "No space left on device", "/target/usr/lib/x"),
    "scollegato": OSError(errno.ENODEV, "No such device"),
    "sola lettura": OSError(errno.EROFS, "Read-only file system", "/target"),
    "memoria del computer è piena": MemoryError(),
    "manca il programma «sfdisk»": FileNotFoundError(errno.ENOENT, "No such file or directory", "sfdisk"),
    "ha rifiutato un passaggio": FileNotFoundError(errno.ENOENT, "No such file or directory", "/target/etc/x"),
    "errore imprevisto": KeyError("username"),
}
for words, error in cases.items():
    text = installer.explain_error(error)
    ok(words in text and not text.startswith("[Errno") and "Traceback" not in text,
       f"{type(error).__name__} expliqué en italien ({words})")
try:
    {}["username"]
except KeyError as raised:
    text = installer.explain_error(raised)
ok(installer.ERROR_LOG in text and "KeyError" in text and os.path.isfile(installer.ERROR_LOG)
   and "Traceback" in open(installer.ERROR_LOG, encoding="utf-8").read(),
   "erreur imprévue : trace complète dans le journal, chemin donné")
ok(installer.explain_error(RuntimeError("Phrase déjà traduite.")) == "Phrase déjà traduite.",
   "nos propres messages passent tels quels")
installer.tr._lang = "fr_FR"
ok("install_error(str(" not in src and "self.install_error(explain_error(e))" in src,
   "plus aucun message Python brut vers la page d'erreur")


class Broken:
    """run_installation with a bug inside: the thread ends on the error page."""
    shown = []

    def _run_installation(self):
        {}["username"]

    def safe_release_target(self):
        pass

    def install_error(self, message):
        self.shown.append(message)


installer.InstallerApp.run_installation(Broken())
ok(Broken.shown and "erreur imprévue" in Broken.shown[0], "bogue dans l'installation : page d'erreur, pas de silence")


class Detect:
    disk_partitions = {}
    detected_os = {}

    refresh_partition_page = apply_answer_disk = None

    def detect_luks_support(self):
        raise OSError(errno.EIO, "Input/output error")


with mock.patch.object(installer, "detect_disks", return_value=[{"path": "/dev/sda"}]), \
        mock.patch.object(installer, "detect_partitions", side_effect=ValueError("table abîmée")), \
        mock.patch.object(installer, "detect_hardware_summary", return_value={}), \
        mock.patch.object(installer, "system_size_bytes", return_value=0), \
        mock.patch.object(installer.GLib, "idle_add"):
    d = Detect()
    installer.InstallerApp.bg_detect(d)
ok(d.detect_done and d.disk_partitions["/dev/sda"] == [] and d.luks_supported is False,
   "détection : un disque illisible ne bloque pas la page")
ok("sys.excepthook = " in src and "threading.excepthook = " in src, "filet pour les pages et les fils")

# 4i. cryptsetup in the live session: no wait for udev (#1245), old volumes closed (#1246).
ok(installer.cryptsetup_env().get("DM_DISABLE_UDEV") == "1", "cryptsetup sans attente d'udev")
calls = re.findall(r'subprocess\.run\(\["cryptsetup".*?\)\n', src, re.S)
ok(len(calls) >= 4 and all("env=cryptsetup_env()" in c for c in calls),
   "chaque appel à cryptsetup passe DM_DISABLE_UDEV")
sysroot = tempfile.mkdtemp(prefix="winlux-sys-")
for name, files in {"dm-0": {"dm/name": "coffre-ancien", "dm/uuid": "CRYPT-LUKS2-abc-coffre"},
                    "dm-1": {"dm/name": "vg-home", "dm/uuid": "LVM-xyz"}}.items():
    os.makedirs(f"{sysroot}/{name}/dm"); os.makedirs(f"{sysroot}/{name}/holders")
    for rel, value in files.items():
        with open(f"{sysroot}/{name}/{rel}", "w") as f:
            f.write(value + "\n")
os.symlink("../../dm-1", f"{sysroot}/dm-0/holders/dm-1")
installer.SYS_BLOCK = sysroot
runs = []
with mock.patch.object(installer.subprocess, "run", side_effect=lambda cmd, **kw: runs.append((cmd, kw))), \
        mock.patch.object(installer.shutil, "which", return_value="/usr/sbin/x"):
    installer.close_holder("dm-0")
ok([c for c, _ in runs] == [["dmsetup", "remove", "vg-home"], ["cryptsetup", "close", "coffre-ancien"]]
   and runs[1][1]["env"]["DM_DISABLE_UDEV"] == "1",
   "ancien volume chiffré ouvert : fermé (le volume posé dessus d'abord)")
installer.SYS_BLOCK = "/sys/block"

# 4j. The work folder (kernel + initramfs copies, in RAM) goes away, never under a mount (#1247).
work = tempfile.mkdtemp(prefix="winlux-gui-install.")
os.makedirs(f"{work}/target"); open(f"{work}/vmlinuz", "wb").write(b"x" * 1024)
mounts = os.path.join(tempfile.mkdtemp(), "mounts")
open(mounts, "w").write(f"/dev/sda2 {os.path.realpath(work)}/target ext4 rw 0 0\n")
ok(not installer.remove_work_dir(work, mounts) and os.path.isfile(f"{work}/vmlinuz"),
   "dossier de travail gardé tant que la cible est montée")
open(mounts, "w").write("/dev/sda2 /mnt ext4 rw 0 0\n")
ok(installer.remove_work_dir(work, mounts) and not os.path.exists(work), "dossier de travail supprimé ensuite")
ok("remove_work_dir(getattr(self, \"_work\", None))" in src, "nettoyage à chaque fin, réussie ou non")
init = open(os.path.join(HERE, "build-live-iso.sh"), encoding="utf-8").read()
block = init[init.index("Session live (clé USB) : pas de mise"):]
ok(block.index("live/lower") < block.index("winlux-sysupdate --tick") < block.index("\nfi\n"),
   "pas d'apt automatique en session live (#1248)")

# 4k. A program kept a folder of the disk open: ended before unmounting (#1249).
busy_dir = tempfile.mkdtemp(prefix="winlux-busy-")
# Detached like a file manager of the session (not a child of ours: no zombie left).
subprocess.run(["sh", "-c", "sleep 60 >/dev/null 2>&1 &"], cwd=busy_dir, check=True)
time.sleep(0.3)
holders = installer.programs_in(busy_dir)
ok(len(holders) == 1 and os.getpid() not in holders, "programme ouvert dans la partition trouvé (et pas l'installateur)")
ok(installer.stop_programs_in(busy_dir) and not installer.programs_in(busy_dir), "programme arrêté")
calls = []
results = iter([1, 0])
with mock.patch.object(installer, "disk_uses", side_effect=[[("/dev/sda1", "/mnt/a")], [], []]), \
        mock.patch.object(installer, "stop_programs_in", return_value=True) as stopped, \
        mock.patch("subprocess.run", side_effect=lambda a, **k: calls.append(a) or
                   subprocess.CompletedProcess(a, next(results) if a[0] == "umount" else 0)):
    installer.release_disk("/dev/sda")
ok(stopped.called and calls.count(["umount", "/mnt/a"]) == 2 and ["umount", "-l", "/mnt/a"] not in calls,
   "partition occupée : programmes arrêtés puis vrai démontage")

# 4l. Disk unplugged or broken during the copy: our sentence first (#1250).
installer.tr._lang = "it_IT"
eio = subprocess.CalledProcessError(1, ["cp", "-a", "/x/.", "/t/"],
                                    stderr="cp: cannot create directory '/t/usr': Input/output error")
installer.INSTALL_DISK["path"] = "/dev/winlux-test-gone"
text = installer.explain_error(eio)
ok(text.startswith("Il disco ha smesso di rispondere") and "Input/output error" in text.split("\n\n", 2)[-1],
   "disque débranché : phrase italienne d'abord, sortie de cp sous les détails")
both = subprocess.CalledProcessError(1, ["cp"], stderr="cp: x: Read-only file system\ncp: y: Input/output error")
ok(installer.explain_error(both).startswith("Il disco ha smesso di rispondere"),
   "disque disparu : « débranché » l'emporte sur lecture seule")
installer.INSTALL_DISK["path"] = "/dev/null"
ok(installer.explain_error(eio).startswith(installer.tr("err_disk_io_hint")), "disque présent mais en erreur : conseil E/S")
rofs = subprocess.CalledProcessError(1, ["cp"], stderr="cp: cannot create '/t/a': Read-only file system")
ok(installer.explain_error(rofs).startswith(installer.tr("err_disk_ro_hint")), "disque en lecture seule reconnu")
installer.INSTALL_DISK.clear()
installer.tr._lang = "fr_FR"

# 4m. Encrypted boot: only our prompt, the phrase through a pipe (#1258).
live_init = open(os.path.join(HERE, "winlux-live-init.sh"), encoding="utf-8").read()
ok("--key-file=-" in live_init and "--tries 1" not in live_init and "stty -echo" in live_init
   and "Phrase secrète incorrecte" in live_init, "déverrouillage : invite Winlux seule, sans écho")
# A VT resets echo when its last open file closes: stty and read share one open (#1461).
prompt = live_init[live_init.index("saisissez la phrase secrète"):live_init.index("Phrase secrète incorrecte")]
ok('stty -echo <"$tty"' not in prompt and 'read -r phrase <"$tty"' not in prompt
   and prompt.index("{\n") < prompt.index("\"$B\" stty -echo") < prompt.index("read -r phrase") < prompt.index('} <"$tty"'),
   "phrase masquée : stty et read dans une seule ouverture du terminal")

# 4n. Firmware that drops the « Winlux » entry (#1360).
esp = tempfile.mkdtemp(prefix="winlux-esp-")
ok(installer.write_shell_startup(esp, "BOOT") and os.path.isfile(f"{esp}/EFI/BOOT/WINLUX.ID"),
   "startup.nsh posé avec la marque Winlux")
nsh = open(f"{esp}/startup.nsh", newline="").read()
ok("\r\n" in nsh and "fs%i:\\EFI\\BOOT\\WINLUX.ID" in nsh and "\\EFI\\BOOT\\BOOTX64.EFI" in nsh
   and "endfor" in nsh, "le shell UEFI relance BOOTX64.EFI de la partition marquée")
open(f"{esp}/startup.nsh", "w").write("echo autre\r\n")
ok(not installer.write_shell_startup(esp, "BOOT") and open(f"{esp}/startup.nsh").read() == "echo autre\n",
   "un startup.nsh étranger n'est pas remplacé")
installer.write_shell_startup(esp, "winlux")
ok(os.path.isfile(f"{esp}/EFI/winlux/WINLUX.ID"), "partition partagée : marque dans EFI/winlux")
etc = tempfile.mkdtemp(prefix="winlux-etc-")
ok(installer.remember_efi_entry(f"{etc}/winlux/efi-entry", "9766dd5e-02", "\\EFI\\BOOT\\BOOTX64.EFI")
   and open(f"{etc}/winlux/efi-entry").read() == "PARTUUID=9766dd5e-02\nLOADER=\\EFI\\BOOT\\BOOTX64.EFI\nLABEL=Winlux\n",
   "partition EFI et chargeur notés pour winlux-efi-entry")
ok(not installer.remember_efi_entry(f"{etc}/x", "", "y"), "sans PARTUUID : rien d'écrit")
ok("winlux-efi-entry repair" in init and "winlux-efi-entry.sh" in init, "entrée réparée à chaque démarrage du système installé")

# 5. Translations in the 6 languages.
for key in ("btn_retry", "err_disk_timeout", "err_disk_failed", "err_disk_busy", "err_disk_in_use_hint",
            "err_disk_kernel", "err_command_failed", "err_command_timeout", "err_tool_details",
            "err_disk_io_hint", "err_disk_ro_hint", "err_disk_too_small", "err_no_space_hint",
            "error_subtitle_untouched", "error_subtitle_written", "step_failed", "err_tool_missing",
            "error_subtitle_kept", "part_type_full_erase_os", "part_type_dualboot_recommended",
            "import_files_one", "import_files_many", "err_disk_gone", "err_no_memory", "err_permission",
            "err_system", "err_unexpected", "err_log_saved", "err_unexpected_page"):
    langs = [lang for lang, table in installer.TRANSLATIONS.items() if key in table]
    ok(len(langs) >= 6, f"{key} traduit ({len(langs)} langues)")

# 6. Error page: cross, no Reboot, Retry back to the summary. Only under
# xvfb-run (never on a real screen).
if os.environ.get("DISPLAY") and "xvfb-run" in os.environ.get("XAUTHORITY", ""):
    from gi.repository import GLib, Gtk  # noqa: E402
    app = installer.InstallerApp()
    app.cleanup_windows_import = lambda: None

    def pump(seconds):
        end = GLib.get_monotonic_time() + int(seconds * 1e6)
        while GLib.get_monotonic_time() < end:
            while Gtk.events_pending():
                Gtk.main_iteration_do(False)
            GLib.usleep(20000)

    def check():
        try:
            # Windows on the disk: keeping it is preselected, erasing it says so (#1230).
            disk = {"path": "/dev/sda", "name": "sda", "size": 64 * 1024**3, "model": "Test", "type": "HDD"}
            esp = {"path": "/dev/sda1", "number": 1, "parttype": installer.ESP_PARTTYPE, "fstype": "vfat",
                   "size": 260 * 1024**2, "label": "", "start": 1024**2}
            app.hw_info = {"uefi": True}
            app.disk_partitions["/dev/sda"] = [esp]
            app.detected_os["/dev/sda"] = [{"partition": "/dev/sda3", "number": 3, "os_name": "Windows",
                                            "size": 63 * 1024**3, "label": "Windows", "bitlocker": False,
                                            "min_size": 2 * 1024**3}]
            with mock.patch("shutil.which", return_value="/usr/sbin/tool"):
                app.select_disk(disk)
            pump(0.2)
            ok(app.type_dualboot_rb.get_active() and app.config["install_type"] == "dualboot",
               "Windows présent : dual-boot présélectionné")
            ok("efface Windows" in app.type_full_rb.get_label(), "l'option d'effacement dit qu'elle efface Windows")
            app.type_full_rb.set_active(True)
            with mock.patch("shutil.which", return_value="/usr/sbin/tool"):
                app.select_disk(disk)
            ok(app.type_full_rb.get_active(), "le choix de l'utilisateur est respecté")
            app.config["install_type"] = "dualboot"
            app.disk_written = True
            app.install_error("x")
            pump(0.2)
            ok("Windows et vos autres partitions restent en place" in app.done_sub.get_text(),
               "échec en dual-boot : la page dit que Windows reste")
            app.config["install_type"] = "full"
            app.disk_written = False
            app.install_error("Le disque /dev/sda (3,0 Go) est trop petit pour Winlux.")
            pump(0.3)
            sub = app.done_sub.get_text()
            ok("Rien n'a encore été écrit" in sub and "fermez l'installateur" not in sub,
               "disque intact : la page le dit et ne demande pas de fermer")
            ok(app.step_labels[-1].get_text().strip() == "14. Échec", "barre latérale : Échec, pas Terminé")
            app.disk_written = True
            app.install_error("La commande « parted » a échoué (code 1).")
            pump(0.3)
            ok("ne démarrera pas tant que" in app.done_sub.get_text(), "disque déjà écrit : la page le dit")
            ok(app.done_icon.get_text() == "✕", "page d'erreur : croix")
            ok(app.done_retry_btn.get_visible() and not app.done_reboot_btn.get_visible(),
               "page d'erreur : Réessayer visible, Redémarrer caché")
            app.done_retry_btn.clicked()
            pump(0.3)
            ok(installer.STEP_KEYS[app.current_step] == "summary", "Réessayer ramène au résumé")
            ok(app.done_icon.get_text() == "✓" and not app.done_retry_btn.get_visible(),
               "page de fin remise à neuf")
            ok(app.step_labels[-1].get_text().strip() == "14. Terminé", "barre latérale remise à neuf")
        except Exception as exc:  # noqa: BLE001
            ok(False, f"exception : {exc}")
        finally:
            app.quit()

    app.connect("activate", lambda _a: GLib.timeout_add(600, lambda: check() or False))
    app.run([])
else:
    print("(sans xvfb-run : page d'erreur non pilotée)")

sys.exit(1 if fails else 0)
