// System.Xml de la mscorlib Winlux : un DOM réduit (XmlDocument, XmlElement,
// XmlAttribute, nœuds texte et commentaires), son analyseur, XmlReader pour
// le charger, XmlConvert et XmlTextWriter. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « XmlDocument Class », « XmlNode Class », « XmlElement.GetAttribute »,
// « XmlNodeType Enum », « XmlReader.Create », « XmlConvert.EncodeLocalName »,
// « XmlTextWriter Class ») et la recommandation XML 1.0 du W3C. Premier
// besoin : log4net, qui lit sa configuration (log4net.xml) au démarrage de
// Greenshot 1.3 (#389). Pas de DTD, d'espaces de noms résolus ni de XPath.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Runtime.CompilerServices;
using System.Text;
// Pas de foreach sur une chaîne : avec notre mscorlib, le compilateur
// échoue à l'émission (CS7038). Boucles indexées à la place.

namespace System.Xml
{
    public enum XmlNodeType
    {
        None = 0, Element = 1, Attribute = 2, Text = 3, CDATA = 4, EntityReference = 5, Entity = 6,
        ProcessingInstruction = 7, Comment = 8, Document = 9, DocumentType = 10, DocumentFragment = 11,
        Notation = 12, Whitespace = 13, SignificantWhitespace = 14, EndElement = 15, EndEntity = 16,
        XmlDeclaration = 17
    }

    public enum DtdProcessing { Prohibit = 0, Ignore = 1, Parse = 2 }

    public enum Formatting { None = 0, Indented = 1 }

    public enum XmlDateTimeSerializationMode { Local = 0, Utc = 1, Unspecified = 2, RoundtripKind = 3 }

    public class XmlException : SystemException
    {
        public XmlException() : base("XML error.") { }
        public XmlException(string message) : base(message) { }
        public XmlException(string message, Exception innerException) : base(message, innerException) { }
    }

    // Winlux ne va chercher aucune ressource externe (DTD, entités) : le
    // résolveur n'est gardé que pour être relu.
    public abstract class XmlResolver
    {
    }

    public class XmlUrlResolver : XmlResolver
    {
    }

    public sealed class XmlReaderSettings
    {
        public XmlReaderSettings() { DtdProcessing = DtdProcessing.Prohibit; }
        public DtdProcessing DtdProcessing { get; set; }
        public XmlResolver XmlResolver { set { } }
        public bool IgnoreComments { get; set; }
        public bool IgnoreWhitespace { get; set; }
        public bool IgnoreProcessingInstructions { get; set; }
        public bool CloseInput { get; set; }
        public bool ProhibitDtd
        {
            get { return DtdProcessing == DtdProcessing.Prohibit; }
            set { DtdProcessing = value ? DtdProcessing.Prohibit : DtdProcessing.Parse; }
        }
    }

    // Lecteur réduit : il garde le texte du document, que XmlDocument.Load
    // analyse d'un coup. La lecture nœud par nœud (Read) n'est pas fournie.
    public abstract class XmlReader : IDisposable
    {
        internal string texte;
        internal XmlReaderSettings reglages;

        public static XmlReader Create(Stream input) { return Create(input, null); }

        public static XmlReader Create(Stream input, XmlReaderSettings settings)
        {
            if (input == null) throw new ArgumentNullException("input");
            StreamReader r = new StreamReader(input, Encoding.UTF8, true);
            string t = r.ReadToEnd();
            if (settings != null && settings.CloseInput) input.Close();
            return new LecteurTexte(t, settings);
        }

        public static XmlReader Create(TextReader input) { return Create(input, null); }

        public static XmlReader Create(TextReader input, XmlReaderSettings settings)
        {
            if (input == null) throw new ArgumentNullException("input");
            return new LecteurTexte(input.ReadToEnd(), settings);
        }

        public static XmlReader Create(string inputUri) { return Create(inputUri, null); }

        public static XmlReader Create(string inputUri, XmlReaderSettings settings)
        {
            if (inputUri == null) throw new ArgumentNullException("inputUri");
            string chemin = inputUri.StartsWith("file://", StringComparison.OrdinalIgnoreCase)
                ? new Uri(inputUri).LocalPath : inputUri;
            using (StreamReader r = new StreamReader(chemin, Encoding.UTF8, true))
                return new LecteurTexte(r.ReadToEnd(), settings);
        }

        public virtual void Close() { }
        public void Dispose() { Dispose(true); }
        protected virtual void Dispose(bool disposing) { Close(); }

        private sealed class LecteurTexte : XmlReader
        {
            // Sans réglages, ceux par défaut d'XmlReader : DTD interdite.
            internal LecteurTexte(string t, XmlReaderSettings s) { texte = t; reglages = s ?? new XmlReaderSettings(); }
        }
    }

    public class XmlTextReader : XmlReader
    {
        public XmlTextReader(Stream input) { texte = new StreamReader(input, Encoding.UTF8, true).ReadToEnd(); }
        public XmlTextReader(TextReader input) { texte = input.ReadToEnd(); }
        public XmlTextReader(string url) { using (StreamReader r = new StreamReader(url, Encoding.UTF8, true)) texte = r.ReadToEnd(); }
        public XmlResolver XmlResolver { set { } }
        public DtdProcessing DtdProcessing { get; set; }
    }

    // ---------- Nœuds ----------

    public abstract class XmlNode : IEnumerable, ICloneable
    {
        internal XmlDocument proprietaire;
        internal XmlNode parent;
        internal List<XmlNode> enfants;

        internal XmlNode(XmlDocument doc) { proprietaire = doc; }

        public abstract string Name { get; }
        public virtual string LocalName
        {
            get { string n = Name; int i = n.IndexOf(':'); return i < 0 ? n : n.Substring(i + 1); }
        }
        public virtual string Prefix
        {
            get { string n = Name; int i = n.IndexOf(':'); return i < 0 ? "" : n.Substring(0, i); }
        }
        public virtual string NamespaceURI { get { return ""; } }
        public abstract XmlNodeType NodeType { get; }
        public virtual string Value { get { return null; } set { throw new InvalidOperationException("This node has no value."); } }
        public virtual XmlDocument OwnerDocument { get { return proprietaire; } }
        public virtual XmlNode ParentNode { get { return parent; } }
        public virtual XmlAttributeCollection Attributes { get { return null; } }

        public virtual XmlNodeList ChildNodes { get { return new XmlNodeList(enfants); } }
        public virtual bool HasChildNodes { get { return enfants != null && enfants.Count > 0; } }
        public virtual XmlNode FirstChild { get { return HasChildNodes ? enfants[0] : null; } }
        public virtual XmlNode LastChild { get { return HasChildNodes ? enfants[enfants.Count - 1] : null; } }

        public virtual XmlNode NextSibling
        {
            get
            {
                if (parent == null || parent.enfants == null) return null;
                int i = parent.enfants.IndexOf(this);
                return i >= 0 && i + 1 < parent.enfants.Count ? parent.enfants[i + 1] : null;
            }
        }

        public virtual XmlNode PreviousSibling
        {
            get
            {
                if (parent == null || parent.enfants == null) return null;
                int i = parent.enfants.IndexOf(this);
                return i > 0 ? parent.enfants[i - 1] : null;
            }
        }

        public virtual string InnerText
        {
            get
            {
                if (enfants == null) return Value ?? "";
                StringBuilder sb = new StringBuilder();
                foreach (XmlNode n in enfants)
                    if (n.NodeType != XmlNodeType.Comment && n.NodeType != XmlNodeType.ProcessingInstruction)
                        sb.Append(n.InnerText);
                return sb.ToString();
            }
            set
            {
                if (enfants == null) { Value = value; return; }
                enfants.Clear();
                AppendChild(OwnerDocument.CreateTextNode(value));
            }
        }

        public virtual string InnerXml
        {
            get
            {
                StringBuilder sb = new StringBuilder();
                if (enfants != null) foreach (XmlNode n in enfants) n.Ecrire(sb);
                return sb.ToString();
            }
        }

        public virtual string OuterXml { get { StringBuilder sb = new StringBuilder(); Ecrire(sb); return sb.ToString(); } }

        public XmlElement this[string name]
        {
            get
            {
                if (enfants != null)
                    foreach (XmlNode n in enfants)
                        if (n.NodeType == XmlNodeType.Element && n.Name == name) return (XmlElement)n;
                return null;
            }
        }

        public virtual XmlNode AppendChild(XmlNode newChild)
        {
            if (enfants == null) throw new InvalidOperationException("This node cannot have children.");
            if (newChild == null) throw new ArgumentNullException("newChild");
            if (newChild.parent != null) newChild.parent.RemoveChild(newChild);
            newChild.parent = this;
            enfants.Add(newChild);
            return newChild;
        }

        public virtual XmlNode PrependChild(XmlNode newChild)
        {
            if (enfants == null) throw new InvalidOperationException("This node cannot have children.");
            if (newChild.parent != null) newChild.parent.RemoveChild(newChild);
            newChild.parent = this;
            enfants.Insert(0, newChild);
            return newChild;
        }

        public virtual XmlNode RemoveChild(XmlNode oldChild)
        {
            if (enfants == null || !enfants.Remove(oldChild)) throw new ArgumentException("The node is not a child of this node.");
            oldChild.parent = null;
            return oldChild;
        }

        public virtual void RemoveAll() { if (enfants != null) { foreach (XmlNode n in enfants) n.parent = null; enfants.Clear(); } }

        public abstract XmlNode CloneNode(bool deep);
        public virtual XmlNode Clone() { return CloneNode(true); }
        object ICloneable.Clone() { return CloneNode(true); }

        public IEnumerator GetEnumerator() { return ChildNodes.GetEnumerator(); }

        internal void CopierEnfants(XmlNode copie, XmlDocument doc)
        {
            if (enfants == null) return;
            foreach (XmlNode n in enfants) copie.AppendChild(doc.Importer(n, true));
        }

        internal abstract void Ecrire(StringBuilder sb);

        internal static void Echapper(StringBuilder sb, string s, bool attribut)
        {
            for (int ii = 0; ii < s.Length; ii++)
            { char c = s[ii];
                switch (c)
                {
                    case '<': sb.Append("&lt;"); break;
                    case '>': sb.Append("&gt;"); break;
                    case '&': sb.Append("&amp;"); break;
                    case '"': if (attribut) sb.Append("&quot;"); else sb.Append(c); break;
                    default: sb.Append(c); break;
                }
            }
        }
    }

    public class XmlNodeList : IEnumerable
    {
        private readonly List<XmlNode> noeuds;
        internal XmlNodeList(List<XmlNode> n) { noeuds = n ?? new List<XmlNode>(); }
        public virtual int Count { get { return noeuds.Count; } }
        public virtual XmlNode Item(int index) { return index >= 0 && index < noeuds.Count ? noeuds[index] : null; }
        [IndexerName("ItemOf")]
        public virtual XmlNode this[int i] { get { return Item(i); } }
        public virtual IEnumerator GetEnumerator() { return new List<XmlNode>(noeuds).GetEnumerator(); }
    }

    public class XmlAttributeCollection : IEnumerable
    {
        internal readonly List<XmlAttribute> liste = new List<XmlAttribute>();
        public int Count { get { return liste.Count; } }

        [IndexerName("ItemOf")]
        public XmlAttribute this[int i] { get { return i >= 0 && i < liste.Count ? liste[i] : null; } }

        [IndexerName("ItemOf")]
        public XmlAttribute this[string name]
        {
            get { foreach (XmlAttribute a in liste) if (a.Name == name) return a; return null; }
        }

        public XmlNode Item(int index) { return this[index]; }
        public IEnumerator GetEnumerator() { return new List<XmlAttribute>(liste).GetEnumerator(); }
    }

    public class XmlAttribute : XmlNode
    {
        private readonly string nom;
        private string valeur = "";
        internal XmlElement element;

        internal XmlAttribute(string name, XmlDocument doc) : base(doc) { nom = name; }

        public override string Name { get { return nom; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Attribute; } }
        public override string Value { get { return valeur; } set { valeur = value ?? ""; } }
        public override string InnerText { get { return valeur; } set { valeur = value ?? ""; } }
        public virtual XmlElement OwnerElement { get { return element; } }
        public override XmlNode ParentNode { get { return null; } }
        public virtual bool Specified { get { return true; } }

        public override XmlNode CloneNode(bool deep)
        {
            XmlAttribute a = new XmlAttribute(nom, proprietaire);
            a.valeur = valeur;
            return a;
        }

        internal override void Ecrire(StringBuilder sb)
        {
            sb.Append(nom).Append("=\"");
            Echapper(sb, valeur, true);
            sb.Append('"');
        }
    }

    public class XmlElement : XmlNode
    {
        private readonly string nom;
        private readonly XmlAttributeCollection attributs = new XmlAttributeCollection();

        internal XmlElement(string name, XmlDocument doc) : base(doc) { nom = name; enfants = new List<XmlNode>(); }

        public override string Name { get { return nom; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Element; } }
        public override XmlAttributeCollection Attributes { get { return attributs; } }
        public virtual bool HasAttributes { get { return attributs.Count > 0; } }
        public bool IsEmpty { get { return enfants.Count == 0; } set { if (value) RemoveAll(); } }

        // Learn : chaîne vide quand l'attribut n'existe pas.
        public virtual string GetAttribute(string name)
        {
            XmlAttribute a = attributs[name];
            return a == null ? "" : a.Value;
        }

        public virtual string GetAttribute(string localName, string namespaceURI) { return GetAttribute(localName); }
        public virtual XmlAttribute GetAttributeNode(string name) { return attributs[name]; }
        public virtual XmlAttribute GetAttributeNode(string localName, string namespaceURI) { return attributs[localName]; }
        public virtual bool HasAttribute(string name) { return attributs[name] != null; }

        public virtual void SetAttribute(string name, string value)
        {
            XmlAttribute a = attributs[name];
            if (a == null)
            {
                a = new XmlAttribute(name, proprietaire);
                a.element = this;
                attributs.liste.Add(a);
            }
            a.Value = value;
        }

        public virtual XmlAttribute SetAttributeNode(XmlAttribute newAttr)
        {
            XmlAttribute ancien = attributs[newAttr.Name];
            if (ancien != null) attributs.liste.Remove(ancien);
            newAttr.element = this;
            attributs.liste.Add(newAttr);
            return ancien;
        }

        public virtual void RemoveAttribute(string name)
        {
            XmlAttribute a = attributs[name];
            if (a != null) { attributs.liste.Remove(a); a.element = null; }
        }

        public virtual XmlNodeList GetElementsByTagName(string name)
        {
            List<XmlNode> r = new List<XmlNode>();
            XmlDocument.Chercher(this, name, r);
            return new XmlNodeList(r);
        }

        public override XmlNode CloneNode(bool deep)
        {
            XmlElement e = new XmlElement(nom, proprietaire);
            foreach (XmlAttribute a in attributs.liste) e.SetAttribute(a.Name, a.Value);
            if (deep) CopierEnfants(e, proprietaire);
            return e;
        }

        internal override void Ecrire(StringBuilder sb)
        {
            sb.Append('<').Append(nom);
            foreach (XmlAttribute a in attributs.liste) { sb.Append(' '); a.Ecrire(sb); }
            if (enfants.Count == 0) { sb.Append(" />"); return; }
            sb.Append('>');
            foreach (XmlNode n in enfants) n.Ecrire(sb);
            sb.Append("</").Append(nom).Append('>');
        }
    }

    public abstract class XmlCharacterData : XmlNode
    {
        private string donnees;
        internal XmlCharacterData(string data, XmlDocument doc) : base(doc) { donnees = data ?? ""; }
        public virtual string Data { get { return donnees; } set { donnees = value ?? ""; } }
        public override string Value { get { return donnees; } set { donnees = value ?? ""; } }
        public override string InnerText { get { return donnees; } set { donnees = value ?? ""; } }
        public virtual int Length { get { return donnees.Length; } }
    }

    public class XmlText : XmlCharacterData
    {
        internal XmlText(string data, XmlDocument doc) : base(data, doc) { }
        public override string Name { get { return "#text"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Text; } }
        public override XmlNode CloneNode(bool deep) { return new XmlText(Data, proprietaire); }
        internal override void Ecrire(StringBuilder sb) { Echapper(sb, Data, false); }
    }

    public class XmlWhitespace : XmlCharacterData
    {
        internal XmlWhitespace(string data, XmlDocument doc) : base(data, doc) { }
        public override string Name { get { return "#whitespace"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Whitespace; } }
        public override XmlNode CloneNode(bool deep) { return new XmlWhitespace(Data, proprietaire); }
        internal override void Ecrire(StringBuilder sb) { sb.Append(Data); }
    }

    public class XmlCDataSection : XmlCharacterData
    {
        internal XmlCDataSection(string data, XmlDocument doc) : base(data, doc) { }
        public override string Name { get { return "#cdata-section"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.CDATA; } }
        public override XmlNode CloneNode(bool deep) { return new XmlCDataSection(Data, proprietaire); }
        internal override void Ecrire(StringBuilder sb) { sb.Append("<![CDATA[").Append(Data).Append("]]>"); }
    }

    public class XmlComment : XmlCharacterData
    {
        internal XmlComment(string data, XmlDocument doc) : base(data, doc) { }
        public override string Name { get { return "#comment"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Comment; } }
        public override XmlNode CloneNode(bool deep) { return new XmlComment(Data, proprietaire); }
        internal override void Ecrire(StringBuilder sb) { sb.Append("<!--").Append(Data).Append("-->"); }
    }

    public class XmlDocument : XmlNode
    {
        public XmlDocument() : base(null) { enfants = new List<XmlNode>(); }

        public override string Name { get { return "#document"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Document; } }
        public override XmlDocument OwnerDocument { get { return null; } }
        public virtual XmlResolver XmlResolver { set { } }
        public bool PreserveWhitespace { get; set; }

        public XmlElement DocumentElement
        {
            get { foreach (XmlNode n in enfants) if (n.NodeType == XmlNodeType.Element) return (XmlElement)n; return null; }
        }

        public virtual XmlElement CreateElement(string name) { return new XmlElement(name, this); }
        public XmlElement CreateElement(string qualifiedName, string namespaceURI) { return new XmlElement(qualifiedName, this); }
        public XmlAttribute CreateAttribute(string name) { return new XmlAttribute(name, this); }
        public virtual XmlText CreateTextNode(string text) { return new XmlText(text, this); }
        public virtual XmlComment CreateComment(string data) { return new XmlComment(data, this); }
        public virtual XmlCDataSection CreateCDataSection(string data) { return new XmlCDataSection(data, this); }
        public virtual XmlWhitespace CreateWhitespace(string text) { return new XmlWhitespace(text, this); }

        public virtual XmlNode ImportNode(XmlNode node, bool deep)
        {
            if (node == null) throw new InvalidOperationException("Cannot import a null node.");
            return Importer(node, deep);
        }

        internal XmlNode Importer(XmlNode node, bool deep)
        {
            switch (node.NodeType)
            {
                case XmlNodeType.Element:
                    {
                        XmlElement src = (XmlElement)node;
                        XmlElement e = new XmlElement(src.Name, this);
                        foreach (XmlAttribute a in src.Attributes.liste) e.SetAttribute(a.Name, a.Value);
                        if (deep) src.CopierEnfants(e, this);
                        return e;
                    }
                case XmlNodeType.Attribute:
                    {
                        XmlAttribute a = new XmlAttribute(node.Name, this);
                        a.Value = node.Value;
                        return a;
                    }
                case XmlNodeType.Text: return new XmlText(node.Value, this);
                case XmlNodeType.CDATA: return new XmlCDataSection(node.Value, this);
                case XmlNodeType.Comment: return new XmlComment(node.Value, this);
                case XmlNodeType.Whitespace: return new XmlWhitespace(node.Value, this);
                default: throw new InvalidOperationException("Cannot import nodes of type " + node.NodeType + ".");
            }
        }

        public virtual XmlNodeList GetElementsByTagName(string name)
        {
            List<XmlNode> r = new List<XmlNode>();
            Chercher(this, name, r);
            return new XmlNodeList(r);
        }

        internal static void Chercher(XmlNode racine, string nom, List<XmlNode> r)
        {
            if (racine.enfants == null) return;
            foreach (XmlNode n in racine.enfants)
            {
                if (n.NodeType != XmlNodeType.Element) continue;
                if (nom == "*" || n.Name == nom) r.Add(n);
                Chercher(n, nom, r);
            }
        }

        public virtual void Load(XmlReader reader)
        {
            if (reader == null) throw new ArgumentNullException("reader");
            Analyser(reader.texte ?? "", reader.reglages);
        }

        // Comme un XmlTextReader : DTD acceptée (sautée).
        public virtual void Load(Stream inStream) { Load(new XmlTextReader(inStream)); }
        public virtual void Load(TextReader txtReader) { Load(new XmlTextReader(txtReader)); }
        public virtual void Load(string filename) { Load(new XmlTextReader(filename)); }
        public virtual void LoadXml(string xml) { Analyser(xml ?? "", null); }

        public virtual void Save(string filename) { File.WriteAllText(filename, "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n" + InnerXml, Encoding.UTF8); }
        public virtual void Save(TextWriter writer) { writer.Write(InnerXml); }
        public virtual void Save(Stream outStream)
        {
            byte[] b = Encoding.UTF8.GetBytes(InnerXml);
            outStream.Write(b, 0, b.Length);
        }

        public override XmlNode CloneNode(bool deep)
        {
            XmlDocument d = new XmlDocument();
            if (deep) foreach (XmlNode n in enfants) d.AppendChild(d.Importer(n, true));
            return d;
        }

        internal override void Ecrire(StringBuilder sb) { foreach (XmlNode n in enfants) n.Ecrire(sb); }

        private void Analyser(string texte, XmlReaderSettings reglages)
        {
            RemoveAll();
            new Analyseur(this, texte, reglages).Document();
        }

        // ---------- Analyseur (XML 1.0, sans DTD) ----------

        private sealed class Analyseur
        {
            private readonly XmlDocument doc;
            private readonly string s;
            private readonly XmlReaderSettings reglages;
            private int p;

            internal Analyseur(XmlDocument d, string texte, XmlReaderSettings r)
            {
                doc = d; s = texte; reglages = r;
                if (s.Length > 0 && s[0] == '﻿') p = 1;
            }

            private XmlException Erreur(string quoi)
            {
                int ligne = 1, col = 1;
                for (int i = 0; i < p && i < s.Length; i++) { if (s[i] == '\n') { ligne++; col = 1; } else col++; }
                return new XmlException(quoi + " Line " + ligne + ", position " + col + ".");
            }

            private bool Commence(string m)
            {
                if (p + m.Length > s.Length) return false;
                for (int i = 0; i < m.Length; i++) if (s[p + i] != m[i]) return false;
                return true;
            }

            private void Attendre(string m)
            {
                if (!Commence(m)) throw Erreur("'" + m + "' is expected.");
                p += m.Length;
            }

            private static bool Blanc(char c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; }
            private void Blancs() { while (p < s.Length && Blanc(s[p])) p++; }

            private static bool DebutNom(char c) { return char.IsLetter(c) || c == '_' || c == ':' || c > 0x7F; }
            private static bool CarNom(char c) { return DebutNom(c) || char.IsDigit(c) || c == '-' || c == '.'; }

            private string Nom()
            {
                int d = p;
                if (p >= s.Length || !DebutNom(s[p])) throw Erreur("A name is expected.");
                while (p < s.Length && CarNom(s[p])) p++;
                return s.Substring(d, p - d);
            }

            internal void Document()
            {
                Contenu(doc, true);
                if (doc.DocumentElement == null) throw Erreur("Root element is missing.");
            }

            private void Contenu(XmlNode parent, bool racine)
            {
                StringBuilder texte = new StringBuilder();
                while (p < s.Length)
                {
                    char c = s[p];
                    if (c == '<')
                    {
                        if (Commence("</"))
                        {
                            if (racine) throw Erreur("Unexpected end tag.");
                            Texte(parent, texte);
                            return;
                        }
                        Texte(parent, texte);
                        if (Commence("<!--")) Commentaire(parent);
                        else if (Commence("<![CDATA[")) CData(parent);
                        else if (Commence("<?")) Instruction();
                        else if (Commence("<!DOCTYPE")) Doctype();
                        else
                        {
                            if (racine && doc.DocumentElement != null) throw Erreur("There are multiple root elements.");
                            Element(parent);
                        }
                    }
                    else if (c == '&') { texte.Append(Entite()); }
                    else
                    {
                        if (racine && !Blanc(c)) throw Erreur("Data at the root level is invalid.");
                        texte.Append(c == '\r' ? '\n' : c);
                        if (c == '\r' && p + 1 < s.Length && s[p + 1] == '\n') p++;
                        p++;
                    }
                }
                if (!racine) throw Erreur("Unexpected end of file.");
                Texte(parent, texte);
            }

            private void Texte(XmlNode parent, StringBuilder texte)
            {
                if (texte.Length == 0) return;
                string t = texte.ToString();
                texte.Length = 0;
                bool blanc = true;
                for (int ii=0; ii<t.Length; ii++) if (!Blanc(t[ii])) { blanc = false; break; }
                if (blanc)
                {
                    bool ignorer = reglages != null && reglages.IgnoreWhitespace;
                    if (doc.PreserveWhitespace && !ignorer && parent != doc) parent.AppendChild(new XmlWhitespace(t, doc));
                    return;
                }
                parent.AppendChild(new XmlText(t, doc));
            }

            private void Commentaire(XmlNode parent)
            {
                p += 4;
                int f = s.IndexOf("-->", p, StringComparison.Ordinal);
                if (f < 0) throw Erreur("Unexpected end of file while parsing Comment.");
                string t = s.Substring(p, f - p);
                p = f + 3;
                if (reglages == null || !reglages.IgnoreComments) parent.AppendChild(new XmlComment(t, doc));
            }

            private void CData(XmlNode parent)
            {
                p += 9;
                int f = s.IndexOf("]]>", p, StringComparison.Ordinal);
                if (f < 0) throw Erreur("Unexpected end of file while parsing CDATA.");
                parent.AppendChild(new XmlCDataSection(s.Substring(p, f - p), doc));
                p = f + 3;
            }

            // Déclaration XML et instructions de traitement : lues, pas gardées.
            private void Instruction()
            {
                int f = s.IndexOf("?>", p + 2, StringComparison.Ordinal);
                if (f < 0) throw Erreur("Unexpected end of file.");
                p = f + 2;
            }

            private void Doctype()
            {
                if (reglages != null && reglages.DtdProcessing == DtdProcessing.Prohibit)
                    throw Erreur("DTD is prohibited in this XML document.");
                int profondeur = 0;
                while (p < s.Length)
                {
                    char c = s[p++];
                    if (c == '[') profondeur++;
                    else if (c == ']') profondeur--;
                    else if (c == '>' && profondeur <= 0) return;
                }
                throw Erreur("Unexpected end of file while parsing DOCTYPE.");
            }

            private void Element(XmlNode parent)
            {
                p++;
                string nom = Nom();
                XmlElement e = new XmlElement(nom, doc);
                parent.AppendChild(e);
                while (true)
                {
                    Blancs();
                    if (p >= s.Length) throw Erreur("Unexpected end of file.");
                    if (Commence("/>")) { p += 2; return; }
                    if (s[p] == '>') { p++; break; }
                    string an = Nom();
                    Blancs();
                    Attendre("=");
                    Blancs();
                    if (p >= s.Length || (s[p] != '"' && s[p] != '\'')) throw Erreur("'\"' is expected.");
                    char q = s[p++];
                    StringBuilder v = new StringBuilder();
                    while (p < s.Length && s[p] != q)
                    {
                        if (s[p] == '&') v.Append(Entite());
                        else if (s[p] == '<') throw Erreur("'<' is not allowed in an attribute value.");
                        else { char c = s[p++]; v.Append(Blanc(c) ? ' ' : c); }
                    }
                    if (p >= s.Length) throw Erreur("Unexpected end of file.");
                    p++;
                    if (e.HasAttribute(an)) throw Erreur("'" + an + "' is a duplicate attribute name.");
                    e.SetAttribute(an, v.ToString());
                }
                Contenu(e, false);
                Attendre("</");
                string fin = Nom();
                if (fin != nom) throw Erreur("The '" + nom + "' start tag does not match the end tag of '" + fin + "'.");
                Blancs();
                Attendre(">");
            }

            private string Entite()
            {
                int f = s.IndexOf(';', p);
                if (f < 0 || f - p > 12) throw Erreur("An entity reference is not terminated.");
                string nom = s.Substring(p + 1, f - p - 1);
                p = f + 1;
                switch (nom)
                {
                    case "lt": return "<";
                    case "gt": return ">";
                    case "amp": return "&";
                    case "quot": return "\"";
                    case "apos": return "'";
                }
                if (nom.Length > 1 && nom[0] == '#')
                {
                    int code;
                    bool ok = nom[1] == 'x'
                        ? int.TryParse(nom.Substring(2), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out code)
                        : int.TryParse(nom.Substring(1), NumberStyles.None, CultureInfo.InvariantCulture, out code);
                    if (ok && code >= 0 && code <= 0xFFFF) return new string((char)code, 1);
                    if (ok && code > 0xFFFF && code <= 0x10FFFF)
                    {
                        code -= 0x10000;
                        return new string(new char[] { (char)(0xD800 + (code >> 10)), (char)(0xDC00 + (code & 0x3FF)) });
                    }
                }
                throw Erreur("Reference to undeclared entity '" + nom + "'.");
            }
        }
    }

    // ---------- XmlConvert ----------

    public class XmlConvert
    {
        // Learn, « EncodeLocalName » : un caractère interdit dans un nom
        // devient _xHHHH_ ; « : » aussi, dans un nom local.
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
                bool debut = char.IsLetter(c) || c == '_' || (c == ':' && !local);
                bool suite = debut || char.IsDigit(c) || c == '-' || c == '.';
                bool permis = (i == 0 && !jeton) ? debut : suite;
                // « _x » suivi de 4 chiffres serait relu comme un code : on le code.
                if (c == '_' && i + 1 < name.Length && name[i + 1] == 'x') permis = false;
                if (permis) sb.Append(c);
                else sb.Append("_x").Append(((int)c).ToString("X4", CultureInfo.InvariantCulture)).Append('_');
            }
            return sb.ToString();
        }

        public static string DecodeName(string name)
        {
            if (string.IsNullOrEmpty(name) || name.IndexOf("_x", StringComparison.Ordinal) < 0) return name;
            StringBuilder sb = new StringBuilder();
            int i = 0;
            while (i < name.Length)
            {
                int code;
                if (i + 6 < name.Length + 0 && name[i] == '_' && name[i + 1] == 'x' && i + 6 < name.Length && name[i + 6] == '_'
                    && int.TryParse(name.Substring(i + 2, 4), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out code))
                {
                    sb.Append((char)code);
                    i += 7;
                }
                else sb.Append(name[i++]);
            }
            return sb.ToString();
        }

        public static string ToString(bool value) { return value ? "true" : "false"; }
        public static string ToString(int value) { return value.ToString(CultureInfo.InvariantCulture); }
        public static string ToString(long value) { return value.ToString(CultureInfo.InvariantCulture); }
        public static string ToString(double value)
        {
            if (double.IsPositiveInfinity(value)) return "INF";
            if (double.IsNegativeInfinity(value)) return "-INF";
            return value.ToString("R", CultureInfo.InvariantCulture);
        }
        public static string ToString(Guid value) { return value.ToString(); }
        public static string ToString(TimeSpan value) { return value.ToString(); }
        public static string ToString(DateTime value, string format) { return value.ToString(format, CultureInfo.InvariantCulture); }

        // Learn, « XmlConvert.ToString(DateTime, XmlDateTimeSerializationMode) » :
        // aaaa-MM-jjTHH:mm:ss.fffffff, suivi de Z (Utc) ou du décalage (Local).
        public static string ToString(DateTime value, XmlDateTimeSerializationMode dateTimeOption)
        {
            if (dateTimeOption == XmlDateTimeSerializationMode.Local) value = value.Kind == DateTimeKind.Utc ? value.ToLocalTime() : value;
            else if (dateTimeOption == XmlDateTimeSerializationMode.Utc) value = value.Kind == DateTimeKind.Local ? value.ToUniversalTime() : value;
            StringBuilder sb = new StringBuilder();
            sb.Append(value.Year.ToString("D4", CultureInfo.InvariantCulture)).Append('-')
              .Append(value.Month.ToString("D2", CultureInfo.InvariantCulture)).Append('-')
              .Append(value.Day.ToString("D2", CultureInfo.InvariantCulture)).Append('T')
              .Append(value.Hour.ToString("D2", CultureInfo.InvariantCulture)).Append(':')
              .Append(value.Minute.ToString("D2", CultureInfo.InvariantCulture)).Append(':')
              .Append(value.Second.ToString("D2", CultureInfo.InvariantCulture));
            long fraction = value.Ticks % TimeSpan.TicksPerSecond;
            if (fraction != 0)
            {
                string f = fraction.ToString("D7", CultureInfo.InvariantCulture).TrimEnd('0');
                sb.Append('.').Append(f);
            }
            bool utc = dateTimeOption == XmlDateTimeSerializationMode.Utc
                || (dateTimeOption == XmlDateTimeSerializationMode.RoundtripKind && value.Kind == DateTimeKind.Utc);
            bool local = dateTimeOption == XmlDateTimeSerializationMode.Local
                || (dateTimeOption == XmlDateTimeSerializationMode.RoundtripKind && value.Kind == DateTimeKind.Local);
            if (utc) sb.Append('Z');
            else if (local)
            {
                TimeSpan d = value - value.ToUniversalTime();
                sb.Append(d < TimeSpan.Zero ? '-' : '+');
                d = d.Duration();
                sb.Append(d.Hours.ToString("D2", CultureInfo.InvariantCulture)).Append(':')
                  .Append(d.Minutes.ToString("D2", CultureInfo.InvariantCulture));
            }
            return sb.ToString();
        }

        public static bool ToBoolean(string s)
        {
            s = s.Trim();
            if (s == "true" || s == "1") return true;
            if (s == "false" || s == "0") return false;
            throw new FormatException("The string '" + s + "' is not a valid Boolean value.");
        }
        public static int ToInt32(string s) { return int.Parse(s, NumberStyles.Integer, CultureInfo.InvariantCulture); }
        public static long ToInt64(string s) { return long.Parse(s, NumberStyles.Integer, CultureInfo.InvariantCulture); }
        public static double ToDouble(string s)
        {
            s = s.Trim();
            if (s == "INF") return double.PositiveInfinity;
            if (s == "-INF") return double.NegativeInfinity;
            return double.Parse(s, NumberStyles.Float, CultureInfo.InvariantCulture);
        }
    }

    // ---------- Écriture ----------

    public abstract class XmlWriter : IDisposable
    {
        public abstract void WriteStartElement(string prefix, string localName, string ns);
        public void WriteStartElement(string localName) { WriteStartElement(null, localName, null); }
        public void WriteStartElement(string localName, string ns) { WriteStartElement(null, localName, ns); }
        public abstract void WriteEndElement();
        public abstract void WriteStartAttribute(string prefix, string localName, string ns);
        public abstract void WriteEndAttribute();
        public abstract void WriteString(string text);
        public abstract void WriteCData(string text);
        public abstract void WriteComment(string text);
        public abstract void WriteWhitespace(string ws);
        public abstract void WriteRaw(string data);
        public abstract void Flush();

        public void WriteAttributeString(string localName, string value)
        {
            WriteStartAttribute(null, localName, null);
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

        public void WriteElementString(string localName, string value)
        {
            WriteStartElement(localName);
            if (value != null) WriteString(value);
            WriteEndElement();
        }

        public virtual void Close() { Flush(); }
        public void Dispose() { Dispose(true); }
        protected virtual void Dispose(bool disposing) { Close(); }
    }

    public class XmlTextWriter : XmlWriter
    {
        private readonly TextWriter sortie;
        private readonly Stack<string> ouverts = new Stack<string>();
        private bool baliseOuverte, dansAttribut, contenu;

        public XmlTextWriter(TextWriter w) { sortie = w; Indentation = 2; IndentChar = ' '; }
        public XmlTextWriter(Stream w, Encoding encoding) : this(new StreamWriter(w, encoding ?? Encoding.UTF8)) { }
        public XmlTextWriter(string filename, Encoding encoding) : this(new StreamWriter(filename, false, encoding ?? Encoding.UTF8)) { }

        public Formatting Formatting { get; set; }
        public bool Namespaces { get; set; }
        public int Indentation { get; set; }
        public char IndentChar { get; set; }
        public char QuoteChar { get { return '"'; } set { } }
        public TextWriter BaseStream { get { return sortie; } }

        private void FermerBalise()
        {
            if (!baliseOuverte) return;
            sortie.Write('>');
            baliseOuverte = false;
        }

        private void Indenter()
        {
            if (Formatting != Formatting.Indented) return;
            sortie.Write(Environment.NewLine);
            sortie.Write(new string(IndentChar, Indentation * ouverts.Count));
        }

        private string Qualifier(string prefix, string localName)
        {
            return string.IsNullOrEmpty(prefix) ? localName : prefix + ":" + localName;
        }

        public override void WriteStartElement(string prefix, string localName, string ns)
        {
            FermerBalise();
            if (ouverts.Count > 0 || contenu) Indenter();
            string nom = Qualifier(prefix, localName);
            sortie.Write('<');
            sortie.Write(nom);
            ouverts.Push(nom);
            baliseOuverte = true;
            contenu = true;
        }

        public override void WriteEndElement()
        {
            if (ouverts.Count == 0) throw new InvalidOperationException("There was no XML start tag open.");
            string nom = ouverts.Pop();
            if (baliseOuverte) { sortie.Write(" />"); baliseOuverte = false; return; }
            sortie.Write("</");
            sortie.Write(nom);
            sortie.Write('>');
        }

        public override void WriteStartAttribute(string prefix, string localName, string ns)
        {
            if (!baliseOuverte) throw new InvalidOperationException("Token StartAttribute in state Content would result in an invalid XML document.");
            sortie.Write(' ');
            sortie.Write(Qualifier(prefix, localName));
            sortie.Write("=\"");
            dansAttribut = true;
        }

        public override void WriteEndAttribute()
        {
            sortie.Write('"');
            dansAttribut = false;
        }

        public override void WriteString(string text)
        {
            if (text == null) return;
            if (!dansAttribut) FermerBalise();
            StringBuilder sb = new StringBuilder();
            XmlNode.Echapper(sb, text, dansAttribut);
            sortie.Write(sb.ToString());
        }

        public override void WriteCData(string text)
        {
            FermerBalise();
            sortie.Write("<![CDATA[");
            sortie.Write((text ?? "").Replace("]]>", "]]]]><![CDATA[>"));
            sortie.Write("]]>");
        }

        public override void WriteComment(string text)
        {
            FermerBalise();
            sortie.Write("<!--");
            sortie.Write(text ?? "");
            sortie.Write("-->");
        }

        public override void WriteWhitespace(string ws)
        {
            if (!dansAttribut) FermerBalise();
            sortie.Write(ws ?? "");
        }

        public override void WriteRaw(string data)
        {
            if (!dansAttribut) FermerBalise();
            sortie.Write(data ?? "");
        }

        public override void Flush() { sortie.Flush(); }
        public override void Close() { while (ouverts.Count > 0) WriteEndElement(); sortie.Flush(); }
    }
}
