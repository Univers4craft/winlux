// System.IO.Compression de la mscorlib Winlux, suite (#733) : compression
// DEFLATE et flux GZip dans les deux sens, pour les bases KeePass (KDBX
// compressées en GZip) et tout programme qui en écrit. Licence GPL 3.
//
// Écrit d'après la RFC 1951 (format DEFLATE : codes de Huffman fixes,
// recherche de répétitions LZ77), la RFC 1952 (format GZIP, CRC-32) et la
// documentation publique de .NET Framework 4.x (MS Learn : « GZipStream »).
// Aucun code de Microsoft, de Mono, de Wine ni de zlib.
using System.Collections.Generic;

namespace System.IO.Compression
{
    // Compresseur DEFLATE : blocs à codes de Huffman fixes (§ 3.2.6),
    // répétitions trouvées par chaînes de hachage sur 3 octets.
    internal sealed class Deflateur
    {
        private const int Fenetre = 32768, MaxLong = 258, MinLong = 3, MaxChaine = 64, TailleHachage = 1 << 15;
        private static readonly int[] BaseLong = { 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258 };
        private static readonly int[] ExtraLong = { 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0 };
        private static readonly int[] BaseDist = { 1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577 };
        private static readonly int[] ExtraDist = { 0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13 };

        private readonly MemoryStream _sortie = new MemoryStream();
        private int _acc, _nb;

        private Deflateur() { }

        public static byte[] Compresser(byte[] entree)
        {
            Deflateur d = new Deflateur();
            d.Tout(entree);
            return d._sortie.ToArray();
        }

        private void Bits(int valeur, int n)
        {
            _acc |= valeur << _nb;
            _nb += n;
            while (_nb >= 8)
            {
                _sortie.WriteByte((byte)_acc);
                _acc >>= 8;
                _nb -= 8;
            }
        }

        // Les codes de Huffman s'écrivent bit de poids fort d'abord.
        private void Code(int code, int longueur)
        {
            int r = 0;
            for (int i = 0; i < longueur; i++) { r = (r << 1) | (code & 1); code >>= 1; }
            Bits(r, longueur);
        }

        private void Litteral(int v)
        {
            if (v < 144) Code(0x30 + v, 8);
            else if (v < 256) Code(0x190 + v - 144, 9);
            else if (v < 280) Code(v - 256, 7);
            else Code(0xC0 + v - 280, 8);
        }

        private void Repetition(int longueur, int distance)
        {
            int i = BaseLong.Length - 1;
            while (BaseLong[i] > longueur) i--;
            Litteral(257 + i);
            if (ExtraLong[i] > 0) Bits(longueur - BaseLong[i], ExtraLong[i]);
            int j = BaseDist.Length - 1;
            while (BaseDist[j] > distance) j--;
            Code(j, 5);
            if (ExtraDist[j] > 0) Bits(distance - BaseDist[j], ExtraDist[j]);
        }

        private static int Hacher(byte[] e, int i) { return ((e[i] << 10) ^ (e[i + 1] << 5) ^ e[i + 2]) & (TailleHachage - 1); }

        private void Tout(byte[] e)
        {
            Bits(1, 1); // dernier bloc
            Bits(1, 2); // codes fixes
            int[] tete = new int[TailleHachage];
            int[] prec = new int[Fenetre];
            for (int k = 0; k < tete.Length; k++) tete[k] = -1;
            int i = 0, n = e.Length;
            while (i < n)
            {
                int meilleure = 0, distance = 0;
                if (i + MinLong <= n)
                {
                    int h = Hacher(e, i);
                    int c = tete[h];
                    int limite = MaxChaine;
                    int max = Math.Min(MaxLong, n - i);
                    while (c >= 0 && i - c <= Fenetre && limite-- > 0)
                    {
                        if (e[c + meilleure] == e[i + meilleure])
                        {
                            int l = 0;
                            while (l < max && e[c + l] == e[i + l]) l++;
                            if (l > meilleure) { meilleure = l; distance = i - c; if (l == max) break; }
                        }
                        c = prec[c & (Fenetre - 1)];
                    }
                    prec[i & (Fenetre - 1)] = tete[h];
                    tete[h] = i;
                }
                if (meilleure >= MinLong)
                {
                    Repetition(meilleure, distance);
                    // Les positions sautées entrent aussi dans les chaînes.
                    for (int k = i + 1; k < i + meilleure && k + MinLong <= n; k++)
                    {
                        int h = Hacher(e, k);
                        prec[k & (Fenetre - 1)] = tete[h];
                        tete[h] = k;
                    }
                    i += meilleure;
                }
                else
                {
                    Litteral(e[i]);
                    i++;
                }
            }
            Litteral(256); // fin de bloc
            if (_nb > 0) { _sortie.WriteByte((byte)_acc); _acc = 0; _nb = 0; }
        }
    }

    // CRC-32 de la RFC 1952 (polynôme 0xEDB88320).
    internal static class Crc32
    {
        private static uint[] s_table;

        public static uint Calculer(byte[] d, int debut, int longueur)
        {
            if (s_table == null)
            {
                uint[] t = new uint[256];
                for (uint n = 0; n < 256; n++)
                {
                    uint c = n;
                    for (int k = 0; k < 8; k++) c = (c & 1) != 0 ? 0xEDB88320u ^ (c >> 1) : c >> 1;
                    t[n] = c;
                }
                s_table = t;
            }
            uint crc = 0xFFFFFFFFu;
            for (int i = debut; i < debut + longueur; i++) crc = s_table[(crc ^ d[i]) & 0xFF] ^ (crc >> 8);
            return crc ^ 0xFFFFFFFFu;
        }
    }

    public class GZipStream : Stream
    {
        private Stream _source;
        private readonly bool _laisserOuvert;
        private MemoryStream _clair;
        private MemoryStream _aEcrire;

        public GZipStream(Stream stream, CompressionMode mode) : this(stream, mode, false) { }

        public GZipStream(Stream stream, CompressionMode mode, bool leaveOpen)
        {
            if (stream == null) throw new ArgumentNullException("stream");
            if (mode == CompressionMode.Compress)
            {
                if (!stream.CanWrite) throw new ArgumentException("Stream does not support writing.", "stream");
                _aEcrire = new MemoryStream();
            }
            else if (mode != CompressionMode.Decompress) throw new ArgumentException("Enum value was out of legal range.", "mode");
            else if (!stream.CanRead) throw new ArgumentException("Stream does not support reading.", "stream");
            _source = stream;
            _laisserOuvert = leaveOpen;
        }

        public GZipStream(Stream stream, CompressionLevel compressionLevel) : this(stream, CompressionMode.Compress, false) { }
        public GZipStream(Stream stream, CompressionLevel compressionLevel, bool leaveOpen) : this(stream, CompressionMode.Compress, leaveOpen) { }

        public Stream BaseStream { get { return _source; } }
        public override bool CanRead { get { return _source != null && _aEcrire == null; } }
        public override bool CanSeek { get { return false; } }
        public override bool CanWrite { get { return _source != null && _aEcrire != null; } }
        public override long Length { get { throw new NotSupportedException("This operation is not supported."); } }
        public override long Position
        {
            get { throw new NotSupportedException("This operation is not supported."); }
            set { throw new NotSupportedException("This operation is not supported."); }
        }

        public override void Flush() { if (_source == null) throw new ObjectDisposedException("GZipStream"); }
        public override long Seek(long offset, SeekOrigin origin) { throw new NotSupportedException("This operation is not supported."); }
        public override void SetLength(long value) { throw new NotSupportedException("This operation is not supported."); }

        public override void Write(byte[] buffer, int offset, int count)
        {
            if (_source == null) throw new ObjectDisposedException("GZipStream");
            if (_aEcrire == null) throw new InvalidOperationException("Writing to the compression stream is not supported.");
            _aEcrire.Write(buffer, offset, count);
        }

        public override int Read(byte[] buffer, int offset, int count)
        {
            if (_source == null) throw new ObjectDisposedException("GZipStream");
            if (_aEcrire != null) throw new InvalidOperationException("Reading from the compression stream is not supported.");
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (offset < 0 || count < 0 || offset + count > buffer.Length) throw new ArgumentOutOfRangeException("count");
            if (_clair == null)
            {
                MemoryStream brut = new MemoryStream();
                _source.CopyTo(brut);
                _clair = new MemoryStream(Decompresser(brut.ToArray()));
            }
            return _clair.Read(buffer, offset, count);
        }

        // RFC 1952 § 2.3 : en-tête (1F 8B, méthode 8, drapeaux, date, XFL,
        // système), champs facultatifs, données DEFLATE, CRC-32 et taille.
        private static byte[] Decompresser(byte[] g)
        {
            if (g.Length == 0) return g;
            if (g.Length < 18 || g[0] != 0x1F || g[1] != 0x8B || g[2] != 8)
                throw new InvalidDataException("The magic number in GZip header is not correct. Make sure you are passing in a GZip stream.");
            int drapeaux = g[3];
            int p = 10;
            if ((drapeaux & 4) != 0) p += 2 + (g[p] | (g[p + 1] << 8));
            if ((drapeaux & 8) != 0) { while (p < g.Length && g[p] != 0) p++; p++; }
            if ((drapeaux & 16) != 0) { while (p < g.Length && g[p] != 0) p++; p++; }
            if ((drapeaux & 2) != 0) p += 2;
            if (p > g.Length - 8) throw new InvalidDataException("Found invalid data while decoding.");
            byte[] corps = new byte[g.Length - p];
            Array.Copy(g, p, corps, 0, corps.Length);
            return Inflateur.Decompresser(corps);
        }

        protected override void Dispose(bool disposing)
        {
            try
            {
                if (disposing && _source != null && _aEcrire != null)
                {
                    byte[] clair = _aEcrire.ToArray();
                    byte[] entete = { 0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 0x0B };
                    _source.Write(entete, 0, entete.Length);
                    byte[] c = Deflateur.Compresser(clair);
                    _source.Write(c, 0, c.Length);
                    uint crc = Crc32.Calculer(clair, 0, clair.Length);
                    byte[] fin = new byte[8];
                    for (int i = 0; i < 4; i++) { fin[i] = (byte)(crc >> (8 * i)); fin[4 + i] = (byte)((uint)clair.Length >> (8 * i)); }
                    _source.Write(fin, 0, 8);
                    _source.Flush();
                }
            }
            finally
            {
                if (disposing && _source != null && !_laisserOuvert) _source.Dispose();
                _source = null;
                _aEcrire = null;
                base.Dispose(disposing);
            }
        }
    }
}
