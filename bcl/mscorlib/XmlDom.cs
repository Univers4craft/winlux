// System.Xml : modèle d'objets du document (lot 7 de #733).
//
// Sources : documentation publique de XmlDocument, XmlNode, XmlElement,
// XmlAttribute et des autres classes du DOM (Microsoft Learn), et la
// recommandation W3C « Document Object Model (DOM) Level 1 Core » pour le
// comportement des nœuds (insertion, retrait, clonage).
//
// Les enfants d'un nœud sont gardés dans une liste ; les attributs d'un
// élément dans sa XmlAttributeCollection. Le texte d'un attribut est une
// simple chaîne (pas de nœuds texte enfants).

using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Xml.XPath;

namespace System.Xml
{
    public enum XmlNodeChangedAction { Insert = 0, Remove = 1, Change = 2 }

    public class XmlNodeChangedEventArgs : EventArgs
    {
        public XmlNodeChangedEventArgs(XmlNode node, XmlNode oldParent, XmlNode newParent, string oldValue, string newValue, XmlNodeChangedAction action)
        {
            Node = node; OldParent = oldParent; NewParent = newParent; OldValue = oldValue; NewValue = newValue; Action = action;
        }

        public XmlNodeChangedAction Action { get; private set; }
        public XmlNode NewParent { get; private set; }
        public string NewValue { get; private set; }
        public XmlNode Node { get; private set; }
        public XmlNode OldParent { get; private set; }
        public string OldValue { get; private set; }
    }

    public delegate void XmlNodeChangedEventHandler(object sender, XmlNodeChangedEventArgs e);

    // ── Listes ──

    public abstract class XmlNodeList : IEnumerable, IDisposable
    {
        protected XmlNodeList() { }
        public abstract int Count { get; }
        public abstract XmlNode Item(int index);
        public abstract IEnumerator GetEnumerator();
        [System.Runtime.CompilerServices.IndexerName("ItemOf")]
        public virtual XmlNode this[int i] { get { return Item(i); } }
        void IDisposable.Dispose() { PrivateDisposeNodeList(); }
        protected virtual void PrivateDisposeNodeList() { }
    }

    internal sealed class ListeNoeuds : XmlNodeList
    {
        private readonly List<XmlNode> _l;
        public ListeNoeuds(List<XmlNode> l) { _l = l; }
        public override int Count { get { return _l.Count; } }
        public override XmlNode Item(int index) { return index >= 0 && index < _l.Count ? _l[index] : null; }

        public override IEnumerator GetEnumerator()
        {
            // Copie : un nœud retiré pendant le parcours ne le dérègle pas.
            return new List<XmlNode>(_l).GetEnumerator();
        }
    }

    public class XmlNamedNodeMap : IEnumerable
    {
        internal readonly List<XmlNode> _l = new List<XmlNode>();
        internal XmlNode _proprietaire;

        internal XmlNamedNodeMap(XmlNode proprietaire) { _proprietaire = proprietaire; }

        public virtual int Count { get { return _l.Count; } }
        public virtual XmlNode Item(int index) { return index >= 0 && index < _l.Count ? _l[index] : null; }

        public virtual XmlNode GetNamedItem(string name)
        {
            for (int i = 0; i < _l.Count; i++) if (_l[i].Name == name) return _l[i];
            return null;
        }

        public virtual XmlNode GetNamedItem(string localName, string namespaceURI)
        {
            if (namespaceURI == null) namespaceURI = string.Empty;
            for (int i = 0; i < _l.Count; i++)
                if (_l[i].LocalName == localName && _l[i].NamespaceURI == namespaceURI) return _l[i];
            return null;
        }

        public virtual XmlNode SetNamedItem(XmlNode node)
        {
            if (node == null) return null;
            for (int i = 0; i < _l.Count; i++)
            {
                if (_l[i].Name == node.Name)
                {
                    XmlNode ancien = _l[i];
                    _l[i] = node;
                    Attacher(node);
                    ancien._parent = null;
                    return ancien;
                }
            }
            _l.Add(node);
            Attacher(node);
            return null;
        }

        internal virtual void Attacher(XmlNode n) { n._parent = _proprietaire; }

        public virtual XmlNode RemoveNamedItem(string name)
        {
            for (int i = 0; i < _l.Count; i++)
                if (_l[i].Name == name) { XmlNode n = _l[i]; _l.RemoveAt(i); n._parent = null; return n; }
            return null;
        }

        public virtual XmlNode RemoveNamedItem(string localName, string namespaceURI)
        {
            XmlNode n = GetNamedItem(localName, namespaceURI);
            if (n != null) { _l.Remove(n); n._parent = null; }
            return n;
        }

        public virtual IEnumerator GetEnumerator() { return new List<XmlNode>(_l).GetEnumerator(); }
    }

    public sealed class XmlAttributeCollection : XmlNamedNodeMap, ICollection
    {
        internal XmlAttributeCollection(XmlElement e) : base(e) { }

        [System.Runtime.CompilerServices.IndexerName("ItemOf")]
        public XmlAttribute this[int i]
        {
            get
            {
                if (i < 0 || i >= _l.Count) throw new ArgumentOutOfRangeException("i");
                return (XmlAttribute)_l[i];
            }
        }

        [System.Runtime.CompilerServices.IndexerName("ItemOf")]
        public XmlAttribute this[string name] { get { return (XmlAttribute)GetNamedItem(name); } }

        [System.Runtime.CompilerServices.IndexerName("ItemOf")]
        public XmlAttribute this[string localName, string namespaceURI] { get { return (XmlAttribute)GetNamedItem(localName, namespaceURI); } }

        internal override void Attacher(XmlNode n) { ((XmlAttribute)n)._element = (XmlElement)_proprietaire; }

        public override XmlNode SetNamedItem(XmlNode node)
        {
            XmlAttribute a = node as XmlAttribute;
            if (a == null) throw new ArgumentException("An attribute node is expected.");
            XmlNode ancien = GetNamedItem(a.LocalName, a.NamespaceURI);
            if (ancien != null)
            {
                int i = _l.IndexOf(ancien);
                _l[i] = a;
                ((XmlAttribute)ancien)._element = null;
            }
            else _l.Add(a);
            Attacher(a);
            return ancien;
        }

        public XmlAttribute Append(XmlAttribute node) { Retirer(node); SetNamedItem(node); return node; }

        public XmlAttribute Prepend(XmlAttribute node)
        {
            Retirer(node);
            XmlNode ancien = GetNamedItem(node.LocalName, node.NamespaceURI);
            if (ancien != null) Remove((XmlAttribute)ancien);
            _l.Insert(0, node);
            Attacher(node);
            return node;
        }

        public XmlAttribute InsertBefore(XmlAttribute newNode, XmlAttribute refNode)
        {
            Retirer(newNode);
            int i = refNode == null ? _l.Count : _l.IndexOf(refNode);
            if (i < 0) throw new ArgumentException("The reference node is not a child of this node.");
            _l.Insert(i, newNode);
            Attacher(newNode);
            return newNode;
        }

        public XmlAttribute InsertAfter(XmlAttribute newNode, XmlAttribute refNode)
        {
            Retirer(newNode);
            int i = refNode == null ? 0 : _l.IndexOf(refNode) + 1;
            if (i < 0) throw new ArgumentException("The reference node is not a child of this node.");
            _l.Insert(i, newNode);
            Attacher(newNode);
            return newNode;
        }

        private void Retirer(XmlAttribute a)
        {
            if (a == null) throw new ArgumentNullException("node");
            if (a._element != null) a._element.Attributes.Remove(a);
        }

        public XmlAttribute Remove(XmlAttribute node)
        {
            if (node != null && _l.Remove(node)) { node._element = null; return node; }
            return null;
        }

        public XmlAttribute RemoveAt(int i)
        {
            if (i < 0 || i >= _l.Count) return null;
            return Remove((XmlAttribute)_l[i]);
        }

        public void RemoveAll()
        {
            for (int i = 0; i < _l.Count; i++) ((XmlAttribute)_l[i])._element = null;
            _l.Clear();
        }

        public void CopyTo(XmlAttribute[] array, int index)
        {
            for (int i = 0; i < _l.Count; i++) array[index + i] = (XmlAttribute)_l[i];
        }

        public void CopyTo(Array array, int index)
        {
            for (int i = 0; i < _l.Count; i++) array.SetValue(_l[i], index + i);
        }

        public bool IsSynchronized { get { return false; } }
        public object SyncRoot { get { return this; } }
        int ICollection.Count { get { return _l.Count; } }
    }

    // ── Nœud ──

    public abstract class XmlNode : ICloneable, IEnumerable, IXPathNavigable
    {
        internal XmlDocument _doc;
        internal XmlNode _parent;
        internal List<XmlNode> _enfants;

        internal XmlNode(XmlDocument doc) { _doc = doc; }

        public abstract string Name { get; }
        public abstract string LocalName { get; }
        public abstract XmlNodeType NodeType { get; }
        public abstract XmlNode CloneNode(bool deep);
        public abstract void WriteTo(XmlWriter w);
        public abstract void WriteContentTo(XmlWriter w);

        public virtual string Value
        {
            get { return null; }
            set { throw new InvalidOperationException(string.Concat("Cannot set a value on node type '", NodeType.ToString(), "'.")); }
        }

        public virtual string NamespaceURI { get { return string.Empty; } }
        public virtual string Prefix { get { return string.Empty; } set { } }
        public virtual XmlDocument OwnerDocument { get { return _doc; } }
        public virtual XmlNode ParentNode { get { return _parent; } }
        public virtual XmlAttributeCollection Attributes { get { return null; } }
        public virtual bool IsReadOnly { get { return false; } }
        public virtual string BaseURI { get { return _parent != null ? _parent.BaseURI : string.Empty; } }
        public virtual XmlNode PreviousText { get { return null; } }

        internal virtual bool PeutAvoirEnfants { get { return false; } }

        internal List<XmlNode> Enfants
        {
            get
            {
                if (_enfants == null) _enfants = new List<XmlNode>();
                return _enfants;
            }
        }

        public virtual XmlNodeList ChildNodes { get { return new ListeNoeuds(Enfants); } }
        public virtual bool HasChildNodes { get { return _enfants != null && _enfants.Count > 0; } }
        public virtual XmlNode FirstChild { get { return HasChildNodes ? _enfants[0] : null; } }
        public virtual XmlNode LastChild { get { return HasChildNodes ? _enfants[_enfants.Count - 1] : null; } }

        public virtual XmlNode NextSibling
        {
            get
            {
                if (_parent == null || _parent._enfants == null) return null;
                int i = _parent._enfants.IndexOf(this);
                return i >= 0 && i + 1 < _parent._enfants.Count ? _parent._enfants[i + 1] : null;
            }
        }

        public virtual XmlNode PreviousSibling
        {
            get
            {
                if (_parent == null || _parent._enfants == null) return null;
                int i = _parent._enfants.IndexOf(this);
                return i > 0 ? _parent._enfants[i - 1] : null;
            }
        }

        public virtual XmlElement this[string name]
        {
            get
            {
                if (_enfants == null) return null;
                for (int i = 0; i < _enfants.Count; i++)
                {
                    XmlElement e = _enfants[i] as XmlElement;
                    if (e != null && e.Name == name) return e;
                }
                return null;
            }
        }

        public virtual XmlElement this[string localname, string ns]
        {
            get
            {
                if (_enfants == null) return null;
                for (int i = 0; i < _enfants.Count; i++)
                {
                    XmlElement e = _enfants[i] as XmlElement;
                    if (e != null && e.LocalName == localname && e.NamespaceURI == ns) return e;
                }
                return null;
            }
        }

        // ── Texte ──

        public virtual string InnerText
        {
            get
            {
                if (_enfants == null) return Value ?? string.Empty;
                StringBuilder sb = new StringBuilder();
                Texte(sb);
                return sb.ToString();
            }
            set
            {
                if (!PeutAvoirEnfants) { Value = value; return; }
                RemoveChildren();
                if (!string.IsNullOrEmpty(value)) AppendChild(OwnerDocument.CreateTextNode(value));
            }
        }

        internal void Texte(StringBuilder sb)
        {
            if (_enfants == null) return;
            for (int i = 0; i < _enfants.Count; i++)
            {
                XmlNode n = _enfants[i];
                switch (n.NodeType)
                {
                    case XmlNodeType.Text:
                    case XmlNodeType.CDATA:
                    case XmlNodeType.Whitespace:
                    case XmlNodeType.SignificantWhitespace:
                        sb.Append(n.Value);
                        break;
                    case XmlNodeType.Element:
                    case XmlNodeType.EntityReference:
                    case XmlNodeType.DocumentFragment:
                        n.Texte(sb);
                        break;
                }
            }
        }

        public virtual string InnerXml
        {
            get
            {
                StringWriter sw = new StringWriter(CultureInfo.InvariantCulture);
                XmlWriter w = XmlWriter.CreerFragment(sw);
                WriteContentTo(w);
                w.Flush();
                return sw.ToString();
            }
            set { throw new InvalidOperationException("Cannot set the 'InnerXml' for the current node because it is either read-only or cannot have children."); }
        }

        public virtual string OuterXml
        {
            get
            {
                StringWriter sw = new StringWriter(CultureInfo.InvariantCulture);
                XmlWriter w = XmlWriter.CreerFragment(sw);
                WriteTo(w);
                w.Flush();
                return sw.ToString();
            }
        }

        // ── Arbre ──

        internal virtual bool AccepteEnfant(XmlNode n)
        {
            return PeutAvoirEnfants && n.NodeType != XmlNodeType.Attribute && n.NodeType != XmlNodeType.Document;
        }

        private void Verifier(XmlNode n)
        {
            if (n == null) throw new ArgumentNullException("newChild");
            if (!AccepteEnfant(n))
                throw new InvalidOperationException(string.Concat("The specified node cannot be inserted as the valid child of this node, because the specified node is the wrong type."));
            XmlDocument doc = this as XmlDocument ?? _doc;
            if (n._doc != doc && n.NodeType != XmlNodeType.DocumentFragment)
                throw new ArgumentException("The node to be inserted is from a different document context.");
            for (XmlNode a = this; a != null; a = a._parent)
                if (a == n) throw new ArgumentException("The new child element is an ancestor of the current node.");
        }

        private void Inserer(int i, XmlNode n)
        {
            if (n.NodeType == XmlNodeType.DocumentFragment)
            {
                List<XmlNode> l = new List<XmlNode>(n.Enfants);
                n.Enfants.Clear();
                for (int k = 0; k < l.Count; k++)
                {
                    l[k]._parent = null;
                    Inserer(i + k, l[k]);
                }
                return;
            }
            if (n._parent != null) n._parent.RemoveChild(n);
            Enfants.Insert(i, n);
            n._parent = this;
            ApresAjout();
        }

        internal virtual void ApresAjout() { }

        public virtual XmlNode AppendChild(XmlNode newChild)
        {
            Verifier(newChild);
            if (newChild._parent == this) Enfants.Remove(newChild);
            Inserer(Enfants.Count, newChild);
            return newChild;
        }

        public virtual XmlNode PrependChild(XmlNode newChild)
        {
            Verifier(newChild);
            if (newChild._parent == this) Enfants.Remove(newChild);
            Inserer(0, newChild);
            return newChild;
        }

        public virtual XmlNode InsertBefore(XmlNode newChild, XmlNode refChild)
        {
            if (refChild == null) return AppendChild(newChild);
            Verifier(newChild);
            if (newChild == refChild) return newChild;
            if (newChild._parent == this) Enfants.Remove(newChild);
            int i = Enfants.IndexOf(refChild);
            if (i < 0) throw new ArgumentException("The reference node is not a child of this node.");
            Inserer(i, newChild);
            return newChild;
        }

        public virtual XmlNode InsertAfter(XmlNode newChild, XmlNode refChild)
        {
            if (refChild == null) return PrependChild(newChild);
            Verifier(newChild);
            if (newChild == refChild) return newChild;
            if (newChild._parent == this) Enfants.Remove(newChild);
            int i = Enfants.IndexOf(refChild);
            if (i < 0) throw new ArgumentException("The reference node is not a child of this node.");
            Inserer(i + 1, newChild);
            return newChild;
        }

        public virtual XmlNode RemoveChild(XmlNode oldChild)
        {
            if (oldChild == null || _enfants == null || !_enfants.Remove(oldChild))
                throw new ArgumentException("The node to be removed is not a child of this node.");
            oldChild._parent = null;
            return oldChild;
        }

        public virtual XmlNode ReplaceChild(XmlNode newChild, XmlNode oldChild)
        {
            XmlNode suivant = oldChild == null ? null : oldChild.NextSibling;
            RemoveChild(oldChild);
            InsertBefore(newChild, suivant);
            return oldChild;
        }

        internal void RemoveChildren()
        {
            if (_enfants == null) return;
            for (int i = 0; i < _enfants.Count; i++) _enfants[i]._parent = null;
            _enfants.Clear();
        }

        public virtual void RemoveAll()
        {
            RemoveChildren();
            if (Attributes != null) Attributes.RemoveAll();
        }

        public virtual void Normalize()
        {
            if (_enfants == null) return;
            for (int i = 0; i < _enfants.Count; i++)
            {
                XmlNode n = _enfants[i];
                if (n.NodeType == XmlNodeType.Element) n.Normalize();
                else if (n.NodeType == XmlNodeType.Text && i + 1 < _enfants.Count && _enfants[i + 1].NodeType == XmlNodeType.Text)
                {
                    ((XmlText)n).Data = n.Value + _enfants[i + 1].Value;
                    RemoveChild(_enfants[i + 1]);
                    i--;
                }
            }
        }

        public virtual bool Supports(string feature, string version) { return string.Equals(feature, "XML", StringComparison.OrdinalIgnoreCase); }

        public virtual XmlNode Clone() { return CloneNode(true); }
        object ICloneable.Clone() { return CloneNode(true); }

        internal void CopierEnfants(XmlNode copie, bool deep)
        {
            if (!deep || _enfants == null) return;
            for (int i = 0; i < _enfants.Count; i++)
            {
                XmlNode c = _enfants[i].CloneNode(true);
                copie.Enfants.Add(c);
                c._parent = copie;
            }
        }

        internal void FixerDocument(XmlDocument d)
        {
            _doc = d;
            if (Attributes != null)
                for (int i = 0; i < Attributes.Count; i++) Attributes[i]._doc = d;
            if (_enfants != null)
                for (int i = 0; i < _enfants.Count; i++) _enfants[i].FixerDocument(d);
        }

        public IEnumerator GetEnumerator() { return ChildNodes.GetEnumerator(); }

        // ── Espaces de noms ──

        public virtual string GetNamespaceOfPrefix(string prefix)
        {
            if (prefix == null) prefix = string.Empty;
            if (prefix == "xml") return XmlNamespaceManager.NsXml;
            if (prefix == "xmlns") return XmlNamespaceManager.NsXmlns;
            for (XmlNode n = this; n != null; n = n is XmlAttribute ? ((XmlAttribute)n).OwnerElement : n._parent)
            {
                XmlElement e = n as XmlElement;
                if (e == null) continue;
                if (e.Prefix == prefix && e.NamespaceURI.Length > 0) return e.NamespaceURI;
                XmlAttribute a = prefix.Length == 0 ? e.Attributes["xmlns"] : e.Attributes[string.Concat("xmlns:", prefix)];
                if (a != null) return a.Value;
            }
            return string.Empty;
        }

        public virtual string GetPrefixOfNamespace(string namespaceURI)
        {
            for (XmlNode n = this; n != null; n = n is XmlAttribute ? ((XmlAttribute)n).OwnerElement : n._parent)
            {
                XmlElement e = n as XmlElement;
                if (e == null) continue;
                if (e.NamespaceURI == namespaceURI) return e.Prefix;
                for (int i = 0; i < e.Attributes.Count; i++)
                {
                    XmlAttribute a = e.Attributes[i];
                    if (a.Prefix == "xmlns" && a.Value == namespaceURI) return a.LocalName;
                }
            }
            return string.Empty;
        }

        internal void PorteeNs(XmlTextReader r)
        {
            // Déclarations des ancêtres, de la plus lointaine à la plus proche.
            List<XmlElement> chaine = new List<XmlElement>();
            for (XmlNode n = this; n != null; n = n._parent)
                if (n is XmlElement) chaine.Add((XmlElement)n);
            for (int k = chaine.Count - 1; k >= 0; k--)
            {
                XmlElement e = chaine[k];
                if (e.NamespaceURI.Length > 0) r.DeclarerPortee(e.Prefix, e.NamespaceURI);
                for (int i = 0; i < e.Attributes.Count; i++)
                {
                    XmlAttribute a = e.Attributes[i];
                    if (a.Name == "xmlns") r.DeclarerPortee(string.Empty, a.Value);
                    else if (a.Prefix == "xmlns") r.DeclarerPortee(a.LocalName, a.Value);
                }
            }
        }

        // ── XPath ──

        public virtual XPathNavigator CreateNavigator()
        {
            XmlDocument d = this as XmlDocument ?? _doc;
            return new NavigateurDom(this, d);
        }

        public XmlNodeList SelectNodes(string xpath) { return SelectNodes(xpath, null); }

        public XmlNodeList SelectNodes(string xpath, XmlNamespaceManager nsmgr)
        {
            return new ListeNoeuds(MoteurXPath.SelectionnerNoeuds(this, xpath, nsmgr));
        }

        public XmlNode SelectSingleNode(string xpath) { return SelectSingleNode(xpath, null); }

        public XmlNode SelectSingleNode(string xpath, XmlNamespaceManager nsmgr)
        {
            List<XmlNode> l = MoteurXPath.SelectionnerNoeuds(this, xpath, nsmgr);
            return l.Count > 0 ? l[0] : null;
        }
    }

    public abstract class XmlLinkedNode : XmlNode
    {
        internal XmlLinkedNode(XmlDocument doc) : base(doc) { }
    }

    // ── Caractères ──

    public abstract class XmlCharacterData : XmlLinkedNode
    {
        private string _data;

        protected internal XmlCharacterData(string data, XmlDocument doc) : base(doc) { _data = data ?? string.Empty; }

        public virtual string Data { get { return _data; } set { _data = value ?? string.Empty; } }
        public virtual int Length { get { return _data.Length; } }
        public override string Value { get { return _data; } set { Data = value; } }
        public override string InnerText { get { return _data; } set { Data = value; } }

        public virtual void AppendData(string strData) { Data = _data + strData; }
        public virtual void DeleteData(int offset, int count) { Data = _data.Remove(offset, Math.Min(count, _data.Length - offset)); }
        public virtual void InsertData(int offset, string strData) { Data = _data.Insert(offset, strData); }
        public virtual void ReplaceData(int offset, int count, string strData) { DeleteData(offset, count); InsertData(offset, strData); }
        public virtual string Substring(int offset, int count) { return _data.Substring(offset, Math.Min(count, _data.Length - offset)); }

        public override void WriteContentTo(XmlWriter w) { }
    }

    public class XmlText : XmlCharacterData
    {
        protected internal XmlText(string strData, XmlDocument doc) : base(strData, doc) { }
        public override string Name { get { return "#text"; } }
        public override string LocalName { get { return "#text"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Text; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateTextNode(Data); }
        public override void WriteTo(XmlWriter w) { w.WriteString(Data); }

        public virtual XmlText SplitText(int offset)
        {
            XmlText suite = OwnerDocument.CreateTextNode(Data.Substring(offset));
            Data = Data.Substring(0, offset);
            if (ParentNode != null) ParentNode.InsertAfter(suite, this);
            return suite;
        }
    }

    public class XmlCDataSection : XmlCharacterData
    {
        protected internal XmlCDataSection(string data, XmlDocument doc) : base(data, doc) { }
        public override string Name { get { return "#cdata-section"; } }
        public override string LocalName { get { return "#cdata-section"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.CDATA; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateCDataSection(Data); }
        public override void WriteTo(XmlWriter w) { w.WriteCData(Data); }
    }

    public class XmlComment : XmlCharacterData
    {
        protected internal XmlComment(string comment, XmlDocument doc) : base(comment, doc) { }
        public override string Name { get { return "#comment"; } }
        public override string LocalName { get { return "#comment"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Comment; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateComment(Data); }
        public override void WriteTo(XmlWriter w) { w.WriteComment(Data); }
    }

    public class XmlWhitespace : XmlCharacterData
    {
        protected internal XmlWhitespace(string strData, XmlDocument doc) : base(strData, doc) { }
        public override string Name { get { return "#whitespace"; } }
        public override string LocalName { get { return "#whitespace"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Whitespace; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateWhitespace(Data); }
        public override void WriteTo(XmlWriter w) { w.WriteWhitespace(Data); }
    }

    public class XmlSignificantWhitespace : XmlCharacterData
    {
        protected internal XmlSignificantWhitespace(string strData, XmlDocument doc) : base(strData, doc) { }
        public override string Name { get { return "#significant-whitespace"; } }
        public override string LocalName { get { return "#significant-whitespace"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.SignificantWhitespace; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateSignificantWhitespace(Data); }
        public override void WriteTo(XmlWriter w) { w.WriteWhitespace(Data); }
    }

    public class XmlProcessingInstruction : XmlLinkedNode
    {
        private readonly string _cible;
        private string _data;

        protected internal XmlProcessingInstruction(string target, string data, XmlDocument doc) : base(doc)
        {
            _cible = target;
            _data = data ?? string.Empty;
        }

        public string Target { get { return _cible; } }
        public string Data { get { return _data; } set { _data = value ?? string.Empty; } }
        public override string Name { get { return _cible; } }
        public override string LocalName { get { return _cible; } }
        public override string Value { get { return _data; } set { Data = value; } }
        public override string InnerText { get { return _data; } set { Data = value; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.ProcessingInstruction; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateProcessingInstruction(_cible, _data); }
        public override void WriteTo(XmlWriter w) { w.WriteProcessingInstruction(_cible, _data); }
        public override void WriteContentTo(XmlWriter w) { }
    }

    public class XmlDeclaration : XmlLinkedNode
    {
        private string _encodage = string.Empty, _autonome = string.Empty;

        protected internal XmlDeclaration(string version, string encoding, string standalone, XmlDocument doc) : base(doc)
        {
            if (version != "1.0") throw new ArgumentException("Wrong XML version information. The XML must match production \"VersionNum ::= '1.' [0-9]+\".");
            Encoding = encoding;
            Standalone = standalone;
        }

        public string Version { get { return "1.0"; } }
        public string Encoding { get { return _encodage; } set { _encodage = value ?? string.Empty; } }

        public string Standalone
        {
            get { return _autonome; }
            set
            {
                if (value == null) value = string.Empty;
                if (value.Length != 0 && value != "yes" && value != "no")
                    throw new ArgumentException("Wrong value for the XML declaration standalone attribute of '" + value + "'.");
                _autonome = value;
            }
        }

        public override string Name { get { return "xml"; } }
        public override string LocalName { get { return "xml"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.XmlDeclaration; } }

        public override string Value
        {
            get
            {
                StringBuilder sb = new StringBuilder("version=\"1.0\"");
                if (_encodage.Length > 0) { sb.Append(" encoding=\""); sb.Append(_encodage); sb.Append('"'); }
                if (_autonome.Length > 0) { sb.Append(" standalone=\""); sb.Append(_autonome); sb.Append('"'); }
                return sb.ToString();
            }
            set { }
        }

        public override string InnerText { get { return Value; } set { } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateXmlDeclaration("1.0", _encodage, _autonome); }
        public override void WriteTo(XmlWriter w) { w.WriteProcessingInstruction("xml", Value); }
        public override void WriteContentTo(XmlWriter w) { }
    }

    public class XmlDocumentType : XmlLinkedNode
    {
        private readonly string _nom, _public, _systeme, _sousEnsemble;

        protected internal XmlDocumentType(string name, string publicId, string systemId, string internalSubset, XmlDocument doc) : base(doc)
        {
            _nom = name;
            _public = publicId;
            _systeme = systemId;
            _sousEnsemble = internalSubset;
        }

        public string PublicId { get { return _public; } }
        public string SystemId { get { return _systeme; } }
        public string InternalSubset { get { return _sousEnsemble; } }
        public override string Name { get { return _nom; } }
        public override string LocalName { get { return _nom; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.DocumentType; } }
        public override bool IsReadOnly { get { return true; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateDocumentType(_nom, _public, _systeme, _sousEnsemble); }
        public override void WriteTo(XmlWriter w) { w.WriteDocType(_nom, _public, _systeme, _sousEnsemble); }
        public override void WriteContentTo(XmlWriter w) { }
    }

    public class XmlDocumentFragment : XmlNode
    {
        protected internal XmlDocumentFragment(XmlDocument ownerDocument) : base(ownerDocument) { }
        public override string Name { get { return "#document-fragment"; } }
        public override string LocalName { get { return "#document-fragment"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.DocumentFragment; } }
        public override XmlNode ParentNode { get { return null; } }
        internal override bool PeutAvoirEnfants { get { return true; } }

        public override XmlNode CloneNode(bool deep)
        {
            XmlDocumentFragment f = OwnerDocument.CreateDocumentFragment();
            CopierEnfants(f, deep);
            return f;
        }

        public override string InnerXml
        {
            get { return base.InnerXml; }
            set
            {
                RemoveChildren();
                OwnerDocument.ChargerFragment(this, value);
            }
        }

        public override void WriteTo(XmlWriter w) { WriteContentTo(w); }

        public override void WriteContentTo(XmlWriter w)
        {
            if (_enfants == null) return;
            for (int i = 0; i < _enfants.Count; i++) _enfants[i].WriteTo(w);
        }
    }

    // ── Attribut ──

    public class XmlAttribute : XmlNode
    {
        private readonly string _prefixe, _local, _uri;
        private string _valeur = string.Empty;
        internal XmlElement _element;

        protected internal XmlAttribute(string prefix, string localName, string namespaceURI, XmlDocument doc) : base(doc)
        {
            _prefixe = prefix ?? string.Empty;
            _local = localName;
            _uri = namespaceURI ?? string.Empty;
        }

        public override string Name { get { return _prefixe.Length == 0 ? _local : string.Concat(_prefixe, ":", _local); } }
        public override string LocalName { get { return _local; } }
        public override string NamespaceURI { get { return _uri; } }
        public override string Prefix { get { return _prefixe; } set { } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Attribute; } }
        public override XmlNode ParentNode { get { return null; } }
        public virtual XmlElement OwnerElement { get { return _element; } }
        public virtual bool Specified { get { return true; } }
        public override string Value { get { return _valeur; } set { _valeur = value ?? string.Empty; } }
        public override string InnerText { get { return _valeur; } set { Value = value; } }

        public override string InnerXml
        {
            get { return XmlTextWriter.EchapperAttribut(_valeur, '"', NewLineHandling.Replace); }
            set
            {
                XmlTextReader r = new XmlTextReader(new StringReader(string.Concat("<a v=\"", value, "\"/>")));
                r.Read();
                _valeur = r.GetAttribute("v");
            }
        }

        public override XmlNode CloneNode(bool deep)
        {
            XmlAttribute a = OwnerDocument.CreateAttribute(_prefixe, _local, _uri);
            a._valeur = _valeur;
            return a;
        }

        public override void WriteTo(XmlWriter w)
        {
            w.WriteStartAttribute(_prefixe, _local, _uri);
            w.WriteString(_valeur);
            w.WriteEndAttribute();
        }

        public override void WriteContentTo(XmlWriter w) { w.WriteString(_valeur); }

        public override XmlNode AppendChild(XmlNode newChild)
        {
            if (newChild == null) throw new ArgumentNullException("newChild");
            _valeur += newChild.Value;
            return newChild;
        }
    }

    // ── Élément ──

    public class XmlElement : XmlLinkedNode
    {
        private readonly string _prefixe, _local, _uri;
        private readonly XmlAttributeCollection _attrs;
        private bool _vide = true;

        protected internal XmlElement(string prefix, string localName, string namespaceURI, XmlDocument doc) : base(doc)
        {
            _prefixe = prefix ?? string.Empty;
            _local = localName;
            _uri = namespaceURI ?? string.Empty;
            _attrs = new XmlAttributeCollection(this);
        }

        public override string Name { get { return _prefixe.Length == 0 ? _local : string.Concat(_prefixe, ":", _local); } }
        public override string LocalName { get { return _local; } }
        public override string NamespaceURI { get { return _uri; } }
        public override string Prefix { get { return _prefixe; } set { } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Element; } }
        public override XmlAttributeCollection Attributes { get { return _attrs; } }
        public virtual bool HasAttributes { get { return _attrs.Count > 0; } }
        internal override bool PeutAvoirEnfants { get { return true; } }

        internal override bool AccepteEnfant(XmlNode n)
        {
            XmlNodeType t = n.NodeType;
            return t != XmlNodeType.Attribute && t != XmlNodeType.Document && t != XmlNodeType.DocumentType && t != XmlNodeType.XmlDeclaration;
        }

        internal override void ApresAjout() { _vide = false; }

        public bool IsEmpty
        {
            get { return _vide && !HasChildNodes; }
            set
            {
                if (value) RemoveChildren();
                _vide = value;
            }
        }

        public override string InnerText
        {
            get { return base.InnerText; }
            set
            {
                RemoveChildren();
                if (!string.IsNullOrEmpty(value)) AppendChild(OwnerDocument.CreateTextNode(value));
                else _vide = false;
            }
        }

        public override string InnerXml
        {
            get { return base.InnerXml; }
            set
            {
                RemoveChildren();
                _vide = false;
                OwnerDocument.ChargerFragment(this, value);
            }
        }

        public virtual string GetAttribute(string name)
        {
            XmlAttribute a = _attrs[name];
            return a != null ? a.Value : string.Empty;
        }

        public virtual string GetAttribute(string localName, string namespaceURI)
        {
            XmlAttribute a = _attrs[localName, namespaceURI];
            return a != null ? a.Value : string.Empty;
        }

        public virtual void SetAttribute(string name, string value)
        {
            XmlAttribute a = _attrs[name];
            if (a == null)
            {
                a = OwnerDocument.CreateAttribute(name);
                _attrs.Append(a);
            }
            a.Value = value;
        }

        public virtual string SetAttribute(string localName, string namespaceURI, string value)
        {
            XmlAttribute a = _attrs[localName, namespaceURI];
            if (a == null)
            {
                a = OwnerDocument.CreateAttribute(string.Empty, localName, namespaceURI);
                if (!string.IsNullOrEmpty(namespaceURI))
                {
                    string p = GetPrefixOfNamespace(namespaceURI);
                    if (p.Length > 0) a = OwnerDocument.CreateAttribute(p, localName, namespaceURI);
                }
                _attrs.Append(a);
            }
            a.Value = value;
            return value;
        }

        public virtual bool HasAttribute(string name) { return _attrs[name] != null; }
        public virtual bool HasAttribute(string localName, string namespaceURI) { return _attrs[localName, namespaceURI] != null; }
        public virtual void RemoveAttribute(string name) { _attrs.RemoveNamedItem(name); }
        public virtual void RemoveAttribute(string localName, string namespaceURI) { _attrs.RemoveNamedItem(localName, namespaceURI); }
        public virtual XmlNode RemoveAttributeAt(int i) { return _attrs.RemoveAt(i); }
        public virtual void RemoveAllAttributes() { _attrs.RemoveAll(); }
        public virtual XmlAttribute GetAttributeNode(string name) { return _attrs[name]; }
        public virtual XmlAttribute GetAttributeNode(string localName, string namespaceURI) { return _attrs[localName, namespaceURI]; }
        public virtual XmlAttribute SetAttributeNode(XmlAttribute newAttr) { return (XmlAttribute)_attrs.SetNamedItem(newAttr); }

        public virtual XmlAttribute SetAttributeNode(string localName, string namespaceURI)
        {
            XmlAttribute a = _attrs[localName, namespaceURI];
            if (a == null)
            {
                a = OwnerDocument.CreateAttribute(string.Empty, localName, namespaceURI);
                _attrs.Append(a);
            }
            return a;
        }

        public virtual XmlAttribute RemoveAttributeNode(XmlAttribute oldAttr) { return _attrs.Remove(oldAttr); }
        public virtual XmlAttribute RemoveAttributeNode(string localName, string namespaceURI) { return (XmlAttribute)_attrs.RemoveNamedItem(localName, namespaceURI); }

        public override void RemoveAll()
        {
            base.RemoveAll();
            _vide = true;
        }

        public virtual XmlNodeList GetElementsByTagName(string name)
        {
            List<XmlNode> l = new List<XmlNode>();
            XmlDocument.Descendants(this, name, null, false, l);
            return new ListeNoeuds(l);
        }

        public virtual XmlNodeList GetElementsByTagName(string localName, string namespaceURI)
        {
            List<XmlNode> l = new List<XmlNode>();
            XmlDocument.Descendants(this, localName, namespaceURI, true, l);
            return new ListeNoeuds(l);
        }

        public override XmlNode CloneNode(bool deep)
        {
            XmlElement e = OwnerDocument.CreateElement(_prefixe, _local, _uri);
            for (int i = 0; i < _attrs.Count; i++) e._attrs.Append((XmlAttribute)_attrs[i].CloneNode(true));
            CopierEnfants(e, deep);
            e._vide = deep ? _vide : true;
            return e;
        }

        public override void WriteTo(XmlWriter w)
        {
            w.WriteStartElement(_prefixe, _local, _uri);
            for (int i = 0; i < _attrs.Count; i++) _attrs[i].WriteTo(w);
            if (IsEmpty) w.WriteEndElement();
            else
            {
                WriteContentTo(w);
                w.WriteFullEndElement();
            }
        }

        public override void WriteContentTo(XmlWriter w)
        {
            if (_enfants == null) return;
            for (int i = 0; i < _enfants.Count; i++) _enfants[i].WriteTo(w);
        }
    }

    public class XmlEntityReference : XmlLinkedNode
    {
        private readonly string _nom;
        protected internal XmlEntityReference(string name, XmlDocument doc) : base(doc) { _nom = name; }
        public override string Name { get { return _nom; } }
        public override string LocalName { get { return _nom; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.EntityReference; } }
        public override XmlNode CloneNode(bool deep) { return OwnerDocument.CreateEntityReference(_nom); }
        public override void WriteTo(XmlWriter w) { w.WriteEntityRef(_nom); }
        public override void WriteContentTo(XmlWriter w) { }
    }

    public class XmlImplementation
    {
        public XmlImplementation() { }
        public bool HasFeature(string strFeature, string strVersion) { return string.Equals(strFeature, "XML", StringComparison.OrdinalIgnoreCase); }
        public virtual XmlDocument CreateDocument() { return new XmlDocument(); }
    }

    // ── Document ──

    public class XmlDocument : XmlNode
    {
        private readonly XmlNameTable _noms;
        private string _base = string.Empty;

        public XmlDocument() : this(new NameTable()) { }
        public XmlDocument(XmlNameTable nt) : base(null) { _noms = nt ?? new NameTable(); }
        protected internal XmlDocument(XmlImplementation imp) : this(new NameTable()) { }

        public override string Name { get { return "#document"; } }
        public override string LocalName { get { return "#document"; } }
        public override XmlNodeType NodeType { get { return XmlNodeType.Document; } }
        public override XmlDocument OwnerDocument { get { return null; } }
        public override XmlNode ParentNode { get { return null; } }
        public override string BaseURI { get { return _base; } }
        internal override bool PeutAvoirEnfants { get { return true; } }

        public XmlNameTable NameTable { get { return _noms; } }
        public XmlImplementation Implementation { get { return new XmlImplementation(); } }
        public bool PreserveWhitespace { get; set; }
        public virtual XmlResolver XmlResolver { set { } }
        public System.Xml.Schema.XmlSchemaSet Schemas { get; set; }

        public event XmlNodeChangedEventHandler NodeChanged { add { } remove { } }
        public event XmlNodeChangedEventHandler NodeChanging { add { } remove { } }
        public event XmlNodeChangedEventHandler NodeInserted { add { } remove { } }
        public event XmlNodeChangedEventHandler NodeInserting { add { } remove { } }
        public event XmlNodeChangedEventHandler NodeRemoved { add { } remove { } }
        public event XmlNodeChangedEventHandler NodeRemoving { add { } remove { } }

        internal override bool AccepteEnfant(XmlNode n)
        {
            XmlNodeType t = n.NodeType;
            if (t == XmlNodeType.Element) return DocumentElement == null || n._parent == this;
            return t == XmlNodeType.Comment || t == XmlNodeType.ProcessingInstruction || t == XmlNodeType.XmlDeclaration
                || t == XmlNodeType.DocumentType || t == XmlNodeType.Whitespace || t == XmlNodeType.SignificantWhitespace
                || t == XmlNodeType.DocumentFragment;
        }

        public XmlElement DocumentElement
        {
            get
            {
                if (_enfants == null) return null;
                for (int i = 0; i < _enfants.Count; i++)
                    if (_enfants[i] is XmlElement) return (XmlElement)_enfants[i];
                return null;
            }
        }

        public virtual XmlDocumentType DocumentType
        {
            get
            {
                if (_enfants == null) return null;
                for (int i = 0; i < _enfants.Count; i++)
                    if (_enfants[i] is XmlDocumentType) return (XmlDocumentType)_enfants[i];
                return null;
            }
        }

        public override string InnerText
        {
            get { return base.InnerText; }
            set { throw new InvalidOperationException("The 'InnerText' of a 'Document' node is read-only and cannot be set."); }
        }

        public override string InnerXml
        {
            get { return base.InnerXml; }
            set { LoadXml(value); }
        }

        // ── Création ──

        private static void Decouper(string nom, out string prefixe, out string local)
        {
            int k = nom.IndexOf(':');
            if (k > 0) { prefixe = nom.Substring(0, k); local = nom.Substring(k + 1); }
            else { prefixe = string.Empty; local = nom; }
        }

        public XmlElement CreateElement(string name)
        {
            string p, l;
            Decouper(name, out p, out l);
            return CreateElement(p, l, string.Empty);
        }

        public XmlElement CreateElement(string qualifiedName, string namespaceURI)
        {
            string p, l;
            Decouper(qualifiedName, out p, out l);
            return CreateElement(p, l, namespaceURI);
        }

        public virtual XmlElement CreateElement(string prefix, string localName, string namespaceURI)
        {
            if (string.IsNullOrEmpty(localName)) throw new ArgumentException("The local name for elements or attributes cannot be null or an empty string.");
            return new XmlElement(prefix == null ? string.Empty : _noms.Add(prefix), _noms.Add(localName), namespaceURI, this);
        }

        public XmlAttribute CreateAttribute(string name)
        {
            string p, l;
            Decouper(name, out p, out l);
            string uri = string.Empty;
            if (name == "xmlns" || p == "xmlns") uri = XmlNamespaceManager.NsXmlns;
            else if (p == "xml") uri = XmlNamespaceManager.NsXml;
            return CreateAttribute(p, l, uri);
        }

        public XmlAttribute CreateAttribute(string qualifiedName, string namespaceURI)
        {
            string p, l;
            Decouper(qualifiedName, out p, out l);
            return CreateAttribute(p, l, namespaceURI);
        }

        public virtual XmlAttribute CreateAttribute(string prefix, string localName, string namespaceURI)
        {
            return new XmlAttribute(prefix == null ? string.Empty : _noms.Add(prefix), _noms.Add(localName), namespaceURI, this);
        }

        public virtual XmlText CreateTextNode(string text) { return new XmlText(text, this); }
        public virtual XmlCDataSection CreateCDataSection(string data) { return new XmlCDataSection(data, this); }
        public virtual XmlComment CreateComment(string data) { return new XmlComment(data, this); }
        public virtual XmlWhitespace CreateWhitespace(string text) { return new XmlWhitespace(text, this); }
        public virtual XmlSignificantWhitespace CreateSignificantWhitespace(string text) { return new XmlSignificantWhitespace(text, this); }
        public virtual XmlProcessingInstruction CreateProcessingInstruction(string target, string data) { return new XmlProcessingInstruction(target, data, this); }
        public virtual XmlDeclaration CreateXmlDeclaration(string version, string encoding, string standalone) { return new XmlDeclaration(version, encoding, standalone, this); }
        public virtual XmlDocumentFragment CreateDocumentFragment() { return new XmlDocumentFragment(this); }
        public virtual XmlDocumentType CreateDocumentType(string name, string publicId, string systemId, string internalSubset) { return new XmlDocumentType(name, publicId, systemId, internalSubset, this); }
        public virtual XmlEntityReference CreateEntityReference(string name) { return new XmlEntityReference(name, this); }

        public virtual XmlNode CreateNode(XmlNodeType type, string name, string namespaceURI)
        {
            switch (type)
            {
                case XmlNodeType.Element: return CreateElement(name, namespaceURI);
                case XmlNodeType.Attribute: return CreateAttribute(name, namespaceURI);
                case XmlNodeType.Text: return CreateTextNode(string.Empty);
                case XmlNodeType.CDATA: return CreateCDataSection(string.Empty);
                case XmlNodeType.Comment: return CreateComment(string.Empty);
                case XmlNodeType.ProcessingInstruction: return CreateProcessingInstruction(name, string.Empty);
                case XmlNodeType.XmlDeclaration: return CreateXmlDeclaration("1.0", null, null);
                case XmlNodeType.DocumentFragment: return CreateDocumentFragment();
                case XmlNodeType.Whitespace: return CreateWhitespace(string.Empty);
                case XmlNodeType.SignificantWhitespace: return CreateSignificantWhitespace(string.Empty);
                case XmlNodeType.Document: return new XmlDocument();
                case XmlNodeType.EntityReference: return CreateEntityReference(name);
            }
            throw new ArgumentException(string.Concat("Cannot create node of type ", type.ToString(), "."));
        }

        public virtual XmlNode CreateNode(string nodeTypeString, string name, string namespaceURI)
        {
            XmlNodeType t;
            switch (nodeTypeString)
            {
                case "element": t = XmlNodeType.Element; break;
                case "attribute": t = XmlNodeType.Attribute; break;
                case "text": t = XmlNodeType.Text; break;
                case "cdatasection": t = XmlNodeType.CDATA; break;
                case "comment": t = XmlNodeType.Comment; break;
                case "processinginstruction": t = XmlNodeType.ProcessingInstruction; break;
                case "documentfragment": t = XmlNodeType.DocumentFragment; break;
                case "whitespace": t = XmlNodeType.Whitespace; break;
                case "significantwhitespace": t = XmlNodeType.SignificantWhitespace; break;
                default: throw new ArgumentException(string.Concat("'", nodeTypeString, "' does not represent any 'XmlNodeType'."));
            }
            return CreateNode(t, name, namespaceURI);
        }

        public virtual XmlNode CreateNode(XmlNodeType type, string prefix, string name, string namespaceURI)
        {
            if (type == XmlNodeType.Element) return CreateElement(prefix, name, namespaceURI);
            if (type == XmlNodeType.Attribute) return CreateAttribute(prefix, name, namespaceURI);
            return CreateNode(type, name, namespaceURI);
        }

        public virtual XmlNode ImportNode(XmlNode node, bool deep)
        {
            if (node == null) throw new InvalidOperationException("Cannot import a null node.");
            if (node.NodeType == XmlNodeType.Document)
                throw new InvalidOperationException("Cannot import nodes of type 'Document'.");
            XmlNode c = node.CloneNode(deep);
            c.FixerDocument(this);
            return c;
        }

        public override XmlNode CloneNode(bool deep)
        {
            XmlDocument d = new XmlDocument(_noms);
            d.PreserveWhitespace = PreserveWhitespace;
            if (deep && _enfants != null)
            {
                for (int i = 0; i < _enfants.Count; i++)
                {
                    XmlNode c = _enfants[i].CloneNode(true);
                    c.FixerDocument(d);
                    d.Enfants.Add(c);
                    c._parent = d;
                }
            }
            return d;
        }

        internal static void Descendants(XmlNode n, string nom, string uri, bool parLocal, List<XmlNode> l)
        {
            if (n._enfants == null) return;
            for (int i = 0; i < n._enfants.Count; i++)
            {
                XmlElement e = n._enfants[i] as XmlElement;
                if (e == null) continue;
                bool ok = parLocal
                    ? (nom == "*" || e.LocalName == nom) && (uri == "*" || e.NamespaceURI == uri)
                    : nom == "*" || e.Name == nom;
                if (ok) l.Add(e);
                Descendants(e, nom, uri, parLocal, l);
            }
        }

        public virtual XmlNodeList GetElementsByTagName(string name)
        {
            List<XmlNode> l = new List<XmlNode>();
            Descendants(this, name, null, false, l);
            return new ListeNoeuds(l);
        }

        public virtual XmlNodeList GetElementsByTagName(string localName, string namespaceURI)
        {
            List<XmlNode> l = new List<XmlNode>();
            Descendants(this, localName, namespaceURI, true, l);
            return new ListeNoeuds(l);
        }

        public virtual XmlElement GetElementById(string elementId) { return null; }

        // ── Chargement ──

        public virtual void Load(string filename)
        {
            if (filename == null) throw new ArgumentNullException("filename");
            using (Stream s = File.OpenRead(filename))
            {
                _base = filename;
                Load(s);
            }
        }

        public virtual void Load(Stream inStream) { Charger(new XmlTextReader(inStream)); }
        public virtual void Load(TextReader txtReader) { Charger(new XmlTextReader(txtReader)); }

        public virtual void Load(XmlReader reader)
        {
            if (reader == null) throw new ArgumentNullException("reader");
            RemoveChildren();
            Construire(this, reader);
        }

        public virtual void LoadXml(string xml)
        {
            if (xml == null) throw new ArgumentNullException("xml");
            Charger(new XmlTextReader(new StringReader(xml)));
        }

        private void Charger(XmlTextReader r)
        {
            r.WhitespaceHandling = PreserveWhitespace ? WhitespaceHandling.All : WhitespaceHandling.Significant;
            r.DtdProcessing = DtdProcessing.Parse;
            try
            {
                RemoveChildren();
                Construire(this, r);
            }
            finally
            {
                r.Close();
            }
        }

        internal void ChargerFragment(XmlNode parent, string xml) { ChargerFragment(parent, xml, parent); }

        internal void ChargerFragment(XmlNode parent, string xml, XmlNode portee)
        {
            if (string.IsNullOrEmpty(xml)) return;
            XmlTextReader r = new XmlTextReader(new StringReader(xml));
            XmlReaderSettings s = new XmlReaderSettings();
            s.ConformanceLevel = ConformanceLevel.Fragment;
            s.IgnoreWhitespace = !PreserveWhitespace;
            s.DtdProcessing = DtdProcessing.Parse;
            r.Regler(s, true);
            if (portee != null) portee.PorteeNs(r);
            Construire(parent, r);
        }

        private void Construire(XmlNode racine, XmlReader r)
        {
            XmlNode courant = racine;
            while (r.Read())
            {
                switch (r.NodeType)
                {
                    case XmlNodeType.Element:
                        {
                            XmlElement e = CreateElement(r.Prefix, r.LocalName, r.NamespaceURI);
                            bool vide = r.IsEmptyElement;
                            if (r.MoveToFirstAttribute())
                            {
                                do
                                {
                                    XmlAttribute a = CreateAttribute(r.Prefix, r.LocalName, r.NamespaceURI);
                                    a.Value = r.Value;
                                    e.Attributes.Append(a);
                                } while (r.MoveToNextAttribute());
                                r.MoveToElement();
                            }
                            courant.AppendChild(e);
                            if (!vide)
                            {
                                e.IsEmpty = false;
                                courant = e;
                            }
                            break;
                        }
                    case XmlNodeType.EndElement:
                        if (courant == racine) return;
                        courant = courant._parent;
                        break;
                    case XmlNodeType.Text:
                        courant.AppendChild(CreateTextNode(r.Value));
                        break;
                    case XmlNodeType.CDATA:
                        courant.AppendChild(CreateCDataSection(r.Value));
                        break;
                    case XmlNodeType.Comment:
                        courant.AppendChild(CreateComment(r.Value));
                        break;
                    case XmlNodeType.ProcessingInstruction:
                        courant.AppendChild(CreateProcessingInstruction(r.Name, r.Value));
                        break;
                    case XmlNodeType.Whitespace:
                        if (PreserveWhitespace) courant.AppendChild(CreateWhitespace(r.Value));
                        break;
                    case XmlNodeType.SignificantWhitespace:
                        courant.AppendChild(CreateSignificantWhitespace(r.Value));
                        break;
                    case XmlNodeType.XmlDeclaration:
                        if (courant == this)
                            AppendChild(CreateXmlDeclaration("1.0", r.GetAttribute("encoding"), r.GetAttribute("standalone")));
                        break;
                    case XmlNodeType.DocumentType:
                        if (courant == this)
                            AppendChild(CreateDocumentType(r.Name, r.GetAttribute("PUBLIC"), r.GetAttribute("SYSTEM"), r.Value));
                        break;
                }
            }
        }

        // ── Enregistrement ──

        private Encoding EncodageDeclare()
        {
            XmlDeclaration d = _enfants != null && _enfants.Count > 0 ? _enfants[0] as XmlDeclaration : null;
            if (d != null && d.Encoding.Length > 0)
            {
                try { return System.Text.Encoding.GetEncoding(d.Encoding); }
                catch (Exception) { }
            }
            return new UTF8Encoding(true);
        }

        public virtual void Save(string filename)
        {
            using (Stream s = new FileStream(filename, FileMode.Create, FileAccess.Write, FileShare.Read))
                Save(s);
        }

        public virtual void Save(Stream outStream)
        {
            StreamWriter sw = new StreamWriter(outStream, EncodageDeclare(), 4096, true);
            XmlTextWriter w = new XmlTextWriter(sw);
            w.FermerSortie(false);
            if (!PreserveWhitespace) w.Formatting = Formatting.Indented;
            WriteContentTo(w);
            w.Flush();
            sw.Flush();
        }

        public virtual void Save(TextWriter writer)
        {
            XmlTextWriter w = new XmlTextWriter(writer);
            w.FermerSortie(false);
            if (!PreserveWhitespace) w.Formatting = Formatting.Indented;
            WriteContentTo(w);
            w.Flush();
        }

        public virtual void Save(XmlWriter w)
        {
            WriteContentTo(w);
            w.Flush();
        }

        public override void WriteTo(XmlWriter w) { WriteContentTo(w); }

        public override void WriteContentTo(XmlWriter w)
        {
            if (_enfants == null) return;
            for (int i = 0; i < _enfants.Count; i++) _enfants[i].WriteTo(w);
        }

        public virtual XmlNode ReadNode(XmlReader reader)
        {
            if (reader == null) throw new ArgumentNullException("reader");
            if (reader.ReadState == ReadState.Initial) reader.Read();
            XmlDocumentFragment f = CreateDocumentFragment();
            string xml = reader.ReadOuterXml();
            ChargerFragment(f, xml);
            return f.FirstChild;
        }

        public void Validate(System.Xml.Schema.ValidationEventHandler validationEventHandler) { }
    }
}
