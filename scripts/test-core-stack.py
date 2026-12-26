#!/usr/bin/python3
"""Pile d'une application Linux plantée (#363) : winlux-core lit, sous le
compte, la pile du fil fautif dans le vidage que le noyau écrit sur son
entrée standard, et l'ajoute à l'entrée du journal (« frame# » module+décalage,
build-id des modules).

Le vidage est fabriqué ici au format du noyau (ELF ET_CORE x86_64 : en-têtes,
note PT_NOTE avec NT_PRSTATUS et NT_FILE, puis les segments PT_LOAD), sans
vrai plantage. Vérifié aussi sur un vrai vidage du noyau : mêmes cadres que
systemd-coredump, frame par frame (PR, notes de test).
"""
import importlib.util
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import threading

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("winlux_core", HERE / "winlux-core.py")
core = importlib.util.module_from_spec(spec)
spec.loader.exec_module(core)
work = Path(tempfile.mkdtemp())
failures = []


def ok(condition, label):
    print(("OK    " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def note(name, kind, desc):
    pad = lambda b: b + b"\0" * (-len(b) % 4)
    return struct.pack("<III", len(name) + 1, len(desc), kind) + pad(name + b"\0") + pad(desc)


def elf_module(path, build_id):
    """Petit ELF partagé avec une note GNU de build-id."""
    desc = note(b"GNU", 3, build_id)
    head = b"\x7fELF" + bytes([2, 1, 1]) + b"\0" * 9 + struct.pack(
        "<HHIQQQIHHHHHH", 3, 62, 1, 0, 64, 0, 0, 64, 56, 1, 64, 0, 0)
    phdr = struct.pack("<IIQQQQQQ", 4, 4, 120, 0, 0, len(desc), len(desc), 4)
    path.write_bytes(head + phdr + desc)


LIB = 0x7F0000000000
STACK = 0x7FFF00000000


def make_core(lib_path, rbp_chain=True, maps_path=None):
    """Vidage au format du noyau : la pile du fil fautif contient une chaîne
    de pointeurs de cadre (ou seulement des adresses de retour)."""
    rsp = STACK + 0x100
    stack = bytearray(0x1000)
    put = lambda addr, value: stack.__setitem__(slice(addr - STACK, addr - STACK + 8), struct.pack("<Q", value))
    if rbp_chain:
        # rbp → [rbp]=cadre suivant, [rbp+8]=adresse de retour
        frames = [STACK + 0x200, STACK + 0x300, STACK + 0x400]
        for i, bp in enumerate(frames):
            put(bp, frames[i + 1] if i + 1 < len(frames) else 0)
            put(bp + 8, LIB + 0x1000 + 0x10 * (i + 1))
        rbp = frames[0]
    else:
        put(rsp + 0x18, LIB + 0x1abc)
        put(rsp + 0x40, 0x1234)  # pas une adresse de code
        rbp = 0
    regs = [0] * 27
    regs[core.REG_RBP], regs[core.REG_RIP], regs[core.REG_RSP] = rbp, LIB + 0x1005, rsp
    prstatus = b"\0" * core.PR_REG + struct.pack("<27Q", *regs) + b"\0" * 8
    maps = [(LIB, LIB + 0x1000, 0), (LIB + 0x1000, LIB + 0x3000, 1)]
    name = str(maps_path or lib_path).encode()
    nt_file = struct.pack("<QQ", len(maps), 0x1000) + b"".join(struct.pack("<QQQ", *m) for m in maps) + (name + b"\0") * len(maps)
    notes = note(b"CORE", 1, prstatus) + note(b"CORE", 0x46494C45, nt_file)
    loads = [(LIB, 0x1000, 4, b""), (LIB + 0x1000, 0x2000, 5, b""), (STACK, 0x1000, 6, bytes(stack))]
    phnum = 1 + len(loads)
    offset = 64 + 56 * phnum
    note_off = offset
    offset += len(notes)
    phdrs = [struct.pack("<IIQQQQQQ", 4, 0, note_off, 0, 0, len(notes), 0, 4)]
    body = notes
    for vaddr, size, flags, data in loads:
        phdrs.append(struct.pack("<IIQQQQQQ", 1, flags, offset, vaddr, 0, len(data), size, 0x1000))
        body += data
        offset += len(data)
    head = b"\x7fELF" + bytes([2, 1, 1]) + b"\0" * 9 + struct.pack(
        "<HHIQQQIHHHHHH", 4, 62, 1, 0, 64, 0, 0, 64, 56, phnum, 64, 0, 0)
    return head + b"".join(phdrs) + body


def through_pipe(data, fn):
    """Le vidage arrive par un tube, comme depuis le noyau."""
    r, w = os.pipe()

    def writer():
        try:
            os.write(w, data)
        except BrokenPipeError:
            pass
        finally:
            os.close(w)
    t = threading.Thread(target=writer)
    t.start()
    with os.fdopen(r, "rb") as stream:
        result = fn(stream)
    t.join()
    return result


lib = work / "libessai.so.1"
elf_module(lib, bytes.fromhex("0123456789abcdef0123456789abcdef01234567"))

lines = through_pipe(make_core(lib), core.stack_lines)
ok(lines.splitlines()[:4] == ["  frame#0 libessai.so.1+0x1005", "  frame#1 libessai.so.1+0x1010",
                              "  frame#2 libessai.so.1+0x1020", "  frame#3 libessai.so.1+0x1030"],
   "chaîne des pointeurs de cadre : module+décalage, dans l'ordre")
ok("  detail=build-id=libessai.so.1:0123456789abcdef0123456789abcdef01234567" in lines,
   "build-id du module lu sur le disque")

lines = through_pipe(make_core(lib, rbp_chain=False), core.stack_lines)
ok(lines.splitlines()[:2] == ["  frame#0 libessai.so.1+0x1005", "  frame#1 libessai.so.1+0x1abc ?"],
   "sans pointeurs de cadre : adresses de retour trouvées sur la pile, marquées « ? »")
ok("0x1234" not in lines, "une valeur hors du code n'est pas un cadre")
ok(all("0x7f" not in l for l in lines.splitlines()), "aucune adresse brute dans le journal")

private = work / "home-secret" / "libperso.so"
lines = through_pipe(make_core(lib, maps_path=private), core.stack_lines)
ok("home-secret" not in lines and "libperso.so+0x1005" in lines, "seul le nom du module entre dans le journal, pas son chemin")
ok("build-id" not in lines, "module absent du disque : pas de build-id, pas d'erreur")

data = make_core(lib)
ok(through_pipe(data[:200], core.stack_lines) == "", "vidage tronqué : aucune ligne, pas d'erreur")
ok(through_pipe(b"pas un ELF" * 10, core.stack_lines) == "", "pas un vidage ELF : aucune ligne")
ok(through_pipe(data, lambda s: core.core_stack(s, limit=len(data) - 0x800))[0] == ["libessai.so.1+0x1005"],
   "au-delà de la borne de lecture : la pile n'est pas lue, le reste tient")
big = bytearray(data)
struct.pack_into("<H", big, 56, 0xFFFF)
ok(through_pipe(bytes(big), core.stack_lines) == "", "nombre d'en-têtes absurde : refusé")

with open(work / "fichier", "wb") as f:
    f.write(data)
with open(work / "fichier", "rb") as f:
    ok(core.stack_lines(f) == "", "un fichier ordinaire en entrée n'est jamais lu (seul le tube du noyau)")

# Pile lue seulement pour un processus qui n'a jamais changé d'identité.
proc = work / "proc"
core.PROC = proc
uid, gid = os.getuid(), os.getgid()
def status(pid, uids, gids):
    (proc / str(pid)).mkdir(parents=True)
    (proc / str(pid) / "status").write_text(f"Name:\tx\nUid:\t{uids}\nGid:\t{gids}\n")
status(10, f"{uid}\t{uid}\t{uid}\t{uid}", f"{gid}\t{gid}\t{gid}\t{gid}")
status(11, f"{uid}\t0\t0\t{uid}", f"{gid}\t{gid}\t{gid}\t{gid}")
status(12, f"{uid}\t{uid}\t{uid}\t{uid}", f"{gid}\t0\t{gid}\t{gid}")
if uid != 0:
    ok(core.stack_allowed(10, uid, "1"), "processus du compte, vidage ordinaire : pile lue")
    ok(not core.stack_allowed(10, uid, "2"), "vidage d'un programme qui a changé d'identité (%d=2) : pile jamais lue")
    ok(not core.stack_allowed(10, uid, ""), "ancien core_pattern sans %d : pile jamais lue")
    ok(not core.stack_allowed(11, uid, "1"), "uid effectif root (setuid) : pile jamais lue")
    ok(not core.stack_allowed(12, uid, "1"), "gid effectif différent (setgid) : pile jamais lue")
ok(not core.stack_allowed(10, 0, "1"), "processus root : pile jamais lue")
ok(not core.stack_allowed(99, uid, "1"), "processus disparu : pile jamais lue")
ok("%t %d %E" in (HERE / "build-live-iso.sh").read_text(), "core_pattern de l'ISO passe le mode de vidage")

# Lu dans le processus qui a quitté root, avant l'écriture du journal.
src = (HERE / "winlux-core.py").read_text()
ok(src.index("entry += stack_lines(sys.stdin.buffer)") > src.index("os.setuid(uid)") and "if read_stack:" in src,
   "le vidage n'est lu qu'après la perte des droits root")

if failures:
    sys.exit(f"ÉCHEC : {len(failures)} vérification(s)")
print("OK: pile des applications Linux plantées")
