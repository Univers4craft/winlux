// System.Xml.XmlReader et XmlTextReader (lot 7 de #733).
//
// Sources : documentation publique de XmlReader et XmlTextReader (Microsoft
// Learn) pour le contrat des membres, spécification XML 1.0 du W3C pour
// l'analyse (balises, attributs, sections CDATA, commentaires, instructions
// de traitement, références de caractère et d'entité prédéfinie, fins de
// ligne), et « Namespaces in XML 1.0 » pour la résolution des préfixes.
//
// Les membres de commodité de XmlReader (MoveToContent, ReadElementString,
// Skip, ReadInnerXml…) sont écrits une fois sur la classe de base, au-dessus
// des membres abstraits, comme le prévoit le contrat public.

using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace System.Xml
{
    public abstract class XmlReader : IDisposable
    {
        protected XmlReader() { }

        public abstract int AttributeCount { get; }
        public abstract string BaseURI { get; }
        public abstract int Depth { get; }
        public abstract bool EOF { get; }
        public abstract bool IsEmptyElement { get; }
        public abstract string LocalName { get; }
        public abstract string NamespaceURI { get; }
        public abstract XmlNameTable NameTable { get; }
        public abstract XmlNodeType NodeType { get; }
        public abstract string Prefix { get; }
        public abstract ReadState ReadState { get; }
        public abstract string Value { get; }

        public abstract string GetAttribute(int i);
        public abstract string GetAttribute(string name);
        public abstract string GetAttribute(string name, string namespaceURI);
        public abstract string LookupNamespace(string prefix);
        public abstract bool MoveToAttribute(string name);
        public abstract bool MoveToAttribute(string name, string ns);
        public abstract bool MoveToElement();
        public abstract bool MoveToFirstAttribute();
        public abstract bool MoveToNextAttribute();
        public abstract bool Read();
        public abstract bool ReadAttributeValue();
        public abstract void ResolveEntity();

        public virtual string Name
        {
            get
            {
                string p = Prefix;
                return string.IsNullOrEmpty(p) ? LocalName : string.Concat(p, ":", LocalName);
            }
        }

        public virtual bool HasValue
        {
            get
            {
                switch (NodeType)
                {
                    case XmlNodeType.Attribute:
                    case XmlNodeType.Text:
                    case XmlNodeType.CDATA:
                    case XmlNodeType.ProcessingInstruction:
                    case XmlNodeType.Comment:
                    case XmlNodeType.Whitespace:
                    case XmlNodeType.SignificantWhitespace:
                    case XmlNodeType.XmlDeclaration:
                    case XmlNodeType.DocumentType:
                        return true;
                }
                return false;
            }
        }

        public virtual bool HasAttributes { get { return AttributeCount > 0; } }
        public virtual bool IsDefault { get { return false; } }
        public virtual char QuoteChar { get { return '"'; } }
        public virtual XmlSpace XmlSpace { get { return XmlSpace.None; } }
        public virtual string XmlLang { get { return string.Empty; } }
        public virtual Type ValueType { get { return typeof(string); } }
        public virtual XmlReaderSettings Settings { get { return null; } }
        public virtual bool CanResolveEntity { get { return false; } }
        public virtual bool CanReadBinaryContent { get { return true; } }
        public virtual bool CanReadValueChunk { get { return false; } }

        public virtual string this[int i] { get { return GetAttribute(i); } }
        public virtual string this[string name] { get { return GetAttribute(name); } }
        public virtual string this[string name, string namespaceURI] { get { return GetAttribute(name, namespaceURI); } }

        public virtual void MoveToAttribute(int i)
        {
            if (i < 0 || i >= AttributeCount) throw new ArgumentOutOfRangeException("i");
            MoveToElement();
            MoveToFirstAttribute();
            for (int k = 0; k < i; k++) MoveToNextAttribute();
        }

        public virtual void Close() { }

        public void Dispose() { Dispose(true); }

        protected virtual void Dispose(bool disposing)
        {
            if (disposing && ReadState != ReadState.Closed) Close();
        }

        // ── Contenu ──

        private static bool EstContenu(XmlNodeType t)
        {
            return t == XmlNodeType.Element || t == XmlNodeType.Text || t == XmlNodeType.CDATA
                || t == XmlNodeType.EndElement || t == XmlNodeType.EntityReference || t == XmlNodeType.EndEntity;
        }

        private static bool EstTexte(XmlNodeType t)
        {
            return t == XmlNodeType.Text || t == XmlNodeType.CDATA || t == XmlNodeType.Whitespace || t == XmlNodeType.SignificantWhitespace;
        }

        public virtual XmlNodeType MoveToContent()
        {
            do
            {
                XmlNodeType t = NodeType;
                if (t == XmlNodeType.Attribute) { MoveToElement(); return NodeType; }
                if (EstContenu(t)) return t;
            } while (Read());
            return NodeType;
        }

        public virtual bool IsStartElement() { return MoveToContent() == XmlNodeType.Element; }
        public virtual bool IsStartElement(string name) { return MoveToContent() == XmlNodeType.Element && Name == name; }
        public virtual bool IsStartElement(string localname, string ns) { return MoveToContent() == XmlNodeType.Element && LocalName == localname && NamespaceURI == ns; }

        private XmlException Erreur(string message)
        {
            IXmlLineInfo li = this as IXmlLineInfo;
            if (li != null && li.HasLineInfo()) return new XmlException(message, null, li.LineNumber, li.LinePosition);
            return new XmlException(message);
        }

        private void ExigerElement()
        {
            if (MoveToContent() != XmlNodeType.Element)
                throw Erreur(string.Concat("'", NodeType.ToString(), "' is an invalid XmlNodeType."));
        }

        private void ExigerNom(string name)
        {
            if (Name != name) throw Erreur(string.Concat("Element '", name, "' was not found."));
        }

        private void ExigerNom(string localname, string ns)
        {
            if (LocalName != localname || NamespaceURI != ns)
                throw Erreur(string.Concat("Element '", localname, "' with namespace name '", ns, "' was not found."));
        }

        public virtual void ReadStartElement() { ExigerElement(); Read(); }
        public virtual void ReadStartElement(string name) { ExigerElement(); ExigerNom(name); Read(); }
        public virtual void ReadStartElement(string localname, string ns) { ExigerElement(); ExigerNom(localname, ns); Read(); }

        public virtual void ReadEndElement()
        {
            if (MoveToContent() != XmlNodeType.EndElement)
                throw Erreur(string.Concat("'", NodeType.ToString(), "' is an invalid XmlNodeType."));
            Read();
        }

        public virtual string ReadString()
        {
            if (ReadState != ReadState.Interactive) return string.Empty;
            MoveToElement();
            if (NodeType == XmlNodeType.Element)
            {
                if (IsEmptyElement) return string.Empty;
                if (!Read()) throw Erreur("Unexpected end of file.");
                if (NodeType == XmlNodeType.EndElement) return string.Empty;
            }
            StringBuilder sb = null;
            string un = string.Empty;
            while (EstTexte(NodeType))
            {
                if (sb == null && un.Length == 0) un = Value;
                else
                {
                    if (sb == null) { sb = new StringBuilder(un); }
                    sb.Append(Value);
                }
                if (!Read()) break;
            }
            return sb == null ? un : sb.ToString();
        }

        public virtual string ReadElementString()
        {
            ExigerElement();
            return LireElementTexte();
        }

        public virtual string ReadElementString(string name)
        {
            ExigerElement();
            ExigerNom(name);
            return LireElementTexte();
        }

        public virtual string ReadElementString(string localname, string ns)
        {
            ExigerElement();
            ExigerNom(localname, ns);
            return LireElementTexte();
        }

        private string LireElementTexte()
        {
            string r = string.Empty;
            if (!IsEmptyElement)
            {
                Read();
                r = ReadString();
                if (NodeType != XmlNodeType.EndElement)
                    throw Erreur(string.Concat("'", NodeType.ToString(), "' is an invalid XmlNodeType."));
            }
            Read();
            return r;
        }

        public virtual string ReadContentAsString()
        {
            if (NodeType == XmlNodeType.Attribute) return Value;
            StringBuilder sb = new StringBuilder();
            while (true)
            {
                XmlNodeType t = NodeType;
                if (EstTexte(t)) sb.Append(Value);
                else if (t != XmlNodeType.Comment && t != XmlNodeType.ProcessingInstruction) break;
                if (!Read()) break;
            }
            return sb.ToString();
        }

        public virtual object ReadContentAsObject() { return ReadContentAsString(); }
        public virtual bool ReadContentAsBoolean() { return XmlConvert.ToBoolean(ReadContentAsString()); }
        public virtual int ReadContentAsInt() { return XmlConvert.ToInt32(ReadContentAsString()); }
        public virtual long ReadContentAsLong() { return XmlConvert.ToInt64(ReadContentAsString()); }
        public virtual double ReadContentAsDouble() { return XmlConvert.ToDouble(ReadContentAsString()); }
        public virtual float ReadContentAsFloat() { return XmlConvert.ToSingle(ReadContentAsString()); }
        public virtual decimal ReadContentAsDecimal() { return XmlConvert.ToDecimal(ReadContentAsString()); }
        public virtual DateTime ReadContentAsDateTime() { return XmlConvert.ToDateTime(ReadContentAsString(), XmlDateTimeSerializationMode.RoundtripKind); }
        public virtual DateTimeOffset ReadContentAsDateTimeOffset() { return XmlConvert.ToDateTimeOffset(ReadContentAsString()); }

        public virtual object ReadContentAs(Type returnType, IXmlNamespaceResolver namespaceResolver)
        {
            return Convertir(ReadContentAsString(), returnType);
        }

        internal static object Convertir(string s, Type t)
        {
            if (t == null) throw new ArgumentNullException("returnType");
            if (t == typeof(string) || t == typeof(object)) return s;
            if (t == typeof(bool)) return XmlConvert.ToBoolean(s);
            if (t == typeof(int)) return XmlConvert.ToInt32(s);
            if (t == typeof(long)) return XmlConvert.ToInt64(s);
            if (t == typeof(uint)) return XmlConvert.ToUInt32(s);
            if (t == typeof(ulong)) return XmlConvert.ToUInt64(s);
            if (t == typeof(short)) return XmlConvert.ToInt16(s);
            if (t == typeof(ushort)) return XmlConvert.ToUInt16(s);
            if (t == typeof(byte)) return XmlConvert.ToByte(s);
            if (t == typeof(sbyte)) return XmlConvert.ToSByte(s);
            if (t == typeof(double)) return XmlConvert.ToDouble(s);
            if (t == typeof(float)) return XmlConvert.ToSingle(s);
            if (t == typeof(decimal)) return XmlConvert.ToDecimal(s);
            if (t == typeof(DateTime)) return XmlConvert.ToDateTime(s, XmlDateTimeSerializationMode.RoundtripKind);
            if (t == typeof(TimeSpan)) return XmlConvert.ToTimeSpan(s);
            if (t == typeof(Guid)) return XmlConvert.ToGuid(s);
            if (t == typeof(char)) return XmlConvert.ToChar(s);
            if (t == typeof(byte[])) return Convert.FromBase64String(s);
            if (t.IsEnum) return Enum.Parse(t, s);
            throw new InvalidCastException(string.Concat("Content cannot be converted to the type ", t.FullName, "."));
        }

        public virtual string ReadElementContentAsString()
        {
            ExigerElement();
            return LireContenuElement();
        }

        public virtual string ReadElementContentAsString(string localName, string namespaceURI)
        {
            ExigerElement();
            ExigerNom(localName, namespaceURI);
            return LireContenuElement();
        }

        private string LireContenuElement()
        {
            if (IsEmptyElement) { Read(); return string.Empty; }
            Read();
            string s = ReadContentAsString();
            if (NodeType != XmlNodeType.EndElement)
                throw Erreur(string.Concat("'", NodeType.ToString(), "' is an invalid XmlNodeType."));
            Read();
            return s;
        }

        public virtual object ReadElementContentAsObject() { return ReadElementContentAsString(); }
        public virtual bool ReadElementContentAsBoolean() { return XmlConvert.ToBoolean(ReadElementContentAsString()); }
        public virtual int ReadElementContentAsInt() { return XmlConvert.ToInt32(ReadElementContentAsString()); }
        public virtual long ReadElementContentAsLong() { return XmlConvert.ToInt64(ReadElementContentAsString()); }
        public virtual double ReadElementContentAsDouble() { return XmlConvert.ToDouble(ReadElementContentAsString()); }
        public virtual float ReadElementContentAsFloat() { return XmlConvert.ToSingle(ReadElementContentAsString()); }
        public virtual decimal ReadElementContentAsDecimal() { return XmlConvert.ToDecimal(ReadElementContentAsString()); }
        public virtual DateTime ReadElementContentAsDateTime() { return XmlConvert.ToDateTime(ReadElementContentAsString(), XmlDateTimeSerializationMode.RoundtripKind); }

        public virtual bool ReadElementContentAsBoolean(string localName, string namespaceURI) { return XmlConvert.ToBoolean(ReadElementContentAsString(localName, namespaceURI)); }
        public virtual int ReadElementContentAsInt(string localName, string namespaceURI) { return XmlConvert.ToInt32(ReadElementContentAsString(localName, namespaceURI)); }
        public virtual long ReadElementContentAsLong(string localName, string namespaceURI) { return XmlConvert.ToInt64(ReadElementContentAsString(localName, namespaceURI)); }
        public virtual double ReadElementContentAsDouble(string localName, string namespaceURI) { return XmlConvert.ToDouble(ReadElementContentAsString(localName, namespaceURI)); }

        public virtual object ReadElementContentAs(Type returnType, IXmlNamespaceResolver namespaceResolver)
        {
            return Convertir(ReadElementContentAsString(), returnType);
        }

        // ── Base64 par morceaux ──

        private byte[] _b64;
        private int _b64Pos;
        private bool _b64Element;

        public virtual int ReadContentAsBase64(byte[] buffer, int index, int count)
        {
            if (_b64 == null)
            {
                _b64 = Convert.FromBase64String(ReadContentAsString());
                _b64Pos = 0;
                _b64Element = false;
            }
            return DonnerBase64(buffer, index, count);
        }

        public virtual int ReadElementContentAsBase64(byte[] buffer, int index, int count)
        {
            if (_b64 == null)
            {
                ExigerElement();
                if (IsEmptyElement) { Read(); return 0; }
                Read();
                _b64 = Convert.FromBase64String(ReadContentAsString());
                _b64Pos = 0;
                _b64Element = true;
            }
            return DonnerBase64(buffer, index, count);
        }

        private int DonnerBase64(byte[] buffer, int index, int count)
        {
            if (buffer == null) throw new ArgumentNullException("buffer");
            int n = Math.Min(count, _b64.Length - _b64Pos);
            Array.Copy(_b64, _b64Pos, buffer, index, n);
            _b64Pos += n;
            if (n == 0)
            {
                if (_b64Element && NodeType == XmlNodeType.EndElement) Read();
                _b64 = null;
            }
            return n;
        }

        public virtual int ReadContentAsBinHex(byte[] buffer, int index, int count)
        {
            throw new NotSupportedException("BinHex content is not supported.");
        }

        public virtual int ReadElementContentAsBinHex(byte[] buffer, int index, int count)
        {
            throw new NotSupportedException("BinHex content is not supported.");
        }

        public virtual int ReadValueChunk(char[] buffer, int index, int count)
        {
            throw new NotSupportedException("ReadValueChunk is not supported on this reader.");
        }

        // ── Parcours ──

        public virtual void Skip()
        {
            if (ReadState != ReadState.Interactive) return;
            MoveToElement();
            if (NodeType == XmlNodeType.Element && !IsEmptyElement)
            {
                int d = Depth;
                while (Read() && !(NodeType == XmlNodeType.EndElement && Depth == d)) { }
            }
            Read();
        }

        public virtual bool ReadToFollowing(string name)
        {
            while (Read())
                if (NodeType == XmlNodeType.Element && Name == name) return true;
            return false;
        }

        public virtual bool ReadToFollowing(string localName, string namespaceURI)
        {
            while (Read())
                if (NodeType == XmlNodeType.Element && LocalName == localName && NamespaceURI == namespaceURI) return true;
            return false;
        }

        public virtual bool ReadToDescendant(string name)
        {
            if (ReadState == ReadState.Initial) { MoveToContent(); if (NodeType == XmlNodeType.Element && Name == name) return true; }
            MoveToElement();
            if (NodeType != XmlNodeType.Element || IsEmptyElement) return false;
            int d = Depth;
            while (Read() && Depth > d)
                if (NodeType == XmlNodeType.Element && Name == name) return true;
            return false;
        }

        public virtual bool ReadToDescendant(string localName, string namespaceURI)
        {
            MoveToElement();
            if (NodeType != XmlNodeType.Element || IsEmptyElement) return false;
            int d = Depth;
            while (Read() && Depth > d)
                if (NodeType == XmlNodeType.Element && LocalName == localName && NamespaceURI == namespaceURI) return true;
            return false;
        }

        public virtual bool ReadToNextSibling(string name)
        {
            MoveToElement();
            int d = Depth;
            while (true)
            {
                if (NodeType == XmlNodeType.Element && !IsEmptyElement) Skip();
                else if (!Read()) return false;
                if (EOF || Depth < d) return false;
                if (Depth == d && NodeType == XmlNodeType.Element && Name == name) return true;
            }
        }

        public virtual bool ReadToNextSibling(string localName, string namespaceURI)
        {
            MoveToElement();
            int d = Depth;
            while (true)
            {
                if (NodeType == XmlNodeType.Element && !IsEmptyElement) Skip();
                else if (!Read()) return false;
                if (EOF || Depth < d) return false;
                if (Depth == d && NodeType == XmlNodeType.Element && LocalName == localName && NamespaceURI == namespaceURI) return true;
            }
        }

        public virtual string ReadInnerXml()
        {
            if (ReadState != ReadState.Interactive) return string.Empty;
            if (NodeType == XmlNodeType.Attribute) return Value;
            if (NodeType != XmlNodeType.Element) { Read(); return string.Empty; }
            if (IsEmptyElement) { Read(); return string.Empty; }
            int d = Depth;
            StringWriter sw = new StringWriter(CultureInfo.InvariantCulture);
            XmlWriter w = XmlWriter.CreerFragment(sw);
            Read();
            while (!EOF && !(NodeType == XmlNodeType.EndElement && Depth == d))
                w.WriteNode(this, false);
            w.Flush();
            Read();
            return sw.ToString();
        }

        public virtual string ReadOuterXml()
        {
            if (ReadState != ReadState.Interactive) return string.Empty;
            if (NodeType == XmlNodeType.Attribute)
            {
                string a = string.Concat(Name, "=\"", EcrivainXml.EchapperAttribut(Value), "\"");
                return a;
            }
            StringWriter sw = new StringWriter(CultureInfo.InvariantCulture);
            XmlWriter w = XmlWriter.CreerFragment(sw);
            w.WriteNode(this, false);
            w.Flush();
            return sw.ToString();
        }

        public virtual XmlReader ReadSubtree()
        {
            if (NodeType != XmlNodeType.Element)
                throw new InvalidOperationException("ReadSubtree() can be called only if the reader is on an element node.");
            // Le sous-lecteur lit une copie du sous-arbre ; le lecteur parent
            // passe tout de suite après l'élément.
            XmlReaderSettings s = Settings != null ? Settings.Clone() : new XmlReaderSettings();
            s.ConformanceLevel = ConformanceLevel.Fragment;
            return XmlReader.Create(new StringReader(ReadOuterXml()), s);
        }

        public static bool IsName(string str)
        {
            if (string.IsNullOrEmpty(str) || !XmlConvert.EstDebutNom(str[0])) return false;
            for (int i = 1; i < str.Length; i++)
                if (!XmlConvert.EstCarNom(str[i])) return false;
            return true;
        }

        public static bool IsNameToken(string str)
        {
            if (string.IsNullOrEmpty(str)) return false;
            for (int i = 0; i < str.Length; i++)
                if (!XmlConvert.EstCarNom(str[i])) return false;
            return true;
        }

        // ── Création ──

        public static XmlReader Create(string inputUri) { return Create(inputUri, null); }

        public static XmlReader Create(string inputUri, XmlReaderSettings settings)
        {
            if (inputUri == null) throw new ArgumentNullException("inputUri");
            string chemin = inputUri;
            if (chemin.StartsWith("file:", StringComparison.OrdinalIgnoreCase)) chemin = new Uri(chemin).LocalPath;
            XmlReaderSettings s = settings != null ? settings.Clone() : new XmlReaderSettings();
            s.CloseInput = true;
            return new LecteurXml(File.OpenRead(chemin), s, inputUri);
        }

        public static XmlReader Create(string inputUri, XmlReaderSettings settings, XmlParserContext inputContext) { return Create(inputUri, settings); }

        public static XmlReader Create(Stream input) { return Create(input, null, (string)null); }
        public static XmlReader Create(Stream input, XmlReaderSettings settings) { return Create(input, settings, (string)null); }

        public static XmlReader Create(Stream input, XmlReaderSettings settings, string baseUri)
        {
            if (input == null) throw new ArgumentNullException("input");
            return new LecteurXml(input, settings ?? new XmlReaderSettings(), baseUri);
        }

        public static XmlReader Create(Stream input, XmlReaderSettings settings, XmlParserContext inputContext) { return Create(input, settings, (string)null); }

        public static XmlReader Create(TextReader input) { return Create(input, null, (string)null); }
        public static XmlReader Create(TextReader input, XmlReaderSettings settings) { return Create(input, settings, (string)null); }

        public static XmlReader Create(TextReader input, XmlReaderSettings settings, string baseUri)
        {
            if (input == null) throw new ArgumentNullException("input");
            return new LecteurXml(input, settings ?? new XmlReaderSettings(), baseUri);
        }

        public static XmlReader Create(TextReader input, XmlReaderSettings settings, XmlParserContext inputContext) { return Create(input, settings, (string)null); }

        public static XmlReader Create(XmlReader reader, XmlReaderSettings settings)
        {
            if (reader == null) throw new ArgumentNullException("reader");
            return reader;
        }
    }

    // ── Analyseur ──

    public class XmlTextReader : XmlReader, IXmlLineInfo, IXmlNamespaceResolver
    {
        private sealed class Attr
        {
            public string Nom, Prefixe, Local, Uri, Valeur;
        }

        private string _t = string.Empty;
        private int _p;
        private bool _charge;
        private Stream _flux;
        private TextReader _lecteur;
        private bool _fermerEntree;
        private string _baseUri = string.Empty;
        private XmlNameTable _noms = new NameTable();
        private XmlNamespaceManager _ns;
        private ReadState _etat = ReadState.Initial;
        private XmlReaderSettings _reglages;

        private XmlNodeType _type = XmlNodeType.None;
        private string _nom = string.Empty, _prefixe = string.Empty, _local = string.Empty, _uri = string.Empty, _valeur = string.Empty;
        private bool _vide;
        private int _profondeur;
        private int _debut;
        private readonly List<Attr> _attrs = new List<Attr>();
        private int _attrCourant = -1;
        private bool _dansValeur;
        private readonly Stack<string> _ouverts = new Stack<string>();
        private readonly Stack<bool> _preserver = new Stack<bool>();
        private bool _depiler;
        private bool _racineVue;

        public XmlTextReader(string url) : this(OuvrirFichier(url))
        {
            _baseUri = url;
            _fermerEntree = true;
        }

        public XmlTextReader(Stream input) : this()
        {
            if (input == null) throw new ArgumentNullException("input");
            _flux = input;
        }

        public XmlTextReader(TextReader input) : this()
        {
            if (input == null) throw new ArgumentNullException("input");
            _lecteur = input;
        }

        public XmlTextReader(string url, Stream input) : this(input) { _baseUri = url ?? string.Empty; }
        public XmlTextReader(string url, TextReader input) : this(input) { _baseUri = url ?? string.Empty; }
        public XmlTextReader(Stream xmlFragment, XmlNodeType fragType, XmlParserContext context) : this(xmlFragment) { }
        public XmlTextReader(string xmlFragment, XmlNodeType fragType, XmlParserContext context) : this(new StringReader(xmlFragment)) { }

        protected XmlTextReader()
        {
            _ns = new XmlNamespaceManager(_noms);
            WhitespaceHandling = WhitespaceHandling.All;
            DtdProcessing = DtdProcessing.Parse;
            Namespaces = true;
        }

        protected XmlTextReader(XmlNameTable nt) : this()
        {
            if (nt != null) { _noms = nt; _ns = new XmlNamespaceManager(nt); }
        }

        private static Stream OuvrirFichier(string url)
        {
            if (url == null) throw new ArgumentNullException("url");
            string chemin = url.StartsWith("file:", StringComparison.OrdinalIgnoreCase) ? new Uri(url).LocalPath : url;
            return File.OpenRead(chemin);
        }

        internal void Regler(XmlReaderSettings s, bool fermer)
        {
            _reglages = s;
            if (s.NameTable != null) { _noms = s.NameTable; _ns = new XmlNamespaceManager(_noms); }
            WhitespaceHandling = s.IgnoreWhitespace ? WhitespaceHandling.None : WhitespaceHandling.All;
            DtdProcessing = s.DtdProcessing;
            _fermerEntree = fermer;
        }

        internal void FixerBase(string b) { _baseUri = b ?? string.Empty; }

        // Portée héritée d'un nœud du DOM (InnerXml d'un élément).
        internal void DeclarerPortee(string prefixe, string uri) { _ns.AddNamespaceInterne(prefixe, uri); }

        public WhitespaceHandling WhitespaceHandling { get; set; }
        public DtdProcessing DtdProcessing { get; set; }
        public bool Namespaces { get; set; }
        public bool Normalization { get; set; }
        public EntityHandling EntityHandling { get; set; }
        public XmlResolver XmlResolver { set { } }
        public Encoding Encoding { get; private set; }

        [Obsolete("Use DtdProcessing property instead.")]
        public bool ProhibitDtd
        {
            get { return DtdProcessing == DtdProcessing.Prohibit; }
            set { DtdProcessing = value ? DtdProcessing.Prohibit : DtdProcessing.Parse; }
        }

        public override XmlReaderSettings Settings { get { return _reglages; } }

        // ── Chargement ──

        private void Charger()
        {
            if (_charge) return;
            _charge = true;
            if (_lecteur != null)
            {
                _t = _lecteur.ReadToEnd();
            }
            else if (_flux != null)
            {
                MemoryStream ms = new MemoryStream();
                byte[] tampon = new byte[16384];
                int n;
                while ((n = _flux.Read(tampon, 0, tampon.Length)) > 0) ms.Write(tampon, 0, n);
                _t = Decoder(ms.ToArray());
            }
            if (_t.Length > 0 && _t[0] == (char)0xFEFF) _t = _t.Substring(1);
            // XML 1.0 §2.11 : CR LF et CR seul deviennent LF.
            if (_t.IndexOf('\r') >= 0) _t = _t.Replace("\r\n", "\n").Replace('\r', '\n');
        }

        private string Decoder(byte[] b)
        {
            Encoding e = null;
            int saut = 0;
            if (b.Length >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF) { e = new UTF8Encoding(false); saut = 3; }
            else if (b.Length >= 2 && b[0] == 0xFF && b[1] == 0xFE) { e = new UnicodeEncoding(false, false); saut = 2; }
            else if (b.Length >= 2 && b[0] == 0xFE && b[1] == 0xFF) { e = new UnicodeEncoding(true, false); saut = 2; }
            else if (b.Length >= 4 && b[0] == '<' && b[1] == 0 && b[2] == '?' && b[3] == 0) e = new UnicodeEncoding(false, false);
            else if (b.Length >= 4 && b[0] == 0 && b[1] == '<' && b[2] == 0 && b[3] == '?') e = new UnicodeEncoding(true, false);
            else
            {
                // Déclaration « encoding="…" » lue en ASCII.
                int fin = Math.Min(b.Length, 200);
                StringBuilder sb = new StringBuilder();
                for (int i = 0; i < fin; i++) sb.Append((char)b[i]);
                string tete = sb.ToString();
                int q = tete.IndexOf("?>", StringComparison.Ordinal);
                int k = tete.IndexOf("encoding", StringComparison.Ordinal);
                if (tete.StartsWith("<?xml", StringComparison.Ordinal) && k > 0 && (q < 0 || k < q))
                {
                    int g = k + 8;
                    while (g < tete.Length && (tete[g] == ' ' || tete[g] == '=')) g++;
                    if (g < tete.Length && (tete[g] == '"' || tete[g] == '\''))
                    {
                        int f = tete.IndexOf(tete[g], g + 1);
                        if (f > g)
                        {
                            try { e = Encoding.GetEncoding(tete.Substring(g + 1, f - g - 1)); }
                            catch (Exception) { e = null; }
                        }
                    }
                }
                if (e == null) e = new UTF8Encoding(false);
            }
            Encoding = e;
            return e.GetString(b, saut, b.Length - saut);
        }

        // ── État ──

        public override XmlNodeType NodeType
        {
            get
            {
                if (_dansValeur) return XmlNodeType.Text;
                return _attrCourant >= 0 ? XmlNodeType.Attribute : _type;
            }
        }

        public override string Name
        {
            get
            {
                if (_dansValeur) return string.Empty;
                return _attrCourant >= 0 ? _attrs[_attrCourant].Nom : _nom;
            }
        }

        public override string LocalName
        {
            get
            {
                if (_dansValeur) return string.Empty;
                return _attrCourant >= 0 ? _attrs[_attrCourant].Local : _local;
            }
        }

        public override string Prefix
        {
            get
            {
                if (_dansValeur) return string.Empty;
                return _attrCourant >= 0 ? _attrs[_attrCourant].Prefixe : _prefixe;
            }
        }

        public override string NamespaceURI
        {
            get
            {
                if (_dansValeur) return string.Empty;
                return _attrCourant >= 0 ? _attrs[_attrCourant].Uri : _uri;
            }
        }

        public override string Value { get { return _attrCourant >= 0 ? _attrs[_attrCourant].Valeur : _valeur; } }

        public override int Depth
        {
            get
            {
                if (_attrCourant >= 0) return _profondeur + (_dansValeur ? 2 : 1);
                return _profondeur;
            }
        }

        public override bool IsEmptyElement { get { return _attrCourant < 0 && _type == XmlNodeType.Element && _vide; } }
        public override int AttributeCount { get { return _type == XmlNodeType.Element || _type == XmlNodeType.XmlDeclaration ? _attrs.Count : 0; } }
        public override string BaseURI { get { return _baseUri; } }
        public override bool EOF { get { return _etat == ReadState.EndOfFile; } }
        public override ReadState ReadState { get { return _etat; } }
        public override XmlNameTable NameTable { get { return _noms; } }

        public override XmlSpace XmlSpace
        {
            get { return _preserver.Count > 0 && _preserver.Peek() ? XmlSpace.Preserve : XmlSpace.None; }
        }

        public override string GetAttribute(int i)
        {
            if (i < 0 || i >= AttributeCount) throw new ArgumentOutOfRangeException("i");
            return _attrs[i].Valeur;
        }

        public override string GetAttribute(string name)
        {
            int i = Chercher(name);
            return i >= 0 ? _attrs[i].Valeur : null;
        }

        public override string GetAttribute(string localName, string namespaceURI)
        {
            int i = Chercher(localName, namespaceURI);
            return i >= 0 ? _attrs[i].Valeur : null;
        }

        private int Chercher(string nom)
        {
            int n = AttributeCount;
            for (int i = 0; i < n; i++)
                if (_attrs[i].Nom == nom) return i;
            return -1;
        }

        private int Chercher(string local, string uri)
        {
            int n = AttributeCount;
            if (uri == null) uri = string.Empty;
            for (int i = 0; i < n; i++)
                if (_attrs[i].Local == local && _attrs[i].Uri == uri) return i;
            return -1;
        }

        public override bool MoveToAttribute(string name)
        {
            int i = Chercher(name);
            if (i < 0) return false;
            _attrCourant = i;
            _dansValeur = false;
            return true;
        }

        public override bool MoveToAttribute(string name, string ns)
        {
            int i = Chercher(name, ns);
            if (i < 0) return false;
            _attrCourant = i;
            _dansValeur = false;
            return true;
        }

        public override void MoveToAttribute(int i)
        {
            if (i < 0 || i >= AttributeCount) throw new ArgumentOutOfRangeException("i");
            _attrCourant = i;
            _dansValeur = false;
        }

        public override bool MoveToElement()
        {
            if (_attrCourant < 0) return false;
            _attrCourant = -1;
            _dansValeur = false;
            return true;
        }

        public override bool MoveToFirstAttribute()
        {
            if (AttributeCount == 0) return false;
            _attrCourant = 0;
            _dansValeur = false;
            return true;
        }

        public override bool MoveToNextAttribute()
        {
            if (_attrCourant + 1 >= AttributeCount) return false;
            _attrCourant++;
            _dansValeur = false;
            return true;
        }

        public override bool ReadAttributeValue()
        {
            if (_attrCourant < 0 || _dansValeur) return false;
            _dansValeur = true;
            return true;
        }

        public override void ResolveEntity()
        {
            throw new InvalidOperationException("The text reader cannot resolve entities.");
        }

        public override string LookupNamespace(string prefix) { return _ns.LookupNamespace(prefix ?? string.Empty); }

        IDictionary<string, string> IXmlNamespaceResolver.GetNamespacesInScope(XmlNamespaceScope scope) { return _ns.GetNamespacesInScope(scope); }
        string IXmlNamespaceResolver.LookupPrefix(string namespaceName) { return _ns.LookupPrefix(namespaceName); }

        public IDictionary<string, string> GetNamespacesInScope(XmlNamespaceScope scope) { return _ns.GetNamespacesInScope(scope); }

        public bool HasLineInfo() { return true; }

        public int LineNumber
        {
            get
            {
                int n = 1;
                int fin = Math.Min(_debut, _t.Length);
                for (int i = 0; i < fin; i++) if (_t[i] == '\n') n++;
                return n;
            }
        }

        public int LinePosition
        {
            get
            {
                int fin = Math.Min(_debut, _t.Length);
                int i = fin - 1;
                while (i >= 0 && _t[i] != '\n') i--;
                return fin - i;
            }
        }

        public override void Close()
        {
            if (_etat == ReadState.Closed) return;
            _etat = ReadState.Closed;
            _type = XmlNodeType.None;
            if (_fermerEntree)
            {
                if (_flux != null) _flux.Close();
                if (_lecteur != null) _lecteur.Close();
            }
        }

        public void ResetState() { throw new InvalidOperationException("Cannot call ResetState when parsing an XML fragment."); }

        public string ReadString(bool unused) { return ReadString(); }

        // ── Analyse ──

        private XmlException Faute(string message)
        {
            _debut = _p;
            _etat = ReadState.Error;
            return new XmlException(message, null, LineNumber, LinePosition);
        }

        private void Noeud(XmlNodeType type, string nom, string valeur)
        {
            _type = type;
            _nom = nom;
            _local = nom;
            _prefixe = string.Empty;
            _uri = string.Empty;
            _valeur = valeur;
            _vide = false;
            _attrs.Clear();
        }

        public override bool Read()
        {
            if (_etat == ReadState.Closed || _etat == ReadState.EndOfFile || _etat == ReadState.Error) return false;
            Charger();
            _etat = ReadState.Interactive;
            _attrCourant = -1;
            _dansValeur = false;
            if (_depiler)
            {
                _ns.PopScope();
                if (_preserver.Count > 0) _preserver.Pop();
                _depiler = false;
            }
            while (true)
            {
                _debut = _p;
                _profondeur = _ouverts.Count;
                if (_p >= _t.Length)
                {
                    if (_ouverts.Count > 0) throw Faute(string.Concat("Unexpected end of file has occurred. The following elements are not closed: ", _ouverts.Peek(), "."));
                    if (!_racineVue && (_reglages == null || _reglages.ConformanceLevel == ConformanceLevel.Document))
                        throw Faute("Root element is missing.");
                    Noeud(XmlNodeType.None, string.Empty, string.Empty);
                    _etat = ReadState.EndOfFile;
                    return false;
                }
                if (_t[_p] != '<')
                {
                    if (LireTexte()) return true;
                    continue;
                }
                if (Commence("<?"))
                {
                    if (LireInstruction()) return true;
                    continue;
                }
                if (Commence("<!--"))
                {
                    int fin = _t.IndexOf("-->", _p + 4, StringComparison.Ordinal);
                    if (fin < 0) throw Faute("Unexpected end of file while parsing Comment has occurred.");
                    string c = _t.Substring(_p + 4, fin - _p - 4);
                    _p = fin + 3;
                    if (_reglages != null && _reglages.IgnoreComments) continue;
                    Noeud(XmlNodeType.Comment, string.Empty, c);
                    return true;
                }
                if (Commence("<![CDATA["))
                {
                    if (_ouverts.Count == 0) throw Faute("Data at the root level is invalid.");
                    int fin = _t.IndexOf("]]>", _p + 9, StringComparison.Ordinal);
                    if (fin < 0) throw Faute("Unexpected end of file while parsing CDATA has occurred.");
                    string c = _t.Substring(_p + 9, fin - _p - 9);
                    _p = fin + 3;
                    Noeud(XmlNodeType.CDATA, string.Empty, c);
                    return true;
                }
                if (Commence("<!DOCTYPE"))
                {
                    if (LireDoctype()) return true;
                    continue;
                }
                if (Commence("</"))
                {
                    LireFin();
                    return true;
                }
                LireDebut();
                return true;
            }
        }

        private bool Commence(string s)
        {
            return string.CompareOrdinal(_t, _p, s, 0, s.Length) == 0;
        }

        private static bool Blanc(char c) { return c == ' ' || c == '\t' || c == '\n' || c == '\r'; }

        private void SauterBlancs()
        {
            while (_p < _t.Length && Blanc(_t[_p])) _p++;
        }

        private string LireNom()
        {
            int d = _p;
            if (_p >= _t.Length || !XmlConvert.EstDebutNom(_t[_p]))
                throw Faute(_p < _t.Length ? string.Concat("Name cannot begin with the '", _t[_p].ToString(), "' character.") : "Unexpected end of file.");
            _p++;
            while (_p < _t.Length && XmlConvert.EstCarNom(_t[_p])) _p++;
            return _noms.Add(_t.Substring(d, _p - d));
        }

        private bool LireTexte()
        {
            int fin = _t.IndexOf('<', _p);
            if (fin < 0) fin = _t.Length;
            string brut = _t.Substring(_p, fin - _p);
            _p = fin;
            bool blanc = true;
            for (int i = 0; i < brut.Length; i++)
                if (!Blanc(brut[i])) { blanc = false; break; }
            if (blanc)
            {
                bool preserve = _preserver.Count > 0 && _preserver.Peek();
                if (WhitespaceHandling == WhitespaceHandling.None) return false;
                if (WhitespaceHandling == WhitespaceHandling.Significant && !preserve) return false;
                Noeud(preserve && _ouverts.Count > 0 ? XmlNodeType.SignificantWhitespace : XmlNodeType.Whitespace, string.Empty, brut);
                return true;
            }
            if (_ouverts.Count == 0 && (_reglages == null || _reglages.ConformanceLevel != ConformanceLevel.Fragment))
            {
                _p -= brut.Length;
                throw Faute("Data at the root level is invalid.");
            }
            Noeud(XmlNodeType.Text, string.Empty, Entites(brut, false));
            return true;
        }

        // Références de caractère et entités prédéfinies (XML 1.0 §4.1, §4.6).
        private string Entites(string s, bool attribut)
        {
            if (s.IndexOf('&') < 0 && !(attribut && (s.IndexOf('\n') >= 0 || s.IndexOf('\t') >= 0)))
                return s;
            StringBuilder sb = new StringBuilder(s.Length);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (attribut && (c == '\n' || c == '\t')) { sb.Append(' '); continue; }
                if (c != '&') { sb.Append(c); continue; }
                int f = s.IndexOf(';', i + 1);
                if (f < 0) throw Faute("An error occurred while parsing EntityName.");
                string nom = s.Substring(i + 1, f - i - 1);
                i = f;
                if (nom.Length > 1 && nom[0] == '#')
                {
                    int v;
                    bool ok = nom[1] == 'x'
                        ? int.TryParse(nom.Substring(2), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out v)
                        : int.TryParse(nom.Substring(1), NumberStyles.Integer, CultureInfo.InvariantCulture, out v);
                    if (!ok || v < 0 || v > 0x10FFFF) throw Faute(string.Concat("Invalid character reference '&", nom, ";'."));
                    sb.Append(char.ConvertFromUtf32(v));
                    continue;
                }
                switch (nom)
                {
                    case "lt": sb.Append('<'); break;
                    case "gt": sb.Append('>'); break;
                    case "amp": sb.Append('&'); break;
                    case "quot": sb.Append('"'); break;
                    case "apos": sb.Append('\''); break;
                    default: throw Faute(string.Concat("Reference to undeclared entity '", nom, "'."));
                }
            }
            return sb.ToString();
        }

        private bool LireInstruction()
        {
            _p += 2;
            string cible = LireNom();
            int fin = _t.IndexOf("?>", _p, StringComparison.Ordinal);
            if (fin < 0) throw Faute("Unexpected end of file while parsing PI has occurred.");
            string contenu = _t.Substring(_p, fin - _p).Trim(' ', '\t', '\n', '\r');
            _p = fin + 2;
            if (cible == "xml")
            {
                Noeud(XmlNodeType.XmlDeclaration, "xml", contenu);
                LirePseudoAttributs(contenu);
                return true;
            }
            if (_reglages != null && _reglages.IgnoreProcessingInstructions) return false;
            Noeud(XmlNodeType.ProcessingInstruction, cible, contenu);
            return true;
        }

        private void LirePseudoAttributs(string s)
        {
            int i = 0;
            while (i < s.Length)
            {
                while (i < s.Length && Blanc(s[i])) i++;
                int d = i;
                while (i < s.Length && s[i] != '=' && !Blanc(s[i])) i++;
                if (i == d) break;
                string nom = s.Substring(d, i - d);
                while (i < s.Length && (Blanc(s[i]) || s[i] == '=')) i++;
                if (i >= s.Length || (s[i] != '"' && s[i] != '\'')) break;
                int f = s.IndexOf(s[i], i + 1);
                if (f < 0) break;
                Attr a = new Attr();
                a.Nom = nom; a.Local = nom; a.Prefixe = string.Empty; a.Uri = string.Empty;
                a.Valeur = s.Substring(i + 1, f - i - 1);
                _attrs.Add(a);
                i = f + 1;
            }
        }

        private bool LireDoctype()
        {
            if (DtdProcessing == DtdProcessing.Prohibit)
                throw Faute("For security reasons DTD is prohibited in this XML document. To enable DTD processing set the DtdProcessing property on XmlReaderSettings to Parse and pass the settings into XmlReader.Create method.");
            _p += 9;
            SauterBlancs();
            string nom = LireNom();
            int d = _p;
            int niveau = 0;
            while (_p < _t.Length)
            {
                char c = _t[_p];
                if (c == '[') niveau++;
                else if (c == ']') niveau--;
                else if (c == '"' || c == '\'')
                {
                    int f = _t.IndexOf(c, _p + 1);
                    if (f < 0) break;
                    _p = f;
                }
                else if (c == '>' && niveau <= 0) break;
                _p++;
            }
            if (_p >= _t.Length) throw Faute("Unexpected end of file while parsing DOCTYPE has occurred.");
            string corps = _t.Substring(d, _p - d);
            _p++;
            if (DtdProcessing == DtdProcessing.Ignore) return false;
            int crochet = corps.IndexOf('[');
            Noeud(XmlNodeType.DocumentType, nom, crochet >= 0 ? corps.Substring(crochet + 1, Math.Max(0, corps.LastIndexOf(']') - crochet - 1)) : string.Empty);
            return true;
        }

        private void Decouper(string nom, out string prefixe, out string local)
        {
            int k = Namespaces ? nom.IndexOf(':') : -1;
            if (k > 0)
            {
                prefixe = _noms.Add(nom.Substring(0, k));
                local = _noms.Add(nom.Substring(k + 1));
            }
            else
            {
                prefixe = string.Empty;
                local = nom;
            }
        }

        private void LireDebut()
        {
            _p++;
            string nom = LireNom();
            if (_ouverts.Count == 0)
            {
                if (_racineVue && (_reglages == null || _reglages.ConformanceLevel == ConformanceLevel.Document))
                    throw Faute("There are multiple root elements.");
                _racineVue = true;
            }
            Noeud(XmlNodeType.Element, nom, string.Empty);
            while (true)
            {
                bool blanc = _p < _t.Length && Blanc(_t[_p]);
                SauterBlancs();
                if (_p >= _t.Length) throw Faute("Unexpected end of file while parsing Name has occurred.");
                char c = _t[_p];
                if (c == '>') { _p++; break; }
                if (c == '/')
                {
                    if (_p + 1 >= _t.Length || _t[_p + 1] != '>') throw Faute("Unexpected character '/'.");
                    _p += 2;
                    _vide = true;
                    break;
                }
                if (!blanc) throw Faute("Required white space was missing.");
                string an = LireNom();
                SauterBlancs();
                if (_p >= _t.Length || _t[_p] != '=') throw Faute(string.Concat("'", an, "' is missing its value."));
                _p++;
                SauterBlancs();
                if (_p >= _t.Length || (_t[_p] != '"' && _t[_p] != '\'')) throw Faute("'\"' or ''' expected.");
                char q = _t[_p];
                int f = _t.IndexOf(q, _p + 1);
                if (f < 0) throw Faute("Unexpected end of file while parsing attribute value.");
                string v = _t.Substring(_p + 1, f - _p - 1);
                if (v.IndexOf('<') >= 0) throw Faute("'<', hexadecimal value 0x3C, is an invalid attribute character.");
                _p = f + 1;
                for (int i = 0; i < _attrs.Count; i++)
                    if (_attrs[i].Nom == an) throw Faute(string.Concat("'", an, "' is a duplicate attribute name."));
                Attr a = new Attr();
                a.Nom = an;
                a.Valeur = Entites(v, true);
                _attrs.Add(a);
            }
            _ns.PushScope();
            bool preserve = _preserver.Count > 0 && _preserver.Peek();
            for (int i = 0; i < _attrs.Count; i++)
            {
                Attr a = _attrs[i];
                if (Namespaces && a.Nom == "xmlns") _ns.AddNamespaceInterne(string.Empty, a.Valeur);
                else if (Namespaces && a.Nom.StartsWith("xmlns:", StringComparison.Ordinal)) _ns.AddNamespaceInterne(_noms.Add(a.Nom.Substring(6)), a.Valeur);
                else if (a.Nom == "xml:space") preserve = a.Valeur == "preserve";
            }
            _preserver.Push(preserve);
            for (int i = 0; i < _attrs.Count; i++)
            {
                Attr a = _attrs[i];
                Decouper(a.Nom, out a.Prefixe, out a.Local);
                if (!Namespaces) a.Uri = string.Empty;
                else if (a.Nom == "xmlns" || a.Prefixe == "xmlns") a.Uri = XmlNamespaceManager.NsXmlns;
                else if (a.Prefixe.Length == 0) a.Uri = string.Empty;
                else
                {
                    a.Uri = _ns.LookupNamespace(a.Prefixe);
                    if (a.Uri == null) throw Faute(string.Concat("'", a.Prefixe, "' is an undeclared prefix."));
                }
            }
            Decouper(nom, out _prefixe, out _local);
            if (Namespaces)
            {
                _uri = _ns.LookupNamespace(_prefixe);
                if (_uri == null) throw Faute(string.Concat("'", _prefixe, "' is an undeclared prefix."));
            }
            if (_vide) _depiler = true;
            else _ouverts.Push(nom);
        }

        private void LireFin()
        {
            _p += 2;
            string nom = LireNom();
            SauterBlancs();
            if (_p >= _t.Length || _t[_p] != '>') throw Faute("'>' is expected.");
            _p++;
            if (_ouverts.Count == 0) throw Faute(string.Concat("Unexpected end tag '", nom, "'."));
            string attendu = _ouverts.Pop();
            if (attendu != nom)
                throw Faute(string.Concat("The '", attendu, "' start tag does not match the end tag of '", nom, "'."));
            Noeud(XmlNodeType.EndElement, nom, string.Empty);
            _profondeur = _ouverts.Count;
            Decouper(nom, out _prefixe, out _local);
            if (Namespaces) _uri = _ns.LookupNamespace(_prefixe) ?? string.Empty;
            _depiler = true;
        }
    }

    // Lecteur rendu par XmlReader.Create.
    internal sealed class LecteurXml : XmlTextReader
    {
        public LecteurXml(Stream flux, XmlReaderSettings s, string baseUri) : base(flux)
        {
            Regler(s, s.CloseInput);
            FixerBase(baseUri);
        }

        public LecteurXml(TextReader lecteur, XmlReaderSettings s, string baseUri) : base(lecteur)
        {
            Regler(s, s.CloseInput);
            FixerBase(baseUri);
        }
    }
}
