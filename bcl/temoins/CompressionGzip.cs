// Témoin de GZipStream et de la compression DEFLATE (#733) : aller-retour
// d'un texte répétitif et d'octets variés, flux vide, en-tête GZip.
// La sortie a aussi été vérifiée avec gzip -t (CRC-32 et taille justes).
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.IO;
using System.IO.Compression;
using System.Text;

static class Program
{
    static byte[] Gzip(byte[] d)
    {
        MemoryStream m = new MemoryStream();
        using (GZipStream g = new GZipStream(m, CompressionMode.Compress, true)) g.Write(d, 0, d.Length);
        return m.ToArray();
    }

    static byte[] Gunzip(byte[] d)
    {
        MemoryStream sortie = new MemoryStream();
        using (GZipStream g = new GZipStream(new MemoryStream(d), CompressionMode.Decompress)) g.CopyTo(sortie);
        return sortie.ToArray();
    }

    static bool Egaux(byte[] a, byte[] b)
    {
        if (a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++) if (a[i] != b[i]) return false;
        return true;
    }

    static int Main()
    {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 2000; i++) sb.Append("<Entry><Title>Compte ").Append(i % 37).Append("</Title></Entry>\n");
        byte[] texte = Encoding.UTF8.GetBytes(sb.ToString());
        byte[] z = Gzip(texte);
        if (z.Length < 18 || z[0] != 0x1F || z[1] != 0x8B || z[2] != 8) return 1;
        if (z.Length * 5 > texte.Length) return 2; // le texte répétitif doit rétrécir
        if (!Egaux(Gunzip(z), texte)) return 3;

        byte[] varies = new byte[70000];
        uint x = 12345;
        for (int i = 0; i < varies.Length; i++) { x = x * 1103515245 + 12345; varies[i] = (byte)(i < 40000 ? x >> 16 : varies[i - 33000]); }
        if (!Egaux(Gunzip(Gzip(varies)), varies)) return 4;
        if (Gunzip(Gzip(new byte[0])).Length != 0) return 5;

        MemoryStream m = new MemoryStream();
        using (DeflateStream d = new DeflateStream(m, CompressionMode.Compress, true)) d.Write(texte, 0, texte.Length);
        MemoryStream r = new MemoryStream();
        m.Position = 0;
        using (DeflateStream d = new DeflateStream(m, CompressionMode.Decompress)) d.CopyTo(r);
        if (!Egaux(r.ToArray(), texte)) return 6;

        try { Gunzip(new byte[] { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18 }); return 7; }
        catch (InvalidDataException) { }
        return 200;
    }
}
