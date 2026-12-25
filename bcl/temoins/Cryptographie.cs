// Témoin de System.Security.Cryptography (#167, KeePass).
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
// Valeurs attendues tirées des normes : FIPS 180-4 (exemples « abc » et
// message de deux blocs), RFC 1321 (MD5), RFC 4231 cas 2 (HMAC-SHA-256),
// RFC 2202 cas 2 (HMAC-SHA-1), FIPS 197 annexe C (AES-128 et AES-256),
// NIST SP 800-38A F.2.1 (AES-128 CBC).
using System;
using System.IO;
using System.Security.Cryptography;
using System.Text;

static class Program
{
    static string Hex(byte[] b)
    {
        StringBuilder s = new StringBuilder();
        foreach (byte x in b) s.Append(x.ToString("x2"));
        return s.ToString();
    }

    static byte[] Bytes(string hex)
    {
        byte[] r = new byte[hex.Length / 2];
        for (int i = 0; i < r.Length; i++) r[i] = (byte)Convert.ToInt32(hex.Substring(2 * i, 2), 16);
        return r;
    }

    static int Main()
    {
        byte[] abc = Encoding.ASCII.GetBytes("abc");
        if (Hex(new MD5CryptoServiceProvider().ComputeHash(abc)) != "900150983cd24fb0d6963f7d28e17f72") return 1;
        if (Hex(new SHA1Managed().ComputeHash(abc)) != "a9993e364706816aba3e25717850c26c9cd0d89d") return 2;
        if (Hex(new SHA256Managed().ComputeHash(abc)) != "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad") return 3;
        if (Hex(new SHA384Managed().ComputeHash(abc)) != "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7") return 4;
        if (Hex(new SHA512Managed().ComputeHash(abc)) != "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f") return 5;

        // Deux blocs, et le même message donné par morceaux.
        byte[] two = Encoding.ASCII.GetBytes("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq");
        if (Hex(SHA256.Create().ComputeHash(two)) != "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1") return 6;
        SHA256 parts = new SHA256Managed();
        parts.TransformBlock(two, 0, 5, null, 0);
        parts.TransformBlock(two, 5, 50, null, 0);
        parts.TransformFinalBlock(two, 55, two.Length - 55);
        if (Hex(parts.Hash) != "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1") return 7;
        if (Hex(new SHA256Managed().ComputeHash(new MemoryStream(two))) != "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1") return 8;

        byte[] jefe = Encoding.ASCII.GetBytes("Jefe");
        byte[] what = Encoding.ASCII.GetBytes("what do ya want for nothing?");
        if (Hex(new HMACSHA256(jefe).ComputeHash(what)) != "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843") return 9;
        if (Hex(new HMACSHA1(jefe).ComputeHash(what)) != "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79") return 10;
        if (Hex(new HMACSHA512(jefe).ComputeHash(what)) != "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737") return 11;

        // AES par blocs (ECB, sans rembourrage) : FIPS 197 C.1 et C.3.
        byte[] pt = Bytes("00112233445566778899aabbccddeeff");
        RijndaelManaged r = new RijndaelManaged();
        r.BlockSize = 128;
        r.KeySize = 128;
        r.Mode = CipherMode.ECB;
        r.Padding = PaddingMode.None;
        ICryptoTransform e128 = r.CreateEncryptor(Bytes("000102030405060708090a0b0c0d0e0f"), new byte[16]);
        byte[] c128 = new byte[16];
        e128.TransformBlock(pt, 0, 16, c128, 0);
        if (Hex(c128) != "69c4e0d86a7b0430d8cdb78070b4c55a") return 12;
        Aes aes = Aes.Create();
        aes.Mode = CipherMode.ECB;
        aes.Padding = PaddingMode.None;
        byte[] k256 = Bytes("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
        byte[] c256 = aes.CreateEncryptor(k256, null).TransformFinalBlock(pt, 0, 16);
        if (Hex(c256) != "8ea2b7ca516745bfeafc49904b496089") return 13;
        if (Hex(aes.CreateDecryptor(k256, null).TransformFinalBlock(c256, 0, 16)) != Hex(pt)) return 14;

        // CBC : SP 800-38A F.2.1, deux premiers blocs.
        byte[] key = Bytes("2b7e151628aed2a6abf7158809cf4f3c");
        byte[] iv = Bytes("000102030405060708090a0b0c0d0e0f");
        byte[] plain = Bytes("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        AesCryptoServiceProvider cbc = new AesCryptoServiceProvider();
        cbc.Mode = CipherMode.CBC;
        cbc.Padding = PaddingMode.None;
        byte[] ct = cbc.CreateEncryptor(key, iv).TransformFinalBlock(plain, 0, plain.Length);
        if (Hex(ct) != "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2") return 15;

        // CryptoStream et rembourrage PKCS #7 : aller et retour.
        cbc.Padding = PaddingMode.PKCS7;
        byte[] msg = Encoding.UTF8.GetBytes("Winlux chiffre et déchiffre ce texte de quarante octets environ.");
        MemoryStream sink = new MemoryStream();
        CryptoStream w = new CryptoStream(sink, cbc.CreateEncryptor(key, iv), CryptoStreamMode.Write);
        w.Write(msg, 0, 7);
        w.Write(msg, 7, msg.Length - 7);
        w.FlushFinalBlock();
        byte[] sealedBytes = sink.ToArray();
        if (sealedBytes.Length != (msg.Length / 16 + 1) * 16) return 16;
        CryptoStream rd = new CryptoStream(new MemoryStream(sealedBytes), cbc.CreateDecryptor(key, iv), CryptoStreamMode.Read);
        MemoryStream back = new MemoryStream();
        byte[] buf = new byte[5];
        int n;
        while ((n = rd.Read(buf, 0, buf.Length)) > 0) back.Write(buf, 0, n);
        if (Hex(back.ToArray()) != Hex(msg)) return 17;

        // Mauvais rembourrage : exception.
        sealedBytes[sealedBytes.Length - 1] ^= 1;
        bool thrown = false;
        try { cbc.CreateDecryptor(key, iv).TransformFinalBlock(sealedBytes, 0, sealedBytes.Length); }
        catch (CryptographicException) { thrown = true; }
        if (!thrown) return 18;

        // Aléa.
        byte[] rnd1 = new byte[32], rnd2 = new byte[32];
        new RNGCryptoServiceProvider().GetBytes(rnd1);
        RandomNumberGenerator.Create().GetBytes(rnd2);
        if (Hex(rnd1) == Hex(rnd2) || Hex(rnd1) == Hex(new byte[32])) return 19;

        // Hachage dérivé par le programme (comme KeePass) : HashSizeValue,
        // HashCore et HashFinal à lui.
        Somme s = new Somme();
        if (s.HashSize != 8 || s.ComputeHash(abc)[0] != unchecked((byte)('a' + 'b' + 'c'))) return 20;
        return 200;
    }

    sealed class Somme : HashAlgorithm
    {
        byte total;
        public Somme() { HashSizeValue = 8; }
        public override void Initialize() { total = 0; }
        protected override void HashCore(byte[] a, int o, int n) { for (int i = 0; i < n; i++) total += a[o + i]; }
        protected override byte[] HashFinal() { return new byte[] { total }; }
    }
}
