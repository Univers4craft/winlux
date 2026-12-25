#!/usr/bin/env python3
"""Génère runtime/src/dlls/xaml/table.txt depuis les métadonnées publiques
du SDK (fichiers .winmd du paquet NuGet Microsoft.Windows.SDK.Contracts).

Usage : python3 -I scripts/xaml-table.py SORTIE FICHIER.winmd...

La table décrit, pour les espaces de noms Windows.UI.Xaml* : chaque
interface (IID, méthodes dans l'ordre de la vtable, paramètres réduits à
l'ABI), chaque classe (classe de base, interfaces, fabriques), chaque
délégué (IID), ainsi que les instanciations d'interfaces paramétrées
qu'elles utilisent (IID calculé, méthodes avec T remplacé). C'est notre
propre format, lu par runtime/src/dlls/xaml/table.rs.

Format, une ligne par enregistrement, champs séparés par une tabulation :
  I  nom  {iid}                      interface
  M  nom  paramètres                 méthode de l'interface précédente
  C  nom  base  défaut  interfaces;…  activables;…  statiques;…  composables;…
     (activable « * » : constructeur sans argument)
  D  nom  {iid}                      délégué
  S  nom  taille                     struct (taille en octets)
Paramètre : direction puis code, séparés par des virgules.
  direction : > entrée, < sortie (pointeur), [ tableau en entrée (taille,
  pointeur), { tableau à remplir (taille, pointeur), } tableau rendu
  (pointeur de taille, pointeur de pointeur).
  code : b bool, y u8, h i16, H u16, c char16, i i32, I u32, l i64,
  L u64, f f32, d f64, s HSTRING, g GUID, o:Nom objet ou interface,
  e4:Nom énumération, t<taille>:Nom struct.
La valeur de retour, s'il y en a une, est le dernier paramètre de sortie.

Fichiers lus (métadonnées seules, jamais de code) :
- Microsoft.Windows.SDK.Contracts 10.0.28000.3231 (api.nuget.org) :
  Windows.Foundation.FoundationContract.winmd,
  Windows.Foundation.UniversalApiContract.winmd,
  Windows.UI.Xaml.Hosting.HostingContract.winmd ;
- Microsoft.UI.Xaml 2.8.2 (api.nuget.org, sha256 du paquet
  7dfb0604d4fb16079eeb55dffc3a721da18a9cdd08122a2b99f416496b734384) :
  lib/uap10.0/Microsoft.UI.Xaml.winmd (sha256
  50e0eb1786a1e57518ea8c6565accb59ece4f4a7c7edf61acba8e823cdba1dd5).

Calcul des IID des types paramétrés : Microsoft Learn, « Type system
(C++/WinRT) » et la spécification publique du système de types Windows
Runtime (signatures pinterface, rc, struct, enum, delegate ; UUID version 5
sur l'espace de noms 11f47ad5-7b73-42c0-abae-878b1e16adee).
"""

import hashlib
import importlib.util
import os
import struct
import sys

here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("winmd_dump", os.path.join(here, "winmd-dump.py"))
wd = importlib.util.module_from_spec(spec)
spec.loader.exec_module(wd)

SCOPE = ("Windows.UI.Xaml", "Windows.UI.Core.", "Microsoft.UI.Xaml",
         "Windows.UI.ViewManagement.AccessibilitySettings",
         "Windows.UI.ViewManagement.IAccessibilitySettings",
         # Lecture du paquet de scripts de React Native (OneDrive) : fichiers,
         # tampons et opérations asynchrones. ApplicationData reste servie par
         # storage_appdata.rs.
         "Windows.Foundation.IAsyncInfo", "Windows.Foundation.IAsyncAction",
         "Windows.Foundation.AsyncActionCompletedHandler",
         "Windows.Storage.StorageFile", "Windows.Storage.IStorageFile",
         "Windows.Storage.IStorageItem", "Windows.Storage.FileIO",
         "Windows.Storage.IFileIOStatics", "Windows.Storage.PathIO",
         "Windows.Storage.IPathIOStatics",
         "Windows.Storage.FileProperties.BasicProperties",
         "Windows.Storage.FileProperties.IBasicProperties",
         "Windows.Storage.Streams.Buffer", "Windows.Storage.Streams.IBuffer",
         "Windows.Storage.Streams.DataReader", "Windows.Storage.Streams.IDataReader",
         # Mesures d'écran lues par React Native (DeviceInfo).
         "Windows.Graphics.Display.DisplayInformation",
         "Windows.Graphics.Display.IDisplayInformation",
         # Langue des scripts de React Native (I18nManager).
         "Windows.Globalization.ApplicationLanguages",
         "Windows.Globalization.IApplicationLanguagesStatics",
         "Windows.Foundation.Deferral", "Windows.Foundation.IDeferral",
         "Windows.Foundation.DeferralCompletedHandler",
         # Couleurs nommées et ColorHelper (react-native-svg de OneDrive).
         "Windows.UI.Colors", "Windows.UI.IColorsStatics",
         "Windows.UI.ColorHelper", "Windows.UI.IColorHelperStatics",
         # Graisses nommées (FontWeights.Bold…) du texte de React Native.
         "Windows.UI.Text.FontWeights", "Windows.UI.Text.IFontWeightsStatics",
         # Points du pointeur lus par React Native (TouchEventHandler).
         "Windows.UI.Input.PointerPoint", "Windows.UI.Input.IPointerPoint",
         "Windows.UI.Input.PointerPointProperties",
         "Windows.UI.Input.IPointerPointProperties",
         "Windows.Devices.Input.PointerDevice", "Windows.Devices.Input.IPointerDevice")

FOUNDATION_STRUCTS = {
    "Windows.Foundation.Point": 8, "Windows.Foundation.Size": 8, "Windows.Foundation.Rect": 16,
    "Windows.Foundation.TimeSpan": 8, "Windows.Foundation.DateTime": 8,
    "Windows.Foundation.EventRegistrationToken": 8, "Windows.Foundation.HResult": 4,
}
PRIM_SIG = {"bool": "b1", "u8": "u1", "i16": "i2", "u16": "u2", "i32": "i4", "u32": "u4",
            "i64": "i8", "u64": "u8", "f32": "f4", "f64": "f8", "char": "c2",
            "HSTRING": "string", "System.Guid": "g16", "object": "cinterface(IInspectable)"}
PRIM_CODE = {"bool": "b", "u8": "y", "i16": "h", "u16": "H", "char": "c", "i32": "i",
             "u32": "I", "i64": "l", "u64": "L", "f32": "f", "f64": "d", "HSTRING": "s",
             "System.Guid": "g", "object": "o:Object"}
PINTERFACE_NS = bytes.fromhex("11f47ad57b7342c0abae878b1e16adee")


def guid_bytes_to_str(b):
    a, c, d = struct.unpack_from(">IHH", b, 0)
    return f"{{{a:08x}-{c:04x}-{d:04x}-{b[8]:02x}{b[9]:02x}-" + "".join(f"{x:02x}" for x in b[10:16]) + "}"


def pinterface_iid(sig):
    h = bytearray(hashlib.sha1(PINTERFACE_NS + sig.encode()).digest()[:16])
    h[6] = (h[6] & 0x0F) | 0x50
    h[8] = (h[8] & 0x3F) | 0x80
    return guid_bytes_to_str(bytes(h)).upper().replace("{", "{").replace("X", "x")


class Type:
    """Type nommé, ou instanciation générique (base, arguments)."""

    def __init__(self, name, args=()):
        self.name, self.args = name, tuple(args)

    def __str__(self):
        return self.name + ("<" + ", ".join(map(str, self.args)) + ">" if self.args else "")


class Universe:
    def __init__(self, files):
        self.defs = {}
        for f in files:
            w = wd.Winmd(open(f, "rb").read())
            w.attr_index = {}
            for i in range(1, w.rows["CustomAttribute"] + 1):
                parent, typ, val = w.row("CustomAttribute", i)
                w.attr_index.setdefault(parent, []).append((typ, val))
            n = w.rows["TypeDef"]
            for i in range(1, n + 1):
                r = w.row("TypeDef", i)
                full = f"{w.str(r[2])}.{w.str(r[1])}"
                if full not in self.defs:
                    self.defs[full] = (w, i)
        self.instances = {}

    # -- lecture ------------------------------------------------------
    def attrs(self, w, tab, idx):
        bits, tabs = wd.CODED["HasCustomAttribute"]
        code = (idx << bits) | tabs.index(tab)
        out = []
        for typ, val in w.attr_index.get(code, []):
            tt, k = w.coded("CustomAttributeType", typ)
            name = "?"
            if tt == "MemberRef":
                cls = w.row("MemberRef", k)[0]
                name = w.tname(*w.coded("MemberRefParent", cls))
            out.append((name.rsplit(".", 1)[-1], w.blob(val)))
        return out

    def kind(self, name):
        if name not in self.defs:
            return None
        w, i = self.defs[name]
        flags, _, _, extends, _, _ = w.row("TypeDef", i)
        if flags & 0x20:
            return "interface"
        if extends:
            base = w.tname(*w.coded("TypeDefOrRef", extends))
            return {"System.Enum": "enum", "System.ValueType": "struct",
                    "System.MulticastDelegate": "delegate"}.get(base, "class")
        return "class"

    def guid(self, name):
        w, i = self.defs[name]
        for a, b in self.attrs(w, "TypeDef", i):
            if a == "GuidAttribute":
                return wd.guid_of(b).lower()
        return None

    def decode(self, w, blob, pos, gen):
        """Type d'une signature ; `gen` remplace !n."""
        b = blob

        def u():
            x = b[pos[0]]
            if x & 0x80 == 0:
                pos[0] += 1
                return x
            if x & 0x40 == 0:
                v = ((x & 0x3F) << 8) | b[pos[0] + 1]
                pos[0] += 2
                return v
            v = struct.unpack(">I", bytes(b[pos[0]:pos[0] + 4]))[0] & 0x1FFFFFFF
            pos[0] += 4
            return v

        e = u()
        simple = {1: "void", 2: "bool", 3: "char", 5: "u8", 6: "i16", 7: "u16", 8: "i32",
                  9: "u32", 10: "i64", 11: "u64", 12: "f32", 13: "f64", 14: "HSTRING",
                  0x1C: "object", 4: "i8", 0x18: "u64", 0x19: "u64"}
        if e in simple:
            return Type(simple[e])
        if e in (0x11, 0x12):
            t = u()
            tab = ["TypeDef", "TypeRef", "TypeSpec"][t & 3]
            if tab == "TypeSpec":
                sb = list(w.blob(w.row("TypeSpec", t >> 2)[0]))
                return self.decode(w, sb, [0], gen)
            return Type(w.tname(tab, t >> 2))
        if e == 0x15:
            base = self.decode(w, b, pos, gen)
            n = u()
            return Type(base.name, [self.decode(w, b, pos, gen) for _ in range(n)])
        if e == 0x13:
            return gen[u()]
        if e == 0x1D:
            t = self.decode(w, b, pos, gen)
            return Type("[]", [t])
        if e == 0x10:
            t = self.decode(w, b, pos, gen)
            return Type("&", [t])
        if e in (0x1F, 0x20):
            u()
            return self.decode(w, b, pos, gen)
        raise ValueError(f"élément de signature {e:#x}")

    # -- signatures et IID ---------------------------------------------
    def sig(self, t):
        if t.name in PRIM_SIG:
            return PRIM_SIG[t.name]
        k = self.kind(t.name)
        if t.args:
            return f"pinterface({self.guid(t.name)};" + ";".join(self.sig(a) for a in t.args) + ")"
        if k == "interface":
            return self.guid(t.name)
        if k == "delegate":
            return f"delegate({self.guid(t.name)})"
        if k == "enum":
            w, i = self.defs[t.name]
            flags = any(a == "FlagsAttribute" for a, _ in self.attrs(w, "TypeDef", i))
            return f"enum({t.name};{'u4' if flags else 'i4'})"
        if k == "struct":
            return f"struct({t.name};" + ";".join(self.sig(f) for f in self.fields(t.name)) + ")"
        if k == "class":
            d = self.default_iface(t.name)
            return f"rc({t.name};{self.sig(d)})"
        raise ValueError(f"signature de {t}")

    def iid(self, t):
        if t.args:
            return pinterface_iid(self.sig(t)).lower()
        return self.guid(t.name)

    def fields(self, name):
        w, i = self.defs[name]
        n = w.rows["TypeDef"]
        f0 = w.row("TypeDef", i)[4]
        fend = w.row("TypeDef", i + 1)[4] if i < n else w.rows["Field"] + 1
        out = []
        for f in range(f0, fend):
            fl, _, sig = w.row("Field", f)
            if fl & 0x10:  # static
                continue
            out.append(self.decode(w, list(w.blob(sig)), [1], ()))
        return out

    def size(self, t):
        sizes = {"bool": (1, 1), "u8": (1, 1), "i16": (2, 2), "u16": (2, 2), "char": (2, 2),
                 "i32": (4, 4), "u32": (4, 4), "f32": (4, 4), "i64": (8, 8), "u64": (8, 8),
                 "f64": (8, 8), "HSTRING": (8, 8), "object": (8, 8), "System.Guid": (16, 4)}
        if t.name in sizes:
            return sizes[t.name]
        if t.args:
            return (8, 8)
        k = self.kind(t.name)
        if k == "enum":
            return (4, 4)
        if k == "struct":
            off, al = 0, 1
            for f in self.fields(t.name):
                s, a = self.size(f)
                off = (off + a - 1) // a * a + s
                al = max(al, a)
            return ((off + al - 1) // al * al, al)
        if t.name in FOUNDATION_STRUCTS:
            return (FOUNDATION_STRUCTS[t.name], 4 if t.name != "Windows.Foundation.TimeSpan" else 8)
        return (8, 8)

    def default_iface(self, name):
        w, i = self.defs[name]
        for k in range(1, w.rows["InterfaceImpl"] + 1):
            cls, iface = w.row("InterfaceImpl", k)
            if cls == i and any(a == "DefaultAttribute" for a, _ in self.attrs(w, "InterfaceImpl", k)):
                return self.impl_type(w, iface)
        return Type("Object")

    def impl_type(self, w, coded):
        tab, j = w.coded("TypeDefOrRef", coded)
        if tab == "TypeSpec":
            return self.decode(w, list(w.blob(w.row("TypeSpec", j)[0])), [0], ())
        return Type(w.tname(tab, j))

    # -- méthodes --------------------------------------------------------
    def methods(self, name, gen=()):
        w, i = self.defs[name]
        n = w.rows["TypeDef"]
        m0 = w.row("TypeDef", i)[5]
        end = w.row("TypeDef", i + 1)[5] if i < n else w.rows["MethodDef"] + 1
        out = []
        for m in range(m0, end):
            _, _, _, mname, sig, p0 = w.row("MethodDef", m)
            pend = w.row("MethodDef", m + 1)[5] if m < w.rows["MethodDef"] else w.rows["Param"] + 1
            flags = {}
            for p in range(p0, pend):
                pf, seq, _ = w.row("Param", p)
                flags[seq] = pf
            b = list(w.blob(sig))
            pos = [1]
            if b[0] & 0x10:
                pos[0] += 1
            cnt = b[pos[0]]
            pos[0] += 1
            ret = self.decode(w, b, pos, gen)
            params = []
            for k in range(cnt):
                t = self.decode(w, b, pos, gen)
                params.append((t, flags.get(k + 1, 1)))
            out.append((w.str(mname), params, ret))
        return out

    def code(self, t):
        if t.name in PRIM_CODE:
            return PRIM_CODE[t.name]
        if t.args:
            self.instance(t)
            return f"o:{t}"
        k = self.kind(t.name)
        if k == "enum":
            return f"e4:{t.name}"
        if k == "struct" or t.name in FOUNDATION_STRUCTS:
            return f"t{self.size(t)[0]}:{t.name}"
        return f"o:{t.name}"

    def lower(self, params, ret):
        out = []
        for t, f in params:
            if t.name == "[]":
                out.append(("{" if f & 2 else "[") + self.code(t.args[0]))
            elif t.name == "&":
                inner = t.args[0]
                if inner.name == "[]":
                    out.append("}" + self.code(inner.args[0]))
                else:
                    out.append("<" + self.code(inner))
            else:
                out.append(">" + self.code(t))
        if ret.name != "void":
            if ret.name == "[]":
                out.append("}" + self.code(ret.args[0]))
            else:
                out.append("<" + self.code(ret))
        return ",".join(out)

    def instance(self, t):
        key = str(t)
        if key in self.instances or self.kind(t.name) != "interface":
            return
        self.instances[key] = None
        meths = self.methods(t.name, t.args)
        self.instances[key] = (self.iid(t), [(m, self.lower(p, r)) for m, p, r in meths])


def factory_type(blob):
    """Nom de type en tête d'un attribut (Activatable, Static, Composable)."""
    if len(blob) < 4:
        return None
    n = blob[2]
    if n == 0xFF or n == 0 or 3 + n > len(blob):
        return None
    s = bytes(blob[3:3 + n])
    try:
        text = s.decode()
    except UnicodeDecodeError:
        return None
    return text if "." in text and text.isprintable() else None


def main():
    out_path, files = sys.argv[1], sys.argv[2:]
    u = Universe(files)
    lines = []
    names = sorted(n for n in u.defs if n.startswith(SCOPE))
    for name in names:
        k = u.kind(name)
        w, i = u.defs[name]
        if k == "interface":
            gp = sum(1 for g in range(1, w.rows["GenericParam"] + 1)
                     if w.coded("TypeOrMethodDef", w.row("GenericParam", g)[2]) == ("TypeDef", i))
            if gp:
                continue
            lines.append(f"I\t{name}\t{u.guid(name)}")
            for m, p, r in u.methods(name):
                lines.append(f"M\t{m}\t{u.lower(p, r)}")
        elif k == "delegate":
            lines.append(f"D\t{name}\t{u.guid(name)}")
            for m, p, r in u.methods(name):
                if m == "Invoke":
                    lines.append(f"M\t{m}\t{u.lower(p, r)}")
        elif k == "struct":
            lines.append(f"S\t{name}\t{u.size(Type(name))[0]}")
        elif k == "class":
            extends = w.row("TypeDef", i)[3]
            base = u.impl_type(w, extends).name if extends else ""
            ifaces = []
            default = ""
            for j in range(1, w.rows["InterfaceImpl"] + 1):
                cls, iface = w.row("InterfaceImpl", j)
                if cls != i:
                    continue
                t = u.impl_type(w, iface)
                if t.args:
                    u.instance(t)
                ifaces.append(str(t))
                if any(a == "DefaultAttribute" for a, _ in u.attrs(w, "InterfaceImpl", j)):
                    default = str(t)
            act, stat, comp = [], [], []
            for a, b in u.attrs(w, "TypeDef", i):
                f = factory_type(b)
                if a == "ActivatableAttribute":
                    act.append(f or "*")
                elif a == "StaticAttribute" and f:
                    stat.append(f)
                elif a == "ComposableAttribute" and f:
                    comp.append(f)
            lines.append("\t".join(["C", name, base, default, ";".join(ifaces), ";".join(act),
                                    ";".join(stat), ";".join(comp)]))
    # Interfaces hors Windows.UI.Xaml que les classes implémentent
    # (IClosable…) ou que les méthodes attendent.
    emitted = {l.split("\t")[1] for l in lines if l.startswith("I\t")}
    wanted = set()
    for l in lines:
        f = l.split("\t")
        if f[0] == "C":
            wanted.update(x for x in f[4].split(";") if x and "`" not in x)
    for name in sorted(wanted - emitted):
        if u.kind(name) == "interface":
            lines.append(f"I\t{name}\t{u.guid(name)}")
            for m, p, r in u.methods(name):
                lines.append(f"M\t{m}\t{u.lower(p, r)}")
    for key, val in sorted(u.instances.items()):
        if val is None:
            continue
        iid, meths = val
        lines.append(f"I\t{key}\t{iid}")
        for m, p in meths:
            lines.append(f"M\t{m}\t{p}")
    with open(out_path, "w") as f:
        f.write("# Table générée par scripts/xaml-table.py depuis les métadonnées publiques du SDK.\n")
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
