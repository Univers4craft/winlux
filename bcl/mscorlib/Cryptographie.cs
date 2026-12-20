// System.Security.Cryptography de la mscorlib Winlux (#167, KeePass) :
// hachages (MD5, SHA-1, SHA-256, SHA-384, SHA-512), HMAC, AES et Rijndael à
// blocs de 128 bits (ECB, CBC), CryptoStream, générateur aléatoire, DPAPI
// (ProtectedData, ProtectedMemory) et la vérification de signature RSA.
// Licence GPL 3. Écrit d'après la documentation publique : Learn (classes
// HashAlgorithm, KeyedHashAlgorithm, HMAC, SymmetricAlgorithm, Aes,
// Rijndael, CryptoStream, RandomNumberGenerator, ProtectedData,
// ProtectedMemory, RSACryptoServiceProvider, ICryptoTransform), FIPS 180-4
// (SHA), FIPS 197 (AES), RFC 1321 (MD5), RFC 2104 (HMAC), RFC 8017
// (PKCS #1 v1.5) et NIST SP 800-38A (modes ECB et CBC). Aucun code de
// Microsoft, de Mono ni de Wine.
//
// Limites, nommées : Rijndael n'accepte que des blocs de 128 bits (c'est
// AES) ; modes ECB et CBC seulement ; RSA ne fait que vérifier une
// signature PKCS #1 v1.5 (clé publique lue par FromXmlString).
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace System.Security.Cryptography
{
    public class CryptographicException : SystemException
    {
        public CryptographicException() : base("Error occurred during a cryptographic operation.") { }
        public CryptographicException(string message) : base(message) { }
        public CryptographicException(string message, Exception inner) : base(message, inner) { }
        public CryptographicException(int hr) : base("Error occurred during a cryptographic operation.") { }
    }

    public class CryptographicUnexpectedOperationException : CryptographicException
    {
        public CryptographicUnexpectedOperationException() { }
        public CryptographicUnexpectedOperationException(string message) : base(message) { }
    }

    public interface ICryptoTransform : IDisposable
    {
        int InputBlockSize { get; }
        int OutputBlockSize { get; }
        bool CanTransformMultipleBlocks { get; }
        bool CanReuseTransform { get; }
        int TransformBlock(byte[] inputBuffer, int inputOffset, int inputCount, byte[] outputBuffer, int outputOffset);
        byte[] TransformFinalBlock(byte[] inputBuffer, int inputOffset, int inputCount);
    }

    public enum CipherMode { CBC = 1, ECB = 2, OFB = 3, CFB = 4, CTS = 5 }
    public enum PaddingMode { None = 1, PKCS7 = 2, Zeros = 3, ANSIX923 = 4, ISO10126 = 5 }
    public enum CryptoStreamMode { Read = 0, Write = 1 }
    public enum DataProtectionScope { CurrentUser = 0, LocalMachine = 1 }
    public enum MemoryProtectionScope { SameProcess = 0, CrossProcess = 1, SameLogon = 2 }

    public sealed class KeySizes
    {
        public KeySizes(int minSize, int maxSize, int skipSize) { MinSize = minSize; MaxSize = maxSize; SkipSize = skipSize; }
        public int MinSize { get; private set; }
        public int MaxSize { get; private set; }
        public int SkipSize { get; private set; }
        internal bool Allows(int size)
        {
            if (size < MinSize || size > MaxSize) return false;
            if (SkipSize == 0) return size == MinSize;
            return (size - MinSize) % SkipSize == 0;
        }
    }

    // ------------------------------------------------------------------
    //  Hachages
    // ------------------------------------------------------------------

    public abstract class HashAlgorithm : ICryptoTransform, IDisposable
    {
        protected int HashSizeValue;
        protected internal byte[] HashValue;
        protected int State;
        private bool disposed;

        protected HashAlgorithm() { }

        public static HashAlgorithm Create() { return new SHA1Managed(); }
        public static HashAlgorithm Create(string hashName) { return CryptoNames.Hash(hashName); }

        public virtual int HashSize { get { return HashSizeValue; } }
        public virtual byte[] Hash
        {
            get
            {
                if (disposed) throw new ObjectDisposedException(null);
                if (State != 0) throw new CryptographicUnexpectedOperationException("Hash must be finalized before the hash value is retrieved.");
                return HashValue == null ? null : (byte[])HashValue.Clone();
            }
        }
        public virtual int InputBlockSize { get { return 1; } }
        public virtual int OutputBlockSize { get { return 1; } }
        public virtual bool CanTransformMultipleBlocks { get { return true; } }
        public virtual bool CanReuseTransform { get { return true; } }

        public abstract void Initialize();
        protected abstract void HashCore(byte[] array, int ibStart, int cbSize);
        protected abstract byte[] HashFinal();

        public byte[] ComputeHash(byte[] buffer)
        {
            if (buffer == null) throw new ArgumentNullException("buffer");
            return ComputeHash(buffer, 0, buffer.Length);
        }

        public byte[] ComputeHash(byte[] buffer, int offset, int count)
        {
            if (disposed) throw new ObjectDisposedException(null);
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (offset < 0 || count < 0 || count > buffer.Length - offset) throw new ArgumentException("Invalid offset or length.");
            HashCore(buffer, offset, count);
            HashValue = HashFinal();
            byte[] r = (byte[])HashValue.Clone();
            Initialize();
            State = 0;
            return r;
        }

        public byte[] ComputeHash(Stream inputStream)
        {
            if (disposed) throw new ObjectDisposedException(null);
            byte[] b = new byte[4096];
            int n;
            while ((n = inputStream.Read(b, 0, b.Length)) > 0) HashCore(b, 0, n);
            HashValue = HashFinal();
            byte[] r = (byte[])HashValue.Clone();
            Initialize();
            State = 0;
            return r;
        }

        public int TransformBlock(byte[] inputBuffer, int inputOffset, int inputCount, byte[] outputBuffer, int outputOffset)
        {
            if (disposed) throw new ObjectDisposedException(null);
            if (inputBuffer == null) throw new ArgumentNullException("inputBuffer");
            if (inputOffset < 0 || inputCount < 0 || inputCount > inputBuffer.Length - inputOffset) throw new ArgumentException("Invalid offset or length.");
            State = 1;
            HashCore(inputBuffer, inputOffset, inputCount);
            if (outputBuffer != null && (inputBuffer != outputBuffer || inputOffset != outputOffset))
                Array.Copy(inputBuffer, inputOffset, outputBuffer, outputOffset, inputCount);
            return inputCount;
        }

        public byte[] TransformFinalBlock(byte[] inputBuffer, int inputOffset, int inputCount)
        {
            if (disposed) throw new ObjectDisposedException(null);
            if (inputBuffer == null) throw new ArgumentNullException("inputBuffer");
            if (inputOffset < 0 || inputCount < 0 || inputCount > inputBuffer.Length - inputOffset) throw new ArgumentException("Invalid offset or length.");
            HashCore(inputBuffer, inputOffset, inputCount);
            HashValue = HashFinal();
            byte[] copy = new byte[inputCount];
            Array.Copy(inputBuffer, inputOffset, copy, 0, inputCount);
            State = 0;
            return copy;
        }

        public void Clear() { ((IDisposable)this).Dispose(); }
        public void Dispose() { Dispose(true); }
        protected virtual void Dispose(bool disposing)
        {
            if (disposing)
            {
                if (HashValue != null) Array.Clear(HashValue, 0, HashValue.Length);
                HashValue = null;
                disposed = true;
            }
        }
        void IDisposable.Dispose() { Dispose(true); }
    }

    /// Hachage par blocs : tampon, compteur de longueur, rembourrage
    /// Merkle-Damgård (FIPS 180-4 § 5.1, RFC 1321 § 3.1-3.2).
    internal abstract class BlockHash
    {
        readonly byte[] block;
        int fill;
        ulong length;
        readonly bool littleEndianLength;

        protected BlockHash(int blockSize, bool littleEndianLength)
        {
            block = new byte[blockSize];
            this.littleEndianLength = littleEndianLength;
        }

        protected abstract void Compress(byte[] b, int o);
        protected abstract void ResetState();
        protected abstract byte[] Digest();

        public void Reset() { fill = 0; length = 0; Array.Clear(block, 0, block.Length); ResetState(); }

        public void Update(byte[] a, int o, int n)
        {
            length += (ulong)n;
            if (fill > 0)
            {
                int take = Math.Min(n, block.Length - fill);
                Array.Copy(a, o, block, fill, take);
                fill += take; o += take; n -= take;
                if (fill == block.Length) { Compress(block, 0); fill = 0; }
            }
            while (n >= block.Length) { Compress(a, o); o += block.Length; n -= block.Length; }
            if (n > 0) { Array.Copy(a, o, block, 0, n); fill = n; }
        }

        public byte[] Final()
        {
            ulong bits = length * 8;
            int lenBytes = block.Length == 128 ? 16 : 8;
            byte[] pad = new byte[block.Length * 2];
            pad[0] = 0x80;
            int padLen = block.Length - fill;
            if (padLen < 1 + lenBytes) padLen += block.Length;
            // Longueur en bits sur les derniers octets (les 64 bits de poids
            // fort de SHA-384/512 restent à zéro).
            for (int i = 0; i < 8; i++)
            {
                byte v = (byte)(bits >> (8 * i));
                if (littleEndianLength) pad[padLen - 8 + i] = v;
                else pad[padLen - 1 - i] = v;
            }
            ulong saved = length;
            Update(pad, 0, padLen);
            length = saved;
            byte[] d = Digest();
            Reset();
            return d;
        }

        protected static uint Be32(byte[] b, int o) { return (uint)(b[o] << 24 | b[o + 1] << 16 | b[o + 2] << 8 | b[o + 3]); }
        protected static uint Le32(byte[] b, int o) { return (uint)(b[o] | b[o + 1] << 8 | b[o + 2] << 16 | b[o + 3] << 24); }
        protected static ulong Be64(byte[] b, int o) { return ((ulong)Be32(b, o) << 32) | Be32(b, o + 4); }
        protected static void PutBe32(byte[] b, int o, uint v) { b[o] = (byte)(v >> 24); b[o + 1] = (byte)(v >> 16); b[o + 2] = (byte)(v >> 8); b[o + 3] = (byte)v; }
        protected static void PutLe32(byte[] b, int o, uint v) { b[o] = (byte)v; b[o + 1] = (byte)(v >> 8); b[o + 2] = (byte)(v >> 16); b[o + 3] = (byte)(v >> 24); }
        protected static void PutBe64(byte[] b, int o, ulong v) { PutBe32(b, o, (uint)(v >> 32)); PutBe32(b, o + 4, (uint)v); }
        protected static uint Rol(uint x, int n) { return (x << n) | (x >> (32 - n)); }
        protected static uint Ror(uint x, int n) { return (x >> n) | (x << (32 - n)); }
        protected static ulong Ror64(ulong x, int n) { return (x >> n) | (x << (64 - n)); }
    }

    /// MD5 (RFC 1321).
    internal sealed class Md5Core : BlockHash
    {
        uint a, b, c, d;
        readonly uint[] x = new uint[16];
        static readonly int[] S = {
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
            5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
            4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21 };
        static readonly uint[] T = MakeT();
        static uint[] MakeT()
        {
            // T[i] = partie entière de 2^32 × |sin(i + 1)| (RFC 1321 § 3.4).
            uint[] t = new uint[64];
            for (int i = 0; i < 64; i++) t[i] = (uint)(long)(Math.Abs(Math.Sin(i + 1)) * 4294967296.0);
            return t;
        }
        public Md5Core() : base(64, true) { ResetState(); }
        protected override void ResetState() { a = 0x67452301; b = 0xefcdab89; c = 0x98badcfe; d = 0x10325476; }
        protected override void Compress(byte[] m, int o)
        {
            for (int i = 0; i < 16; i++) x[i] = Le32(m, o + 4 * i);
            uint aa = a, bb = b, cc = c, dd = d;
            for (int i = 0; i < 64; i++)
            {
                uint f; int g;
                if (i < 16) { f = (bb & cc) | (~bb & dd); g = i; }
                else if (i < 32) { f = (bb & dd) | (cc & ~dd); g = (5 * i + 1) & 15; }
                else if (i < 48) { f = bb ^ cc ^ dd; g = (3 * i + 5) & 15; }
                else { f = cc ^ (bb | ~dd); g = (7 * i) & 15; }
                uint tmp = dd; dd = cc; cc = bb;
                bb = bb + Rol(aa + f + T[i] + x[g], S[i]);
                aa = tmp;
            }
            a += aa; b += bb; c += cc; d += dd;
        }
        protected override byte[] Digest()
        {
            byte[] r = new byte[16];
            PutLe32(r, 0, a); PutLe32(r, 4, b); PutLe32(r, 8, c); PutLe32(r, 12, d);
            return r;
        }
    }

    /// SHA-1 (FIPS 180-4 § 6.1).
    internal sealed class Sha1Core : BlockHash
    {
        readonly uint[] h = new uint[5];
        readonly uint[] w = new uint[80];
        public Sha1Core() : base(64, false) { ResetState(); }
        protected override void ResetState() { h[0] = 0x67452301; h[1] = 0xefcdab89; h[2] = 0x98badcfe; h[3] = 0x10325476; h[4] = 0xc3d2e1f0; }
        protected override void Compress(byte[] m, int o)
        {
            for (int t = 0; t < 16; t++) w[t] = Be32(m, o + 4 * t);
            for (int t = 16; t < 80; t++) w[t] = Rol(w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16], 1);
            uint a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
            for (int t = 0; t < 80; t++)
            {
                uint f, k;
                if (t < 20) { f = (b & c) | (~b & d); k = 0x5a827999; }
                else if (t < 40) { f = b ^ c ^ d; k = 0x6ed9eba1; }
                else if (t < 60) { f = (b & c) | (b & d) | (c & d); k = 0x8f1bbcdc; }
                else { f = b ^ c ^ d; k = 0xca62c1d6; }
                uint tmp = Rol(a, 5) + f + e + k + w[t];
                e = d; d = c; c = Rol(b, 30); b = a; a = tmp;
            }
            h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e;
        }
        protected override byte[] Digest()
        {
            byte[] r = new byte[20];
            for (int i = 0; i < 5; i++) PutBe32(r, 4 * i, h[i]);
            return r;
        }
    }

    /// SHA-256 (FIPS 180-4 § 6.2).
    internal sealed class Sha256Core : BlockHash
    {
        static readonly uint[] K = {
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
            0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
            0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
            0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
            0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
            0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2 };
        readonly uint[] h = new uint[8];
        readonly uint[] w = new uint[64];
        public Sha256Core() : base(64, false) { ResetState(); }
        protected override void ResetState()
        {
            h[0] = 0x6a09e667; h[1] = 0xbb67ae85; h[2] = 0x3c6ef372; h[3] = 0xa54ff53a;
            h[4] = 0x510e527f; h[5] = 0x9b05688c; h[6] = 0x1f83d9ab; h[7] = 0x5be0cd19;
        }
        protected override void Compress(byte[] m, int o)
        {
            for (int t = 0; t < 16; t++) w[t] = Be32(m, o + 4 * t);
            for (int t = 16; t < 64; t++)
            {
                uint s0 = Ror(w[t - 15], 7) ^ Ror(w[t - 15], 18) ^ (w[t - 15] >> 3);
                uint s1 = Ror(w[t - 2], 17) ^ Ror(w[t - 2], 19) ^ (w[t - 2] >> 10);
                w[t] = w[t - 16] + s0 + w[t - 7] + s1;
            }
            uint a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7];
            for (int t = 0; t < 64; t++)
            {
                uint t1 = hh + (Ror(e, 6) ^ Ror(e, 11) ^ Ror(e, 25)) + ((e & f) ^ (~e & g)) + K[t] + w[t];
                uint t2 = (Ror(a, 2) ^ Ror(a, 13) ^ Ror(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
                hh = g; g = f; f = e; e = d + t1; d = c; c = b; b = a; a = t1 + t2;
            }
            h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e; h[5] += f; h[6] += g; h[7] += hh;
        }
        protected override byte[] Digest()
        {
            byte[] r = new byte[32];
            for (int i = 0; i < 8; i++) PutBe32(r, 4 * i, h[i]);
            return r;
        }
    }

    /// SHA-512 et SHA-384 (FIPS 180-4 § 6.4, § 6.5).
    internal sealed class Sha512Core : BlockHash
    {
        static readonly ulong[] K = {
            0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc, 0x3956c25bf348b538,
            0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118, 0xd807aa98a3030242, 0x12835b0145706fbe,
            0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2, 0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235,
            0xc19bf174cf692694, 0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
            0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5, 0x983e5152ee66dfab,
            0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4, 0xc6e00bf33da88fc2, 0xd5a79147930aa725,
            0x06ca6351e003826f, 0x142929670a0e6e70, 0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed,
            0x53380d139d95b3df, 0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
            0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30, 0xd192e819d6ef5218,
            0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8, 0x19a4c116b8d2d0c8, 0x1e376c085141ab53,
            0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8, 0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373,
            0x682e6ff3d6b2b8a3, 0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
            0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b, 0xca273eceea26619c,
            0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178, 0x06f067aa72176fba, 0x0a637dc5a2c898a6,
            0x113f9804bef90dae, 0x1b710b35131c471b, 0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc,
            0x431d67c49c100d4c, 0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817 };
        readonly ulong[] h = new ulong[8];
        readonly ulong[] w = new ulong[80];
        readonly bool is384;
        public Sha512Core(bool is384) : base(128, false) { this.is384 = is384; ResetState(); }
        protected override void ResetState()
        {
            if (is384)
            {
                h[0] = 0xcbbb9d5dc1059ed8; h[1] = 0x629a292a367cd507; h[2] = 0x9159015a3070dd17; h[3] = 0x152fecd8f70e5939;
                h[4] = 0x67332667ffc00b31; h[5] = 0x8eb44a8768581511; h[6] = 0xdb0c2e0d64f98fa7; h[7] = 0x47b5481dbefa4fa4;
            }
            else
            {
                h[0] = 0x6a09e667f3bcc908; h[1] = 0xbb67ae8584caa73b; h[2] = 0x3c6ef372fe94f82b; h[3] = 0xa54ff53a5f1d36f1;
                h[4] = 0x510e527fade682d1; h[5] = 0x9b05688c2b3e6c1f; h[6] = 0x1f83d9abfb41bd6b; h[7] = 0x5be0cd19137e2179;
            }
        }
        protected override void Compress(byte[] m, int o)
        {
            for (int t = 0; t < 16; t++) w[t] = Be64(m, o + 8 * t);
            for (int t = 16; t < 80; t++)
            {
                ulong s0 = Ror64(w[t - 15], 1) ^ Ror64(w[t - 15], 8) ^ (w[t - 15] >> 7);
                ulong s1 = Ror64(w[t - 2], 19) ^ Ror64(w[t - 2], 61) ^ (w[t - 2] >> 6);
                w[t] = w[t - 16] + s0 + w[t - 7] + s1;
            }
            ulong a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7];
            for (int t = 0; t < 80; t++)
            {
                ulong t1 = hh + (Ror64(e, 14) ^ Ror64(e, 18) ^ Ror64(e, 41)) + ((e & f) ^ (~e & g)) + K[t] + w[t];
                ulong t2 = (Ror64(a, 28) ^ Ror64(a, 34) ^ Ror64(a, 39)) + ((a & b) ^ (a & c) ^ (b & c));
                hh = g; g = f; f = e; e = d + t1; d = c; c = b; b = a; a = t1 + t2;
            }
            h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e; h[5] += f; h[6] += g; h[7] += hh;
        }
        protected override byte[] Digest()
        {
            byte[] full = new byte[64];
            for (int i = 0; i < 8; i++) PutBe64(full, 8 * i, h[i]);
            if (!is384) return full;
            byte[] r = new byte[48];
            Array.Copy(full, r, 48);
            return r;
        }
    }

    /// Hachage .NET adossé à un `BlockHash`.
    public abstract class MD5 : HashAlgorithm
    {
        internal BlockHash core = new Md5Core();
        protected MD5() { HashSizeValue = 128; }
        public static new MD5 Create() { return new MD5CryptoServiceProvider(); }
        public static new MD5 Create(string name) { return new MD5CryptoServiceProvider(); }
        public override void Initialize() { core.Reset(); }
        protected override void HashCore(byte[] a, int o, int n) { core.Update(a, o, n); }
        protected override byte[] HashFinal() { return core.Final(); }
    }
    public sealed class MD5CryptoServiceProvider : MD5 { }
    public sealed class MD5Cng : MD5 { }

    public abstract class SHA1 : HashAlgorithm
    {
        internal BlockHash core = new Sha1Core();
        protected SHA1() { HashSizeValue = 160; }
        public static new SHA1 Create() { return new SHA1Managed(); }
        public static new SHA1 Create(string name) { return new SHA1Managed(); }
        public override void Initialize() { core.Reset(); }
        protected override void HashCore(byte[] a, int o, int n) { core.Update(a, o, n); }
        protected override byte[] HashFinal() { return core.Final(); }
    }
    public class SHA1Managed : SHA1 { }
    public sealed class SHA1CryptoServiceProvider : SHA1 { }
    public sealed class SHA1Cng : SHA1 { }

    public abstract class SHA256 : HashAlgorithm
    {
        internal BlockHash core = new Sha256Core();
        protected SHA256() { HashSizeValue = 256; }
        public static new SHA256 Create() { return new SHA256Managed(); }
        public static new SHA256 Create(string name) { return new SHA256Managed(); }
        public override void Initialize() { core.Reset(); }
        protected override void HashCore(byte[] a, int o, int n) { core.Update(a, o, n); }
        protected override byte[] HashFinal() { return core.Final(); }
    }
    public class SHA256Managed : SHA256 { }
    public sealed class SHA256CryptoServiceProvider : SHA256 { }
    public sealed class SHA256Cng : SHA256 { }

    public abstract class SHA384 : HashAlgorithm
    {
        internal BlockHash core = new Sha512Core(true);
        protected SHA384() { HashSizeValue = 384; }
        public static new SHA384 Create() { return new SHA384Managed(); }
        public static new SHA384 Create(string name) { return new SHA384Managed(); }
        public override void Initialize() { core.Reset(); }
        protected override void HashCore(byte[] a, int o, int n) { core.Update(a, o, n); }
        protected override byte[] HashFinal() { return core.Final(); }
    }
    public class SHA384Managed : SHA384 { }
    public sealed class SHA384CryptoServiceProvider : SHA384 { }

    public abstract class SHA512 : HashAlgorithm
    {
        internal BlockHash core = new Sha512Core(false);
        protected SHA512() { HashSizeValue = 512; }
        public static new SHA512 Create() { return new SHA512Managed(); }
        public static new SHA512 Create(string name) { return new SHA512Managed(); }
        public override void Initialize() { core.Reset(); }
        protected override void HashCore(byte[] a, int o, int n) { core.Update(a, o, n); }
        protected override byte[] HashFinal() { return core.Final(); }
    }
    public class SHA512Managed : SHA512 { }
    public sealed class SHA512CryptoServiceProvider : SHA512 { }
    public sealed class SHA512Cng : SHA512 { }

    internal static class CryptoNames
    {
        static string Norm(string n)
        {
            if (n == null) return "";
            n = n.ToUpperInvariant();
            int dot = n.LastIndexOf('.');
            if (dot >= 0) n = n.Substring(dot + 1);
            return n.Replace("-", "");
        }
        internal static HashAlgorithm Hash(string name)
        {
            switch (Norm(name))
            {
                case "MD5": case "MD5CRYPTOSERVICEPROVIDER": return new MD5CryptoServiceProvider();
                case "SHA": case "SHA1": case "SHA1MANAGED": case "SHA1CRYPTOSERVICEPROVIDER": return new SHA1Managed();
                case "SHA256": case "SHA256MANAGED": case "SHA256CRYPTOSERVICEPROVIDER": return new SHA256Managed();
                case "SHA384": case "SHA384MANAGED": return new SHA384Managed();
                case "SHA512": case "SHA512MANAGED": case "SHA512CRYPTOSERVICEPROVIDER": return new SHA512Managed();
                default: return null;
            }
        }
        /// Nom court (« SHA256 ») d'un algorithme désigné par un nom, un
        /// Type ou une instance (paramètre `halg` de RSA).
        internal static HashAlgorithm FromObject(object halg)
        {
            HashAlgorithm h = halg as HashAlgorithm;
            if (h != null) return h;
            Type t = halg as Type;
            if (t != null) return Hash(t.Name);
            string s = halg as string;
            if (s != null) return Hash(s);
            throw new ArgumentException("Value was invalid.", "halg");
        }
    }

    // ------------------------------------------------------------------
    //  HMAC (RFC 2104)
    // ------------------------------------------------------------------

    public abstract class KeyedHashAlgorithm : HashAlgorithm
    {
        protected byte[] KeyValue;
        public virtual byte[] Key
        {
            get { return KeyValue == null ? null : (byte[])KeyValue.Clone(); }
            set
            {
                if (State != 0) throw new CryptographicException("Hash key cannot be changed after the first write to the stream.");
                KeyValue = (byte[])value.Clone();
            }
        }
        public static new KeyedHashAlgorithm Create() { return new HMACSHA1(); }
        protected override void Dispose(bool disposing)
        {
            if (disposing && KeyValue != null) Array.Clear(KeyValue, 0, KeyValue.Length);
            base.Dispose(disposing);
        }
    }

    public abstract class HMAC : KeyedHashAlgorithm
    {
        HashAlgorithm inner, outer;
        int blockSize = 64;
        bool started;
        string hashName = "SHA1";

        protected int BlockSizeValue { get { return blockSize; } set { blockSize = value; } }
        public string HashName
        {
            get { return hashName; }
            set { hashName = value; inner = CryptoNames.Hash(value); outer = CryptoNames.Hash(value); }
        }

        internal void Setup(HashAlgorithm i, HashAlgorithm o, int block, byte[] key)
        {
            inner = i; outer = o; blockSize = block; HashSizeValue = i.HashSize;
            Key = key;
        }

        public override byte[] Key
        {
            get { return base.Key; }
            set
            {
                if (State != 0) throw new CryptographicException("Hash key cannot be changed after the first write to the stream.");
                byte[] k = value;
                if (k.Length > blockSize) k = CryptoNames.Hash(hashName).ComputeHash(k);
                KeyValue = (byte[])k.Clone();
                Initialize();
            }
        }

        byte[] Pad(byte fill)
        {
            byte[] p = new byte[blockSize];
            for (int i = 0; i < blockSize; i++) p[i] = (byte)((i < KeyValue.Length ? KeyValue[i] : 0) ^ fill);
            return p;
        }

        public override void Initialize()
        {
            if (inner == null) return;
            inner.Initialize();
            outer.Initialize();
            started = false;
        }

        protected override void HashCore(byte[] rgb, int ib, int cb)
        {
            if (!started)
            {
                byte[] ipad = Pad(0x36);
                inner.TransformBlock(ipad, 0, ipad.Length, null, 0);
                started = true;
            }
            inner.TransformBlock(rgb, ib, cb, null, 0);
        }

        protected override byte[] HashFinal()
        {
            if (!started) HashCore(new byte[0], 0, 0);
            inner.TransformFinalBlock(new byte[0], 0, 0);
            byte[] ih = inner.Hash;
            byte[] opad = Pad(0x5c);
            outer.TransformBlock(opad, 0, opad.Length, null, 0);
            outer.TransformFinalBlock(ih, 0, ih.Length);
            byte[] r = outer.Hash;
            Initialize();
            return r;
        }

        internal static byte[] RandomKey(int n)
        {
            byte[] k = new byte[n];
            new RNGCryptoServiceProvider().GetBytes(k);
            return k;
        }
    }

    public class HMACMD5 : HMAC
    {
        public HMACMD5() : this(RandomKey(64)) { }
        public HMACMD5(byte[] key) { HashName = "MD5"; Setup(new MD5CryptoServiceProvider(), new MD5CryptoServiceProvider(), 64, key); }
    }
    public class HMACSHA1 : HMAC
    {
        public HMACSHA1() : this(RandomKey(64)) { }
        public HMACSHA1(byte[] key) { HashName = "SHA1"; Setup(new SHA1Managed(), new SHA1Managed(), 64, key); }
        public HMACSHA1(byte[] key, bool useManagedSha1) : this(key) { }
    }
    public class HMACSHA256 : HMAC
    {
        public HMACSHA256() : this(RandomKey(64)) { }
        public HMACSHA256(byte[] key) { HashName = "SHA256"; Setup(new SHA256Managed(), new SHA256Managed(), 64, key); }
    }
    public class HMACSHA384 : HMAC
    {
        public HMACSHA384() : this(RandomKey(128)) { }
        public HMACSHA384(byte[] key) { HashName = "SHA384"; Setup(new SHA384Managed(), new SHA384Managed(), 128, key); }
    }
    public class HMACSHA512 : HMAC
    {
        public HMACSHA512() : this(RandomKey(128)) { }
        public HMACSHA512(byte[] key) { HashName = "SHA512"; Setup(new SHA512Managed(), new SHA512Managed(), 128, key); }
    }

    // ------------------------------------------------------------------
    //  Aléa
    // ------------------------------------------------------------------

    public abstract class RandomNumberGenerator : IDisposable
    {
        protected RandomNumberGenerator() { }
        public static RandomNumberGenerator Create() { return new RNGCryptoServiceProvider(); }
        public static RandomNumberGenerator Create(string name) { return new RNGCryptoServiceProvider(); }
        public abstract void GetBytes(byte[] data);
        public virtual void GetBytes(byte[] data, int offset, int count)
        {
            if (data == null) throw new ArgumentNullException("data");
            if (offset < 0 || count < 0 || count > data.Length - offset) throw new ArgumentException("Invalid offset or length.");
            byte[] t = new byte[count];
            GetBytes(t);
            Array.Copy(t, 0, data, offset, count);
        }
        public virtual void GetNonZeroBytes(byte[] data)
        {
            byte[] one = new byte[1];
            for (int i = 0; i < data.Length; i++)
            {
                do { GetBytes(one); } while (one[0] == 0);
                data[i] = one[0];
            }
        }
        public void Dispose() { Dispose(true); }
        protected virtual void Dispose(bool disposing) { }
    }

    public sealed class RNGCryptoServiceProvider : RandomNumberGenerator
    {
        public RNGCryptoServiceProvider() { }
        public RNGCryptoServiceProvider(string str) { }
        public RNGCryptoServiceProvider(byte[] rgb) { }

        [DllImport("bcrypt.dll")]
        static extern int BCryptGenRandom(IntPtr algorithm, IntPtr buffer, int count, int flags);

        public override unsafe void GetBytes(byte[] data)
        {
            if (data == null) throw new ArgumentNullException("data");
            if (data.Length == 0) return;
            fixed (byte* p = data)
            {
                // BCRYPT_USE_SYSTEM_PREFERRED_RNG (2) : sans fournisseur ouvert.
                if (BCryptGenRandom(IntPtr.Zero, (IntPtr)p, data.Length, 2) != 0)
                    throw new CryptographicException("The random number generator failed.");
            }
        }
    }

    // ------------------------------------------------------------------
    //  Chiffrement symétrique : AES (FIPS 197), ECB et CBC (SP 800-38A)
    // ------------------------------------------------------------------

    public abstract class SymmetricAlgorithm : IDisposable
    {
        protected int BlockSizeValue;
        protected int FeedbackSizeValue;
        protected byte[] IVValue;
        protected byte[] KeyValue;
        protected KeySizes[] LegalBlockSizesValue;
        protected KeySizes[] LegalKeySizesValue;
        protected int KeySizeValue;
        protected CipherMode ModeValue = CipherMode.CBC;
        protected PaddingMode PaddingValue = PaddingMode.PKCS7;

        protected SymmetricAlgorithm() { }

        public virtual int BlockSize
        {
            get { return BlockSizeValue; }
            set
            {
                if (!Legal(LegalBlockSizesValue, value)) throw new CryptographicException("Specified block size is not valid for this algorithm.");
                if (BlockSizeValue != value) { BlockSizeValue = value; IVValue = null; }
            }
        }
        public virtual int FeedbackSize
        {
            get { return FeedbackSizeValue; }
            set
            {
                if (value <= 0 || value > BlockSizeValue || value % 8 != 0) throw new CryptographicException("Specified feedback size is invalid.");
                FeedbackSizeValue = value;
            }
        }
        public virtual int KeySize
        {
            get { return KeySizeValue; }
            set
            {
                if (!Legal(LegalKeySizesValue, value)) throw new CryptographicException("Specified key is not a valid size for this algorithm.");
                KeySizeValue = value;
                KeyValue = null;
            }
        }
        public virtual byte[] IV
        {
            get { if (IVValue == null) GenerateIV(); return (byte[])IVValue.Clone(); }
            set
            {
                if (value == null) throw new ArgumentNullException("value");
                if (value.Length != BlockSizeValue / 8) throw new CryptographicException("Specified initialization vector (IV) does not match the block size for this algorithm.");
                IVValue = (byte[])value.Clone();
            }
        }
        public virtual byte[] Key
        {
            get { if (KeyValue == null) GenerateKey(); return (byte[])KeyValue.Clone(); }
            set
            {
                if (value == null) throw new ArgumentNullException("value");
                if (!Legal(LegalKeySizesValue, value.Length * 8)) throw new CryptographicException("Specified key is not a valid size for this algorithm.");
                KeyValue = (byte[])value.Clone();
                KeySizeValue = value.Length * 8;
            }
        }
        public virtual KeySizes[] LegalBlockSizes { get { return (KeySizes[])LegalBlockSizesValue.Clone(); } }
        public virtual KeySizes[] LegalKeySizes { get { return (KeySizes[])LegalKeySizesValue.Clone(); } }
        public virtual CipherMode Mode
        {
            get { return ModeValue; }
            set
            {
                if (value != CipherMode.CBC && value != CipherMode.ECB) throw new CryptographicException("Specified cipher mode is not valid for this algorithm.");
                ModeValue = value;
            }
        }
        public virtual PaddingMode Padding
        {
            get { return PaddingValue; }
            set
            {
                if (value < PaddingMode.None || value > PaddingMode.ISO10126) throw new CryptographicException("Specified padding mode is not valid for this algorithm.");
                PaddingValue = value;
            }
        }

        public bool ValidKeySize(int bitLength) { return Legal(LegalKeySizesValue, bitLength); }
        static bool Legal(KeySizes[] sizes, int v)
        {
            if (sizes == null) return true;
            foreach (KeySizes k in sizes) if (k.Allows(v)) return true;
            return false;
        }

        public virtual ICryptoTransform CreateEncryptor() { return CreateEncryptor(Key, IV); }
        public virtual ICryptoTransform CreateDecryptor() { return CreateDecryptor(Key, IV); }
        public abstract ICryptoTransform CreateEncryptor(byte[] rgbKey, byte[] rgbIV);
        public abstract ICryptoTransform CreateDecryptor(byte[] rgbKey, byte[] rgbIV);
        public abstract void GenerateIV();
        public abstract void GenerateKey();

        public static SymmetricAlgorithm Create() { return new RijndaelManaged(); }
        public static SymmetricAlgorithm Create(string name) { return new RijndaelManaged(); }

        public void Clear() { Dispose(true); }
        public void Dispose() { Dispose(true); }
        protected virtual void Dispose(bool disposing)
        {
            if (!disposing) return;
            if (KeyValue != null) { Array.Clear(KeyValue, 0, KeyValue.Length); KeyValue = null; }
            if (IVValue != null) { Array.Clear(IVValue, 0, IVValue.Length); IVValue = null; }
        }
    }

    /// Algorithme AES à blocs de 128 bits (FIPS 197).
    ///
    /// Les blocs passent par l'AES de notre bcrypt (CNG, mode ECB), qui
    /// chiffre en natif : un programme comme KeePass dérive sa clé en
    /// chiffrant des dizaines de milliers de fois, trop lent en IL
    /// interprété (#733). Le calcul en C# ci-dessous reste le repli si
    /// bcrypt refuse la clé.
    internal sealed class AesCore
    {
        [System.Runtime.InteropServices.DllImport("bcrypt.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        static extern int BCryptOpenAlgorithmProvider(out IntPtr phAlgorithm, string pszAlgId, string pszImplementation, int dwFlags);
        [System.Runtime.InteropServices.DllImport("bcrypt.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        static extern int BCryptSetProperty(IntPtr hObject, string pszProperty, string pbInput, int cbInput, int dwFlags);
        [System.Runtime.InteropServices.DllImport("bcrypt.dll")]
        static extern int BCryptGenerateSymmetricKey(IntPtr hAlgorithm, out IntPtr phKey, IntPtr pbKeyObject, int cbKeyObject, byte[] pbSecret, int cbSecret, int dwFlags);
        [System.Runtime.InteropServices.DllImport("bcrypt.dll")]
        static extern int BCryptEncrypt(IntPtr hKey, byte[] pbInput, int cbInput, IntPtr pPaddingInfo, IntPtr pbIV, int cbIV, byte[] pbOutput, int cbOutput, out int pcbResult, int dwFlags);
        [System.Runtime.InteropServices.DllImport("bcrypt.dll")]
        static extern int BCryptDecrypt(IntPtr hKey, byte[] pbInput, int cbInput, IntPtr pPaddingInfo, IntPtr pbIV, int cbIV, byte[] pbOutput, int cbOutput, out int pcbResult, int dwFlags);
        [System.Runtime.InteropServices.DllImport("bcrypt.dll")]
        static extern int BCryptDestroyKey(IntPtr hKey);

        static IntPtr s_algo;
        static bool s_algoEssaye;
        IntPtr _cle;

        // Poignée AES en mode ECB, ouverte une fois ; zéro si bcrypt manque.
        static IntPtr Algo()
        {
            if (s_algoEssaye) return s_algo;
            s_algoEssaye = true;
            try
            {
                IntPtr h;
                if (BCryptOpenAlgorithmProvider(out h, "AES", null, 0) != 0) return IntPtr.Zero;
                const string ecb = "ChainingModeECB";
                if (BCryptSetProperty(h, "ChainingMode", ecb, (ecb.Length + 1) * 2, 0) != 0) return IntPtr.Zero;
                s_algo = h;
            }
            catch (Exception) { s_algo = IntPtr.Zero; }
            return s_algo;
        }

        ~AesCore()
        {
            if (_cle != IntPtr.Zero) BCryptDestroyKey(_cle);
        }

        // Un bloc par bcrypt ; faux si la voie native n'est pas là.
        bool Natif(bool chiffrer, byte[] input, int io, byte[] output, int oo)
        {
            if (_cle == IntPtr.Zero) return false;
            byte[] e = new byte[16], r = new byte[16];
            Array.Copy(input, io, e, 0, 16);
            int n;
            int st = chiffrer
                ? BCryptEncrypt(_cle, e, 16, IntPtr.Zero, IntPtr.Zero, 0, r, 16, out n, 0)
                : BCryptDecrypt(_cle, e, 16, IntPtr.Zero, IntPtr.Zero, 0, r, 16, out n, 0);
            if (st != 0 || n != 16) return false;
            Array.Copy(r, 0, output, oo, 16);
            return true;
        }
        static readonly byte[] Sbox = new byte[256];
        static readonly byte[] InvSbox = new byte[256];
        static AesCore()
        {
            // Boîte S de FIPS 197 § 5.1.1 : inverse dans GF(2^8) puis
            // transformation affine, calculée plutôt que recopiée.
            byte p = 1, q = 1;
            do
            {
                p = (byte)(p ^ (p << 1) ^ ((p & 0x80) != 0 ? 0x1b : 0));
                q ^= (byte)(q << 1); q ^= (byte)(q << 2); q ^= (byte)(q << 4);
                if ((q & 0x80) != 0) q ^= 0x09;
                byte x = (byte)(q ^ Rol8(q, 1) ^ Rol8(q, 2) ^ Rol8(q, 3) ^ Rol8(q, 4) ^ 0x63);
                Sbox[p] = x;
            } while (p != 1);
            Sbox[0] = 0x63;
            for (int i = 0; i < 256; i++) InvSbox[Sbox[i]] = (byte)i;
        }
        static byte Rol8(byte x, int n) { return (byte)((x << n) | (x >> (8 - n))); }
        static byte Xt(byte x) { return (byte)((x << 1) ^ ((x & 0x80) != 0 ? 0x1b : 0)); }
        static byte Mul(byte a, byte b)
        {
            byte r = 0;
            while (b != 0) { if ((b & 1) != 0) r ^= a; a = Xt(a); b >>= 1; }
            return r;
        }

        readonly byte[] w;
        readonly int rounds;

        public AesCore(byte[] key)
        {
            int nk = key.Length / 4;
            if (nk != 4 && nk != 6 && nk != 8) throw new CryptographicException("Specified key is not a valid size for this algorithm.");
            rounds = nk + 6;
            w = new byte[16 * (rounds + 1)];
            Array.Copy(key, w, key.Length);
            byte rcon = 1;
            byte[] t = new byte[4];
            IntPtr algo = Algo();
            if (algo != IntPtr.Zero)
            {
                IntPtr cle;
                if (BCryptGenerateSymmetricKey(algo, out cle, IntPtr.Zero, 0, key, key.Length, 0) == 0) _cle = cle;
            }
            for (int i = nk; i < 4 * (rounds + 1); i++)
            {
                for (int j = 0; j < 4; j++) t[j] = w[4 * (i - 1) + j];
                if (i % nk == 0)
                {
                    byte f = t[0];
                    t[0] = (byte)(Sbox[t[1]] ^ rcon); t[1] = Sbox[t[2]]; t[2] = Sbox[t[3]]; t[3] = Sbox[f];
                    rcon = Xt(rcon);
                }
                else if (nk > 6 && i % nk == 4)
                {
                    for (int j = 0; j < 4; j++) t[j] = Sbox[t[j]];
                }
                for (int j = 0; j < 4; j++) w[4 * i + j] = (byte)(w[4 * (i - nk) + j] ^ t[j]);
            }
        }

        void AddRoundKey(byte[] s, int r) { for (int i = 0; i < 16; i++) s[i] ^= w[16 * r + i]; }

        public void Encrypt(byte[] input, int io, byte[] output, int oo)
        {
            if (Natif(true, input, io, output, oo)) return;
            byte[] s = new byte[16];
            Array.Copy(input, io, s, 0, 16);
            AddRoundKey(s, 0);
            byte[] t = new byte[16];
            for (int r = 1; r <= rounds; r++)
            {
                // SubBytes et ShiftRows : la colonne c reçoit la ligne i
                // décalée de i (état rangé colonne par colonne).
                for (int c = 0; c < 4; c++)
                    for (int i = 0; i < 4; i++)
                        t[4 * c + i] = Sbox[s[4 * ((c + i) & 3) + i]];
                if (r != rounds)
                {
                    for (int c = 0; c < 4; c++)
                    {
                        byte a0 = t[4 * c], a1 = t[4 * c + 1], a2 = t[4 * c + 2], a3 = t[4 * c + 3];
                        s[4 * c] = (byte)(Xt(a0) ^ Xt(a1) ^ a1 ^ a2 ^ a3);
                        s[4 * c + 1] = (byte)(a0 ^ Xt(a1) ^ Xt(a2) ^ a2 ^ a3);
                        s[4 * c + 2] = (byte)(a0 ^ a1 ^ Xt(a2) ^ Xt(a3) ^ a3);
                        s[4 * c + 3] = (byte)(Xt(a0) ^ a0 ^ a1 ^ a2 ^ Xt(a3));
                    }
                }
                else
                {
                    Array.Copy(t, s, 16);
                }
                AddRoundKey(s, r);
            }
            Array.Copy(s, 0, output, oo, 16);
        }

        public void Decrypt(byte[] input, int io, byte[] output, int oo)
        {
            if (Natif(false, input, io, output, oo)) return;
            byte[] s = new byte[16];
            Array.Copy(input, io, s, 0, 16);
            AddRoundKey(s, rounds);
            byte[] t = new byte[16];
            for (int r = rounds - 1; r >= 0; r--)
            {
                // InvShiftRows et InvSubBytes.
                for (int c = 0; c < 4; c++)
                    for (int i = 0; i < 4; i++)
                        t[4 * ((c + i) & 3) + i] = InvSbox[s[4 * c + i]];
                Array.Copy(t, s, 16);
                AddRoundKey(s, r);
                if (r != 0)
                {
                    for (int c = 0; c < 4; c++)
                    {
                        byte a0 = s[4 * c], a1 = s[4 * c + 1], a2 = s[4 * c + 2], a3 = s[4 * c + 3];
                        s[4 * c] = (byte)(Mul(a0, 14) ^ Mul(a1, 11) ^ Mul(a2, 13) ^ Mul(a3, 9));
                        s[4 * c + 1] = (byte)(Mul(a0, 9) ^ Mul(a1, 14) ^ Mul(a2, 11) ^ Mul(a3, 13));
                        s[4 * c + 2] = (byte)(Mul(a0, 13) ^ Mul(a1, 9) ^ Mul(a2, 14) ^ Mul(a3, 11));
                        s[4 * c + 3] = (byte)(Mul(a0, 11) ^ Mul(a1, 13) ^ Mul(a2, 9) ^ Mul(a3, 14));
                    }
                }
            }
            Array.Copy(s, 0, output, oo, 16);
        }
    }

    /// Transformation de chiffrement ou de déchiffrement AES (ECB, CBC) avec
    /// rembourrage.
    internal sealed class AesTransform : ICryptoTransform
    {
        readonly AesCore aes;
        readonly bool encrypt;
        readonly CipherMode mode;
        readonly PaddingMode padding;
        readonly byte[] iv0;
        byte[] chain;
        byte[] held; // déchiffrement : dernier bloc retenu pour le rembourrage

        public AesTransform(byte[] key, byte[] iv, CipherMode mode, PaddingMode padding, bool encrypt)
        {
            if (key == null) throw new ArgumentNullException("rgbKey");
            aes = new AesCore((byte[])key.Clone());
            this.encrypt = encrypt;
            this.mode = mode;
            this.padding = padding;
            if (mode == CipherMode.CBC)
            {
                if (iv == null) throw new CryptographicException("The cipher mode specified requires that an initialization vector (IV) be used.");
                if (iv.Length < 16) throw new CryptographicException("Specified initialization vector (IV) does not match the block size for this algorithm.");
                iv0 = new byte[16];
                Array.Copy(iv, iv0, 16);
            }
            else if (mode != CipherMode.ECB)
            {
                throw new CryptographicException("Specified cipher mode is not valid for this algorithm.");
            }
            Reset();
        }

        void Reset()
        {
            chain = iv0 == null ? null : (byte[])iv0.Clone();
            held = null;
        }

        public int InputBlockSize { get { return 16; } }
        public int OutputBlockSize { get { return 16; } }
        public bool CanTransformMultipleBlocks { get { return true; } }
        public bool CanReuseTransform { get { return true; } }

        void Block(byte[] input, int io, byte[] output, int oo)
        {
            if (encrypt)
            {
                byte[] b = new byte[16];
                for (int i = 0; i < 16; i++) b[i] = (byte)(input[io + i] ^ (chain != null ? chain[i] : 0));
                aes.Encrypt(b, 0, output, oo);
                if (chain != null) Array.Copy(output, oo, chain, 0, 16);
            }
            else
            {
                byte[] c = new byte[16];
                Array.Copy(input, io, c, 0, 16);
                aes.Decrypt(c, 0, output, oo);
                if (chain != null)
                {
                    for (int i = 0; i < 16; i++) output[oo + i] ^= chain[i];
                    Array.Copy(c, chain, 16);
                }
            }
        }

        bool HoldsBack { get { return !encrypt && padding != PaddingMode.None && padding != PaddingMode.Zeros; } }

        public int TransformBlock(byte[] inputBuffer, int inputOffset, int inputCount, byte[] outputBuffer, int outputOffset)
        {
            if (inputBuffer == null) throw new ArgumentNullException("inputBuffer");
            if (outputBuffer == null) throw new ArgumentNullException("outputBuffer");
            if (inputCount < 0 || inputCount % 16 != 0 || inputOffset < 0 || inputCount > inputBuffer.Length - inputOffset)
                throw new ArgumentException("Value was invalid.");
            int written = 0;
            int pos = inputOffset;
            int end = inputOffset + inputCount;
            if (HoldsBack)
            {
                // Le dernier bloc reste de côté jusqu'à TransformFinalBlock,
                // qui retire le rembourrage.
                byte[] copy = new byte[inputCount];
                Array.Copy(inputBuffer, inputOffset, copy, 0, inputCount);
                int n = 0;
                if (held != null && inputCount > 0)
                {
                    Block(held, 0, outputBuffer, outputOffset);
                    written += 16;
                    held = null;
                }
                for (; n + 16 < inputCount; n += 16)
                {
                    Block(copy, n, outputBuffer, outputOffset + written);
                    written += 16;
                }
                if (inputCount > 0)
                {
                    held = new byte[16];
                    Array.Copy(copy, n, held, 0, 16);
                }
                return written;
            }
            byte[] src = new byte[inputCount];
            Array.Copy(inputBuffer, inputOffset, src, 0, inputCount);
            for (int n = 0; n < inputCount; n += 16)
            {
                Block(src, n, outputBuffer, outputOffset + n);
                written += 16;
            }
            return written;
        }

        public byte[] TransformFinalBlock(byte[] inputBuffer, int inputOffset, int inputCount)
        {
            if (inputBuffer == null) throw new ArgumentNullException("inputBuffer");
            if (inputCount < 0 || inputOffset < 0 || inputCount > inputBuffer.Length - inputOffset)
                throw new ArgumentException("Value was invalid.");
            byte[] result;
            if (encrypt)
            {
                int padLen;
                switch (padding)
                {
                    case PaddingMode.None:
                        if (inputCount % 16 != 0) throw new CryptographicException("The input data is not a complete block.");
                        padLen = 0;
                        break;
                    case PaddingMode.Zeros:
                        padLen = inputCount % 16 == 0 ? 0 : 16 - inputCount % 16;
                        break;
                    default:
                        padLen = 16 - inputCount % 16;
                        break;
                }
                byte[] plain = new byte[inputCount + padLen];
                Array.Copy(inputBuffer, inputOffset, plain, 0, inputCount);
                if (padLen > 0)
                {
                    if (padding == PaddingMode.PKCS7)
                        for (int i = inputCount; i < plain.Length; i++) plain[i] = (byte)padLen;
                    else if (padding == PaddingMode.ANSIX923)
                        plain[plain.Length - 1] = (byte)padLen;
                    else if (padding == PaddingMode.ISO10126)
                    {
                        byte[] r = new byte[padLen - 1];
                        new RNGCryptoServiceProvider().GetBytes(r);
                        Array.Copy(r, 0, plain, inputCount, r.Length);
                        plain[plain.Length - 1] = (byte)padLen;
                    }
                }
                result = new byte[plain.Length];
                for (int n = 0; n < plain.Length; n += 16) Block(plain, n, result, n);
                Reset();
                return result;
            }
            if (inputCount % 16 != 0) throw new CryptographicException("The input data is not a complete block.");
            int total = inputCount + (held != null ? 16 : 0);
            byte[] cipher = new byte[total];
            int at = 0;
            if (held != null) { Array.Copy(held, cipher, 16); at = 16; held = null; }
            Array.Copy(inputBuffer, inputOffset, cipher, at, inputCount);
            byte[] dec = new byte[total];
            for (int n = 0; n < total; n += 16) Block(cipher, n, dec, n);
            int keep = total;
            if (HoldsBack && total > 0)
            {
                int p = dec[total - 1];
                if (p < 1 || p > 16) { Reset(); throw new CryptographicException("Padding is invalid and cannot be removed."); }
                if (padding == PaddingMode.PKCS7)
                    for (int i = total - p; i < total; i++)
                        if (dec[i] != p) { Reset(); throw new CryptographicException("Padding is invalid and cannot be removed."); }
                if (padding == PaddingMode.ANSIX923)
                    for (int i = total - p; i < total - 1; i++)
                        if (dec[i] != 0) { Reset(); throw new CryptographicException("Padding is invalid and cannot be removed."); }
                keep = total - p;
            }
            else if (HoldsBack && total == 0)
            {
                Reset();
                throw new CryptographicException("Padding is invalid and cannot be removed.");
            }
            result = new byte[keep];
            Array.Copy(dec, result, keep);
            Reset();
            return result;
        }

        public void Dispose() { }
    }

    public abstract class Rijndael : SymmetricAlgorithm
    {
        protected Rijndael()
        {
            KeySizeValue = 256;
            BlockSizeValue = 128;
            FeedbackSizeValue = 128;
            LegalBlockSizesValue = new KeySizes[] { new KeySizes(128, 256, 64) };
            LegalKeySizesValue = new KeySizes[] { new KeySizes(128, 256, 64) };
        }
        public static new Rijndael Create() { return new RijndaelManaged(); }
        public static new Rijndael Create(string name) { return new RijndaelManaged(); }
    }

    public sealed class RijndaelManaged : Rijndael
    {
        public override ICryptoTransform CreateEncryptor(byte[] rgbKey, byte[] rgbIV) { CheckBlock(); return new AesTransform(rgbKey, rgbIV, ModeValue, PaddingValue, true); }
        public override ICryptoTransform CreateDecryptor(byte[] rgbKey, byte[] rgbIV) { CheckBlock(); return new AesTransform(rgbKey, rgbIV, ModeValue, PaddingValue, false); }
        void CheckBlock()
        {
            if (BlockSizeValue != 128) throw new CryptographicException("Rijndael with a block size other than 128 bits is not supported.");
        }
        public override void GenerateIV() { IVValue = HMAC.RandomKey(BlockSizeValue / 8); }
        public override void GenerateKey() { KeyValue = HMAC.RandomKey(KeySizeValue / 8); }
    }

    public abstract class Aes : SymmetricAlgorithm
    {
        protected Aes()
        {
            KeySizeValue = 256;
            BlockSizeValue = 128;
            FeedbackSizeValue = 8;
            LegalBlockSizesValue = new KeySizes[] { new KeySizes(128, 128, 0) };
            LegalKeySizesValue = new KeySizes[] { new KeySizes(128, 256, 64) };
        }
        public static new Aes Create() { return new AesCryptoServiceProvider(); }
        public static new Aes Create(string name) { return new AesCryptoServiceProvider(); }
        public override ICryptoTransform CreateEncryptor(byte[] rgbKey, byte[] rgbIV) { return new AesTransform(rgbKey, rgbIV, ModeValue, PaddingValue, true); }
        public override ICryptoTransform CreateDecryptor(byte[] rgbKey, byte[] rgbIV) { return new AesTransform(rgbKey, rgbIV, ModeValue, PaddingValue, false); }
        public override void GenerateIV() { IVValue = HMAC.RandomKey(16); }
        public override void GenerateKey() { KeyValue = HMAC.RandomKey(KeySizeValue / 8); }
    }
    public sealed class AesCryptoServiceProvider : Aes { }
    public sealed class AesManaged : Aes { }
    public sealed class AesCng : Aes { }

    // ------------------------------------------------------------------
    //  CryptoStream
    // ------------------------------------------------------------------

    public class CryptoStream : Stream
    {
        readonly Stream stream;
        readonly ICryptoTransform transform;
        readonly CryptoStreamMode mode;
        readonly bool leaveOpen;
        // Écriture : octets en attente d'un bloc entier.
        byte[] pending;
        int pendingCount;
        // Lecture : octets produits pas encore rendus.
        byte[] ready = new byte[0];
        int readyPos;
        bool sourceDone;
        bool finalDone;

        public CryptoStream(Stream stream, ICryptoTransform transform, CryptoStreamMode mode) : this(stream, transform, mode, false) { }
        public CryptoStream(Stream stream, ICryptoTransform transform, CryptoStreamMode mode, bool leaveOpen)
        {
            if (stream == null) throw new ArgumentNullException("stream");
            if (transform == null) throw new ArgumentNullException("transform");
            if (mode == CryptoStreamMode.Read && !stream.CanRead) throw new ArgumentException("Stream was not readable.");
            if (mode == CryptoStreamMode.Write && !stream.CanWrite) throw new ArgumentException("Stream was not writable.");
            this.stream = stream;
            this.transform = transform;
            this.mode = mode;
            this.leaveOpen = leaveOpen;
            pending = new byte[Math.Max(1, transform.InputBlockSize)];
        }

        public override bool CanRead { get { return mode == CryptoStreamMode.Read; } }
        public override bool CanSeek { get { return false; } }
        public override bool CanWrite { get { return mode == CryptoStreamMode.Write; } }
        public override long Length { get { throw new NotSupportedException("Stream does not support seeking."); } }
        public override long Position
        {
            get { throw new NotSupportedException("Stream does not support seeking."); }
            set { throw new NotSupportedException("Stream does not support seeking."); }
        }
        public bool HasFlushedFinalBlock { get { return finalDone; } }
        public override long Seek(long offset, SeekOrigin origin) { throw new NotSupportedException("Stream does not support seeking."); }
        public override void SetLength(long value) { throw new NotSupportedException("Stream does not support seeking."); }
        public override void Flush() { if (mode == CryptoStreamMode.Write) stream.Flush(); }

        public override void Write(byte[] buffer, int offset, int count)
        {
            if (mode != CryptoStreamMode.Write) throw new NotSupportedException("Stream does not support writing.");
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (offset < 0 || count < 0 || count > buffer.Length - offset) throw new ArgumentException("Invalid offset or length.");
            int bs = pending.Length;
            while (count > 0)
            {
                if (pendingCount == 0 && count >= bs && transform.CanTransformMultipleBlocks)
                {
                    int whole = count - count % bs;
                    byte[] outb = new byte[whole + transform.OutputBlockSize];
                    int n = transform.TransformBlock(buffer, offset, whole, outb, 0);
                    stream.Write(outb, 0, n);
                    offset += whole; count -= whole;
                    continue;
                }
                int take = Math.Min(bs - pendingCount, count);
                Array.Copy(buffer, offset, pending, pendingCount, take);
                pendingCount += take; offset += take; count -= take;
                if (pendingCount == bs)
                {
                    byte[] outb = new byte[transform.OutputBlockSize * 2];
                    int n = transform.TransformBlock(pending, 0, bs, outb, 0);
                    stream.Write(outb, 0, n);
                    pendingCount = 0;
                }
            }
        }

        public void FlushFinalBlock()
        {
            if (finalDone) throw new NotSupportedException("FlushFinalBlock() method was called twice on a CryptoStream. It can only be called once.");
            finalDone = true;
            if (mode == CryptoStreamMode.Write)
            {
                byte[] last = transform.TransformFinalBlock(pending, 0, pendingCount);
                pendingCount = 0;
                stream.Write(last, 0, last.Length);
                CryptoStream inner = stream as CryptoStream;
                if (inner != null && !inner.HasFlushedFinalBlock) inner.FlushFinalBlock();
                else stream.Flush();
            }
        }

        public override int Read(byte[] buffer, int offset, int count)
        {
            if (mode != CryptoStreamMode.Read) throw new NotSupportedException("Stream does not support reading.");
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (offset < 0 || count < 0 || count > buffer.Length - offset) throw new ArgumentException("Invalid offset or length.");
            int done = 0;
            while (done < count)
            {
                if (readyPos < ready.Length)
                {
                    int take = Math.Min(count - done, ready.Length - readyPos);
                    Array.Copy(ready, readyPos, buffer, offset + done, take);
                    readyPos += take; done += take;
                    continue;
                }
                if (finalDone) break;
                Refill();
            }
            return done;
        }

        void Refill()
        {
            int bs = pending.Length;
            byte[] chunk = new byte[bs * 64];
            int got = 0;
            if (!sourceDone)
            {
                while (got < chunk.Length)
                {
                    int n = stream.Read(chunk, got, chunk.Length - got);
                    if (n <= 0) { sourceDone = true; break; }
                    got += n;
                }
            }
            byte[] all = new byte[pendingCount + got];
            Array.Copy(pending, all, pendingCount);
            Array.Copy(chunk, 0, all, pendingCount, got);
            if (sourceDone)
            {
                ready = transform.TransformFinalBlock(all, 0, all.Length);
                readyPos = 0;
                pendingCount = 0;
                finalDone = true;
                return;
            }
            int whole = all.Length - all.Length % bs;
            byte[] outb = new byte[whole + transform.OutputBlockSize];
            int produced = whole > 0 ? transform.TransformBlock(all, 0, whole, outb, 0) : 0;
            pendingCount = all.Length - whole;
            Array.Copy(all, whole, pending, 0, pendingCount);
            ready = new byte[produced];
            Array.Copy(outb, ready, produced);
            readyPos = 0;
        }

        protected override void Dispose(bool disposing)
        {
            try
            {
                if (disposing)
                {
                    if (!finalDone && mode == CryptoStreamMode.Write) FlushFinalBlock();
                    if (!leaveOpen) stream.Close();
                }
            }
            finally
            {
                base.Dispose(disposing);
            }
        }

        public void Clear() { Close(); }
    }

    // ------------------------------------------------------------------
    //  DPAPI (assembly System.Security)
    // ------------------------------------------------------------------

    [StructLayout(LayoutKind.Sequential)]
    internal struct DataBlob
    {
        public int Size;
        public IntPtr Data;
    }

    internal static class Dpapi
    {
        [DllImport("crypt32.dll")]
        internal static extern bool CryptProtectData(IntPtr dataIn, IntPtr description, IntPtr entropy, IntPtr reserved, IntPtr prompt, int flags, IntPtr dataOut);
        [DllImport("crypt32.dll")]
        internal static extern bool CryptUnprotectData(IntPtr dataIn, IntPtr description, IntPtr entropy, IntPtr reserved, IntPtr prompt, int flags, IntPtr dataOut);
        [DllImport("crypt32.dll")]
        internal static extern bool CryptProtectMemory(IntPtr data, int size, int flags);
        [DllImport("crypt32.dll")]
        internal static extern bool CryptUnprotectMemory(IntPtr data, int size, int flags);
        [DllImport("kernel32.dll")]
        internal static extern IntPtr LocalFree(IntPtr mem);

        internal static unsafe byte[] Run(bool protect, byte[] data, byte[] entropy, int flags)
        {
            byte[] e = entropy ?? new byte[0];
            fixed (byte* pd = data.Length == 0 ? new byte[1] : data)
            fixed (byte* pe = e.Length == 0 ? new byte[1] : e)
            {
                DataBlob din = new DataBlob { Size = data.Length, Data = (IntPtr)pd };
                DataBlob dent = new DataBlob { Size = e.Length, Data = (IntPtr)pe };
                DataBlob dout = new DataBlob();
                // CRYPTPROTECT_UI_FORBIDDEN (1) : jamais de fenêtre.
                bool ok = protect
                    ? CryptProtectData((IntPtr)(&din), IntPtr.Zero, entropy == null ? IntPtr.Zero : (IntPtr)(&dent), IntPtr.Zero, IntPtr.Zero, flags | 1, (IntPtr)(&dout))
                    : CryptUnprotectData((IntPtr)(&din), IntPtr.Zero, entropy == null ? IntPtr.Zero : (IntPtr)(&dent), IntPtr.Zero, IntPtr.Zero, flags | 1, (IntPtr)(&dout));
                if (!ok) throw new CryptographicException(protect ? "The data protection operation was unsuccessful." : "The data is invalid.");
                byte[] r = new byte[dout.Size];
                if (dout.Size > 0) Marshal.Copy(dout.Data, r, 0, dout.Size);
                LocalFree(dout.Data);
                return r;
            }
        }
    }

    public static class ProtectedData
    {
        public static byte[] Protect(byte[] userData, byte[] optionalEntropy, DataProtectionScope scope)
        {
            if (userData == null) throw new ArgumentNullException("userData");
            // CRYPTPROTECT_LOCAL_MACHINE (4).
            return Dpapi.Run(true, userData, optionalEntropy, scope == DataProtectionScope.LocalMachine ? 4 : 0);
        }
        public static byte[] Unprotect(byte[] encryptedData, byte[] optionalEntropy, DataProtectionScope scope)
        {
            if (encryptedData == null) throw new ArgumentNullException("encryptedData");
            return Dpapi.Run(false, encryptedData, optionalEntropy, 0);
        }
    }

    public static class ProtectedMemory
    {
        static unsafe void Run(bool protect, byte[] userData, MemoryProtectionScope scope)
        {
            if (userData == null) throw new ArgumentNullException("userData");
            if (userData.Length == 0 || userData.Length % 16 != 0)
                throw new CryptographicException("The length of the data to encrypt is invalid.");
            fixed (byte* p = userData)
            {
                bool ok = protect
                    ? Dpapi.CryptProtectMemory((IntPtr)p, userData.Length, (int)scope)
                    : Dpapi.CryptUnprotectMemory((IntPtr)p, userData.Length, (int)scope);
                if (!ok) throw new CryptographicException("The data protection operation was unsuccessful.");
            }
        }
        public static void Protect(byte[] userData, MemoryProtectionScope scope) { Run(true, userData, scope); }
        public static void Unprotect(byte[] encryptedData, MemoryProtectionScope scope) { Run(false, encryptedData, scope); }
    }

    // ------------------------------------------------------------------
    //  RSA : vérification PKCS #1 v1.5 (RFC 8017 § 8.2.2)
    // ------------------------------------------------------------------

    public abstract class AsymmetricAlgorithm : IDisposable
    {
        protected int KeySizeValue;
        protected KeySizes[] LegalKeySizesValue;
        public virtual int KeySize { get { return KeySizeValue; } set { KeySizeValue = value; } }
        public virtual KeySizes[] LegalKeySizes { get { return LegalKeySizesValue; } }
        public virtual string KeyExchangeAlgorithm { get { return null; } }
        public virtual string SignatureAlgorithm { get { return null; } }
        public virtual void FromXmlString(string xmlString) { throw new NotImplementedException(); }
        public virtual string ToXmlString(bool includePrivateParameters) { throw new NotImplementedException(); }
        public void Clear() { Dispose(true); }
        public void Dispose() { Dispose(true); }
        protected virtual void Dispose(bool disposing) { }
    }

    public struct RSAParameters
    {
        public byte[] D, DP, DQ, Exponent, InverseQ, Modulus, P, Q;
    }

    public abstract class RSA : AsymmetricAlgorithm
    {
        public static RSA Create() { return new RSACryptoServiceProvider(); }
        public abstract RSAParameters ExportParameters(bool includePrivateParameters);
        public abstract void ImportParameters(RSAParameters parameters);

        public override void FromXmlString(string xmlString)
        {
            if (xmlString == null) throw new ArgumentNullException("xmlString");
            RSAParameters p = new RSAParameters();
            p.Modulus = Tag(xmlString, "Modulus");
            p.Exponent = Tag(xmlString, "Exponent");
            if (p.Modulus == null || p.Exponent == null) throw new CryptographicException("Input string does not contain a valid encoding of the 'RSA' 'Modulus' parameter.");
            p.P = Tag(xmlString, "P"); p.Q = Tag(xmlString, "Q"); p.DP = Tag(xmlString, "DP");
            p.DQ = Tag(xmlString, "DQ"); p.InverseQ = Tag(xmlString, "InverseQ"); p.D = Tag(xmlString, "D");
            ImportParameters(p);
        }

        public override string ToXmlString(bool includePrivateParameters)
        {
            RSAParameters p = ExportParameters(false);
            return "<RSAKeyValue><Modulus>" + Convert.ToBase64String(p.Modulus) + "</Modulus><Exponent>" + Convert.ToBase64String(p.Exponent) + "</Exponent></RSAKeyValue>";
        }

        static byte[] Tag(string xml, string name)
        {
            string open = "<" + name + ">";
            int a = xml.IndexOf(open, StringComparison.Ordinal);
            if (a < 0) return null;
            a += open.Length;
            int b = xml.IndexOf("</" + name + ">", a, StringComparison.Ordinal);
            if (b < 0) return null;
            return Convert.FromBase64String(xml.Substring(a, b - a).Trim());
        }
    }

    public sealed class CspParameters
    {
        public string KeyContainerName;
        public string ProviderName;
        public int ProviderType;
        public int KeyNumber = -1;
        public CspParameters() { ProviderType = 24; }
        public CspParameters(int dwTypeIn) { ProviderType = dwTypeIn; }
        public CspParameters(int dwTypeIn, string strProviderNameIn) { ProviderType = dwTypeIn; ProviderName = strProviderNameIn; }
        public CspParameters(int dwTypeIn, string strProviderNameIn, string strContainerNameIn) { ProviderType = dwTypeIn; ProviderName = strProviderNameIn; KeyContainerName = strContainerNameIn; }
    }

    public sealed class RSACryptoServiceProvider : RSA
    {
        byte[] modulus, exponent;

        public RSACryptoServiceProvider() { KeySizeValue = 1024; LegalKeySizesValue = new KeySizes[] { new KeySizes(384, 16384, 8) }; }
        public RSACryptoServiceProvider(int dwKeySize) : this() { KeySizeValue = dwKeySize; }
        public RSACryptoServiceProvider(CspParameters parameters) : this() { }
        public RSACryptoServiceProvider(int dwKeySize, CspParameters parameters) : this(dwKeySize) { }

        public bool PersistKeyInCsp { get; set; }
        public bool PublicOnly { get { return true; } }
        public static bool UseMachineKeyStore { get; set; }
        public override string KeyExchangeAlgorithm { get { return "RSA-PKCS1-KeyEx"; } }
        public override string SignatureAlgorithm { get { return "http://www.w3.org/2000/09/xmldsig#rsa-sha1"; } }

        public override RSAParameters ExportParameters(bool includePrivateParameters)
        {
            if (includePrivateParameters) throw new CryptographicException("Key not valid for use in specified state.");
            if (modulus == null) throw new CryptographicException("Key does not exist.");
            RSAParameters p = new RSAParameters();
            p.Modulus = (byte[])modulus.Clone();
            p.Exponent = (byte[])exponent.Clone();
            return p;
        }

        public override void ImportParameters(RSAParameters parameters)
        {
            if (parameters.Modulus == null || parameters.Exponent == null) throw new CryptographicException("Bad Data.");
            modulus = Trim(parameters.Modulus);
            exponent = Trim(parameters.Exponent);
            KeySizeValue = modulus.Length * 8;
        }

        static byte[] Trim(byte[] v)
        {
            int i = 0;
            while (i < v.Length - 1 && v[i] == 0) i++;
            byte[] r = new byte[v.Length - i];
            Array.Copy(v, i, r, 0, r.Length);
            return r;
        }

        public bool VerifyData(byte[] buffer, object halg, byte[] signature)
        {
            if (buffer == null) throw new ArgumentNullException("buffer");
            HashAlgorithm h = CryptoNames.FromObject(halg);
            if (h == null) throw new ArgumentException("Value was invalid.", "halg");
            return Verify(h.ComputeHash(buffer), h, signature);
        }

        public bool VerifyHash(byte[] rgbHash, string str, byte[] rgbSignature)
        {
            HashAlgorithm h = CryptoNames.Hash(str);
            if (h == null) throw new CryptographicException("Unknown hash algorithm.");
            return Verify(rgbHash, h, rgbSignature);
        }

        /// Préfixes DigestInfo DER de RFC 8017 § 9.2, note 1.
        static byte[] DigestInfo(HashAlgorithm h)
        {
            if (h is SHA1) return Hex("3021300906052b0e03021a05000414");
            if (h is SHA256) return Hex("3031300d060960864801650304020105000420");
            if (h is SHA384) return Hex("3041300d060960864801650304020205000430");
            if (h is SHA512) return Hex("3051300d060960864801650304020305000440");
            if (h is MD5) return Hex("3020300c06082a864886f70d020505000410");
            throw new CryptographicException("Unknown hash algorithm.");
        }

        static byte[] Hex(string s)
        {
            byte[] r = new byte[s.Length / 2];
            for (int i = 0; i < r.Length; i++) r[i] = (byte)Convert.ToInt32(s.Substring(2 * i, 2), 16);
            return r;
        }

        bool Verify(byte[] hash, HashAlgorithm h, byte[] signature)
        {
            if (modulus == null) throw new CryptographicException("Key does not exist.");
            if (signature == null) throw new ArgumentNullException("signature");
            int k = modulus.Length;
            if (signature.Length != k) return false;
            uint[] n = BigNat.FromBytes(modulus);
            uint[] s = BigNat.FromBytes(signature);
            if (BigNat.Compare(s, n) >= 0) return false;
            byte[] em = BigNat.ToBytes(BigNat.ModPow(s, BigNat.FromBytes(exponent), n), k);
            byte[] prefix = DigestInfo(h);
            int tLen = prefix.Length + hash.Length;
            if (k < tLen + 11) return false;
            // EM = 0x00 || 0x01 || PS (0xff…, au moins 8) || 0x00 || T
            if (em[0] != 0 || em[1] != 1) return false;
            int psEnd = k - tLen - 1;
            for (int i = 2; i < psEnd; i++) if (em[i] != 0xff) return false;
            if (em[psEnd] != 0) return false;
            bool same = true;
            for (int i = 0; i < prefix.Length; i++) same &= em[psEnd + 1 + i] == prefix[i];
            for (int i = 0; i < hash.Length; i++) same &= em[psEnd + 1 + prefix.Length + i] == hash[i];
            return same;
        }
    }

    /// Entiers naturels en mots de 32 bits, poids faible d'abord : juste ce
    /// qu'il faut pour l'exponentiation modulaire d'une vérification RSA.
    internal static class BigNat
    {
        internal static uint[] FromBytes(byte[] be)
        {
            int n = (be.Length + 3) / 4;
            uint[] r = new uint[Math.Max(n, 1)];
            for (int i = 0; i < be.Length; i++)
            {
                int bit = (be.Length - 1 - i) * 8;
                r[bit / 32] |= (uint)be[i] << (bit % 32);
            }
            return Norm(r);
        }

        internal static byte[] ToBytes(uint[] v, int len)
        {
            byte[] r = new byte[len];
            for (int i = 0; i < len; i++)
            {
                int bit = (len - 1 - i) * 8;
                int w = bit / 32;
                r[i] = w < v.Length ? (byte)(v[w] >> (bit % 32)) : (byte)0;
            }
            return r;
        }

        static uint[] Norm(uint[] v)
        {
            int n = v.Length;
            while (n > 1 && v[n - 1] == 0) n--;
            if (n == v.Length) return v;
            uint[] r = new uint[n];
            Array.Copy(v, r, n);
            return r;
        }

        internal static int Compare(uint[] a, uint[] b)
        {
            a = Norm(a); b = Norm(b);
            if (a.Length != b.Length) return a.Length < b.Length ? -1 : 1;
            for (int i = a.Length - 1; i >= 0; i--)
                if (a[i] != b[i]) return a[i] < b[i] ? -1 : 1;
            return 0;
        }

        static uint[] Mul(uint[] a, uint[] b)
        {
            uint[] r = new uint[a.Length + b.Length];
            for (int i = 0; i < a.Length; i++)
            {
                ulong carry = 0;
                for (int j = 0; j < b.Length; j++)
                {
                    ulong t = (ulong)a[i] * b[j] + r[i + j] + carry;
                    r[i + j] = (uint)t;
                    carry = t >> 32;
                }
                r[i + b.Length] = (uint)carry;
            }
            return Norm(r);
        }

        /// Reste de a / m, bit par bit (décalage et soustraction).
        static uint[] Mod(uint[] a, uint[] m)
        {
            a = Norm(a);
            if (Compare(a, m) < 0) return a;
            uint[] r = new uint[m.Length + 1];
            int bits = a.Length * 32;
            for (int i = bits - 1; i >= 0; i--)
            {
                // r = r * 2 + bit i de a
                uint carry = (a[i / 32] >> (i % 32)) & 1;
                for (int j = 0; j < r.Length; j++)
                {
                    uint nc = r[j] >> 31;
                    r[j] = (r[j] << 1) | carry;
                    carry = nc;
                }
                if (Compare(r, m) >= 0) Sub(r, m);
            }
            return Norm(r);
        }

        static void Sub(uint[] a, uint[] b)
        {
            long borrow = 0;
            for (int i = 0; i < a.Length; i++)
            {
                long t = (long)a[i] - (i < b.Length ? b[i] : 0) - borrow;
                if (t < 0) { t += 1L << 32; borrow = 1; } else borrow = 0;
                a[i] = (uint)t;
            }
        }

        internal static uint[] ModPow(uint[] b, uint[] e, uint[] m)
        {
            uint[] result = new uint[] { 1 };
            uint[] x = Mod(b, m);
            e = Norm(e);
            for (int i = e.Length * 32 - 1; i >= 0; i--)
            {
                result = Mod(Mul(result, result), m);
                if (((e[i / 32] >> (i % 32)) & 1) != 0) result = Mod(Mul(result, x), m);
            }
            return result;
        }
    }
}
