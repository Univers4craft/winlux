#!/usr/bin/python3
"""Jeux de démarrage d'un Winlux installé (#182) : noyau et initramfs.

    winlux-kernel-sets status        état (clé=valeur)
    winlux-kernel-sets migrate-grub  met grub.cfg au format des jeux (une fois)

Le jeu stable garde les noms d'origine, /boot/vmlinuz et
/boot/winlux-initramfs.cpio.gz : tout outil qui lit ou réécrit grub.cfg
(pilotes, mise en veille prolongée, réparation du démarrage) trouve toujours
un noyau qui démarre. Les autres jeux sont posés à côté,
/boot/vmlinuz-<id> et /boot/winlux-initramfs-<id>.cpio.gz, sans jamais
écraser celui qui démarre.

/boot/grub/winlux-kernel.env (bloc d'environnement GRUB de 1024 octets) dit
lequel démarrer : `wlx_stable` (suffixe du jeu stable, vide pour les noms
d'origine), `wlx_prev` (jeu précédent, entrée « noyau précédent »),
`wlx_try` et `wlx_try_set` (jeu à l'essai). Le fichier est toujours remplacé
en entier par renommage ; GRUB n'y écrit que `wlx_try=0` (save_env) avant de
démarrer le jeu à l'essai, avec panic=10. Un noyau qui plante ou n'atteint
jamais le bureau ne sert donc qu'une fois : le démarrage suivant reprend le
jeu stable, sans rien demander à personne.

winlux-ab s'en sert : `stage` à la préparation d'une mise à jour, `confirm`
quand le bureau a tenu, `revert` au retour sur la réserve.
"""
import gzip
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(os.environ.get("WINLUX_AB_ROOT", "/"))
BOOT = ROOT / "boot"
ENV = BOOT / "grub/winlux-kernel.env"
GRUB = BOOT / "grub/grub.cfg"
CMDLINE = Path(os.environ.get("WINLUX_CMDLINE", "/proc/cmdline"))
ENV_SIZE = 1024
ENV_HEADER = "# GRUB Environment Block\n"
VARIABLES = ("wlx_stable", "wlx_prev", "wlx_try", "wlx_try_set",
             "wlx_stable_release", "wlx_prev_release", "wlx_try_release")
SUFFIX = re.compile(r"(-[A-Za-z0-9._+]{1,64})?")
MARKER = "winlux-kernel.env"
KEYMAP = "etc/boot.kmap"
# Marge laissée libre sur /boot après l'écriture d'un jeu.
BOOT_MARGIN = 16 * 1024 * 1024


def kernel(suffix=""):
    return BOOT / f"vmlinuz{suffix}"


def initramfs(suffix=""):
    return BOOT / f"winlux-initramfs{suffix}.cpio.gz"


# ── Bloc d'environnement GRUB ───────────────────────────────────────────

def read_env(path=None):
    path = path or ENV
    try:
        text = path.read_text(errors="replace")
    except OSError:
        return {}
    values = {}
    for line in text.splitlines():
        if line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        if key in VARIABLES:
            values[key] = value
    # Un suffixe illisible ne doit jamais faire démarrer un fichier inattendu.
    for key in ("wlx_stable", "wlx_prev", "wlx_try_set"):
        if not SUFFIX.fullmatch(values.get(key, "")):
            values[key] = ""
    return values


def env_block(values):
    lines = "".join(f"{key}={values[key]}\n" for key in VARIABLES if values.get(key, "") != "")
    for key in VARIABLES:
        if any(c in str(values.get(key, "")) for c in "\n\\"):
            raise ValueError(f"valeur interdite pour {key}")
    body = (ENV_HEADER + lines).encode()
    if len(body) > ENV_SIZE:
        raise ValueError("bloc d'environnement GRUB trop long")
    return body + b"#" * (ENV_SIZE - len(body))


def durable_replace(path, data):
    """Écrit `data` dans un fichier voisin, fsync, renomme, fsync du dossier."""
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(f".{path.name}.tmp")
    with open(temporary, "wb") as handle:
        handle.write(data)
        handle.flush()
        os.fsync(handle.fileno())
    temporary.replace(path)
    descriptor = os.open(path.parent, os.O_RDONLY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def write_env(values):
    """Bloc réécrit sur place, comme grub-editenv (#1379) : GRUB ne rejoue pas
    le journal ext4, un renommage pas encore reporté lui laisserait l'ancien
    fichier, et save_env écrirait dans des blocs peut-être déjà réutilisés.
    Le renommage ne sert qu'à la création."""
    data = env_block(values)
    try:
        descriptor = os.open(ENV, os.O_WRONLY | os.O_NOFOLLOW)
    except FileNotFoundError:
        durable_replace(ENV, data)
        return
    try:
        if os.fstat(descriptor).st_size != len(data):
            raise OSError("taille inattendue")
        os.pwrite(descriptor, data, 0)
        os.fsync(descriptor)
    except OSError:
        os.close(descriptor)
        descriptor = None
        durable_replace(ENV, data)
    finally:
        if descriptor is not None:
            os.close(descriptor)


def durable_copy(source, target):
    temporary = target.with_name(f".{target.name}.tmp")
    shutil.copyfile(source, temporary)
    with open(temporary, "rb") as handle:
        os.fsync(handle.fileno())
    temporary.replace(target)


# ── grub.cfg ────────────────────────────────────────────────────────────

PRELUDE_VERSION = "# winlux-kernel-sets prélude 3"
PRELUDE = PRELUDE_VERSION + """
# Noyau à démarrer (#182, scripts/winlux-kernel-sets.py) : le jeu stable,
# ou une seule fois le jeu à l'essai. wlx_try=0 est écrit avant de le tenter :
# s'il plante (panic=10) ou s'éteint avant le bureau, le démarrage suivant
# reprend le jeu stable. save_env impossible : on ne tente rien.
set wlx_stable=
set wlx_prev=
set wlx_try=
set wlx_try_set=
set wlx_panic=
search --no-floppy --fs-uuid {uuid} --set=root
if [ -f /boot/grub/winlux-kernel.env ]; then
    load_env -f /boot/grub/winlux-kernel.env wlx_stable wlx_prev wlx_try wlx_try_set
fi
set wlx_set="$wlx_stable"
if [ "$wlx_try" = 1 ]; then
    if [ -n "$wlx_try_set" ]; then
        set wlx_try=0
        if save_env -f /boot/grub/winlux-kernel.env wlx_try; then
            # Chargé une fois ici : un noyau que GRUB refuse (fichier abîmé,
            # « invalid magic number ») n'est jamais choisi, l'entrée du
            # bureau démarre alors le jeu stable (#1365).
            if linux /boot/vmlinuz${{wlx_try_set}}; then
                if initrd /boot/winlux-initramfs${{wlx_try_set}}.cpio.gz; then
                    set wlx_set="$wlx_try_set"
                    set wlx_panic="panic=10 winlux.kernel_try=1"
                fi
            fi
        fi
    fi
fi
"""


def entries(lines):
    """(début, fin) des blocs « menuentry » de premier niveau (fin incluse)."""
    blocks, start = [], None
    for index, line in enumerate(lines):
        if start is None and line.startswith("menuentry "):
            start = index
        elif start is not None and line.rstrip() == "}":
            blocks.append((start, index))
            start = None
    return blocks


def upgrade_prelude(text):
    """Prélude d'une version précédente remplacé par l'actuel (menus déjà migrés)."""
    lines = text.split("\n")
    start = next((i for i, l in enumerate(lines) if l.startswith("# Noyau à démarrer (#182")), None)
    end = next((i for i, l in enumerate(lines) if l.startswith("menuentry ")), None)
    if start is None or end is None or start > end:
        return None
    uuid = next((m.group(1) for l in lines[start:end]
                 if (m := re.match(r"search --no-floppy --fs-uuid (\S+) --set=root\s*$", l))), None)
    if uuid is None:
        return None
    if start > 0 and lines[start - 1].startswith("# winlux-kernel-sets prélude"):
        start -= 1
    # winlux-boot-menu.sh pose le verrou du menu (#237) avant la première ligne
    # « if » ou « search », donc parfois au milieu de l'ancien prélude : il est
    # gardé, sinon « e » au menu rouvrirait un shell root.
    kept = [l for l in lines[start:end]
            if l.startswith(("set superusers=", "password", "# Entrées du menu en lecture seule",
                             "# demandent un compte sans mot de passe"))]
    new = "\n".join(lines[:start] + kept + PRELUDE.format(uuid=uuid).rstrip("\n").split("\n") + lines[end:])
    locks = lambda t: sum(1 for l in t.split("\n") if l.startswith(("set superusers=", "password")))
    if locks(new) != locks(text):
        return None
    return new


def migrate_grub_text(text):
    """grub.cfg au format des jeux, ou None si ce menu n'est pas celui de Winlux
    (ou n'utilise pas d'initramfs) : on n'y touche pas."""
    if MARKER in text:
        return text if PRELUDE_VERSION in text else upgrade_prelude(text)
    lines = text.split("\n")
    blocks = entries(lines)
    desktop = next(((s, e) for s, e in blocks if lines[s].startswith('menuentry "Winlux Desktop"')), None)
    if desktop is None:
        return None
    body = lines[desktop[0]:desktop[1] + 1]
    if not any(re.match(r"\s*initrd\s.*/boot/winlux-initramfs\.cpio\.gz(\s|$)", line) for line in body):
        return None
    uuid = next((m.group(1) for line in body
                 if (m := re.match(r"\s*search --no-floppy --fs-uuid (\S+) --set=root\s*$", line))), None)
    if uuid is None or not any(re.match(r"\s*linux\s+/boot/vmlinuz\s", line) for line in body):
        return None

    def rewrite(block, variable, panic):
        out = []
        for line in block:
            if re.match(r"\s*linux\s+/boot/vmlinuz\s", line):
                line = line.replace("/boot/vmlinuz ", "/boot/vmlinuz${%s} " % variable, 1)
                if panic:
                    line += " $wlx_panic"
            elif re.match(r"\s*initrd\s", line):
                line = re.sub(r"/boot/winlux-initramfs\.cpio\.gz(?=\s|$)",
                              "/boot/winlux-initramfs${%s}.cpio.gz" % variable, line)
            out.append(line)
        return out

    result, previous_end = [], 0
    for start, end in blocks:
        block = lines[start:end + 1]
        title = block[0]
        result += lines[previous_end:start]
        if previous_end == 0:
            result += PRELUDE.format(uuid=uuid).rstrip("\n").split("\n")
        if title.startswith('menuentry "Winlux Desktop"'):
            result += rewrite(block, "wlx_set", True)
            flags = "--unrestricted " if "--unrestricted" in title else ""
            result += ['if [ -n "$wlx_prev" ]; then',
                       f'menuentry "Winlux (noyau précédent)" {flags}{{']
            result += rewrite(block, "wlx_prev", False)[1:]
            result += ["fi"]
        elif title.startswith('menuentry "Winlux diagnostic"'):
            result += rewrite(block, "wlx_set", True)
        elif title.startswith('menuentry "Winlux secours'):
            # Le secours ne démarre jamais un jeu à l'essai.
            result += rewrite(block, "wlx_stable", False)
        else:
            result += block
        previous_end = end + 1
    result += lines[previous_end:]
    return "\n".join(result)


def grub_check(path):
    tool = shutil.which("grub-script-check")
    if not tool:
        return True
    return subprocess.run([tool, str(path)], capture_output=True).returncode == 0


def migrate_grub():
    """Vrai si grub.cfg sait démarrer les jeux (déjà, ou après mise à niveau)."""
    try:
        text = GRUB.read_text()
    except OSError:
        return False
    new = migrate_grub_text(text)
    if new is None:
        return False
    if new == text:
        return True
    candidate = GRUB.with_name("grub.cfg.kernel-sets-new")
    candidate.write_text(new)
    if not grub_check(candidate):
        candidate.unlink(missing_ok=True)
        print("grub.cfg : version des jeux de démarrage refusée par grub-script-check, ancienne gardée",
              file=sys.stderr)
        return False
    backup = GRUB.with_name("grub.cfg.before-kernel-sets")
    if not backup.exists():
        shutil.copy2(GRUB, backup)
    os.chmod(candidate, os.stat(GRUB).st_mode & 0o7777)
    with open(candidate, "rb") as handle:
        os.fsync(handle.fileno())
    candidate.replace(GRUB)
    return True


# ── initramfs ───────────────────────────────────────────────────────────

def cpio_entries(data):
    """(nom, contenu) de chaque fichier d'une suite d'archives newc."""
    offset = 0
    while offset + 110 <= len(data):
        if data[offset:offset + 6] not in (b"070701", b"070702"):
            # Remplissage entre deux archives concaténées.
            if data[offset:offset + 1] == b"\0":
                offset += 1
                continue
            return
        header = data[offset:offset + 110]
        size = int(header[54:62], 16)
        name_size = int(header[94:102], 16)
        name_start = offset + 110
        name = data[name_start:name_start + name_size - 1].decode(errors="replace")
        body = name_start + name_size
        body += -body % 4
        yield name, data[body:body + size]
        offset = body + size
        offset += -offset % 4


def cpio_newc(entries):
    """Archive newc non compressée depuis des entrées (nom, mode, contenu)."""
    out = bytearray()
    for ino, (name, mode, data) in enumerate(entries + [("TRAILER!!!", 0, b"")], start=1):
        encoded = name.encode() + b"\0"
        fields = [ino, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(encoded), 0]
        out += b"070701" + "".join(f"{v:08x}" for v in fields).encode() + encoded
        out += b"\0" * (-len(out) % 4)
        out += data
        out += b"\0" * (-len(out) % 4)
    return bytes(out)


def boot_keymap(path):
    """Disposition du clavier ajoutée par l'installateur (installation chiffrée), ou None."""
    try:
        data = gzip.decompress(path.read_bytes())
    except (OSError, EOFError, gzip.BadGzipFile):
        return None
    keymap = None
    for name, body in cpio_entries(data):
        if name.lstrip("./") == KEYMAP:
            keymap = body
    return keymap


def with_keymap(initramfs_bytes, keymap):
    if keymap is None:
        return initramfs_bytes
    archive = cpio_newc([("etc", 0o040755, b""), (KEYMAP, 0o100644, keymap)])
    return initramfs_bytes + gzip.compress(archive, mtime=0)


# ── Jeux ────────────────────────────────────────────────────────────────

def digest(data):
    return hashlib.sha256(data).hexdigest()


def same_content(data, path):
    """Même initramfs une fois décompressé (l'en-tête gzip porte une date)."""
    try:
        return gzip.decompress(data) == gzip.decompress(path.read_bytes())
    except (OSError, EOFError, gzip.BadGzipFile):
        return digest(data) == file_digest(path)


def file_digest(path):
    try:
        return digest(path.read_bytes())
    except OSError:
        return ""


def booted_suffix():
    """Suffixe du jeu qui a démarré ce système (BOOT_IMAGE posé par GRUB), ou None."""
    try:
        words = CMDLINE.read_text().split()
    except OSError:
        return None
    for word in words:
        if word.startswith("BOOT_IMAGE="):
            image = word.split("=", 1)[1]
            image = image.split(")", 1)[-1]
            name = image.rsplit("/", 1)[-1]
            if name == "vmlinuz":
                return ""
            if name.startswith("vmlinuz-") and SUFFIX.fullmatch(name[len("vmlinuz"):]):
                return name[len("vmlinuz"):]
    return None


def set_id(version, taken):
    base = "-" + re.sub(r"[^A-Za-z0-9._+]", "_", version)[:60]
    suffix, n = base, 1
    while suffix in taken:
        n += 1
        suffix = f"{base}.{n}"
    return suffix


def stage(vmlinuz, new_initramfs, version, release):
    """Pose un nouveau jeu à côté du jeu stable et le met à l'essai une fois.

    Renvoie (code, message) : "staged", "unchanged" ou "skipped" (menu non
    Winlux, pas d'initramfs, place insuffisante : la mise à jour se fait
    sans changer de noyau)."""
    values = read_env()
    drop_legacy_backups()
    stable = values.get("wlx_stable", "")
    current_kernel, current_initramfs = kernel(stable), initramfs(stable)
    if not current_kernel.is_file() or not current_initramfs.is_file():
        return "skipped", "jeu de démarrage actuel introuvable"
    kernel_bytes = Path(vmlinuz).read_bytes()
    initramfs_bytes = Path(new_initramfs).read_bytes()
    keymap = boot_keymap(current_initramfs)
    if keymap is not None and boot_keymap(Path(new_initramfs)) is None:
        initramfs_bytes = with_keymap(initramfs_bytes, keymap)
    if digest(kernel_bytes) == file_digest(current_kernel) and same_content(initramfs_bytes, current_initramfs):
        clear_try(values)
        return "unchanged", "noyau et initramfs identiques au jeu actuel"
    if not migrate_grub():
        return "skipped", "menu GRUB non pris en charge : noyau inchangé"
    needed = len(kernel_bytes) + len(initramfs_bytes) + BOOT_MARGIN
    # Un ancien jeu à l'essai laisse sa place.
    old_try = values.get("wlx_try_set", "")
    if old_try and old_try not in (stable, values.get("wlx_prev", "")):
        remove_set(old_try)
    if shutil.disk_usage(BOOT).free < needed:
        return "skipped", f"place insuffisante sur /boot ({needed // 1048576} Mio nécessaires)"
    suffix = set_id(version, {"", stable, values.get("wlx_prev", "")})
    durable_replace(kernel(suffix), kernel_bytes)
    durable_replace(initramfs(suffix), initramfs_bytes)
    values.update({"wlx_try": "1", "wlx_try_set": suffix, "wlx_try_release": release})
    if not values.get("wlx_stable_release"):
        values["wlx_stable_release"] = installed_release()
    write_env(values)
    return "staged", f"noyau {release} à l'essai au prochain démarrage ({suffix[1:]})"


def installed_release():
    try:
        return os.uname().release if ROOT == Path("/") else ""
    except OSError:
        return ""


def remove_set(suffix):
    if not suffix:
        return
    for path in (kernel(suffix), initramfs(suffix)):
        path.unlink(missing_ok=True)


def clear_try(values):
    """Plus rien à l'essai ; les fichiers du jeu abandonné sont effacés."""
    old = values.get("wlx_try_set", "")
    if not old and values.get("wlx_try", "") in ("", "0"):
        return
    values.update({"wlx_try": "0", "wlx_try_set": "", "wlx_try_release": ""})
    write_env(values)
    if old not in ("", values.get("wlx_stable", ""), values.get("wlx_prev", "")):
        remove_set(old)


def refresh_legacy(values):
    """Les noms d'origine reprennent le jeu stable, pour les menus anciens et
    les outils de réparation (copie puis renommage, initramfs d'abord)."""
    stable = values.get("wlx_stable", "")
    if not stable:
        return
    for target, source in ((initramfs(), initramfs(stable)), (kernel(), kernel(stable))):
        if source.is_file() and file_digest(source) != file_digest(target):
            # GRUB ne rejoue pas le journal ext4 (#1379) : tant que le
            # renommage n'est pas reporté, il lit encore l'ancien fichier.
            # Un lien le garde entier (blocs non libérés) jusqu'à la mise à
            # jour suivante, qui l'efface (drop_legacy_backups).
            if target.is_file():
                backup = target.with_name(f".{target.name}.previous")
                backup.unlink(missing_ok=True)
                try:
                    os.link(target, backup)
                except OSError:
                    pass
            durable_copy(source, target)


def drop_legacy_backups():
    for target in (initramfs(), kernel()):
        target.with_name(f".{target.name}.previous").unlink(missing_ok=True)


def prune(values):
    keep = {"", values.get("wlx_stable", ""), values.get("wlx_prev", ""), values.get("wlx_try_set", "")}
    for path in BOOT.glob("vmlinuz-*"):
        suffix = path.name[len("vmlinuz"):]
        if SUFFIX.fullmatch(suffix) and suffix not in keep:
            remove_set(suffix)


def confirm():
    """Le bureau a tenu. Démarré sur le jeu à l'essai : il devient stable,
    l'ancien stable devient le précédent. Démarré sur le jeu stable alors
    qu'un jeu était à l'essai : ce noyau n'a pas atteint le bureau.
    Renvoie "promoted", "failed" ou "none"."""
    values = read_env()
    trial = values.get("wlx_try_set", "")
    if not trial:
        return "none"
    if booted_suffix() == trial:
        values.update({"wlx_prev": values.get("wlx_stable", ""),
                       "wlx_prev_release": values.get("wlx_stable_release", ""),
                       "wlx_stable": trial, "wlx_stable_release": values.get("wlx_try_release", ""),
                       "wlx_try": "0", "wlx_try_set": "", "wlx_try_release": ""})
        # Le précédent garde un nom à lui : les noms d'origine vont être réécrits.
        if values["wlx_prev"] == "":
            legacy = set_id("installe", {"", trial})
            durable_copy(initramfs(), initramfs(legacy))
            durable_copy(kernel(), kernel(legacy))
            values["wlx_prev"] = legacy
        write_env(values)
        refresh_legacy(values)
        prune(values)
        return "promoted"
    if values.get("wlx_try", "") == "1":
        # Préparé mais pas encore tenté (aucun redémarrage depuis) : on attend.
        return "none"
    clear_try(values)
    return "failed"


def revert(promoted):
    """Retour sur la réserve, qui n'a les modules que du noyau d'avant cette
    mise à jour : le jeu à l'essai est abandonné et, si cette mise à jour
    avait promu son noyau (`promoted`), le jeu précédent redevient stable.
    Renvoie "reverted", "cleared" ou "none"."""
    values = read_env()
    result = "none"
    if values.get("wlx_try_set", "") or values.get("wlx_try", "") == "1":
        clear_try(values)
        result = "cleared"
    previous = values.get("wlx_prev", "")
    if promoted and values.get("wlx_stable", "") and kernel(previous).is_file() and initramfs(previous).is_file():
        values.update({"wlx_stable": previous, "wlx_stable_release": values.get("wlx_prev_release", ""),
                       "wlx_prev": "", "wlx_prev_release": ""})
        write_env(values)
        refresh_legacy(values)
        prune(values)
        result = "reverted"
    return result


def status():
    values = read_env()
    for key in VARIABLES:
        print(f"{key}={values.get(key, '')}")
    booted = booted_suffix()
    print("booted=" + ("" if booted is None else booted))
    print("grub=" + ("sets" if GRUB.is_file() and MARKER in GRUB.read_text(errors="replace") else "legacy"))
    return 0


def main(argv):
    if len(argv) == 2 and argv[1] == "status":
        return status()
    if len(argv) == 2 and argv[1] == "migrate-grub":
        return 0 if migrate_grub() else 1
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
