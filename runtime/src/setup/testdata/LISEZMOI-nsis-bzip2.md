# nsis-bzip2-2500000.bz

Bloc de fichier d'un installateur NSIS compressé en bzip2, produit par nous
avec makensis 3 (paquet `nsis` d'Ubuntu 24.04) pour #1203. Le fichier
installé, `big.bin`, fait 2 500 000 octets ; il tient en trois blocs bzip2.

    python3 gen.py 2500000 > big.bin    # gen.py ci-dessous
    cat > essai.nsi <<'NSI'
    SetCompressor bzip2
    Name "Essai Bzip"
    OutFile "essai.exe"
    InstallDir "$PROGRAMFILES\EssaiBzip"
    Section
    SetOutPath $INSTDIR
    File big.bin
    SectionEnd
    NSI
    makensis -V1 essai.nsi

`gen.py` (la même formule que `generated()` dans `nsis_bzip2.rs`) :

    import sys
    n = int(sys.argv[1]); out = bytearray()
    for i in range(n):
        if (i // 1000) % 3 == 0: out.append(65)
        elif (i // 1000) % 3 == 1: out.append(b"winlux bzip2 "[i % 13])
        else: out.append((i * i * 31 + i // 7) % 251)
    sys.stdout.buffer.write(out)

Le bloc est extrait de `essai.exe` : après la structure `firstheader`
(signature « NullsoftInst »), on saute le bloc d'en-tête (sa longueur sur
4 octets, bit haut levé), puis on garde le corps du premier bloc de données
sans ses 4 octets de longueur.
