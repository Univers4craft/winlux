// System.Xml (lot 7 de #733) : types de base, XmlConvert, réglages,
// lecteur et écrivain.
//
// Écrit d'après la documentation publique de System.Xml (Microsoft Learn,
// « XmlReader Class », « XmlWriter Class », « XmlConvert Class ») et la
// spécification XML 1.0 du W3C (cinquième édition) : fins de ligne (§2.11),
// normalisation des valeurs d'attribut (§3.3.3), références de caractère
// et entités prédéfinies (§4.1, §4.6), espaces de noms (Namespaces in XML
// 1.0). Aucune source d'une autre implémentation n'a été consultée.
//
// Le lecteur charge tout le texte puis l'analyse à la demande, nœud par
// nœud. La DTD est sautée (pas d'entités déclarées) : DtdProcessing et
// ProhibitDtd sont acceptés, sans validation.

using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace System.Xml
{
    public enum XmlNodeType
    {
        None = 0, Element = 1, Attribute = 2, Text = 3, CDATA = 4, EntityReference = 5,
        Entity = 6, ProcessingInstruction = 7, Comment = 8, Document = 9, DocumentType = 10,
        DocumentFragment = 11, Notation = 12, Whitespace = 13, SignificantWhitespace = 14,
        EndElement = 15, EndEntity = 16, XmlDeclaration = 17,
    }

    public enum ReadState { Initial = 0, Interactive = 1, Error = 2, EndOfFile = 3, Closed = 4 }
    public enum WriteState { Start = 0, Prolog = 1, Element = 2, Attribute = 3, Content = 4, Closed = 5, Error = 6 }
    public enum ConformanceLevel { Auto = 0, Fragment = 1, Document = 2 }
    public enum NewLineHandling { Replace = 0, Entitize = 1, None = 2 }
    public enum ValidationType { None = 0, Auto = 1, DTD = 2, XDR = 3, Schema = 4 }
    public enum DtdProcessing { Prohibit = 0, Ignore = 1, Parse = 2 }
    public enum WhitespaceHandling { All = 0, Significant = 1, None = 2 }
    public enum XmlSpace { None = 0, Default = 1, Preserve = 2 }
    public enum Formatting { None = 0, Indented = 1 }
    public enum EntityHandling { ExpandEntities = 1, ExpandCharEntities = 2 }
    public enum NamespaceHandling { Default = 0, OmitDuplicates = 1 }
    public enum XmlOutputMethod { Xml = 0, Html = 1, Text = 2, AutoDetect = 3 }

    public enum XmlDateTimeSerializationMode { Local = 0, Utc = 1, Unspecified = 2, RoundtripKind = 3 }

    public class XmlException : SystemException
    {
        private readonly int _ligne, _colonne;

        public XmlException() : base("An XML error has occurred.") { }
        public XmlException(string message) : base(message) { }
        public XmlException(string message, Exception innerException) : base(message, innerException) { }

        public XmlException(string message, Exception innerException, int lineNumber, int linePosition)
            : base(lineNumber > 0 ? string.Concat(message, " Line ", lineNumber.ToString(), ", position ", linePosition.ToString(), ".") : message, innerException)
        {
            _ligne = lineNumber;
            _colonne = linePosition;
        }

        public int LineNumber { get { return _ligne; } }
        public int LinePosition { get { return _colonne; } }
        public string SourceUri { get { return null; } }
    }

    public interface IXmlLineInfo
    {
        bool HasLineInfo();
        int LineNumber { get; }
        int LinePosition { get; }
    }

    public interface IXmlNamespaceResolver
    {
        IDictionary<string, string> GetNamespacesInScope(XmlNamespaceScope scope);
        string LookupNamespace(string prefix);
        string LookupPrefix(string namespaceName);
    }

    public enum XmlNamespaceScope { All = 0, ExcludeXml = 1, Local = 2 }

    // ── Table de noms ──

    public abstract class XmlNameTable
    {
        public abstract string Add(string array);
        public abstract string Add(char[] array, int offset, int length);
        public abstract string Get(string array);
        public abstract string Get(char[] array, int offset, int length);
    }

    public class NameTable : XmlNameTable
    {
        private readonly Dictionary<string, string> _noms = new Dictionary<string, string>();

        public override string Add(string array)
        {
            if (array == null) throw new ArgumentNullException("array");
            string s;
            if (_noms.TryGetValue(array, out s)) return s;
            _noms[array] = array;
            return array;
        }

        public override string Add(char[] array, int offset, int length) { return Add(new string(array, offset, length)); }

        public override string Get(string array)
        {
            if (array == null) throw new ArgumentNullException("array");
            string s;
            return _noms.TryGetValue(array, out s) ? s : null;
        }

        public override string Get(char[] array, int offset, int length) { return Get(new string(array, offset, length)); }
    }

    // ── Espaces de noms ──

    public class XmlNamespaceManager : IXmlNamespaceResolver, IEnumerable
    {
        internal const string NsXml = "http://www.w3.org/XML/1998/namespace";
        internal const string NsXmlns = "http://www.w3.org/2000/xmlns/";

        private readonly XmlNameTable _table;
        private readonly List<KeyValuePair<string, string>> _decl = new List<KeyValuePair<string, string>>();
        private readonly Stack<int> _portees = new Stack<int>();

        public XmlNamespaceManager(XmlNameTable nameTable)
        {
            if (nameTable == null) throw new ArgumentNullException("nameTable");
            _table = nameTable;
        }

        public virtual XmlNameTable NameTable { get { return _table; } }
        public virtual string DefaultNamespace { get { return LookupNamespace(string.Empty) ?? string.Empty; } }

        public virtual void PushScope() { _portees.Push(_decl.Count); }

        public virtual bool PopScope()
        {
            if (_portees.Count == 0) return false;
            int n = _portees.Pop();
            _decl.RemoveRange(n, _decl.Count - n);
            return true;
        }

        public virtual void AddNamespace(string prefix, string uri)
        {
            if (prefix == null) throw new ArgumentNullException("prefix");
            if (uri == null) throw new ArgumentNullException("uri");
            if (prefix == "xml" || prefix == "xmlns")
                throw new ArgumentException("Prefixes beginning with 'xml' are reserved.");
            _decl.Add(new KeyValuePair<string, string>(prefix, uri));
        }

        // Déclaration lue dans un document : préfixe vide permis, sans contrôle.
        internal void AddNamespaceInterne(string prefix, string uri)
        {
            _decl.Add(new KeyValuePair<string, string>(prefix, uri));
        }

        public virtual void RemoveNamespace(string prefix, string uri)
        {
            for (int i = _decl.Count - 1; i >= 0; i--)
                if (_decl[i].Key == prefix && _decl[i].Value == uri) { _decl.RemoveAt(i); return; }
        }

        public virtual string LookupNamespace(string prefix)
        {
            if (prefix == null) prefix = string.Empty;
            if (prefix == "xml") return NsXml;
            if (prefix == "xmlns") return NsXmlns;
            for (int i = _decl.Count - 1; i >= 0; i--)
                if (_decl[i].Key == prefix) return _decl[i].Value;
            return prefix.Length == 0 ? string.Empty : null;
        }

        public virtual string LookupPrefix(string uri)
        {
            if (uri == null) return null;
            if (uri == NsXml) return "xml";
            if (uri == NsXmlns) return "xmlns";
            for (int i = _decl.Count - 1; i >= 0; i--)
                if (_decl[i].Value == uri && LookupNamespace(_decl[i].Key) == uri) return _decl[i].Key;
            return null;
        }

        public virtual bool HasNamespace(string prefix)
        {
            int debut = _portees.Count == 0 ? 0 : _portees.Peek();
            for (int i = _decl.Count - 1; i >= debut; i--)
                if (_decl[i].Key == prefix) return true;
            return false;
        }

        public virtual IDictionary<string, string> GetNamespacesInScope(XmlNamespaceScope scope)
        {
            Dictionary<string, string> d = new Dictionary<string, string>();
            int debut = scope == XmlNamespaceScope.Local && _portees.Count > 0 ? _portees.Peek() : 0;
            for (int i = debut; i < _decl.Count; i++)
                d[_decl[i].Key] = _decl[i].Value;
            if (scope == XmlNamespaceScope.All) d["xml"] = NsXml;
            return d;
        }

        public virtual IEnumerator GetEnumerator()
        {
            List<string> l = new List<string>();
            foreach (KeyValuePair<string, string> p in GetNamespacesInScope(XmlNamespaceScope.All))
                l.Add(p.Key);
            return l.GetEnumerator();
        }
    }

    // ── Résolveurs ──

    public abstract class XmlResolver
    {
        public virtual System.Net.ICredentials Credentials { set { } }
        public abstract object GetEntity(Uri absoluteUri, string role, Type ofObjectToReturn);
        public virtual Uri ResolveUri(Uri baseUri, string relativeUri) { return baseUri == null ? new Uri(relativeUri) : new Uri(baseUri, relativeUri); }
        public virtual bool SupportsType(Uri absoluteUri, Type type) { return type == null || type == typeof(Stream); }
    }

    public class XmlUrlResolver : XmlResolver
    {
        public override object GetEntity(Uri absoluteUri, string role, Type ofObjectToReturn)
        {
            if (absoluteUri == null) throw new ArgumentNullException("absoluteUri");
            return File.OpenRead(absoluteUri.LocalPath);
        }
    }

    // ── XmlConvert ──

    public class XmlConvert
    {
        private static readonly CultureInfo Inv = CultureInfo.InvariantCulture;

        public static string ToString(bool value) { return value ? "true" : "false"; }
        public static string ToString(char value) { return value.ToString(); }
        public static string ToString(byte value) { return value.ToString(Inv); }
        public static string ToString(sbyte value) { return value.ToString(Inv); }
        public static string ToString(short value) { return value.ToString(Inv); }
        public static string ToString(ushort value) { return value.ToString(Inv); }
        public static string ToString(int value) { return value.ToString(Inv); }
        public static string ToString(uint value) { return value.ToString(Inv); }
        public static string ToString(long value) { return value.ToString(Inv); }
        public static string ToString(ulong value) { return value.ToString(Inv); }
        public static string ToString(decimal value) { return value.ToString(Inv); }
        public static string ToString(Guid value) { return value.ToString(); }

        public static string ToString(double value)
        {
            if (double.IsNaN(value)) return "NaN";
            if (double.IsPositiveInfinity(value)) return "INF";
            if (double.IsNegativeInfinity(value)) return "-INF";
            return value.ToString("R", Inv);
        }

        public static string ToString(float value)
        {
            if (float.IsNaN(value)) return "NaN";
            if (float.IsPositiveInfinity(value)) return "INF";
            if (float.IsNegativeInfinity(value)) return "-INF";
            return value.ToString("R", Inv);
        }

        public static string ToString(TimeSpan value)
        {
            // Durée ISO 8601 (XML Schema « duration ») : P1DT2H3M4.5S.
            StringBuilder sb = new StringBuilder();
            long t = value.Ticks;
            if (t < 0) { sb.Append('-'); t = -t; }
            sb.Append('P');
            long jours = t / TimeSpan.TicksPerDay; t %= TimeSpan.TicksPerDay;
            long h = t / TimeSpan.TicksPerHour; t %= TimeSpan.TicksPerHour;
            long m = t / TimeSpan.TicksPerMinute; t %= TimeSpan.TicksPerMinute;
            long s = t / TimeSpan.TicksPerSecond; t %= TimeSpan.TicksPerSecond;
            if (jours != 0) { sb.Append(jours.ToString(Inv)); sb.Append('D'); }
            if (h != 0 || m != 0 || s != 0 || t != 0 || jours == 0)
            {
                sb.Append('T');
                if (h != 0) { sb.Append(h.ToString(Inv)); sb.Append('H'); }
                if (m != 0) { sb.Append(m.ToString(Inv)); sb.Append('M'); }
                if (s != 0 || t != 0 || (h == 0 && m == 0))
                {
                    sb.Append(s.ToString(Inv));
                    if (t != 0)
                    {
                        string f = t.ToString(Inv).PadLeft(7, '0').TrimEnd('0');
                        sb.Append('.');
                        sb.Append(f);
                    }
                    sb.Append('S');
                }
            }
            return sb.ToString();
        }

        [Obsolete("Use XmlConvert.ToString() that takes in XmlDateTimeSerializationMode")]
        public static string ToString(DateTime value) { return ToString(value, XmlDateTimeSerializationMode.RoundtripKind); }

        public static string ToString(DateTime value, string format) { return value.ToString(format, Inv); }

        public static string ToString(DateTime value, XmlDateTimeSerializationMode dateTimeOption)
        {
            switch (dateTimeOption)
            {
                case XmlDateTimeSerializationMode.Utc:
                    return Horodatage(value.Kind == DateTimeKind.Local ? value.ToUniversalTime() : value, "Z");
                case XmlDateTimeSerializationMode.Local:
                    if (value.Kind == DateTimeKind.Utc) value = value.ToLocalTime();
                    return Horodatage(value, Decalage(value));
                case XmlDateTimeSerializationMode.Unspecified:
                    return Horodatage(value, "");
                default:
                    if (value.Kind == DateTimeKind.Utc) return Horodatage(value, "Z");
                    if (value.Kind == DateTimeKind.Local) return Horodatage(value, Decalage(value));
                    return Horodatage(value, "");
            }
        }

        public static string ToString(DateTimeOffset value)
        {
            TimeSpan o = value.Offset;
            return Horodatage(value.DateTime, o == TimeSpan.Zero ? "Z" : FormatDecalage(o.Ticks));
        }

        private static string Decalage(DateTime local)
        {
            long utc = DateTime.SpecifyKind(local, DateTimeKind.Local).ToUniversalTime().Ticks;
            return FormatDecalage(local.Ticks - utc);
        }

        private static string FormatDecalage(long ticks)
        {
            char signe = ticks < 0 ? '-' : '+';
            if (ticks < 0) ticks = -ticks;
            long minutes = ticks / TimeSpan.TicksPerMinute;
            return string.Concat(signe.ToString(), (minutes / 60).ToString("00", Inv), ":", (minutes % 60).ToString("00", Inv));
        }

        private static string Horodatage(DateTime d, string suffixe)
        {
            string s = d.ToString("yyyy-MM-ddTHH:mm:ss", Inv);
            long frac = d.Ticks % TimeSpan.TicksPerSecond;
            if (frac != 0)
                s = string.Concat(s, ".", frac.ToString(Inv).PadLeft(7, '0').TrimEnd('0'));
            return s + suffixe;
        }

        public static bool ToBoolean(string s)
        {
            string t = Rogner(s);
            if (t == "true" || t == "1") return true;
            if (t == "false" || t == "0") return false;
            throw Format(s, "Boolean");
        }

        public static char ToChar(string s)
        {
            if (s == null) throw new ArgumentNullException("s");
            if (s.Length != 1) throw new FormatException("String must be exactly one character long.");
            return s[0];
        }

        public static byte ToByte(string s) { return byte.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static sbyte ToSByte(string s) { return sbyte.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static short ToInt16(string s) { return short.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static ushort ToUInt16(string s) { return ushort.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static int ToInt32(string s) { return int.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static uint ToUInt32(string s) { return uint.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static long ToInt64(string s) { return long.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static ulong ToUInt64(string s) { return ulong.Parse(Rogner(s), NumberStyles.Integer, Inv); }
        public static decimal ToDecimal(string s) { return decimal.Parse(Rogner(s), NumberStyles.Number, Inv); }
        public static Guid ToGuid(string s) { return new Guid(Rogner(s)); }

        public static double ToDouble(string s)
        {
            string t = Rogner(s);
            if (t == "INF") return double.PositiveInfinity;
            if (t == "-INF") return double.NegativeInfinity;
            if (t == "NaN") return double.NaN;
            return double.Parse(t, NumberStyles.Float, Inv);
        }

        public static float ToSingle(string s)
        {
            string t = Rogner(s);
            if (t == "INF") return float.PositiveInfinity;
            if (t == "-INF") return float.NegativeInfinity;
            if (t == "NaN") return float.NaN;
            return float.Parse(t, NumberStyles.Float, Inv);
        }

        public static TimeSpan ToTimeSpan(string s)
        {
            string t = Rogner(s);
            int i = 0;
            bool neg = false;
            if (i < t.Length && t[i] == '-') { neg = true; i++; }
            if (i >= t.Length || t[i] != 'P') throw Format(s, "TimeSpan");
            i++;
            long ticks = 0;
            bool heure = false, vu = false;
            while (i < t.Length)
            {
                if (t[i] == 'T') { heure = true; i++; continue; }
                int debut = i;
                while (i < t.Length && ((t[i] >= '0' && t[i] <= '9') || t[i] == '.')) i++;
                if (i == debut || i >= t.Length) throw Format(s, "TimeSpan");
                string nombre = t.Substring(debut, i - debut);
                char u = t[i++];
                vu = true;
                if (u == 'S' && heure)
                {
                    double sec = double.Parse(nombre, NumberStyles.Float, Inv);
                    ticks += (long)Math.Round(sec * TimeSpan.TicksPerSecond);
                    continue;
                }
                long n = long.Parse(nombre, NumberStyles.Integer, Inv);
                if (!heure && u == 'Y') ticks += n * 365 * TimeSpan.TicksPerDay;
                else if (!heure && u == 'M') ticks += n * 30 * TimeSpan.TicksPerDay;
                else if (!heure && u == 'D') ticks += n * TimeSpan.TicksPerDay;
                else if (heure && u == 'H') ticks += n * TimeSpan.TicksPerHour;
                else if (heure && u == 'M') ticks += n * TimeSpan.TicksPerMinute;
                else throw Format(s, "TimeSpan");
            }
            if (!vu) throw Format(s, "TimeSpan");
            return new TimeSpan(neg ? -ticks : ticks);
        }

        [Obsolete("Use XmlConvert.ToDateTime() that takes in XmlDateTimeSerializationMode")]
        public static DateTime ToDateTime(string s) { return ToDateTime(s, XmlDateTimeSerializationMode.RoundtripKind); }

        // Formats personnalisés : lus comme une date ISO ou invariante.
        public static DateTime ToDateTime(string s, string format) { return ToDateTime(s, XmlDateTimeSerializationMode.RoundtripKind); }
        public static DateTime ToDateTime(string s, string[] formats) { return ToDateTime(s, XmlDateTimeSerializationMode.RoundtripKind); }

        public static DateTime ToDateTime(string s, XmlDateTimeSerializationMode dateTimeOption)
        {
            string t = Rogner(s);
            DateTime d;
            long offset;
            bool avecDecalage;
            if (!DateTime.TryParseCore(t, DateTimeFormatInfo.InvariantInfo, out d, out offset, out avecDecalage))
                throw Format(s, "DateTime");
            // TryParseCore rend une heure locale quand le texte porte Z ou un
            // décalage, l'heure telle quelle sinon.
            switch (dateTimeOption)
            {
                case XmlDateTimeSerializationMode.Utc:
                    return avecDecalage ? d.ToUniversalTime() : DateTime.SpecifyKind(d, DateTimeKind.Utc);
                case XmlDateTimeSerializationMode.Local:
                    return avecDecalage ? DateTime.SpecifyKind(d, DateTimeKind.Local) : DateTime.SpecifyKind(d, DateTimeKind.Local);
                case XmlDateTimeSerializationMode.Unspecified:
                    return DateTime.SpecifyKind(avecDecalage ? d.ToLocalTime() : d, DateTimeKind.Unspecified);
                default:
                    if (!avecDecalage) return DateTime.SpecifyKind(d, DateTimeKind.Unspecified);
                    if (t.EndsWith("Z")) return d.ToUniversalTime();
                    return DateTime.SpecifyKind(d, DateTimeKind.Local);
            }
        }

        public static DateTimeOffset ToDateTimeOffset(string s)
        {
            return new DateTimeOffset(ToDateTime(s, XmlDateTimeSerializationMode.RoundtripKind));
        }

        // Noms : XML 1.0 §2.3, avec les caractères non ASCII acceptés.
        internal static bool EstDebutNom(char c)
        {
            return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_' || c == ':' || c >= 0xC0 && c != 0xD7 && c != 0xF7;
        }

        internal static bool EstCarNom(char c)
        {
            return EstDebutNom(c) || (c >= '0' && c <= '9') || c == '-' || c == '.' || c == 0xB7;
        }

        public static string VerifyName(string name)
        {
            if (name == null) throw new ArgumentNullException("name");
            if (name.Length == 0 || !EstDebutNom(name[0])) throw new XmlException(string.Concat("Invalid name character in '", name, "'."));
            for (int i = 1; i < name.Length; i++)
                if (!EstCarNom(name[i])) throw new XmlException(string.Concat("Invalid name character in '", name, "'."));
            return name;
        }

        public static string VerifyNCName(string name)
        {
            VerifyName(name);
            if (name.IndexOf(':') >= 0) throw new XmlException(string.Concat("Invalid name character in '", name, "'."));
            return name;
        }

        public static string VerifyNMTOKEN(string name)
        {
            if (name == null) throw new ArgumentNullException("name");
            if (name.Length == 0) throw new XmlException("Invalid NmToken value.");
            for (int i = 0; i < name.Length; i++)
                if (!EstCarNom(name[i])) throw new XmlException(string.Concat("Invalid name character in '", name, "'."));
            return name;
        }

        public static bool IsXmlChar(char ch) { return ch == 0x9 || ch == 0xA || ch == 0xD || (ch >= 0x20 && ch <= 0xFFFD && (ch < 0xD800 || ch > 0xDFFF)); }
        public static bool IsWhitespaceChar(char ch) { return ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r'; }
        public static bool IsStartNCNameChar(char ch) { return ch != ':' && EstDebutNom(ch); }
        public static bool IsNCNameChar(char ch) { return ch != ':' && EstCarNom(ch); }
        public static bool IsPublicIdChar(char ch) { return ch == ' ' || ch == '\r' || ch == '\n' || (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') || "-'()+,./:=?;!*#@$_%".IndexOf(ch) >= 0; }

        public static string VerifyXmlChars(string content)
        {
            if (content == null) throw new ArgumentNullException("content");
            for (int i = 0; i < content.Length; i++)
            {
                char c = content[i];
                if (char.IsHighSurrogate(c) && i + 1 < content.Length && char.IsLowSurrogate(content[i + 1])) { i++; continue; }
                if (!IsXmlChar(c)) throw new XmlException(string.Concat("Invalid character in the given encoding."));
            }
            return content;
        }

        // _xHHHH_ (XmlConvert.EncodeName).
        public static string EncodeName(string name) { return Encoder(name, false, false); }
        public static string EncodeLocalName(string name) { return Encoder(name, true, false); }
        public static string EncodeNmToken(string name) { return Encoder(name, false, true); }

        private static string Encoder(string name, bool local, bool jeton)
        {
            if (string.IsNullOrEmpty(name)) return name;
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < name.Length; i++)
            {
                char c = name[i];
                bool echappe = c == '_' && i + 1 < name.Length && name[i + 1] == 'x';
                bool ok = !echappe && (i == 0 && !jeton ? EstDebutNom(c) : EstCarNom(c)) && !(local && c == ':');
                if (ok) { sb.Append(c); continue; }
                sb.Append("_x");
                sb.Append(((int)c).ToString("X4", Inv));
                sb.Append('_');
            }
            return sb.ToString();
        }

        public static string DecodeName(string name)
        {
            if (string.IsNullOrEmpty(name) || name.IndexOf("_x", StringComparison.Ordinal) < 0) return name;
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < name.Length; i++)
            {
                if (name[i] == '_' && i + 6 < name.Length && name[i + 1] == 'x' && name[i + 6] == '_')
                {
                    int v;
                    if (int.TryParse(name.Substring(i + 2, 4), NumberStyles.HexNumber, Inv, out v))
                    {
                        sb.Append((char)v);
                        i += 6;
                        continue;
                    }
                }
                sb.Append(name[i]);
            }
            return sb.ToString();
        }

        private static string Rogner(string s)
        {
            if (s == null) throw new ArgumentNullException("s");
            return s.Trim(' ', '\t', '\n', '\r');
        }

        private static FormatException Format(string s, string type)
        {
            return new FormatException(string.Concat("The string '", s, "' is not a valid ", type, " value."));
        }
    }

    // ── Réglages ──

    public sealed class XmlReaderSettings
    {
        public XmlReaderSettings() { Reset(); }

        public bool CheckCharacters { get; set; }
        public bool CloseInput { get; set; }
        public ConformanceLevel ConformanceLevel { get; set; }
        public DtdProcessing DtdProcessing { get; set; }
        public bool IgnoreComments { get; set; }
        public bool IgnoreProcessingInstructions { get; set; }
        public bool IgnoreWhitespace { get; set; }
        public int LineNumberOffset { get; set; }
        public int LinePositionOffset { get; set; }
        public long MaxCharactersFromEntities { get; set; }
        public long MaxCharactersInDocument { get; set; }
        public XmlNameTable NameTable { get; set; }
        public ValidationType ValidationType { get; set; }
        public XmlResolver XmlResolver { set { } }
        public bool Async { get; set; }

        [Obsolete("Use XmlReaderSettings.DtdProcessing property instead.")]
        public bool ProhibitDtd
        {
            get { return DtdProcessing == DtdProcessing.Prohibit; }
            set { DtdProcessing = value ? DtdProcessing.Prohibit : DtdProcessing.Parse; }
        }

        public System.Xml.Schema.XmlSchemaSet Schemas { get; set; }
        public System.Xml.Schema.XmlSchemaValidationFlags ValidationFlags { get; set; }
        public event System.Xml.Schema.ValidationEventHandler ValidationEventHandler { add { } remove { } }

        public void Reset()
        {
            CheckCharacters = true;
            CloseInput = false;
            ConformanceLevel = ConformanceLevel.Document;
            DtdProcessing = DtdProcessing.Prohibit;
            IgnoreComments = false;
            IgnoreProcessingInstructions = false;
            IgnoreWhitespace = false;
            NameTable = null;
            ValidationType = ValidationType.None;
        }

        public XmlReaderSettings Clone() { return (XmlReaderSettings)MemberwiseClone(); }
    }

    public sealed class XmlWriterSettings
    {
        public XmlWriterSettings() { Reset(); }

        public bool CheckCharacters { get; set; }
        public bool CloseOutput { get; set; }
        public ConformanceLevel ConformanceLevel { get; set; }
        public Encoding Encoding { get; set; }
        public bool Indent { get; set; }
        public string IndentChars { get; set; }
        public NamespaceHandling NamespaceHandling { get; set; }
        public string NewLineChars { get; set; }
        public NewLineHandling NewLineHandling { get; set; }
        public bool NewLineOnAttributes { get; set; }
        public bool OmitXmlDeclaration { get; set; }
        public bool DoNotEscapeUriAttributes { get; set; }
        public bool WriteEndDocumentOnClose { get; set; }
        public bool Async { get; set; }
        public XmlOutputMethod OutputMethod { get { return XmlOutputMethod.Xml; } }

        public void Reset()
        {
            CheckCharacters = true;
            CloseOutput = false;
            ConformanceLevel = ConformanceLevel.Document;
            Encoding = new UTF8Encoding(true);
            Indent = false;
            IndentChars = "  ";
            NamespaceHandling = NamespaceHandling.Default;
            NewLineChars = "\r\n";
            NewLineHandling = NewLineHandling.Replace;
            NewLineOnAttributes = false;
            OmitXmlDeclaration = false;
            WriteEndDocumentOnClose = true;
        }

        public XmlWriterSettings Clone() { return (XmlWriterSettings)MemberwiseClone(); }
    }

    public class XmlParserContext
    {
        public XmlParserContext(XmlNameTable nt, XmlNamespaceManager nsMgr, string xmlLang, XmlSpace xmlSpace)
        {
            NameTable = nt;
            NamespaceManager = nsMgr;
            XmlLang = xmlLang;
            XmlSpace = xmlSpace;
        }

        public XmlNameTable NameTable { get; set; }
        public XmlNamespaceManager NamespaceManager { get; set; }
        public string XmlLang { get; set; }
        public XmlSpace XmlSpace { get; set; }
        public string BaseURI { get; set; }
        public Encoding Encoding { get; set; }
    }
}

namespace System.Xml.Schema
{
    public enum XmlSeverityType { Error = 0, Warning = 1 }

    [Flags]
    public enum XmlSchemaValidationFlags
    {
        None = 0, ProcessInlineSchema = 1, ProcessSchemaLocation = 2, ReportValidationWarnings = 4,
        ProcessIdentityConstraints = 8, AllowXmlAttributes = 16,
    }

    public class XmlSchemaException : SystemException
    {
        public XmlSchemaException() { }
        public XmlSchemaException(string message) : base(message) { }
        public XmlSchemaException(string message, Exception innerException) : base(message, innerException) { }
    }

    public class ValidationEventArgs : EventArgs
    {
        internal ValidationEventArgs(XmlSchemaException ex, XmlSeverityType severity) { Exception = ex; Severity = severity; }
        public XmlSchemaException Exception { get; private set; }
        public string Message { get { return Exception.Message; } }
        public XmlSeverityType Severity { get; private set; }
    }

    public delegate void ValidationEventHandler(object sender, ValidationEventArgs e);

    // Ensemble de schémas : accepté et gardé, sans validation.
    public class XmlSchemaSet
    {
        private readonly List<object> _schemas = new List<object>();
        public int Count { get { return _schemas.Count; } }
        public object Add(string targetNamespace, string schemaUri) { _schemas.Add(schemaUri); return null; }
        public object Add(string targetNamespace, XmlReader schemaDocument) { _schemas.Add(targetNamespace); return null; }
        public void Compile() { }
        public event ValidationEventHandler ValidationEventHandler { add { } remove { } }
    }
}
