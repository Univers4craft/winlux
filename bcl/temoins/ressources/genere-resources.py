#!/usr/bin/env python3
# Produit temoin.resources, le fichier de ressources du témoin
# bcl/temoins/RessourcesGerees.cs (#733). Tout est écrit ici, d'après la
# description publique du format .resources et la spécification publiée
# [MS-NRBF] pour l'image sérialisée ; aucun outil de Microsoft.
# Usage : python3 genere-resources.py [sortie]
import struct, sys, zlib

def lp(s):  # chaîne préfixée par sa longueur en 7 bits (UTF-8)
    b = s.encode('utf-8')
    return uleb(len(b)) + b

def uleb(n):
    out = b''
    while True:
        c = n & 0x7F
        n >>= 7
        out += bytes([c | (0x80 if n else 0)])
        if not n:
            return out

def png(w, h, rgb):
    def bloc(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xFFFFFFFF)
    lignes = b''.join(b'\x00' + bytes(rgb) * w for _ in range(h))
    return (b'\x89PNG\r\n\x1a\n' + bloc(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0))
            + bloc(b'IDAT', zlib.compress(lignes)) + bloc(b'IEND', b''))

def bitmap_nrbf(donnees):
    r = b'\x00' + struct.pack('<iiii', 1, -1, 1, 0)                 # SerializedStreamHeader
    r += b'\x0c' + struct.pack('<i', 2) + lp('System.Drawing')        # BinaryLibrary
    r += b'\x05' + struct.pack('<i', 1) + lp('System.Drawing.Bitmap') + struct.pack('<i', 1) + lp('Data')
    r += b'\x07' + b'\x02' + struct.pack('<i', 2)                     # PrimitiveArray de Byte, bibliothèque 2
    r += b'\x09' + struct.pack('<i', 3)                               # MemberReference
    r += b'\x0f' + struct.pack('<ii', 3, len(donnees)) + b'\x02' + donnees  # ArraySinglePrimitive
    return r + b'\x0b'                                                # MessageEnd

types = ['System.Drawing.Bitmap, System.Drawing']
entrees = [
    ('Texte', uleb(1) + lp('Bonjour de Winlux')),
    ('Nombre', uleb(8) + struct.pack('<i', 42)),
    ('Octets', uleb(0x20) + struct.pack('<i', 3) + b'\x01\x02\x03'),
    ('Image', uleb(0x40) + bitmap_nrbf(png(2, 3, (255, 0, 0)))),
]

entete_types = lp('System.Resources.ResourceReader, mscorlib') + lp('System.Resources.RuntimeResourceSet')
f = struct.pack('<iii', -1091581234, 1, len(entete_types)) + entete_types
f += struct.pack('<iii', 2, len(entrees), len(types))
for t in types:
    f += lp(t)
pad = b'PAD'
i = 0
while len(f) % 8:
    f += pad[i % 3:i % 3 + 1]
    i += 1
noms, donnees, positions = b'', b'', []
for nom, valeur in entrees:
    positions.append(len(noms))
    n = nom.encode('utf-16-le')
    noms += uleb(len(n)) + n + struct.pack('<i', len(donnees))
    donnees += valeur
f += b''.join(struct.pack('<i', k) for k in range(len(entrees)))    # hachages (non lus)
f += b''.join(struct.pack('<i', p) for p in positions)
debut_donnees = len(f) + 4 + len(noms)
f += struct.pack('<i', debut_donnees) + noms + donnees
open(sys.argv[1] if len(sys.argv) > 1 else 'temoin.resources', 'wb').write(f)
