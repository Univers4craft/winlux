// System.Decimal de la mscorlib Winlux (#733 : NumericUpDown.Value, et
// tout programme .NET qui compte en décimal). Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Decimal Struct », « Decimal(Int32, Int32, Int32, Boolean, Byte) »,
// « Decimal.GetBits » : un entier de 96 bits, un signe et une échelle de 0
// à 28 puissances de dix). L'arithmétique est la nôtre, sur trois mots de
// 32 bits. Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Globalization;

namespace System
{
    [Serializable]
    public struct Decimal : IComparable, IFormattable, IComparable<decimal>, IEquatable<decimal>
    {
        // Disposition de Learn « GetBits » : flags (échelle aux bits 16-23,
        // signe au bit 31), puis les mots haut, bas et milieu.
        private readonly int flags, hi, lo, mid;

        public static readonly decimal Zero = new decimal(0, 0, 0, false, 0);
        public static readonly decimal One = new decimal(1, 0, 0, false, 0);
        public static readonly decimal MinusOne = new decimal(1, 0, 0, true, 0);
        public static readonly decimal MaxValue = new decimal(-1, -1, -1, false, 0);
        public static readonly decimal MinValue = new decimal(-1, -1, -1, true, 0);

        public Decimal(int value) { this = Nouveau((uint)Math.Abs((long)value), 0, 0, value < 0, 0); }
        public Decimal(uint value) { this = Nouveau(value, 0, 0, false, 0); }
        public Decimal(long value) { this = Nouveau(Bas(value), Haut(value), 0, value < 0, 0); }
        public Decimal(ulong value) { this = Nouveau((uint)value, (uint)(value >> 32), 0, false, 0); }

        private static uint Bas(long v) { ulong a = v < 0 ? (ulong)(-(v + 1)) + 1 : (ulong)v; return (uint)a; }
        private static uint Haut(long v) { ulong a = v < 0 ? (ulong)(-(v + 1)) + 1 : (ulong)v; return (uint)(a >> 32); }

        public Decimal(float value) { this = DepuisDouble(value, 7); }
        public Decimal(double value) { this = DepuisDouble(value, 15); }

        public Decimal(int lo, int mid, int hi, bool isNegative, byte scale)
        {
            if (scale > 28) throw new ArgumentOutOfRangeException("scale", "Decimal's scale value must be between 0 and 28, inclusive.");
            this.lo = lo; this.mid = mid; this.hi = hi;
            flags = (scale << 16) | (isNegative ? unchecked((int)0x80000000) : 0);
        }

        private static decimal Nouveau(uint lo, uint mid, uint hi, bool negatif, int echelle)
        {
            bool nul = lo == 0 && mid == 0 && hi == 0;
            return new decimal((int)lo, (int)mid, (int)hi, negatif && !nul, (byte)echelle);
        }

        public Decimal(int[] bits)
        {
            if (bits == null) throw new ArgumentNullException("bits");
            if (bits.Length != 4) throw new ArgumentException("Decimal constructor requires an array or span of four valid decimal bytes.");
            lo = bits[0]; mid = bits[1]; hi = bits[2]; flags = bits[3];
        }


        private int Echelle { get { return (flags >> 16) & 0xFF; } }
        private bool Negatif { get { return flags < 0; } }
        private bool EstNul { get { return lo == 0 && mid == 0 && hi == 0; } }

        public static int[] GetBits(decimal d) { return new[] { d.lo, d.mid, d.hi, d.flags }; }
        public byte Scale { get { return (byte)Echelle; } }

        // ── Mantisse sur trois mots (m[0] le plus bas) ──

        private uint[] Mantisse() { return new[] { (uint)lo, (uint)mid, (uint)hi }; }

        private static decimal Faire(uint[] m, bool negatif, int echelle)
        {
            // Réduit la mantisse à 96 bits et l'échelle à 28, avec arrondi au plus proche.
            int haut = m.Length;
            while (echelle > 0 && (Depasse(m) || echelle > 28))
            {
                uint reste = DiviserPar(m, 10);
                echelle--;
                if (reste >= 5 && !(Depasse(m) && echelle == 0)) Ajouter(m, 1);
            }
            if (Depasse(m)) throw new OverflowException("Value was either too large or too small for a Decimal.");
            return Nouveau(m[0], m.Length > 1 ? m[1] : 0, m.Length > 2 ? m[2] : 0, negatif, echelle);
        }

        private static bool Depasse(uint[] m)
        {
            for (int i = 3; i < m.Length; i++) if (m[i] != 0) return true;
            return false;
        }

        private static uint DiviserPar(uint[] m, uint d)
        {
            ulong reste = 0;
            for (int i = m.Length - 1; i >= 0; i--)
            {
                ulong v = (reste << 32) | m[i];
                m[i] = (uint)(v / d);
                reste = v % d;
            }
            return (uint)reste;
        }

        private static bool MultiplierPar(uint[] m, uint f)
        {
            ulong retenue = 0;
            for (int i = 0; i < m.Length; i++)
            {
                ulong v = (ulong)m[i] * f + retenue;
                m[i] = (uint)v;
                retenue = v >> 32;
            }
            return retenue == 0;
        }

        private static void Ajouter(uint[] m, uint v)
        {
            ulong r = v;
            for (int i = 0; i < m.Length && r != 0; i++)
            {
                ulong s = (ulong)m[i] + r;
                m[i] = (uint)s;
                r = s >> 32;
            }
        }

        private static uint[] Etendre(uint[] m, int n)
        {
            uint[] r = new uint[n];
            Array.Copy(m, r, Math.Min(m.Length, n));
            return r;
        }

        private static int Comparer(uint[] a, uint[] b)
        {
            int n = Math.Max(a.Length, b.Length);
            for (int i = n - 1; i >= 0; i--)
            {
                uint x = i < a.Length ? a[i] : 0, y = i < b.Length ? b[i] : 0;
                if (x != y) return x < y ? -1 : 1;
            }
            return 0;
        }

        private static uint[] Somme(uint[] a, uint[] b)
        {
            int n = Math.Max(a.Length, b.Length) + 1;
            uint[] r = new uint[n];
            ulong retenue = 0;
            for (int i = 0; i < n; i++)
            {
                ulong s = (ulong)(i < a.Length ? a[i] : 0) + (i < b.Length ? b[i] : 0) + retenue;
                r[i] = (uint)s;
                retenue = s >> 32;
            }
            return r;
        }

        // a - b, avec a >= b.
        private static uint[] Difference(uint[] a, uint[] b)
        {
            uint[] r = new uint[a.Length];
            long emprunt = 0;
            for (int i = 0; i < a.Length; i++)
            {
                long s = (long)a[i] - (i < b.Length ? b[i] : 0) - emprunt;
                emprunt = s < 0 ? 1 : 0;
                r[i] = (uint)(s + (emprunt << 32));
            }
            return r;
        }

        // Met deux mantisses à la même échelle (sur 7 mots, jamais de perte).
        private static int Aligner(decimal a, decimal b, out uint[] ma, out uint[] mb)
        {
            ma = Etendre(a.Mantisse(), 7);
            mb = Etendre(b.Mantisse(), 7);
            int ea = a.Echelle, eb = b.Echelle;
            while (ea < eb) { MultiplierPar(ma, 10); ea++; }
            while (eb < ea) { MultiplierPar(mb, 10); eb++; }
            return ea;
        }

        // ── Arithmétique ──

        public static decimal Add(decimal d1, decimal d2)
        {
            uint[] a, b;
            int e = Aligner(d1, d2, out a, out b);
            if (d1.Negatif == d2.Negatif) return Faire(Somme(a, b), d1.Negatif, e);
            int c = Comparer(a, b);
            if (c == 0) return Zero;
            return c > 0 ? Faire(Difference(a, b), d1.Negatif, e) : Faire(Difference(b, a), d2.Negatif, e);
        }

        public static decimal Negate(decimal d) { return Nouveau((uint)d.lo, (uint)d.mid, (uint)d.hi, !d.Negatif, d.Echelle); }
        public static decimal Subtract(decimal d1, decimal d2) { return Add(d1, Negate(d2)); }

        public static decimal Multiply(decimal d1, decimal d2)
        {
            uint[] a = d1.Mantisse(), b = d2.Mantisse();
            uint[] r = new uint[7];
            for (int i = 0; i < 3; i++)
            {
                ulong retenue = 0;
                for (int j = 0; j < 3; j++)
                {
                    ulong v = (ulong)a[i] * b[j] + r[i + j] + retenue;
                    r[i + j] = (uint)v;
                    retenue = v >> 32;
                }
                r[i + 3] += (uint)retenue;
            }
            return Faire(r, d1.Negatif != d2.Negatif, d1.Echelle + d2.Echelle);
        }

        // Division longue bit à bit sur des mantisses de 7 mots : le
        // dividende est d'abord poussé au plus de chiffres possible.
        public static decimal Divide(decimal d1, decimal d2)
        {
            if (d2.EstNul) throw new DivideByZeroException("Attempted to divide by zero.");
            if (d1.EstNul) return Zero;
            uint[] a = Etendre(d1.Mantisse(), 7);
            uint[] b = Etendre(d2.Mantisse(), 7);
            int echelle = d1.Echelle - d2.Echelle;
            // 10^28 au plus devant le dividende, pour garder 28 chiffres utiles.
            int pousse = 0;
            while (pousse < 28 + Math.Max(0, -echelle) && (a[6] & 0xF0000000) == 0 && a[5] < 0x0FFFFFFF)
            {
                MultiplierPar(a, 10);
                pousse++;
            }
            echelle += pousse;
            uint[] q = new uint[7], reste = new uint[7];
            for (int bit = 7 * 32 - 1; bit >= 0; bit--)
            {
                // reste = reste * 2 + bit
                uint porte = (a[bit / 32] >> (bit % 32)) & 1;
                for (int i = 6; i > 0; i--) reste[i] = (reste[i] << 1) | (reste[i - 1] >> 31);
                reste[0] = (reste[0] << 1) | porte;
                if (Comparer(reste, b) >= 0)
                {
                    reste = Difference(reste, b);
                    q[bit / 32] |= 1u << (bit % 32);
                }
            }
            // Arrondi au plus proche sur le reste.
            uint[] double_ = Somme(reste, reste);
            if (Comparer(double_, b) >= 0) Ajouter(q, 1);
            while (echelle < 0) { if (!MultiplierPar(q, 10)) throw new OverflowException("Value was either too large or too small for a Decimal."); echelle++; }
            decimal r = Faire(q, d1.Negatif != d2.Negatif, echelle);
            return Normaliser(r);
        }

        // Retire les zéros de fin que la division a pu laisser.
        private static decimal Normaliser(decimal d)
        {
            uint[] m = d.Mantisse();
            int e = d.Echelle;
            while (e > 0)
            {
                uint[] essai = (uint[])m.Clone();
                if (DiviserPar(essai, 10) != 0) break;
                m = essai;
                e--;
            }
            return Nouveau(m[0], m[1], m[2], d.Negatif, e);
        }

        public static decimal Remainder(decimal d1, decimal d2)
        {
            decimal q = Truncate(Divide(d1, d2));
            return Subtract(d1, Multiply(q, d2));
        }

        public static decimal Truncate(decimal d)
        {
            uint[] m = d.Mantisse();
            for (int e = d.Echelle; e > 0; e--) DiviserPar(m, 10);
            return Nouveau(m[0], m[1], m[2], d.Negatif, 0);
        }

        public static decimal Floor(decimal d)
        {
            decimal t = Truncate(d);
            return d.Negatif && t != d ? t - One : t;
        }

        public static decimal Ceiling(decimal d)
        {
            decimal t = Truncate(d);
            return !d.Negatif && t != d ? t + One : t;
        }

        public static decimal Round(decimal d) { return Round(d, 0, MidpointRounding.ToEven); }
        public static decimal Round(decimal d, int decimals) { return Round(d, decimals, MidpointRounding.ToEven); }
        public static decimal Round(decimal d, MidpointRounding mode) { return Round(d, 0, mode); }

        public static decimal Round(decimal d, int decimals, MidpointRounding mode)
        {
            if (decimals < 0 || decimals > 28) throw new ArgumentOutOfRangeException("decimals");
            int e = d.Echelle;
            if (e <= decimals) return d;
            uint[] m = d.Mantisse();
            uint dernier = 0;
            bool resteNonNul = false;
            while (e > decimals)
            {
                if (dernier != 0) resteNonNul = true;
                dernier = DiviserPar(m, 10);
                e--;
            }
            bool monter = dernier > 5 || (dernier == 5 && (resteNonNul || mode == MidpointRounding.AwayFromZero || (m[0] & 1) != 0));
            if (monter) Ajouter(m, 1);
            return Nouveau(m[0], m[1], m[2], d.Negatif, e);
        }

        public static int Compare(decimal d1, decimal d2)
        {
            if (d1.EstNul && d2.EstNul) return 0;
            if (d1.Negatif != d2.Negatif) return d1.Negatif ? -1 : 1;
            uint[] a, b;
            Aligner(d1, d2, out a, out b);
            int c = Comparer(a, b);
            return d1.Negatif ? -c : c;
        }

        public static decimal Abs(decimal d) { return d.Negatif ? Negate(d) : d; }
        public static decimal Max(decimal a, decimal b) { return Compare(a, b) >= 0 ? a : b; }
        public static decimal Min(decimal a, decimal b) { return Compare(a, b) <= 0 ? a : b; }

        public int CompareTo(object value)
        {
            if (value == null) return 1;
            if (!(value is decimal)) throw new ArgumentException("Object must be of type Decimal.");
            return Compare(this, (decimal)value);
        }

        public int CompareTo(decimal value) { return Compare(this, value); }
        public bool Equals(decimal value) { return Compare(this, value) == 0; }
        public override bool Equals(object value) { return value is decimal && Compare(this, (decimal)value) == 0; }
        public static bool Equals(decimal d1, decimal d2) { return Compare(d1, d2) == 0; }

        public override int GetHashCode()
        {
            decimal n = Normaliser(this);
            return n.lo ^ n.mid ^ n.hi ^ (n.Negatif ? 1 : 0) ^ (n.Echelle << 8);
        }

        // ── Opérateurs ──

        public static decimal operator +(decimal d) { return d; }
        public static decimal operator -(decimal d) { return Negate(d); }
        public static decimal operator ++(decimal d) { return Add(d, One); }
        public static decimal operator --(decimal d) { return Subtract(d, One); }
        public static decimal operator +(decimal d1, decimal d2) { return Add(d1, d2); }
        public static decimal operator -(decimal d1, decimal d2) { return Subtract(d1, d2); }
        public static decimal operator *(decimal d1, decimal d2) { return Multiply(d1, d2); }
        public static decimal operator /(decimal d1, decimal d2) { return Divide(d1, d2); }
        public static decimal operator %(decimal d1, decimal d2) { return Remainder(d1, d2); }
        public static bool operator ==(decimal d1, decimal d2) { return Compare(d1, d2) == 0; }
        public static bool operator !=(decimal d1, decimal d2) { return Compare(d1, d2) != 0; }
        public static bool operator <(decimal d1, decimal d2) { return Compare(d1, d2) < 0; }
        public static bool operator <=(decimal d1, decimal d2) { return Compare(d1, d2) <= 0; }
        public static bool operator >(decimal d1, decimal d2) { return Compare(d1, d2) > 0; }
        public static bool operator >=(decimal d1, decimal d2) { return Compare(d1, d2) >= 0; }

        // ── Conversions ──

        public static implicit operator decimal(byte value) { return new decimal((uint)value); }
        public static implicit operator decimal(sbyte value) { return new decimal((int)value); }
        public static implicit operator decimal(short value) { return new decimal((int)value); }
        public static implicit operator decimal(ushort value) { return new decimal((uint)value); }
        public static implicit operator decimal(char value) { return new decimal((uint)value); }
        public static implicit operator decimal(int value) { return new decimal(value); }
        public static implicit operator decimal(uint value) { return new decimal(value); }
        public static implicit operator decimal(long value) { return new decimal(value); }
        public static implicit operator decimal(ulong value) { return new decimal(value); }
        public static explicit operator decimal(float value) { return new decimal(value); }
        public static explicit operator decimal(double value) { return new decimal(value); }

        public static explicit operator byte(decimal value) { return ToByte(value); }
        public static explicit operator sbyte(decimal value) { return ToSByte(value); }
        public static explicit operator short(decimal value) { return ToInt16(value); }
        public static explicit operator ushort(decimal value) { return ToUInt16(value); }
        public static explicit operator char(decimal value) { return (char)ToUInt16(value); }
        public static explicit operator int(decimal value) { return ToInt32(value); }
        public static explicit operator uint(decimal value) { return ToUInt32(value); }
        public static explicit operator long(decimal value) { return ToInt64(value); }
        public static explicit operator ulong(decimal value) { return ToUInt64(value); }
        public static explicit operator float(decimal value) { return ToSingle(value); }
        public static explicit operator double(decimal value) { return ToDouble(value); }

        public static long ToInt64(decimal d)
        {
            decimal t = Truncate(d);
            if (t.hi != 0 || (t.mid & 0x80000000) != 0 && !(t.Negatif && t.mid == unchecked((int)0x80000000) && t.lo == 0))
                throw new OverflowException("Value was either too large or too small for an Int64.");
            long v = ((long)(uint)t.mid << 32) | (uint)t.lo;
            return t.Negatif ? -v : v;
        }

        public static ulong ToUInt64(decimal d)
        {
            decimal t = Truncate(d);
            if (t.hi != 0 || (t.Negatif && !t.EstNul)) throw new OverflowException("Value was either too large or too small for a UInt64.");
            return ((ulong)(uint)t.mid << 32) | (uint)t.lo;
        }

        public static int ToInt32(decimal d)
        {
            long v = ToInt64(d);
            if (v < int.MinValue || v > int.MaxValue) throw new OverflowException("Value was either too large or too small for an Int32.");
            return (int)v;
        }

        public static uint ToUInt32(decimal d) { ulong v = ToUInt64(d); if (v > uint.MaxValue) throw new OverflowException("Value was either too large or too small for a UInt32."); return (uint)v; }
        public static short ToInt16(decimal d) { int v = ToInt32(d); if (v < short.MinValue || v > short.MaxValue) throw new OverflowException("Value was either too large or too small for an Int16."); return (short)v; }
        public static ushort ToUInt16(decimal d) { uint v = ToUInt32(d); if (v > ushort.MaxValue) throw new OverflowException("Value was either too large or too small for a UInt16."); return (ushort)v; }
        public static byte ToByte(decimal d) { uint v = ToUInt32(d); if (v > byte.MaxValue) throw new OverflowException("Value was either too large or too small for an unsigned byte."); return (byte)v; }
        public static sbyte ToSByte(decimal d) { int v = ToInt32(d); if (v < sbyte.MinValue || v > sbyte.MaxValue) throw new OverflowException("Value was either too large or too small for a signed byte."); return (sbyte)v; }

        public static double ToDouble(decimal d)
        {
            double m = (uint)d.lo + (uint)d.mid * 4294967296.0 + (uint)d.hi * 18446744073709551616.0;
            double r = m / Math.Pow(10, d.Echelle);
            return d.Negatif ? -r : r;
        }

        public static float ToSingle(decimal d) { return (float)ToDouble(d); }
        public static int ToOACurrency(decimal value) { return (int)ToInt64(value * 10000m); }

        // Un double garde 15 chiffres sûrs (7 pour un float) : on passe par
        // son écriture décimale arrondie à ce nombre de chiffres.
        private static decimal DepuisDouble(double v, int chiffres)
        {
            if (double.IsNaN(v) || double.IsInfinity(v) || Math.Abs(v) >= 7.9228162514264338E+28)
                throw new OverflowException("Value was either too large or too small for a Decimal.");
            if (v == 0) return Zero;
            string s = v.ToString("E" + (chiffres - 1), CultureInfo.InvariantCulture);
            return Normaliser(Parse(s, NumberStyles.Float, CultureInfo.InvariantCulture));
        }

        // ── Texte ──

        private string Chiffres()
        {
            uint[] m = Mantisse();
            if (EstNul) return "0";
            char[] t = new char[30];
            int n = 0;
            while (m[0] != 0 || m[1] != 0 || m[2] != 0) t[n++] = (char)('0' + DiviserPar(m, 10));
            Array.Reverse(t, 0, n);
            return new string(t, 0, n);
        }

        public override string ToString() { return ToString(null, null); }
        public string ToString(string format) { return ToString(format, null); }
        public string ToString(IFormatProvider provider) { return ToString(null, provider); }

        public string ToString(string format, IFormatProvider provider)
        {
            Separateurs nfi = new Separateurs(provider);
            char code = string.IsNullOrEmpty(format) ? 'G' : char.ToUpperInvariant(format[0]);
            int precision = -1;
            if (!string.IsNullOrEmpty(format) && format.Length > 1)
            {
                int p;
                if (int.TryParse(format.Substring(1), NumberStyles.Integer, CultureInfo.InvariantCulture, out p)) precision = p;
            }
            decimal v = this;
            if ((code == 'F' || code == 'N' || code == 'P') && precision < 0) precision = nfi.NumberDecimalDigits;
            if (code == 'P') v = v * 100m;
            if (code == 'F' || code == 'N' || code == 'P') v = Round(v, Math.Min(28, precision), MidpointRounding.AwayFromZero);
            string ch = v.Chiffres();
            int e = v.Echelle;
            while (ch.Length <= e) ch = "0" + ch;
            string entier = ch.Substring(0, ch.Length - e), frac = ch.Substring(ch.Length - e);
            if (code == 'F' || code == 'N' || code == 'P')
            {
                if (frac.Length < precision) frac = frac + new string('0', precision - frac.Length);
            }
            else if (code != 'G' && code != 'R')
            {
                return ToDouble(v).ToString(format, provider);
            }
            if (code == 'N' || code == 'P')
            {
                string sep = nfi.NumberGroupSeparator;
                System.Text.StringBuilder sb = new System.Text.StringBuilder();
                for (int i = 0; i < entier.Length; i++)
                {
                    if (i > 0 && (entier.Length - i) % 3 == 0) sb.Append(sep);
                    sb.Append(entier[i]);
                }
                entier = sb.ToString();
            }
            string r = frac.Length > 0 ? entier + nfi.NumberDecimalSeparator + frac : entier;
            if (code == 'P') r = r + " " + nfi.PercentSymbol;
            return v.Negatif && !v.EstNul ? nfi.NegativeSign + r : r;
        }

        public static decimal Parse(string s) { return Parse(s, NumberStyles.Number, null); }
        public static decimal Parse(string s, IFormatProvider provider) { return Parse(s, NumberStyles.Number, provider); }
        public static decimal Parse(string s, NumberStyles style) { return Parse(s, style, null); }

        public static decimal Parse(string s, NumberStyles style, IFormatProvider provider)
        {
            if (s == null) throw new ArgumentNullException("s");
            decimal r;
            if (!TryParse(s, style, provider, out r)) throw new FormatException("Input string was not in a correct format.");
            return r;
        }

        public static bool TryParse(string s, out decimal result) { return TryParse(s, NumberStyles.Number, null, out result); }

        public static bool TryParse(string s, NumberStyles style, IFormatProvider provider, out decimal result)
        {
            result = Zero;
            if (s == null) return false;
            Separateurs nfi = new Separateurs(provider);
            string t = s.Trim();
            if (t.Length == 0) return false;
            bool negatif = false;
            if (t.StartsWith(nfi.NegativeSign, StringComparison.Ordinal)) { negatif = true; t = t.Substring(nfi.NegativeSign.Length); }
            else if (t.StartsWith(nfi.PositiveSign, StringComparison.Ordinal)) t = t.Substring(nfi.PositiveSign.Length);
            else if (t.StartsWith("(", StringComparison.Ordinal) && t.EndsWith(")", StringComparison.Ordinal) && (style & NumberStyles.AllowParentheses) != 0) { negatif = true; t = t.Substring(1, t.Length - 2); }
            int exposant = 0;
            int iE = t.IndexOfAny(new[] { 'e', 'E' });
            if (iE >= 0)
            {
                if ((style & NumberStyles.AllowExponent) == 0) return false;
                if (!int.TryParse(t.Substring(iE + 1), NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out exposant)) return false;
                t = t.Substring(0, iE);
            }
            uint[] m = new uint[7];
            int echelle = 0;
            bool virgule = false, chiffre = false;
            string sepDec = nfi.NumberDecimalSeparator, sepGroupe = nfi.NumberGroupSeparator;
            for (int i = 0; i < t.Length; i++)
            {
                char c = t[i];
                if (c >= '0' && c <= '9')
                {
                    chiffre = true;
                    if (Depasse(m) || m[2] >= 0x19999999) { if (!virgule) exposant++; continue; }
                    MultiplierPar(m, 10);
                    Ajouter(m, (uint)(c - '0'));
                    if (virgule) echelle++;
                }
                else if (!virgule && Commence(t, i, sepDec))
                {
                    virgule = true;
                    i += sepDec.Length - 1;
                }
                else if (sepGroupe.Length > 0 && Commence(t, i, sepGroupe) && (style & NumberStyles.AllowThousands) != 0)
                    i += sepGroupe.Length - 1;
                else return false;
            }
            if (!chiffre) return false;
            echelle -= exposant;
            while (echelle < 0) { if (!MultiplierPar(m, 10)) return false; echelle++; }
            try { result = Faire(m, negatif, echelle); }
            catch (OverflowException) { return false; }
            return true;
        }

        private static bool Commence(string t, int i, string motif)
        {
            return motif.Length > 0 && i + motif.Length <= t.Length && string.CompareOrdinal(t.Substring(i, motif.Length), motif) == 0;
        }

        public TypeCode GetTypeCode() { return TypeCode.Decimal; }

        // Séparateurs de la culture, lus dans l'écriture d'un double par le
        // moteur (la mscorlib n'a pas encore NumberFormatInfo).
        private struct Separateurs
        {
            public string NumberDecimalSeparator, NumberGroupSeparator, NegativeSign, PositiveSign, PercentSymbol;
            public int NumberDecimalDigits;

            public Separateurs(IFormatProvider provider)
            {
                string d = (1.5).ToString(provider);
                NumberDecimalSeparator = d.Length == 3 ? d.Substring(1, 1) : ".";
                string g = (1000.0).ToString("N0", provider);
                NumberGroupSeparator = g.Length > 4 ? g.Substring(1, g.Length - 4) : "";
                NegativeSign = "-";
                PositiveSign = "+";
                PercentSymbol = "%";
                NumberDecimalDigits = 2;
            }
        }
    }

}
