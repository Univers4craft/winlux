// System.Xml.XmlWriter et XmlTextWriter (lot 7 de #733).
//
// Sources : documentation publique de XmlWriter, XmlWriterSettings et
// XmlTextWriter (Microsoft Learn) pour le contrat, spécification XML 1.0
// du W3C pour l'échappement (§2.4 caractères de balisage, §3.3.3 valeurs
// d'attribut) et « Namespaces in XML 1.0 » pour les déclarations.
//
// La mise en retrait suit la règle publique : un élément dont le contenu
// mêle du texte n'est pas mis en retrait à l'intérieur.

using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Xml.XPath;

namespace System.Xml
{
    public abstract class XmlWriter : IDisposable
    {
        protected XmlWriter() { }

        public abstract WriteState WriteState { get; }
        public virtual XmlWriterSettings Settings { get { return null; } }
        public virtual XmlSpace XmlSpace { get { return XmlSpace.Default; } }
        public virtual string XmlLang { get { return null; } }

        public abstract void Flush();
        public abstract string LookupPrefix(string ns);
        public abstract void WriteBase64(byte[] buffer, int index, int count);
        public abstract void WriteCData(string text);
        public abstract void WriteCharEntity(char ch);
        public abstract void WriteChars(char[] buffer, int index, int count);
        public abstract void WriteComment(string text);
        public abstract void WriteDocType(string name, string pubid, string sysid, string subset);
        public abstract void WriteEndAttribute();
        public abstract void WriteEndDocument();
        public abstract void WriteEndElement();
        public abstract void WriteEntityRef(string name);
        public abstract void WriteFullEndElement();
        public abstract void WriteProcessingInstruction(string name, string text);
        public abstract void WriteRaw(char[] buffer, int index, int count);
        public abstract void WriteRaw(string data);
        public abstract void WriteStartAttribute(string prefix, string localName, string ns);
        public abstract void WriteStartDocument();
        public abstract void WriteStartDocument(bool standalone);
        public abstract void WriteStartElement(string prefix, string localName, string ns);
        public abstract void WriteString(string text);
        public abstract void WriteSurrogateCharEntity(char lowChar, char highChar);
        public abstract void WriteWhitespace(string ws);

        public virtual void Close() { }
        public void Dispose() { Dispose(true); }

        protected virtual void Dispose(bool disposing)
        {
            if (disposing && WriteState != WriteState.Closed) Close();
        }

        public void WriteStartElement(string localName) { WriteStartElement(null, localName, (string)null); }
        public void WriteStartElement(string localName, string ns) { WriteStartElement(null, localName, ns); }

        public void WriteStartAttribute(string localName) { WriteStartAttribute(null, localName, (string)null); }
        public void WriteStartAttribute(string localName, string ns) { WriteStartAttribute(null, localName, ns); }

        public void WriteAttributeString(string localName, string value)
        {
            WriteStartAttribute(null, localName, (string)null);
            WriteString(value);
            WriteEndAttribute();
        }

        public void WriteAttributeString(string localName, string ns, string value)
        {
            WriteStartAttribute(null, localName, ns);
            WriteString(value);
            WriteEndAttribute();
        }

        public void WriteAttributeString(string prefix, string localName, string ns, string value)
        {
            WriteStartAttribute(prefix, localName, ns);
            WriteString(value);
            WriteEndAttribute();
        }

        public void WriteElementString(string localName, string value) { WriteElementString(null, localName, null, value); }
        public void WriteElementString(string localName, string ns, string value) { WriteElementString(null, localName, ns, value); }

        public void WriteElementString(string prefix, string localName, string ns, string value)
        {
            WriteStartElement(prefix, localName, ns);
            if (value != null && value.Length != 0) WriteString(value);
            WriteEndElement();
        }

        public virtual void WriteValue(object value)
        {
            if (value == null) throw new ArgumentNullException("value");
            if (value is string) { WriteString((string)value); return; }
            if (value is bool) { WriteString(XmlConvert.ToString((bool)value)); return; }
            if (value is DateTime) { WriteValue((DateTime)value); return; }
            if (value is DateTimeOffset) { WriteString(XmlConvert.ToString((DateTimeOffset)value)); return; }
            if (value is double) { WriteString(XmlConvert.ToString((double)value)); return; }
            if (value is float) { WriteString(XmlConvert.ToString((float)value)); return; }
            if (value is decimal) { WriteString(XmlConvert.ToString((decimal)value)); return; }
            if (value is TimeSpan) { WriteString(XmlConvert.ToString((TimeSpan)value)); return; }
            if (value is byte[]) { byte[] b = (byte[])value; WriteBase64(b, 0, b.Length); return; }
            IFormattable f = value as IFormattable;
            WriteString(f != null ? f.ToString(null, CultureInfo.InvariantCulture) : value.ToString());
        }

        public virtual void WriteValue(string value) { if (value != null) WriteString(value); }
        public virtual void WriteValue(bool value) { WriteString(XmlConvert.ToString(value)); }
        public virtual void WriteValue(DateTime value) { WriteString(XmlConvert.ToString(value, XmlDateTimeSerializationMode.RoundtripKind)); }
        public virtual void WriteValue(DateTimeOffset value) { WriteString(XmlConvert.ToString(value)); }
        public virtual void WriteValue(double value) { WriteString(XmlConvert.ToString(value)); }
        public virtual void WriteValue(float value) { WriteString(XmlConvert.ToString(value)); }
        public virtual void WriteValue(decimal value) { WriteString(XmlConvert.ToString(value)); }
        public virtual void WriteValue(int value) { WriteString(XmlConvert.ToString(value)); }
        public virtual void WriteValue(long value) { WriteString(XmlConvert.ToString(value)); }

        public virtual void WriteBinHex(byte[] buffer, int index, int count)
        {
            if (buffer == null) throw new ArgumentNullException("buffer");
            StringBuilder sb = new StringBuilder(count * 2);
            for (int i = 0; i < count; i++) sb.Append(buffer[index + i].ToString("X2", CultureInfo.InvariantCulture));
            WriteString(sb.ToString());
        }

        public virtual void WriteName(string name) { WriteString(XmlConvert.VerifyName(name)); }
        public virtual void WriteNmToken(string name) { WriteString(XmlConvert.VerifyNMTOKEN(name)); }

        public virtual void WriteQualifiedName(string localName, string ns)
        {
            string p = string.IsNullOrEmpty(ns) ? null : LookupPrefix(ns);
            WriteString(string.IsNullOrEmpty(p) ? localName : string.Concat(p, ":", localName));
        }

        public virtual void WriteAttributes(XmlReader reader, bool defattr)
        {
            if (reader == null) throw new ArgumentNullException("reader");
            XmlNodeType t = reader.NodeType;
            if (t == XmlNodeType.Element || t == XmlNodeType.XmlDeclaration)
            {
                if (reader.MoveToFirstAttribute())
                {
                    WriteAttributes(reader, defattr);
                    reader.MoveToElement();
                }
                return;
            }
            if (t != XmlNodeType.Attribute)
                throw new XmlException("The current position on the Reader is neither an element nor an attribute.");
            do
            {
                if (!defattr && reader.IsDefault) continue;
                WriteStartAttribute(reader.Prefix, reader.LocalName, reader.NamespaceURI);
                WriteString(reader.Value);
                WriteEndAttribute();
            } while (reader.MoveToNextAttribute());
        }

        public virtual void WriteNode(XmlReader reader, bool defattr)
        {
            if (reader == null) throw new ArgumentNullException("reader");
            if (reader.ReadState == ReadState.Initial) reader.Read();
            int d = reader.NodeType == XmlNodeType.None ? -1 : reader.Depth;
            do
            {
                switch (reader.NodeType)
                {
                    case XmlNodeType.Element:
                        WriteStartElement(reader.Prefix, reader.LocalName, reader.NamespaceURI);
                        WriteAttributes(reader, defattr);
                        if (reader.IsEmptyElement) WriteEndElement();
                        break;
                    case XmlNodeType.Text: WriteString(reader.Value); break;
                    case XmlNodeType.Whitespace:
                    case XmlNodeType.SignificantWhitespace: WriteWhitespace(reader.Value); break;
                    case XmlNodeType.CDATA: WriteCData(reader.Value); break;
                    case XmlNodeType.EntityReference: WriteEntityRef(reader.Name); break;
                    case XmlNodeType.XmlDeclaration:
                    case XmlNodeType.ProcessingInstruction: WriteProcessingInstruction(reader.Name, reader.Value); break;
                    case XmlNodeType.DocumentType: WriteDocType(reader.Name, reader.GetAttribute("PUBLIC"), reader.GetAttribute("SYSTEM"), reader.Value); break;
                    case XmlNodeType.Comment: WriteComment(reader.Value); break;
                    case XmlNodeType.EndElement: WriteFullEndElement(); break;
                }
            } while (reader.Read() && (d < reader.Depth || (d == reader.Depth && reader.NodeType == XmlNodeType.EndElement)));
        }

        public virtual void WriteNode(XPathNavigator navigator, bool defattr)
        {
            if (navigator == null) throw new ArgumentNullException("navigator");
            WriteRaw(navigator.OuterXml);
        }

        // ── Création ──

        public static XmlWriter Create(Stream output) { return Create(output, null); }

        public static XmlWriter Create(Stream output, XmlWriterSettings settings)
        {
            if (output == null) throw new ArgumentNullException("output");
            XmlWriterSettings s = settings != null ? settings.Clone() : new XmlWriterSettings();
            StreamWriter sw = new StreamWriter(output, s.Encoding ?? new UTF8Encoding(true), 4096, !s.CloseOutput);
            return new EcrivainXml(sw, s, true);
        }

        public static XmlWriter Create(string outputFileName) { return Create(outputFileName, null); }

        public static XmlWriter Create(string outputFileName, XmlWriterSettings settings)
        {
            if (outputFileName == null) throw new ArgumentNullException("outputFileName");
            XmlWriterSettings s = settings != null ? settings.Clone() : new XmlWriterSettings();
            s.CloseOutput = true;
            return Create(new FileStream(outputFileName, FileMode.Create, FileAccess.Write, FileShare.Read), s);
        }

        public static XmlWriter Create(TextWriter output) { return Create(output, null); }

        public static XmlWriter Create(TextWriter output, XmlWriterSettings settings)
        {
            if (output == null) throw new ArgumentNullException("output");
            XmlWriterSettings s = settings != null ? settings.Clone() : new XmlWriterSettings();
            s.Encoding = output.Encoding;
            return new EcrivainXml(output, s, s.CloseOutput);
        }

        public static XmlWriter Create(StringBuilder output) { return Create(output, null); }

        public static XmlWriter Create(StringBuilder output, XmlWriterSettings settings)
        {
            if (output == null) throw new ArgumentNullException("output");
            return Create(new StringWriter(output, CultureInfo.InvariantCulture), settings);
        }

        public static XmlWriter Create(XmlWriter output) { return output; }
        public static XmlWriter Create(XmlWriter output, XmlWriterSettings settings) { return output; }

        internal static XmlWriter CreerFragment(TextWriter sortie)
        {
            XmlWriterSettings s = new XmlWriterSettings();
            s.ConformanceLevel = ConformanceLevel.Fragment;
            s.OmitXmlDeclaration = true;
            s.NewLineHandling = NewLineHandling.None;
            s.CheckCharacters = false;
            return new EcrivainXml(sortie, s, false);
        }
    }

    public class XmlTextWriter : XmlWriter
    {
        private sealed class Cadre
        {
            public string Nom;
            public bool Enfants;
            public bool Mixte;
            public int Decl;
        }

        private TextWriter _w;
        private Stream _base;
        private bool _fermerSortie;
        private WriteState _etat = WriteState.Start;
        private readonly List<Cadre> _pile = new List<Cadre>();
        private readonly List<KeyValuePair<string, string>> _ns = new List<KeyValuePair<string, string>>();
        private bool _baliseOuverte;
        private bool _dansAttribut;
        private string _declAttribut;
        private StringBuilder _valeurDecl;
        private bool _declarationEcrite;
        private bool _rienEcrit = true;
        private byte[] _b64Reste = new byte[0];
        private int _prefixesGeneres;

        // Réglages effectifs.
        internal bool _indenter;
        internal string _retrait = "  ";
        internal string _finLigne = "\r\n";
        internal NewLineHandling _lignes = NewLineHandling.Replace;
        internal bool _ligneParAttribut;
        internal bool _omettreDecl;
        internal bool _declAuto;
        internal bool _verifier;
        internal bool _fermerDocument = true;
        internal ConformanceLevel _niveau = ConformanceLevel.Document;
        internal Encoding _encodage;
        internal XmlWriterSettings _reglages;

        public XmlTextWriter(TextWriter w)
        {
            if (w == null) throw new ArgumentNullException("w");
            _w = w;
            _encodage = w.Encoding;
            Indentation = 2;
            IndentChar = ' ';
            QuoteChar = '"';
            Namespaces = true;
            _fermerSortie = true;
        }

        public XmlTextWriter(Stream w, Encoding encoding)
            : this(new StreamWriter(w, encoding ?? new UTF8Encoding(false)))
        {
            _base = w;
            _encodage = encoding;
        }

        public XmlTextWriter(string filename, Encoding encoding)
            : this(new FileStream(filename, FileMode.Create, FileAccess.Write, FileShare.Read), encoding)
        {
        }

        internal void FermerSortie(bool fermer) { _fermerSortie = fermer; }

        public Stream BaseStream { get { return _base; } }
        public Formatting Formatting { get { return _indenter ? Formatting.Indented : Formatting.None; } set { _indenter = value == Formatting.Indented; } }
        public int Indentation { get; set; }
        public char IndentChar { get; set; }
        public char QuoteChar { get; set; }
        public bool Namespaces { get; set; }

        public override WriteState WriteState { get { return _etat; } }
        public override XmlWriterSettings Settings { get { return _reglages; } }

        private string Retrait
        {
            get { return _reglages != null ? _retrait : new string(IndentChar, Indentation < 0 ? 0 : Indentation); }
        }

        // ── Sortie brute ──

        private void Ecrire(string s)
        {
            if (s.Length == 0) return;
            _w.Write(s);
            _rienEcrit = false;
        }

        private void Ecrire(char c)
        {
            _w.Write(c);
            _rienEcrit = false;
        }

        private void VerifierOuvert()
        {
            if (_etat == WriteState.Closed) throw new InvalidOperationException("The Writer is closed or in error state.");
        }

        private void ViderBase64()
        {
            if (_b64Reste.Length == 0) return;
            byte[] r = _b64Reste;
            _b64Reste = new byte[0];
            Ecrire(Convert.ToBase64String(r));
        }

        private void DeclarationAuto()
        {
            if (_declarationEcrite || !_declAuto || _omettreDecl || _niveau != ConformanceLevel.Document) return;
            EcrireDeclaration(null);
        }

        private void EcrireDeclaration(string standalone)
        {
            _declarationEcrite = true;
            if (_omettreDecl) return;
            Ecrire("<?xml version=\"1.0\"");
            if (_encodage != null)
            {
                Ecrire(" encoding=\"");
                Ecrire(_encodage.WebName);
                Ecrire("\"");
            }
            if (standalone != null)
            {
                Ecrire(" standalone=\"");
                Ecrire(standalone);
                Ecrire("\"");
            }
            Ecrire("?>");
        }

        private void FermerBalise()
        {
            ViderBase64();
            if (_dansAttribut) WriteEndAttribute();
            if (_baliseOuverte)
            {
                Ecrire('>');
                _baliseOuverte = false;
                _etat = WriteState.Content;
            }
        }

        private void NouvelleLigne(int profondeur)
        {
            Ecrire(_finLigne);
            string r = Retrait;
            for (int i = 0; i < profondeur; i++) Ecrire(r);
        }

        // Retrait avant un nœud de balisage (élément, commentaire, PI).
        private void RetraitAvantBalisage()
        {
            if (_pile.Count > 0)
            {
                Cadre c = _pile[_pile.Count - 1];
                c.Enfants = true;
                if (_indenter && !c.Mixte) NouvelleLigne(_pile.Count);
            }
            else if (_indenter && !_rienEcrit)
            {
                NouvelleLigne(0);
            }
        }

        private void MarquerTexte()
        {
            if (_pile.Count > 0) _pile[_pile.Count - 1].Mixte = true;
        }

        // ── Espaces de noms ──

        private string Chercher(string prefixe)
        {
            if (prefixe == "xml") return XmlNamespaceManager.NsXml;
            if (prefixe == "xmlns") return XmlNamespaceManager.NsXmlns;
            for (int i = _ns.Count - 1; i >= 0; i--)
                if (_ns[i].Key == prefixe) return _ns[i].Value;
            return prefixe.Length == 0 ? string.Empty : null;
        }

        public override string LookupPrefix(string ns)
        {
            if (ns == null) throw new ArgumentNullException("ns");
            if (ns == XmlNamespaceManager.NsXml) return "xml";
            if (ns == XmlNamespaceManager.NsXmlns) return "xmlns";
            for (int i = _ns.Count - 1; i >= 0; i--)
                if (_ns[i].Value == ns && Chercher(_ns[i].Key) == ns) return _ns[i].Key;
            return null;
        }

        private void Declarer(string prefixe, string uri)
        {
            _ns.Add(new KeyValuePair<string, string>(prefixe, uri));
            if (_pile.Count > 0) _pile[_pile.Count - 1].Decl++;
            Ecrire(prefixe.Length == 0 ? " xmlns=" : string.Concat(" xmlns:", prefixe, "="));
            Ecrire(QuoteChar);
            Ecrire(EchapperAttribut(uri, QuoteChar, _lignes));
            Ecrire(QuoteChar);
        }

        private bool DejaDeclareIci(string prefixe)
        {
            if (_pile.Count == 0) return false;
            int n = _pile[_pile.Count - 1].Decl;
            for (int i = _ns.Count - n; i < _ns.Count; i++)
                if (_ns[i].Key == prefixe) return true;
            return false;
        }

        // ── Document ──

        public override void WriteStartDocument() { DebutDocument(null); }
        public override void WriteStartDocument(bool standalone) { DebutDocument(standalone ? "yes" : "no"); }

        private void DebutDocument(string standalone)
        {
            VerifierOuvert();
            if (_etat != WriteState.Start) throw new InvalidOperationException("WriteStartDocument cannot be called on writers created with ConformanceLevel.Fragment.");
            _etat = WriteState.Prolog;
            if (!_declarationEcrite) EcrireDeclaration(standalone);
        }

        public override void WriteEndDocument()
        {
            VerifierOuvert();
            while (_pile.Count > 0) WriteEndElement();
            _etat = WriteState.Start;
        }

        // « ] », des blancs XML facultatifs puis « > » fermeraient le DOCTYPE
        // avant la fin du sous-ensemble interne écrit entre crochets.
        private static bool FermeDocType(string subset)
        {
            for (int i = 0; i < subset.Length; i++)
            {
                if (subset[i] != ']') continue;
                int j = i + 1;
                while (j < subset.Length && (subset[j] == ' ' || subset[j] == '\t' || subset[j] == '\r' || subset[j] == '\n')) j++;
                if (j < subset.Length && subset[j] == '>') return true;
            }
            return false;
        }

        public override void WriteDocType(string name, string pubid, string sysid, string subset)
        {
            VerifierOuvert();
            XmlConvert.VerifyName(name);
            // Les identifiants sont écrits entre guillemets : un guillemet
            // dedans fermerait la valeur et injecterait du balisage.
            if (pubid != null && pubid.IndexOf('"') >= 0 || sysid != null && sysid.IndexOf('"') >= 0)
                throw new ArgumentException("A DOCTYPE public or system identifier cannot contain a double quote.");
            if (subset != null && FermeDocType(subset))
                throw new ArgumentException("A DOCTYPE internal subset cannot contain ']' followed by '>'.");
            DeclarationAuto();
            RetraitAvantBalisage();
            Ecrire("<!DOCTYPE ");
            Ecrire(name);
            if (pubid != null) { Ecrire(" PUBLIC \""); Ecrire(pubid); Ecrire("\" \""); Ecrire(sysid ?? string.Empty); Ecrire("\""); }
            else if (sysid != null) { Ecrire(" SYSTEM \""); Ecrire(sysid); Ecrire("\""); }
            if (subset != null) { Ecrire("["); Ecrire(subset); Ecrire("]"); }
            Ecrire('>');
            _etat = WriteState.Prolog;
        }

        // ── Éléments ──

        public override void WriteStartElement(string prefix, string localName, string ns)
        {
            VerifierOuvert();
            if (string.IsNullOrEmpty(localName)) throw new ArgumentException("The empty string '' is not a valid local name.");
            // Un nom n'est jamais échappé : il doit être un nom XML valide.
            XmlConvert.VerifyNCName(localName);
            if (!string.IsNullOrEmpty(prefix)) XmlConvert.VerifyNCName(prefix);
            FermerBalise();
            DeclarationAuto();
            RetraitAvantBalisage();
            if (_pile.Count == 0) _etat = WriteState.Element;
            string p = prefix;
            if (Namespaces && p == null && ns != null)
            {
                p = Chercher(string.Empty) == ns ? string.Empty : LookupPrefix(ns);
                if (p == null) p = string.Empty;
            }
            if (p == null) p = string.Empty;
            string nom = p.Length == 0 ? localName : string.Concat(p, ":", localName);
            Cadre c = new Cadre();
            c.Nom = nom;
            _pile.Add(c);
            Ecrire('<');
            Ecrire(nom);
            _baliseOuverte = true;
            _etat = WriteState.Element;
            if (Namespaces && ns != null && Chercher(p) != ns) Declarer(p, ns);
        }

        public override void WriteEndElement() { FinElement(false); }
        public override void WriteFullEndElement() { FinElement(true); }

        private void FinElement(bool complet)
        {
            VerifierOuvert();
            if (_pile.Count == 0) throw new InvalidOperationException("There was no XML start tag open.");
            ViderBase64();
            if (_dansAttribut) WriteEndAttribute();
            Cadre c = _pile[_pile.Count - 1];
            if (_baliseOuverte && !complet)
            {
                Ecrire(" />");
                _baliseOuverte = false;
            }
            else
            {
                if (_baliseOuverte) { Ecrire('>'); _baliseOuverte = false; }
                else if (_indenter && c.Enfants && !c.Mixte) NouvelleLigne(_pile.Count - 1);
                Ecrire("</");
                Ecrire(c.Nom);
                Ecrire('>');
            }
            _ns.RemoveRange(_ns.Count - c.Decl, c.Decl);
            _pile.RemoveAt(_pile.Count - 1);
            _etat = _pile.Count == 0 ? WriteState.Prolog : WriteState.Content;
        }

        // ── Attributs ──

        public override void WriteStartAttribute(string prefix, string localName, string ns)
        {
            VerifierOuvert();
            if (!_baliseOuverte) throw new InvalidOperationException("Token StartAttribute in state Content would result in an invalid XML document.");
            if (_dansAttribut) WriteEndAttribute();
            if (localName == null) throw new ArgumentNullException("localName");
            XmlConvert.VerifyNCName(localName);
            if (!string.IsNullOrEmpty(prefix)) XmlConvert.VerifyNCName(prefix);
            string p = prefix;
            bool decl = Namespaces && (p == "xmlns" || (string.IsNullOrEmpty(p) && localName == "xmlns") || ns == XmlNamespaceManager.NsXmlns);
            if (decl)
            {
                if (string.IsNullOrEmpty(p) && localName != "xmlns") p = "xmlns";
                _declAttribut = localName == "xmlns" && string.IsNullOrEmpty(prefix) ? string.Empty : localName;
                _valeurDecl = new StringBuilder();
                _dansAttribut = true;
                _etat = WriteState.Attribute;
                return;
            }
            if (Namespaces && !string.IsNullOrEmpty(ns))
            {
                if (p == null) p = LookupPrefix(ns);
                if (string.IsNullOrEmpty(p))
                {
                    _prefixesGeneres++;
                    p = string.Concat("d", _pile.Count.ToString(CultureInfo.InvariantCulture), "p", _prefixesGeneres.ToString(CultureInfo.InvariantCulture));
                }
                if (Chercher(p) != ns) Declarer(p, ns);
            }
            if (_ligneParAttribut && _indenter)
            {
                Ecrire(_finLigne);
                string r = Retrait;
                for (int i = 0; i < _pile.Count; i++) Ecrire(r);
            }
            else Ecrire(' ');
            Ecrire(string.IsNullOrEmpty(p) ? localName : string.Concat(p, ":", localName));
            Ecrire('=');
            Ecrire(QuoteChar);
            _dansAttribut = true;
            _declAttribut = null;
            _etat = WriteState.Attribute;
        }

        public override void WriteEndAttribute()
        {
            VerifierOuvert();
            if (!_dansAttribut) throw new InvalidOperationException("Token EndAttribute in state Element would result in an invalid XML document.");
            ViderBase64();
            _dansAttribut = false;
            _etat = WriteState.Element;
            if (_declAttribut != null)
            {
                string uri = _valeurDecl.ToString();
                string p = _declAttribut;
                _declAttribut = null;
                if (!DejaDeclareIci(p) || Chercher(p) != uri)
                {
                    if (!DejaDeclareIci(p)) Declarer(p, uri);
                }
                return;
            }
            Ecrire(QuoteChar);
        }

        // ── Contenu ──

        public override void WriteString(string text)
        {
            VerifierOuvert();
            if (text == null) return;
            if (_dansAttribut)
            {
                ViderBase64();
                if (_declAttribut != null) { _valeurDecl.Append(text); return; }
                Verifier(text);
                Ecrire(EchapperAttribut(text, QuoteChar, _lignes));
                return;
            }
            if (text.Length == 0) return;
            FermerBalise();
            DeclarationAuto();
            Verifier(text);
            MarquerTexte();
            Ecrire(EchapperTexte(text));
            if (_pile.Count > 0) _etat = WriteState.Content;
        }

        private void Verifier(string s)
        {
            if (!_verifier) return;
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (c < 0x20 && c != '\t' && c != '\n' && c != '\r')
                    throw new ArgumentException(string.Concat("'", c.ToString(), "', hexadecimal value 0x", ((int)c).ToString("X2", CultureInfo.InvariantCulture), ", is an invalid character."));
                if (c == 0xFFFE || c == 0xFFFF)
                    throw new ArgumentException(string.Concat("'", c.ToString(), "', hexadecimal value 0x", ((int)c).ToString("X4", CultureInfo.InvariantCulture), ", is an invalid character."));
            }
        }

        private string EchapperTexte(string s)
        {
            bool special = false;
            for (int i = 0; i < s.Length && !special; i++)
            {
                char c = s[i];
                special = c == '&' || c == '<' || c == '>' || ((c == '\r' || c == '\n') && _lignes != NewLineHandling.None);
            }
            if (!special) return s;
            StringBuilder sb = new StringBuilder(s.Length + 16);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (c == '&') sb.Append("&amp;");
                else if (c == '<') sb.Append("&lt;");
                else if (c == '>') sb.Append("&gt;");
                else if ((c == '\r' || c == '\n') && _lignes == NewLineHandling.Replace)
                {
                    if (c == '\r' && i + 1 < s.Length && s[i + 1] == '\n') i++;
                    sb.Append(_finLigne);
                }
                else if (c == '\r' && _lignes == NewLineHandling.Entitize) sb.Append("&#xD;");
                else sb.Append(c);
            }
            return sb.ToString();
        }

        internal static string EchapperAttribut(string s, char guillemet, NewLineHandling lignes)
        {
            StringBuilder sb = new StringBuilder(s.Length + 8);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                switch (c)
                {
                    case '&': sb.Append("&amp;"); break;
                    case '<': sb.Append("&lt;"); break;
                    case '>': sb.Append("&gt;"); break;
                    case '"': if (guillemet == '"') sb.Append("&quot;"); else sb.Append(c); break;
                    case '\'': if (guillemet == '\'') sb.Append("&apos;"); else sb.Append(c); break;
                    case '\r': if (lignes == NewLineHandling.None) sb.Append(c); else sb.Append("&#xD;"); break;
                    case '\n': if (lignes == NewLineHandling.None) sb.Append(c); else sb.Append("&#xA;"); break;
                    case '\t': if (lignes == NewLineHandling.None) sb.Append(c); else sb.Append("&#x9;"); break;
                    default: sb.Append(c); break;
                }
            }
            return sb.ToString();
        }

        public override void WriteChars(char[] buffer, int index, int count)
        {
            if (buffer == null) throw new ArgumentNullException("buffer");
            WriteString(new string(buffer, index, count));
        }

        public override void WriteRaw(string data)
        {
            VerifierOuvert();
            if (data == null) return;
            if (_dansAttribut) { Ecrire(data); return; }
            FermerBalise();
            DeclarationAuto();
            MarquerTexte();
            Ecrire(data);
        }

        public override void WriteRaw(char[] buffer, int index, int count)
        {
            if (buffer == null) throw new ArgumentNullException("buffer");
            WriteRaw(new string(buffer, index, count));
        }

        public override void WriteCData(string text)
        {
            VerifierOuvert();
            FermerBalise();
            DeclarationAuto();
            MarquerTexte();
            // « ]]> » dans le texte : coupé en deux sections, la seconde
            // commençant par « > » (log4net, #389), plutôt qu'un refus.
            Ecrire("<![CDATA[");
            Ecrire((text ?? string.Empty).Replace("]]>", "]]]]><![CDATA[>"));
            Ecrire("]]>");
        }

        public override void WriteComment(string text)
        {
            VerifierOuvert();
            if (text != null && (text.IndexOf("--", StringComparison.Ordinal) >= 0 || text.EndsWith("-")))
                throw new ArgumentException("An XML comment cannot contain '--', and '-' cannot be the last character.");
            FermerBalise();
            DeclarationAuto();
            RetraitAvantBalisage();
            Ecrire("<!--");
            Ecrire(text ?? string.Empty);
            Ecrire("-->");
        }

        public override void WriteProcessingInstruction(string name, string text)
        {
            VerifierOuvert();
            if (string.IsNullOrEmpty(name)) throw new ArgumentException("The empty string '' is not a valid name.");
            XmlConvert.VerifyNCName(name);
            if (text != null && text.IndexOf("?>", StringComparison.Ordinal) >= 0)
                throw new ArgumentException("Cannot have '?>' inside an XML processing instruction.");
            FermerBalise();
            if (string.Equals(name, "xml", StringComparison.OrdinalIgnoreCase))
            {
                if (_declarationEcrite && !_omettreDecl) throw new InvalidOperationException("Cannot write XML declaration. XML declaration can be only at the beginning of the document.");
                _declarationEcrite = true;
                if (_omettreDecl) return;
            }
            else
            {
                DeclarationAuto();
                RetraitAvantBalisage();
            }
            Ecrire("<?");
            Ecrire(name);
            if (!string.IsNullOrEmpty(text)) { Ecrire(' '); Ecrire(text); }
            Ecrire("?>");
        }

        public override void WriteEntityRef(string name)
        {
            VerifierOuvert();
            FermerBalise();
            MarquerTexte();
            Ecrire('&');
            Ecrire(name);
            Ecrire(';');
        }

        public override void WriteCharEntity(char ch)
        {
            VerifierOuvert();
            if (!_dansAttribut) { FermerBalise(); MarquerTexte(); }
            Ecrire(string.Concat("&#x", ((int)ch).ToString("X", CultureInfo.InvariantCulture), ";"));
        }

        public override void WriteSurrogateCharEntity(char lowChar, char highChar)
        {
            VerifierOuvert();
            if (!_dansAttribut) { FermerBalise(); MarquerTexte(); }
            int v = char.ConvertToUtf32(highChar, lowChar);
            Ecrire(string.Concat("&#x", v.ToString("X", CultureInfo.InvariantCulture), ";"));
        }

        public override void WriteWhitespace(string ws)
        {
            VerifierOuvert();
            if (ws == null) return;
            for (int i = 0; i < ws.Length; i++)
                if (!XmlConvert.IsWhitespaceChar(ws[i])) throw new ArgumentException("Only white space characters should be used.");
            if (_dansAttribut) { WriteString(ws); return; }
            FermerBalise();
            if (_pile.Count > 0) MarquerTexte();
            Ecrire(ws);
        }

        public override void WriteBase64(byte[] buffer, int index, int count)
        {
            VerifierOuvert();
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (index < 0 || count < 0 || index + count > buffer.Length) throw new ArgumentOutOfRangeException("count");
            if (!_dansAttribut)
            {
                if (_baliseOuverte) { Ecrire('>'); _baliseOuverte = false; _etat = WriteState.Content; }
                DeclarationAuto();
                MarquerTexte();
            }
            int total = _b64Reste.Length + count;
            int entier = total - total % 3;
            byte[] tout = new byte[total];
            Array.Copy(_b64Reste, 0, tout, 0, _b64Reste.Length);
            Array.Copy(buffer, index, tout, _b64Reste.Length, count);
            if (entier > 0) Ecrire(Convert.ToBase64String(tout, 0, entier));
            _b64Reste = new byte[total - entier];
            Array.Copy(tout, entier, _b64Reste, 0, _b64Reste.Length);
        }

        public override void Flush()
        {
            ViderBase64();
            _w.Flush();
        }

        public override void Close()
        {
            if (_etat == WriteState.Closed) return;
            try
            {
                if (_fermerDocument)
                    while (_pile.Count > 0) WriteEndElement();
                else FermerBalise();
                Flush();
            }
            finally
            {
                _etat = WriteState.Closed;
                if (_fermerSortie) _w.Close();
            }
        }
    }

    // Écrivain rendu par XmlWriter.Create.
    internal sealed class EcrivainXml : XmlTextWriter
    {
        public EcrivainXml(TextWriter w, XmlWriterSettings s, bool fermer) : base(w)
        {
            _reglages = s;
            _indenter = s.Indent;
            _retrait = s.IndentChars ?? "  ";
            _finLigne = s.NewLineChars ?? "\r\n";
            _lignes = s.NewLineHandling;
            _ligneParAttribut = s.NewLineOnAttributes;
            _omettreDecl = s.OmitXmlDeclaration || s.ConformanceLevel == ConformanceLevel.Fragment;
            _declAuto = s.ConformanceLevel == ConformanceLevel.Document;
            _verifier = s.CheckCharacters;
            _fermerDocument = s.WriteEndDocumentOnClose;
            _niveau = s.ConformanceLevel;
            _encodage = s.Encoding;
            FermerSortie(fermer);
        }

        internal static string EchapperAttribut(string s) { return EchapperAttribut(s, '"', NewLineHandling.Replace); }
    }
}
