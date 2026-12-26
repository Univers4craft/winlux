#!/usr/bin/env python3
"""Liste les interfaces Windows Runtime d'un fichier .winmd public.

Usage : python3 -I scripts/winmd-dump.py FICHIER.winmd MOTIF...

Pour chaque type dont le nom complet contient un des MOTIFS : son genre
(interface, classe, struct, enum), son GUID (GuidAttribute), les
interfaces qu'il implémente, et ses méthodes dans l'ordre de la table
MethodDef, qui est l'ordre de la vtable après les 6 entrées
d'IInspectable. Pour une classe, les attributs Activatable, Static et
Composable nomment ses fabriques.

Écrit pour Winlux d'après la norme ECMA-335 (partition II, § 24 :
en-têtes et tables de métadonnées) ; il ne lit que des métadonnées
publiques du SDK (paquet NuGet Microsoft.Windows.SDK.Contracts), jamais
de code.
"""

import struct
import sys

TABLES = [
    "Module", "TypeRef", "TypeDef", "FieldPtr", "Field", "MethodPtr", "MethodDef",
    "ParamPtr", "Param", "InterfaceImpl", "MemberRef", "Constant", "CustomAttribute",
    "FieldMarshal", "DeclSecurity", "ClassLayout", "FieldLayout", "StandAloneSig",
    "EventMap", "EventPtr", "Event", "PropertyMap", "PropertyPtr", "Property",
    "MethodSemantics", "MethodImpl", "ModuleRef", "TypeSpec", "ImplMap", "FieldRVA",
    "EncLog", "EncMap", "Assembly", "AssemblyProcessor", "AssemblyOS", "AssemblyRef",
    "AssemblyRefProcessor", "AssemblyRefOS", "File", "ExportedType", "ManifestResource",
    "NestedClass", "GenericParam", "MethodSpec", "GenericParamConstraint",
]

CODED = {
    "TypeDefOrRef": (2, ["TypeDef", "TypeRef", "TypeSpec"]),
    "HasConstant": (2, ["Field", "Param", "Property"]),
    "HasCustomAttribute": (5, ["MethodDef", "Field", "TypeRef", "TypeDef", "Param",
                               "InterfaceImpl", "MemberRef", "Module", "DeclSecurity",
                               "Property", "Event", "StandAloneSig", "ModuleRef",
                               "TypeSpec", "Assembly", "AssemblyRef", "File",
                               "ExportedType", "ManifestResource", "GenericParam",
                               "GenericParamConstraint", "MethodSpec"]),
    "HasFieldMarshal": (1, ["Field", "Param"]),
    "HasDeclSecurity": (2, ["TypeDef", "MethodDef", "Assembly"]),
    "MemberRefParent": (3, ["TypeDef", "TypeRef", "ModuleRef", "MethodDef", "TypeSpec"]),
    "HasSemantics": (1, ["Event", "Property"]),
    "MethodDefOrRef": (1, ["MethodDef", "MemberRef"]),
    "MemberForwarded": (1, ["Field", "MethodDef"]),
    "Implementation": (2, ["File", "AssemblyRef", "ExportedType"]),
    "CustomAttributeType": (3, ["", "", "MethodDef", "MemberRef", ""]),
    "ResolutionScope": (2, ["Module", "ModuleRef", "AssemblyRef", "TypeRef"]),
    "TypeOrMethodDef": (1, ["TypeDef", "MethodDef"]),
}

# Colonnes : s=string, g=guid, b=blob, 2/4=entier, T:<table>=index, C:<codé>=index codé
SCHEMA = {
    "Module": "2 s g g g",
    "TypeRef": "C:ResolutionScope s s",
    "TypeDef": "4 s s C:TypeDefOrRef T:Field T:MethodDef",
    "FieldPtr": "T:Field",
    "Field": "2 s b",
    "MethodPtr": "T:MethodDef",
    "MethodDef": "4 2 2 s b T:Param",
    "ParamPtr": "T:Param",
    "Param": "2 2 s",
    "InterfaceImpl": "T:TypeDef C:TypeDefOrRef",
    "MemberRef": "C:MemberRefParent s b",
    "Constant": "2 C:HasConstant b",
    "CustomAttribute": "C:HasCustomAttribute C:CustomAttributeType b",
    "FieldMarshal": "C:HasFieldMarshal b",
    "DeclSecurity": "2 C:HasDeclSecurity b",
    "ClassLayout": "2 4 T:TypeDef",
    "FieldLayout": "4 T:Field",
    "StandAloneSig": "b",
    "EventMap": "T:TypeDef T:Event",
    "EventPtr": "T:Event",
    "Event": "2 s C:TypeDefOrRef",
    "PropertyMap": "T:TypeDef T:Property",
    "PropertyPtr": "T:Property",
    "Property": "2 s b",
    "MethodSemantics": "2 T:MethodDef C:HasSemantics",
    "MethodImpl": "T:TypeDef C:MethodDefOrRef C:MethodDefOrRef",
    "ModuleRef": "s",
    "TypeSpec": "b",
    "ImplMap": "2 C:MemberForwarded s T:ModuleRef",
    "FieldRVA": "4 T:Field",
    "EncLog": "4 4",
    "EncMap": "4",
    "Assembly": "4 2 2 2 2 4 b s s",
    "AssemblyProcessor": "4",
    "AssemblyOS": "4 4 4",
    "AssemblyRef": "2 2 2 2 4 b s s b",
    "AssemblyRefProcessor": "4 T:AssemblyRef",
    "AssemblyRefOS": "4 4 4 T:AssemblyRef",
    "File": "4 s b",
    "ExportedType": "4 4 s s C:Implementation",
    "ManifestResource": "4 4 s C:Implementation",
    "NestedClass": "T:TypeDef T:TypeDef",
    "GenericParam": "2 2 C:TypeOrMethodDef s",
    "MethodSpec": "C:MethodDefOrRef b",
    "GenericParamConstraint": "T:GenericParam C:TypeDefOrRef",
}


class Winmd:
    def __init__(self, data):
        self.d = data
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        nsec = struct.unpack_from("<H", data, pe + 6)[0]
        opt = struct.unpack_from("<H", data, pe + 20)[0]
        magic = struct.unpack_from("<H", data, pe + 24)[0]
        dd = pe + 24 + (96 if magic == 0x10B else 112)
        cli_rva = struct.unpack_from("<I", data, dd + 14 * 8)[0]
        self.secs = []
        s = pe + 24 + opt
        for i in range(nsec):
            va, vs, ro = struct.unpack_from("<III", data, s + i * 40 + 12)[0:1] + \
                struct.unpack_from("<I", data, s + i * 40 + 8) + \
                struct.unpack_from("<I", data, s + i * 40 + 20)
            raw = struct.unpack_from("<I", data, s + i * 40 + 16)[0]
            self.secs.append((va, max(vs, raw), ro))
        cli = self.off(cli_rva)
        md_rva = struct.unpack_from("<I", data, cli + 8)[0]
        md = self.off(md_rva)
        vlen = struct.unpack_from("<I", data, md + 12)[0]
        p = md + 16 + vlen
        nstreams = struct.unpack_from("<H", data, p + 2)[0]
        p += 4
        self.streams = {}
        for _ in range(nstreams):
            o, sz = struct.unpack_from("<II", data, p)
            p += 8
            e = data.index(b"\0", p)
            name = data[p:e].decode()
            p = (e + 4) & ~3
            self.streams[name] = (md + o, sz)
        self.tables()

    def off(self, rva):
        for va, sz, ro in self.secs:
            if va <= rva < va + sz:
                return rva - va + ro
        raise ValueError(hex(rva))

    def tables(self):
        d = self.d
        t = self.streams["#~"][0]
        hs = d[t + 6]
        self.wide = {"s": 4 if hs & 1 else 2, "g": 4 if hs & 2 else 2, "b": 4 if hs & 4 else 2}
        valid = struct.unpack_from("<Q", d, t + 8)[0]
        p = t + 24
        self.rows = {}
        for i, n in enumerate(TABLES):
            if valid >> i & 1:
                self.rows[n] = struct.unpack_from("<I", d, p)[0]
                p += 4
        for n in TABLES:
            self.rows.setdefault(n, 0)

        def isize(tab):
            return 4 if self.rows[tab] > 0xFFFF else 2

        def csize(c):
            bits, tabs = CODED[c]
            m = max(self.rows.get(x, 0) for x in tabs if x)
            return 2 if m < (1 << (16 - bits)) else 4

        self.layout = {}
        for n in TABLES:
            if not self.rows[n]:
                continue
            cols = []
            for c in SCHEMA[n].split():
                if c in ("2", "4"):
                    cols.append((c, int(c)))
                elif c in "sgb":
                    cols.append((c, self.wide[c]))
                elif c.startswith("T:"):
                    cols.append((c, isize(c[2:])))
                else:
                    cols.append((c, csize(c[2:])))
            size = sum(w for _, w in cols)
            self.layout[n] = (p, size, cols)
            p += size * self.rows[n]

    def row(self, tab, i):
        p, size, cols = self.layout[tab]
        q = p + (i - 1) * size
        out = []
        for c, w in cols:
            out.append(struct.unpack_from("<H" if w == 2 else "<I", self.d, q)[0])
            q += w
        return out

    def str(self, i):
        o = self.streams["#Strings"][0] + i
        return self.d[o:self.d.index(b"\0", o)].decode()

    def blob(self, i):
        o = self.streams["#Blob"][0] + i
        b = self.d[o]
        if b & 0x80 == 0:
            n, o = b, o + 1
        elif b & 0x40 == 0:
            n, o = ((b & 0x3F) << 8) | self.d[o + 1], o + 2
        else:
            n, o = struct.unpack(">I", self.d[o:o + 4])[0] & 0x1FFFFFFF, o + 4
        return self.d[o:o + n]

    def coded(self, c, v):
        bits, tabs = CODED[c]
        return tabs[v & ((1 << bits) - 1)], v >> bits

    def tname(self, tab, i):
        if tab == "TypeDef":
            r = self.row("TypeDef", i)
            return f"{self.str(r[2])}.{self.str(r[1])}"
        if tab == "TypeRef":
            r = self.row("TypeRef", i)
            return f"{self.str(r[2])}.{self.str(r[1])}"
        if tab == "TypeSpec":
            return "spec:" + self.sig_type(self.blob(self.row("TypeSpec", i)[0]), [0])
        return "?"

    def sig_type(self, b, pos):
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
        simple = {1: "void", 2: "bool", 3: "char", 4: "i8", 5: "u8", 6: "i16", 7: "u16",
                  8: "i32", 9: "u32", 10: "i64", 11: "u64", 12: "f32", 13: "f64",
                  14: "HSTRING", 0x18: "isize", 0x19: "usize", 0x1C: "object"}
        if e in simple:
            return simple[e]
        if e in (0x11, 0x12):
            t = u()
            tab = ["TypeDef", "TypeRef", "TypeSpec"][t & 3]
            return self.tname(tab, t >> 2)
        if e == 0x15:
            base = self.sig_type(b, pos)
            n = u()
            return base + "<" + ", ".join(self.sig_type(b, pos) for _ in range(n)) + ">"
        if e == 0x13:
            return f"!{u()}"
        if e == 0x1E:
            return f"!!{u()}"
        if e == 0x1D:
            return self.sig_type(b, pos) + "[]"
        if e == 0x10:
            return "&" + self.sig_type(b, pos)
        if e == 0x0F:
            return "*" + self.sig_type(b, pos)
        if e == 0x1F or e == 0x20:
            u()
            return self.sig_type(b, pos)
        return f"?{e:#x}"

    def method_sig(self, blob):
        b = list(blob)
        pos = [1]
        if b[0] & 0x10:
            pos[0] += 1
        n = b[pos[0]]
        pos[0] += 1
        ret = self.sig_type(b, pos)
        params = [self.sig_type(b, pos) for _ in range(n)]
        return ret, params

    def attributes(self, tab_code, idx):
        """(nom de l'attribut, blob) posés sur la ligne `idx` de `tab_code`."""
        out = []
        for i in range(1, self.rows["CustomAttribute"] + 1):
            parent, typ, val = self.row("CustomAttribute", i)
            t, j = self.coded("HasCustomAttribute", parent)
            if t != tab_code or j != idx:
                continue
            tt, k = self.coded("CustomAttributeType", typ)
            if tt == "MemberRef":
                cls = self.row("MemberRef", k)[0]
                ct, cj = self.coded("MemberRefParent", cls)
                name = self.tname(ct, cj)
            else:
                name = "?"
            out.append((name, self.blob(val)))
        return out


def guid_of(blob):
    a, b, c = struct.unpack_from("<IHH", blob, 2)
    rest = blob[10:18]
    return f"{{{a:08X}-{b:04X}-{c:04X}-{rest[0]:02X}{rest[1]:02X}-" + "".join(f"{x:02X}" for x in rest[2:8]) + "}"


def ser_string(blob, pos):
    n = blob[pos]
    if n == 0xFF:
        return None, pos + 1
    return blob[pos + 1:pos + 1 + n].decode(), pos + 1 + n


def main():
    w = Winmd(open(sys.argv[1], "rb").read())
    motifs = sys.argv[2:]
    n = w.rows["TypeDef"]
    for i in range(1, n + 1):
        flags, name, ns, extends, field0, method0 = w.row("TypeDef", i)
        full = f"{w.str(ns)}.{w.str(name)}"
        if not any(m in full for m in motifs):
            continue
        end = w.row("TypeDef", i + 1)[5] if i < n else w.rows["MethodDef"] + 1
        kind = "interface" if flags & 0x20 else "classe"
        if extends:
            base = w.tname(*w.coded("TypeDefOrRef", extends))
            if base == "System.Enum":
                kind = "enum"
            elif base == "System.ValueType":
                kind = "struct"
            elif base == "System.MulticastDelegate":
                kind = "délégué"
        attrs = w.attributes("TypeDef", i)
        guid = next((guid_of(b) for a, b in attrs if a.endswith("GuidAttribute")), "")
        print(f"\n{kind} {full} {guid}")
        for a, b in attrs:
            short = a.rsplit(".", 1)[-1]
            if short in ("ActivatableAttribute", "StaticAttribute", "ComposableAttribute",
                         "ExclusiveToAttribute", "DefaultAttribute"):
                s, _ = ser_string(b, 2) if len(b) > 3 and b[2] != 0 else (None, 0)
                print(f"  [{short[:-9]}{' ' + s if s else ''}]")
        for k in range(1, w.rows["InterfaceImpl"] + 1):
            cls, iface = w.row("InterfaceImpl", k)
            if cls == i:
                default = any(a.endswith("DefaultAttribute") for a, _ in w.attributes("InterfaceImpl", k))
                print(f"  implémente {w.tname(*w.coded('TypeDefOrRef', iface))}{' (défaut)' if default else ''}")
        if kind == "struct":
            fend = w.row("TypeDef", i + 1)[4] if i < n else w.rows["Field"] + 1
            for f in range(field0, fend):
                fl, fn, sig = w.row("Field", f)
                b = list(w.blob(sig))
                print(f"  champ {w.str(fn)} : {w.sig_type(b, [1])}")
        slot = 6
        for m in range(method0, end):
            mflags, _, _, mname, sig, _ = w.row("MethodDef", m)
            ret, params = w.method_sig(w.blob(sig))
            if kind == "interface":
                print(f"  [{slot}] {w.str(mname)}({', '.join(params)}) -> {ret}")
                slot += 1
            elif kind != "enum" and kind != "struct":
                print(f"  {w.str(mname)}({', '.join(params)}) -> {ret}")


if __name__ == "__main__":
    main()
