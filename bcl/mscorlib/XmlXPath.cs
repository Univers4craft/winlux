// System.Xml.XPath (lot 7 de #733) : XPath 1.0 sur le DOM, XPathNavigator,
// XPathDocument, et les types d'extension de System.Xml.Xsl.
//
// Sources : recommandation W3C « XML Path Language (XPath) Version 1.0 »
// (grammaire §3, règles de découpage §3.7, axes §2.2, fonctions §4,
// conversions et comparaisons §3.4), et documentation publique de
// XPathNavigator, XPathExpression, XPathNodeIterator, XPathDocument,
// XsltContext et XslCompiledTransform (Microsoft Learn).
//
// Une expression est découpée puis analysée en arbre une fois ; elle
// s'évalue sur des nœuds XmlNode. Les fonctions et variables inconnues
// passent par le XsltContext fourni, comme le prévoit le contrat public.
// La transformation XSLT elle-même n'est pas encore écrite.

using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Xml.Xsl;

namespace System.Xml.XPath
{
    public enum XPathNodeType
    {
        Root = 0, Element = 1, Attribute = 2, Namespace = 3, Text = 4,
        SignificantWhitespace = 5, Whitespace = 6, ProcessingInstruction = 7, Comment = 8, All = 9,
    }

    public enum XPathResultType { Number = 0, String = 1, Navigator = 1, Boolean = 2, NodeSet = 3, Any = 5, Error = 6 }
    public enum XPathNamespaceScope { All = 0, ExcludeXml = 1, Local = 2 }
    public enum XmlNodeOrder { Before = 0, After = 1, Same = 2, Unknown = 3 }
    public enum XmlSortOrder { Ascending = 1, Descending = 2 }
    public enum XmlCaseOrder { None = 0, UpperFirst = 1, LowerFirst = 2 }
    public enum XmlDataType { Text = 1, Number = 2 }

    public class XPathException : SystemException
    {
        public XPathException() { }
        public XPathException(string message) : base(message) { }
        public XPathException(string message, Exception innerException) : base(message, innerException) { }
    }

    public interface IXPathNavigable
    {
        XPathNavigator CreateNavigator();
    }

    public abstract class XPathItem
    {
        public abstract bool IsNode { get; }
        public abstract string Value { get; }
        public virtual object TypedValue { get { return Value; } }
        public virtual Type ValueType { get { return typeof(string); } }
        public virtual bool ValueAsBoolean { get { return XmlConvert.ToBoolean(Value); } }
        public virtual DateTime ValueAsDateTime { get { return XmlConvert.ToDateTime(Value, XmlDateTimeSerializationMode.RoundtripKind); } }
        public virtual double ValueAsDouble { get { return XmlConvert.ToDouble(Value); } }
        public virtual int ValueAsInt { get { return XmlConvert.ToInt32(Value); } }
        public virtual long ValueAsLong { get { return XmlConvert.ToInt64(Value); } }
        public virtual object ValueAs(Type returnType) { return ValueAs(returnType, null); }
        public virtual object ValueAs(Type returnType, IXmlNamespaceResolver nsResolver) { return XmlReader.Convertir(Value, returnType); }
    }

    // ── Itérateur ──

    public abstract class XPathNodeIterator : ICloneable, IEnumerable
    {
        protected XPathNodeIterator() { }
        public abstract XPathNavigator Current { get; }
        public abstract int CurrentPosition { get; }
        public abstract XPathNodeIterator Clone();
        public abstract bool MoveNext();
        object ICloneable.Clone() { return Clone(); }

        public virtual int Count
        {
            get
            {
                XPathNodeIterator c = Clone();
                int n = 0;
                while (c.MoveNext()) n++;
                return n;
            }
        }

        public virtual IEnumerator GetEnumerator()
        {
            List<XPathNavigator> l = new List<XPathNavigator>();
            XPathNodeIterator c = Clone();
            while (c.MoveNext()) l.Add(c.Current.Clone());
            return l.GetEnumerator();
        }
    }

    internal sealed class IterateurNoeuds : XPathNodeIterator
    {
        private readonly List<XmlNode> _l;
        private readonly XmlDocument _doc;
        private int _i = -1;

        public IterateurNoeuds(List<XmlNode> l, XmlDocument doc) { _l = l; _doc = doc; }
        internal List<XmlNode> Noeuds { get { return _l; } }
        public override XPathNavigator Current { get { return _i >= 0 && _i < _l.Count ? new NavigateurDom(_l[_i], _doc) : null; } }
        public override int CurrentPosition { get { return _i + 1; } }
        public override int Count { get { return _l.Count; } }
        public override bool MoveNext() { if (_i + 1 >= _l.Count) { _i = _l.Count; return false; } _i++; return true; }

        public override XPathNodeIterator Clone()
        {
            IterateurNoeuds c = new IterateurNoeuds(_l, _doc);
            c._i = _i;
            return c;
        }
    }

    // ── Expression compilée ──

    public abstract class XPathExpression
    {
        internal XPathExpression() { }
        public abstract string Expression { get; }
        public abstract XPathResultType ReturnType { get; }
        public abstract void AddSort(object expr, IComparer comparer);
        public abstract void AddSort(object expr, XmlSortOrder order, XmlCaseOrder caseOrder, string lang, XmlDataType dataType);
        public abstract XPathExpression Clone();
        public abstract void SetContext(XmlNamespaceManager nsManager);
        public abstract void SetContext(IXmlNamespaceResolver nsResolver);

        public static XPathExpression Compile(string xpath) { return Compile(xpath, null); }

        public static XPathExpression Compile(string xpath, IXmlNamespaceResolver nsResolver)
        {
            ExpressionXPath e = new ExpressionXPath(xpath, MoteurXPath.Analyser(xpath));
            e.Resolveur = nsResolver;
            return e;
        }
    }

    internal sealed class ExpressionXPath : XPathExpression
    {
        private readonly string _texte;
        internal readonly MoteurXPath.Expr Arbre;
        internal IXmlNamespaceResolver Resolveur;

        public ExpressionXPath(string texte, MoteurXPath.Expr arbre) { _texte = texte; Arbre = arbre; }

        public override string Expression { get { return _texte; } }
        public override XPathResultType ReturnType { get { return Arbre.Type; } }

        public override void AddSort(object expr, IComparer comparer) { throw new NotSupportedException("Sorting XPath results is not supported."); }
        public override void AddSort(object expr, XmlSortOrder order, XmlCaseOrder caseOrder, string lang, XmlDataType dataType) { throw new NotSupportedException("Sorting XPath results is not supported."); }

        public override XPathExpression Clone()
        {
            ExpressionXPath c = new ExpressionXPath(_texte, Arbre);
            c.Resolveur = Resolveur;
            return c;
        }

        public override void SetContext(XmlNamespaceManager nsManager) { Resolveur = nsManager; }
        public override void SetContext(IXmlNamespaceResolver nsResolver) { Resolveur = nsResolver; }
    }

    // ── Navigateur ──

    public abstract class XPathNavigator : XPathItem, ICloneable, IXPathNavigable, IXmlNamespaceResolver
    {
        protected XPathNavigator() { }

        public abstract string BaseURI { get; }
        public abstract bool IsEmptyElement { get; }
        public abstract string LocalName { get; }
        public abstract string Name { get; }
        public abstract string NamespaceURI { get; }
        public abstract XmlNameTable NameTable { get; }
        public abstract XPathNodeType NodeType { get; }
        public abstract string Prefix { get; }
        public abstract XPathNavigator Clone();
        public abstract bool IsSamePosition(XPathNavigator other);
        public abstract bool MoveTo(XPathNavigator other);
        public abstract bool MoveToFirstAttribute();
        public abstract bool MoveToFirstChild();
        public abstract bool MoveToFirstNamespace(XPathNamespaceScope namespaceScope);
        public abstract bool MoveToId(string id);
        public abstract bool MoveToNext();
        public abstract bool MoveToNextAttribute();
        public abstract bool MoveToNextNamespace(XPathNamespaceScope namespaceScope);
        public abstract bool MoveToParent();
        public abstract bool MoveToPrevious();

        object ICloneable.Clone() { return Clone(); }
        public virtual XPathNavigator CreateNavigator() { return Clone(); }
        public override bool IsNode { get { return true; } }
        public virtual object UnderlyingObject { get { return null; } }
        public virtual bool CanEdit { get { return false; } }
        public virtual bool HasAttributes { get { XPathNavigator c = Clone(); return c.MoveToFirstAttribute(); } }
        public virtual bool HasChildren { get { XPathNavigator c = Clone(); return c.MoveToFirstChild(); } }
        public virtual string XmlLang { get { return string.Empty; } }
        public virtual IXmlSchemaInfoStub SchemaInfo { get { return null; } }
        public override string ToString() { return Value; }

        public static IEqualityComparer NavigatorComparer { get { return new ComparateurNav(); } }

        private sealed class ComparateurNav : IEqualityComparer
        {
            public new bool Equals(object x, object y)
            {
                XPathNavigator a = x as XPathNavigator, b = y as XPathNavigator;
                if (a != null && b != null) return a.IsSamePosition(b);
                return object.Equals(x, y);
            }

            public int GetHashCode(object obj)
            {
                XPathNavigator n = obj as XPathNavigator;
                if (n != null && n.UnderlyingObject != null) return n.UnderlyingObject.GetHashCode();
                return obj == null ? 0 : obj.GetHashCode();
            }
        }

        public virtual bool MoveToFirst()
        {
            XPathNodeType t = NodeType;
            if (t == XPathNodeType.Attribute || t == XPathNodeType.Namespace) return false;
            if (!MoveToParent()) return false;
            return MoveToFirstChild();
        }

        public virtual void MoveToRoot() { while (MoveToParent()) { } }

        public virtual bool MoveToAttribute(string localName, string namespaceURI)
        {
            if (!MoveToFirstAttribute()) return false;
            do
            {
                if (LocalName == localName && NamespaceURI == (namespaceURI ?? string.Empty)) return true;
            } while (MoveToNextAttribute());
            MoveToParent();
            return false;
        }

        public virtual string GetAttribute(string localName, string namespaceURI)
        {
            XPathNavigator c = Clone();
            return c.MoveToAttribute(localName, namespaceURI) ? c.Value : string.Empty;
        }

        public virtual string GetNamespace(string name) { return LookupNamespace(name) ?? string.Empty; }

        public virtual bool MoveToChild(string localName, string namespaceURI)
        {
            XPathNavigator c = Clone();
            if (!c.MoveToFirstChild()) return false;
            do
            {
                if (c.NodeType == XPathNodeType.Element && c.LocalName == localName && c.NamespaceURI == (namespaceURI ?? string.Empty))
                    return MoveTo(c);
            } while (c.MoveToNext());
            return false;
        }

        public virtual bool MoveToChild(XPathNodeType type)
        {
            XPathNavigator c = Clone();
            if (!c.MoveToFirstChild()) return false;
            do
            {
                if (type == XPathNodeType.All || c.NodeType == type) return MoveTo(c);
            } while (c.MoveToNext());
            return false;
        }

        public virtual bool MoveToNext(string localName, string namespaceURI)
        {
            XPathNavigator c = Clone();
            while (c.MoveToNext())
                if (c.NodeType == XPathNodeType.Element && c.LocalName == localName && c.NamespaceURI == (namespaceURI ?? string.Empty))
                    return MoveTo(c);
            return false;
        }

        public virtual bool MoveToNext(XPathNodeType type)
        {
            XPathNavigator c = Clone();
            while (c.MoveToNext())
                if (type == XPathNodeType.All || c.NodeType == type) return MoveTo(c);
            return false;
        }

        public virtual bool MoveToFollowing(string localName, string namespaceURI)
        {
            XPathNodeIterator it = SelectDescendantsEtSuivants();
            while (it.MoveNext())
            {
                XPathNavigator c = it.Current;
                if (c.NodeType == XPathNodeType.Element && c.LocalName == localName && c.NamespaceURI == (namespaceURI ?? string.Empty))
                    return MoveTo(c);
            }
            return false;
        }

        public virtual bool MoveToFollowing(XPathNodeType type)
        {
            XPathNodeIterator it = SelectDescendantsEtSuivants();
            while (it.MoveNext())
                if (type == XPathNodeType.All || it.Current.NodeType == type) return MoveTo(it.Current);
            return false;
        }

        private XPathNodeIterator SelectDescendantsEtSuivants() { return Select("following::node() | descendant::node()"); }

        public virtual bool MoveToNamespace(string name) { return false; }

        public virtual bool IsDescendant(XPathNavigator nav)
        {
            if (nav == null) return false;
            XPathNavigator c = nav.Clone();
            while (c.MoveToParent())
                if (c.IsSamePosition(this)) return true;
            return false;
        }

        public virtual XmlNodeOrder ComparePosition(XPathNavigator nav)
        {
            if (nav == null) return XmlNodeOrder.Unknown;
            if (IsSamePosition(nav)) return XmlNodeOrder.Same;
            XmlNode a = UnderlyingObject as XmlNode, b = nav.UnderlyingObject as XmlNode;
            if (a == null || b == null) return XmlNodeOrder.Unknown;
            int c = MoteurXPath.ComparerOrdre(a, b);
            return c < 0 ? XmlNodeOrder.Before : c > 0 ? XmlNodeOrder.After : XmlNodeOrder.Unknown;
        }

        // ── Requêtes ──

        public virtual XPathExpression Compile(string xpath) { return XPathExpression.Compile(xpath); }

        private XmlNode NoeudContexte()
        {
            XmlNode n = UnderlyingObject as XmlNode;
            if (n == null) throw new NotSupportedException("XPath queries need a navigator over an XML document.");
            return n;
        }

        private XmlDocument DocumentContexte()
        {
            XmlNode n = NoeudContexte();
            return n as XmlDocument ?? n.OwnerDocument;
        }

        public virtual XPathNodeIterator Select(string xpath) { return Select(XPathExpression.Compile(xpath)); }
        public virtual XPathNodeIterator Select(string xpath, IXmlNamespaceResolver resolver) { return Select(XPathExpression.Compile(xpath, resolver)); }

        public virtual XPathNodeIterator Select(XPathExpression expr)
        {
            object r = Evaluate(expr);
            XPathNodeIterator it = r as XPathNodeIterator;
            if (it == null) throw new XPathException("Expression must evaluate to a node-set.");
            return it;
        }

        public virtual XPathNavigator SelectSingleNode(string xpath) { return SelectSingleNode(XPathExpression.Compile(xpath)); }
        public virtual XPathNavigator SelectSingleNode(string xpath, IXmlNamespaceResolver resolver) { return SelectSingleNode(XPathExpression.Compile(xpath, resolver)); }

        public virtual XPathNavigator SelectSingleNode(XPathExpression expression)
        {
            XPathNodeIterator it = Select(expression);
            return it.MoveNext() ? it.Current.Clone() : null;
        }

        public virtual object Evaluate(string xpath) { return Evaluate(XPathExpression.Compile(xpath), null); }
        public virtual object Evaluate(string xpath, IXmlNamespaceResolver resolver) { return Evaluate(XPathExpression.Compile(xpath, resolver), null); }
        public virtual object Evaluate(XPathExpression expr) { return Evaluate(expr, null); }

        public virtual object Evaluate(XPathExpression expr, XPathNodeIterator context)
        {
            ExpressionXPath e = expr as ExpressionXPath;
            if (e == null) throw new XPathException("This is an invalid object. Only objects returned from Compile() can be passed as input.");
            XmlNode n = NoeudContexte();
            if (context != null && context.Current != null && context.Current.UnderlyingObject is XmlNode)
                n = (XmlNode)context.Current.UnderlyingObject;
            object r = MoteurXPath.Evaluer(e.Arbre, n, e.Resolveur);
            List<XmlNode> l = r as List<XmlNode>;
            if (l != null) return new IterateurNoeuds(l, DocumentContexte());
            return r;
        }

        public virtual bool Matches(string xpath) { return Matches(XPathExpression.Compile(xpath)); }

        public virtual bool Matches(XPathExpression expr)
        {
            // Un nœud correspond à un motif s'il fait partie du résultat du
            // motif évalué depuis l'un de ses ancêtres (ou lui-même).
            XmlNode n = NoeudContexte();
            ExpressionXPath e = (ExpressionXPath)expr;
            for (XmlNode a = n; a != null; a = MoteurXPath.Parent(a))
            {
                List<XmlNode> l = MoteurXPath.Evaluer(e.Arbre, a, e.Resolveur) as List<XmlNode>;
                if (l == null) throw new XPathException("Expression must evaluate to a node-set.");
                if (l.Contains(n)) return true;
            }
            return false;
        }

        public virtual XPathNodeIterator SelectChildren(XPathNodeType type) { return Select(type == XPathNodeType.All ? "node()" : MoteurXPath.TestDeType(type)); }
        public virtual XPathNodeIterator SelectChildren(string name, string namespaceURI) { return Filtrer("child", name, namespaceURI); }
        public virtual XPathNodeIterator SelectDescendants(XPathNodeType type, bool matchSelf) { return Select((matchSelf ? "descendant-or-self::" : "descendant::") + (type == XPathNodeType.All ? "node()" : MoteurXPath.TestDeType(type))); }
        public virtual XPathNodeIterator SelectDescendants(string name, string namespaceURI, bool matchSelf) { return Filtrer(matchSelf ? "descendant-or-self" : "descendant", name, namespaceURI); }
        public virtual XPathNodeIterator SelectAncestors(XPathNodeType type, bool matchSelf) { return Select((matchSelf ? "ancestor-or-self::" : "ancestor::") + (type == XPathNodeType.All ? "node()" : MoteurXPath.TestDeType(type))); }
        public virtual XPathNodeIterator SelectAncestors(string name, string namespaceURI, bool matchSelf) { return Filtrer(matchSelf ? "ancestor-or-self" : "ancestor", name, namespaceURI); }

        private XPathNodeIterator Filtrer(string axe, string name, string uri)
        {
            List<XmlNode> tous = ((IterateurNoeuds)Select(axe + "::*")).Noeuds;
            List<XmlNode> l = new List<XmlNode>();
            for (int i = 0; i < tous.Count; i++)
                if ((string.IsNullOrEmpty(name) || tous[i].LocalName == name) && tous[i].NamespaceURI == (uri ?? string.Empty)) l.Add(tous[i]);
            return new IterateurNoeuds(l, DocumentContexte());
        }

        // ── Texte ──

        public virtual string InnerXml
        {
            get
            {
                XmlNode n = UnderlyingObject as XmlNode;
                return n != null ? n.InnerXml : string.Empty;
            }
            set { throw new NotSupportedException("This navigator cannot be edited."); }
        }

        public virtual string OuterXml
        {
            get
            {
                XmlNode n = UnderlyingObject as XmlNode;
                return n != null ? n.OuterXml : string.Empty;
            }
            set { throw new NotSupportedException("This navigator cannot be edited."); }
        }

        public virtual XmlReader ReadSubtree()
        {
            XmlReaderSettings s = new XmlReaderSettings();
            s.ConformanceLevel = ConformanceLevel.Fragment;
            return XmlReader.Create(new StringReader(OuterXml), s);
        }

        public virtual void WriteSubtree(XmlWriter writer)
        {
            XmlNode n = UnderlyingObject as XmlNode;
            if (n != null) n.WriteTo(writer);
        }

        // ── Édition (surchargée par le navigateur du DOM) ──

        public virtual void SetValue(string value) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void SetTypedValue(object typedValue) { SetValue(Convert.ToString(typedValue, CultureInfo.InvariantCulture)); }
        public virtual void DeleteSelf() { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void DeleteRange(XPathNavigator lastSiblingToDelete) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void AppendChild(string newChild) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void AppendChild(XPathNavigator newChild) { AppendChild(newChild.OuterXml); }
        public virtual void AppendChild(XmlReader newChild) { AppendChild(newChild.ReadOuterXml()); }
        public virtual void AppendChildElement(string prefix, string localName, string namespaceURI, string value) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void PrependChild(string newChild) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void PrependChild(XPathNavigator newChild) { PrependChild(newChild.OuterXml); }
        public virtual void PrependChildElement(string prefix, string localName, string namespaceURI, string value) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void InsertAfter(string newSibling) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void InsertAfter(XPathNavigator newSibling) { InsertAfter(newSibling.OuterXml); }
        public virtual void InsertBefore(string newSibling) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void InsertBefore(XPathNavigator newSibling) { InsertBefore(newSibling.OuterXml); }
        public virtual void InsertElementAfter(string prefix, string localName, string namespaceURI, string value) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void InsertElementBefore(string prefix, string localName, string namespaceURI, string value) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void ReplaceSelf(string newNode) { throw new NotSupportedException("This navigator cannot be edited."); }
        public virtual void ReplaceSelf(XPathNavigator newNode) { ReplaceSelf(newNode.OuterXml); }
        public virtual void CreateAttribute(string prefix, string localName, string namespaceURI, string value) { throw new NotSupportedException("This navigator cannot be edited."); }

        // ── Espaces de noms ──

        public virtual string LookupNamespace(string prefix)
        {
            XmlNode n = UnderlyingObject as XmlNode;
            if (n == null) return null;
            string r = n.GetNamespaceOfPrefix(prefix ?? string.Empty);
            return r.Length == 0 && !string.IsNullOrEmpty(prefix) ? null : r;
        }

        public virtual string LookupPrefix(string namespaceURI)
        {
            XmlNode n = UnderlyingObject as XmlNode;
            return n == null ? null : n.GetPrefixOfNamespace(namespaceURI);
        }

        public virtual IDictionary<string, string> GetNamespacesInScope(XmlNamespaceScope scope)
        {
            Dictionary<string, string> d = new Dictionary<string, string>();
            for (XmlNode n = UnderlyingObject as XmlNode; n != null; n = MoteurXPath.Parent(n))
            {
                XmlElement e = n as XmlElement;
                if (e == null) continue;
                for (int i = 0; i < e.Attributes.Count; i++)
                {
                    XmlAttribute a = e.Attributes[i];
                    string p = a.Name == "xmlns" ? string.Empty : a.Prefix == "xmlns" ? a.LocalName : null;
                    if (p != null && !d.ContainsKey(p)) d[p] = a.Value;
                }
                if (scope == XmlNamespaceScope.Local) break;
            }
            if (scope == XmlNamespaceScope.All) d["xml"] = XmlNamespaceManager.NsXml;
            return d;
        }
    }

    // Les informations de schéma ne sont pas gérées : la propriété rend null.
    public interface IXmlSchemaInfoStub { }

    // Navigateur sur un nœud du DOM.
    internal sealed class NavigateurDom : XPathNavigator
    {
        private XmlNode _n;
        private readonly XmlDocument _doc;

        public NavigateurDom(XmlNode n, XmlDocument doc) { _n = n; _doc = doc; }

        public override object UnderlyingObject { get { return _n; } }
        public override bool CanEdit { get { return true; } }
        public override XPathNavigator Clone() { return new NavigateurDom(_n, _doc); }
        public override string BaseURI { get { return _n.BaseURI; } }
        public override XmlNameTable NameTable { get { return _doc != null ? _doc.NameTable : new NameTable(); } }

        public override XPathNodeType NodeType
        {
            get
            {
                switch (_n.NodeType)
                {
                    case XmlNodeType.Document:
                    case XmlNodeType.DocumentFragment: return XPathNodeType.Root;
                    case XmlNodeType.Element: return XPathNodeType.Element;
                    case XmlNodeType.Attribute: return ((XmlAttribute)_n).NamespaceURI == XmlNamespaceManager.NsXmlns ? XPathNodeType.Namespace : XPathNodeType.Attribute;
                    case XmlNodeType.Whitespace: return XPathNodeType.Whitespace;
                    case XmlNodeType.SignificantWhitespace: return XPathNodeType.SignificantWhitespace;
                    case XmlNodeType.Comment: return XPathNodeType.Comment;
                    case XmlNodeType.ProcessingInstruction: return XPathNodeType.ProcessingInstruction;
                    default: return XPathNodeType.Text;
                }
            }
        }

        public override string Name { get { return MoteurXPath.EstNomme(_n) ? _n.Name : string.Empty; } }
        public override string LocalName { get { return MoteurXPath.EstNomme(_n) ? _n.LocalName : string.Empty; } }
        public override string NamespaceURI { get { return _n.NamespaceURI; } }
        public override string Prefix { get { return _n.Prefix; } }
        public override string Value { get { return MoteurXPath.Chaine(_n); } }
        public override bool IsEmptyElement { get { XmlElement e = _n as XmlElement; return e != null && e.IsEmpty; } }
        public override bool HasAttributes { get { XmlElement e = _n as XmlElement; return e != null && MoteurXPath.Attributs(e).Count > 0; } }
        public override bool HasChildren { get { return MoteurXPath.Enfants(_n).Count > 0; } }

        public override bool IsSamePosition(XPathNavigator other)
        {
            NavigateurDom o = other as NavigateurDom;
            return o != null && o._n == _n;
        }

        public override bool MoveTo(XPathNavigator other)
        {
            NavigateurDom o = other as NavigateurDom;
            if (o == null || o._doc != _doc) return false;
            _n = o._n;
            return true;
        }

        public override bool MoveToFirstAttribute()
        {
            XmlElement e = _n as XmlElement;
            if (e == null) return false;
            List<XmlNode> l = MoteurXPath.Attributs(e);
            if (l.Count == 0) return false;
            _n = l[0];
            return true;
        }

        public override bool MoveToNextAttribute()
        {
            XmlAttribute a = _n as XmlAttribute;
            if (a == null || a.OwnerElement == null) return false;
            List<XmlNode> l = MoteurXPath.Attributs(a.OwnerElement);
            int i = l.IndexOf(a);
            if (i < 0 || i + 1 >= l.Count) return false;
            _n = l[i + 1];
            return true;
        }

        public override bool MoveToFirstChild()
        {
            List<XmlNode> l = MoteurXPath.Enfants(_n);
            if (l.Count == 0) return false;
            _n = l[0];
            return true;
        }

        public override bool MoveToNext()
        {
            if (_n is XmlAttribute) return false;
            XmlNode p = _n.ParentNode;
            if (p == null) return false;
            List<XmlNode> l = MoteurXPath.Enfants(p);
            int i = l.IndexOf(_n);
            if (i < 0 || i + 1 >= l.Count) return false;
            _n = l[i + 1];
            return true;
        }

        public override bool MoveToPrevious()
        {
            if (_n is XmlAttribute) return false;
            XmlNode p = _n.ParentNode;
            if (p == null) return false;
            List<XmlNode> l = MoteurXPath.Enfants(p);
            int i = l.IndexOf(_n);
            if (i <= 0) return false;
            _n = l[i - 1];
            return true;
        }

        public override bool MoveToParent()
        {
            XmlNode p = MoteurXPath.Parent(_n);
            if (p == null) return false;
            _n = p;
            return true;
        }

        public override void MoveToRoot() { _n = MoteurXPath.Racine(_n); }
        public override bool MoveToId(string id) { return false; }
        public override bool MoveToFirstNamespace(XPathNamespaceScope namespaceScope) { return false; }
        public override bool MoveToNextNamespace(XPathNamespaceScope namespaceScope) { return false; }

        // ── Édition ──

        private XmlDocument Doc { get { return _n as XmlDocument ?? _n.OwnerDocument; } }

        private XmlNode Fragment(string xml)
        {
            // Les préfixes déclarés autour du nœud restent visibles.
            XmlNode contexte = _n is XmlAttribute ? ((XmlAttribute)_n).OwnerElement : _n;
            XmlDocumentFragment f = Doc.CreateDocumentFragment();
            Doc.ChargerFragment(f, xml, contexte);
            return f;
        }

        public override void SetValue(string value)
        {
            if (value == null) throw new ArgumentNullException("value");
            switch (_n.NodeType)
            {
                case XmlNodeType.Element:
                case XmlNodeType.Document:
                case XmlNodeType.DocumentFragment:
                    _n.InnerText = value;
                    break;
                default:
                    _n.Value = value;
                    break;
            }
        }

        public override void DeleteSelf()
        {
            XmlAttribute a = _n as XmlAttribute;
            XmlNode parent = a != null ? (XmlNode)a.OwnerElement : _n.ParentNode;
            if (parent == null) throw new InvalidOperationException("Cannot delete the root node.");
            if (a != null) a.OwnerElement.Attributes.Remove(a);
            else parent.RemoveChild(_n);
            _n = parent;
        }

        public override string InnerXml
        {
            get { return _n.InnerXml; }
            set
            {
                if (_n is XmlAttribute) { _n.InnerXml = value; return; }
                _n.InnerXml = value;
            }
        }

        public override string OuterXml
        {
            get { return _n.OuterXml; }
            set { ReplaceSelf(value); }
        }

        public override void ReplaceSelf(string newNode)
        {
            XmlNode parent = _n.ParentNode;
            if (parent == null) throw new InvalidOperationException("Cannot replace the root node.");
            XmlNode f = Fragment(newNode);
            XmlNode premier = f.FirstChild;
            parent.InsertBefore(f, _n);
            parent.RemoveChild(_n);
            _n = premier ?? parent;
        }

        public override void AppendChild(string newChild) { _n.AppendChild(Fragment(newChild)); }
        public override void PrependChild(string newChild) { _n.PrependChild(Fragment(newChild)); }

        public override void InsertAfter(string newSibling)
        {
            XmlNode p = _n.ParentNode;
            if (p == null) throw new InvalidOperationException("The current position does not allow siblings.");
            p.InsertAfter(Fragment(newSibling), _n);
        }

        public override void InsertBefore(string newSibling)
        {
            XmlNode p = _n.ParentNode;
            if (p == null) throw new InvalidOperationException("The current position does not allow siblings.");
            p.InsertBefore(Fragment(newSibling), _n);
        }

        private XmlElement Element(string prefix, string localName, string namespaceURI, string value)
        {
            XmlElement e = Doc.CreateElement(prefix ?? string.Empty, localName, namespaceURI ?? string.Empty);
            if (value != null) e.InnerText = value;
            return e;
        }

        public override void AppendChildElement(string prefix, string localName, string namespaceURI, string value) { _n.AppendChild(Element(prefix, localName, namespaceURI, value)); }
        public override void PrependChildElement(string prefix, string localName, string namespaceURI, string value) { _n.PrependChild(Element(prefix, localName, namespaceURI, value)); }
        public override void InsertElementAfter(string prefix, string localName, string namespaceURI, string value) { _n.ParentNode.InsertAfter(Element(prefix, localName, namespaceURI, value), _n); }
        public override void InsertElementBefore(string prefix, string localName, string namespaceURI, string value) { _n.ParentNode.InsertBefore(Element(prefix, localName, namespaceURI, value), _n); }

        public override void CreateAttribute(string prefix, string localName, string namespaceURI, string value)
        {
            XmlElement e = _n as XmlElement;
            if (e == null) throw new InvalidOperationException("Attributes can only be created on elements.");
            XmlAttribute a = Doc.CreateAttribute(prefix ?? string.Empty, localName, namespaceURI ?? string.Empty);
            a.Value = value ?? string.Empty;
            e.Attributes.Append(a);
        }

        public override void DeleteRange(XPathNavigator lastSiblingToDelete)
        {
            NavigateurDom fin = lastSiblingToDelete as NavigateurDom;
            if (fin == null) throw new ArgumentNullException("lastSiblingToDelete");
            XmlNode p = _n.ParentNode;
            XmlNode n = _n;
            while (n != null)
            {
                XmlNode suivant = n.NextSibling;
                p.RemoveChild(n);
                if (n == fin._n) break;
                n = suivant;
            }
            _n = p;
        }
    }

    public class XPathDocument : IXPathNavigable
    {
        private readonly XmlDocument _doc = new XmlDocument();

        public XPathDocument(Stream stream) { _doc.Load(stream); }
        public XPathDocument(string uri) { _doc.Load(uri); }
        public XPathDocument(string uri, XmlSpace space) { _doc.PreserveWhitespace = space == XmlSpace.Preserve; _doc.Load(uri); }
        public XPathDocument(TextReader textReader) { _doc.Load(textReader); }
        public XPathDocument(XmlReader reader) { _doc.Load(reader); }
        public XPathDocument(XmlReader reader, XmlSpace space) { _doc.PreserveWhitespace = space == XmlSpace.Preserve; _doc.Load(reader); }

        public XPathNavigator CreateNavigator() { return new NavigateurDom(_doc, _doc); }
    }

    // ── Moteur XPath 1.0 ──

    internal static class MoteurXPath
    {
        // Contexte d'évaluation (§1) : nœud, position, taille.
        internal sealed class Contexte
        {
            public XmlNode Noeud;
            public int Position = 1;
            public int Taille = 1;
            public IXmlNamespaceResolver Ns;
        }

        internal abstract class Expr
        {
            public abstract object Eval(Contexte c);
            public virtual XPathResultType Type { get { return XPathResultType.Any; } }
        }

        // ── API interne ──

        public static Expr Analyser(string xpath)
        {
            if (xpath == null) throw new ArgumentNullException("xpath");
            Analyseur a = new Analyseur(Decouper(xpath), xpath);
            Expr e = a.Ou();
            if (!a.Fini) throw new XPathException(string.Concat("'", xpath, "' has an invalid token."));
            return e;
        }

        public static object Evaluer(Expr e, XmlNode n, IXmlNamespaceResolver ns)
        {
            Contexte c = new Contexte();
            c.Noeud = n;
            c.Ns = ns;
            return e.Eval(c);
        }

        public static List<XmlNode> SelectionnerNoeuds(XmlNode n, string xpath, IXmlNamespaceResolver ns)
        {
            List<XmlNode> l = Evaluer(Analyser(xpath), n, ns) as List<XmlNode>;
            if (l == null) throw new XPathException("Expression must evaluate to a node-set.");
            return l;
        }

        public static string TestDeType(XPathNodeType t)
        {
            switch (t)
            {
                case XPathNodeType.Element: return "*";
                case XPathNodeType.Text:
                case XPathNodeType.Whitespace:
                case XPathNodeType.SignificantWhitespace: return "text()";
                case XPathNodeType.Comment: return "comment()";
                case XPathNodeType.ProcessingInstruction: return "processing-instruction()";
                default: return "node()";
            }
        }

        // ── Modèle de données (§5) ──

        public static bool EstTexte(XmlNode n)
        {
            XmlNodeType t = n.NodeType;
            return t == XmlNodeType.Text || t == XmlNodeType.CDATA || t == XmlNodeType.Whitespace || t == XmlNodeType.SignificantWhitespace;
        }

        public static bool EstNomme(XmlNode n)
        {
            XmlNodeType t = n.NodeType;
            return t == XmlNodeType.Element || t == XmlNodeType.Attribute || t == XmlNodeType.ProcessingInstruction;
        }

        public static XmlNode Parent(XmlNode n)
        {
            XmlAttribute a = n as XmlAttribute;
            return a != null ? a.OwnerElement : n.ParentNode;
        }

        public static XmlNode Racine(XmlNode n)
        {
            XmlNode r = n;
            for (XmlNode p = Parent(n); p != null; p = Parent(p)) r = p;
            return r;
        }

        public static List<XmlNode> Enfants(XmlNode n)
        {
            List<XmlNode> l = new List<XmlNode>();
            if (n._enfants == null || n is XmlAttribute) return l;
            for (int i = 0; i < n._enfants.Count; i++)
            {
                XmlNode e = n._enfants[i];
                XmlNodeType t = e.NodeType;
                if (t == XmlNodeType.XmlDeclaration || t == XmlNodeType.DocumentType) continue;
                if (t == XmlNodeType.EntityReference) { l.AddRange(Enfants(e)); continue; }
                l.Add(e);
            }
            return l;
        }

        public static List<XmlNode> Attributs(XmlElement e)
        {
            List<XmlNode> l = new List<XmlNode>();
            for (int i = 0; i < e.Attributes.Count; i++)
            {
                XmlAttribute a = e.Attributes[i];
                if (a.NamespaceURI == XmlNamespaceManager.NsXmlns || a.Name == "xmlns") continue;
                l.Add(a);
            }
            return l;
        }

        public static string Chaine(XmlNode n)
        {
            switch (n.NodeType)
            {
                case XmlNodeType.Document:
                case XmlNodeType.DocumentFragment:
                case XmlNodeType.Element:
                case XmlNodeType.EntityReference:
                    {
                        StringBuilder sb = new StringBuilder();
                        n.Texte(sb);
                        return sb.ToString();
                    }
                default:
                    return n.Value ?? string.Empty;
            }
        }

        // ── Ordre du document ──

        private static void Numeroter(XmlNode n, Dictionary<XmlNode, int> d, ref int k)
        {
            d[n] = k++;
            XmlElement e = n as XmlElement;
            if (e != null)
                for (int i = 0; i < e.Attributes.Count; i++) d[e.Attributes[i]] = k++;
            if (n._enfants != null)
                for (int i = 0; i < n._enfants.Count; i++) Numeroter(n._enfants[i], d, ref k);
        }

        public static int ComparerOrdre(XmlNode a, XmlNode b)
        {
            if (a == b) return 0;
            XmlNode r = Racine(a);
            if (r != Racine(b)) return 0;
            Dictionary<XmlNode, int> d = new Dictionary<XmlNode, int>();
            int k = 0;
            Numeroter(r, d, ref k);
            return d[a].CompareTo(d[b]);
        }

        public static List<XmlNode> Trier(List<XmlNode> l)
        {
            if (l.Count < 2) return l;
            Dictionary<XmlNode, int> d = new Dictionary<XmlNode, int>();
            int k = 0;
            List<XmlNode> racines = new List<XmlNode>();
            for (int i = 0; i < l.Count; i++)
            {
                XmlNode r = Racine(l[i]);
                if (!racines.Contains(r)) { racines.Add(r); Numeroter(r, d, ref k); }
            }
            HashSet<XmlNode> vus = new HashSet<XmlNode>();
            List<XmlNode> u = new List<XmlNode>();
            for (int i = 0; i < l.Count; i++)
                if (vus.Add(l[i])) u.Add(l[i]);
            u.Sort(delegate (XmlNode x, XmlNode y) { return d[x].CompareTo(d[y]); });
            return u;
        }

        // ── Découpage (§3.7) ──

        private enum Sorte { Op, Nom, Litteral, Nombre, Variable }

        private sealed class Jeton
        {
            public Sorte Sorte;
            public string Texte;
            public double Nombre;
            public Jeton(Sorte s, string t) { Sorte = s; Texte = t; }
        }

        private static bool EstOperande(Jeton j)
        {
            if (j == null) return false;
            if (j.Sorte != Sorte.Op) return true;
            string t = j.Texte;
            return t == ")" || t == "]" || t == "." || t == "..";
        }

        private static List<Jeton> Decouper(string s)
        {
            List<Jeton> l = new List<Jeton>();
            int i = 0;
            while (i < s.Length)
            {
                char c = s[i];
                if (c == ' ' || c == '\t' || c == '\n' || c == '\r') { i++; continue; }
                Jeton prec = l.Count > 0 ? l[l.Count - 1] : null;
                if (c == '"' || c == '\'')
                {
                    int f = s.IndexOf(c, i + 1);
                    if (f < 0) throw new XPathException(string.Concat("'", s, "' has an invalid token."));
                    l.Add(new Jeton(Sorte.Litteral, s.Substring(i + 1, f - i - 1)));
                    i = f + 1;
                    continue;
                }
                if ((c >= '0' && c <= '9') || (c == '.' && i + 1 < s.Length && s[i + 1] >= '0' && s[i + 1] <= '9'))
                {
                    int d = i;
                    while (i < s.Length && ((s[i] >= '0' && s[i] <= '9') || s[i] == '.')) i++;
                    Jeton j = new Jeton(Sorte.Nombre, s.Substring(d, i - d));
                    j.Nombre = double.Parse(j.Texte, NumberStyles.Float, CultureInfo.InvariantCulture);
                    l.Add(j);
                    continue;
                }
                if (c == '$')
                {
                    i++;
                    int d = i;
                    while (i < s.Length && (XmlConvert.EstCarNom(s[i]))) i++;
                    l.Add(new Jeton(Sorte.Variable, s.Substring(d, i - d)));
                    continue;
                }
                if (c == '*')
                {
                    l.Add(EstOperande(prec) ? new Jeton(Sorte.Op, "*mul") : new Jeton(Sorte.Nom, "*"));
                    i++;
                    continue;
                }
                if (XmlConvert.EstDebutNom(c) && c != ':')
                {
                    int d = i;
                    while (i < s.Length && XmlConvert.EstCarNom(s[i]) && s[i] != ':') i++;
                    // QName ou préfixe:*, mais pas l'axe « :: ».
                    if (i + 1 < s.Length && s[i] == ':' && s[i + 1] != ':')
                    {
                        if (s[i + 1] == '*') i += 2;
                        else
                        {
                            i++;
                            while (i < s.Length && XmlConvert.EstCarNom(s[i]) && s[i] != ':') i++;
                        }
                    }
                    string nom = s.Substring(d, i - d);
                    if (EstOperande(prec) && (nom == "and" || nom == "or" || nom == "mod" || nom == "div"))
                        l.Add(new Jeton(Sorte.Op, nom));
                    else l.Add(new Jeton(Sorte.Nom, nom));
                    continue;
                }
                string op = null;
                if (i + 1 < s.Length)
                {
                    string deux = s.Substring(i, 2);
                    if (deux == "//" || deux == "::" || deux == "!=" || deux == "<=" || deux == ">=" || deux == "..") op = deux;
                }
                if (op == null)
                {
                    if ("()[]@,/|+-=<>.".IndexOf(c) < 0) throw new XPathException(string.Concat("'", s, "' has an invalid token."));
                    op = c.ToString();
                }
                l.Add(new Jeton(Sorte.Op, op));
                i += op.Length;
            }
            return l;
        }

        // ── Analyse (§3) ──

        private sealed class Analyseur
        {
            private readonly List<Jeton> _j;
            private readonly string _texte;
            private int _i;

            public Analyseur(List<Jeton> j, string texte) { _j = j; _texte = texte; }

            public bool Fini { get { return _i >= _j.Count; } }
            private Jeton Courant { get { return _i < _j.Count ? _j[_i] : null; } }
            private Jeton Suivant { get { return _i + 1 < _j.Count ? _j[_i + 1] : null; } }

            private bool EstOp(string t) { Jeton j = Courant; return j != null && j.Sorte == Sorte.Op && j.Texte == t; }

            private XPathException Erreur() { return new XPathException(string.Concat("'", _texte, "' has an invalid token.")); }

            private void Attendre(string t)
            {
                if (!EstOp(t)) throw Erreur();
                _i++;
            }

            public Expr Ou()
            {
                Expr g = Et();
                while (EstOp("or")) { _i++; g = new Binaire("or", g, Et()); }
                return g;
            }

            private Expr Et()
            {
                Expr g = Egalite();
                while (EstOp("and")) { _i++; g = new Binaire("and", g, Egalite()); }
                return g;
            }

            private Expr Egalite()
            {
                Expr g = Relation();
                while (EstOp("=") || EstOp("!=")) { string o = Courant.Texte; _i++; g = new Binaire(o, g, Relation()); }
                return g;
            }

            private Expr Relation()
            {
                Expr g = Addition();
                while (EstOp("<") || EstOp(">") || EstOp("<=") || EstOp(">=")) { string o = Courant.Texte; _i++; g = new Binaire(o, g, Addition()); }
                return g;
            }

            private Expr Addition()
            {
                Expr g = Multiplication();
                while (EstOp("+") || EstOp("-")) { string o = Courant.Texte; _i++; g = new Binaire(o, g, Multiplication()); }
                return g;
            }

            private Expr Multiplication()
            {
                Expr g = Unaire();
                while (EstOp("*mul") || EstOp("div") || EstOp("mod")) { string o = Courant.Texte; _i++; g = new Binaire(o, g, Unaire()); }
                return g;
            }

            private Expr Unaire()
            {
                if (EstOp("-")) { _i++; return new Negation(Unaire()); }
                return Union();
            }

            private Expr Union()
            {
                Expr g = Chemin();
                while (EstOp("|")) { _i++; g = new Binaire("|", g, Chemin()); }
                return g;
            }

            private static bool EstTypeNoeud(string n) { return n == "node" || n == "text" || n == "comment" || n == "processing-instruction"; }

            private bool DebutEtape()
            {
                Jeton j = Courant;
                if (j == null) return false;
                if (j.Sorte == Sorte.Op) return j.Texte == "@" || j.Texte == "." || j.Texte == "..";
                if (j.Sorte != Sorte.Nom) return false;
                Jeton s = Suivant;
                if (s != null && s.Sorte == Sorte.Op && s.Texte == "(") return EstTypeNoeud(j.Texte);
                return true;
            }

            private Expr Chemin()
            {
                if (EstOp("/"))
                {
                    _i++;
                    Chemin c = new Chemin(null, true);
                    if (DebutEtape()) Relatif(c);
                    return c;
                }
                if (EstOp("//"))
                {
                    _i++;
                    Chemin c = new Chemin(null, true);
                    c.Etapes.Add(Etape.DescendantOuSoi());
                    Relatif(c);
                    return c;
                }
                if (DebutEtape())
                {
                    Chemin c = new Chemin(null, false);
                    Relatif(c);
                    return c;
                }
                Expr f = Filtre();
                if (EstOp("/") || EstOp("//"))
                {
                    Chemin c = new Chemin(f, false);
                    if (EstOp("//")) c.Etapes.Add(Etape.DescendantOuSoi());
                    _i++;
                    Relatif(c);
                    return c;
                }
                return f;
            }

            private void Relatif(Chemin c)
            {
                c.Etapes.Add(LireEtape());
                while (EstOp("/") || EstOp("//"))
                {
                    if (EstOp("//")) c.Etapes.Add(Etape.DescendantOuSoi());
                    _i++;
                    c.Etapes.Add(LireEtape());
                }
            }

            private Etape LireEtape()
            {
                if (EstOp(".")) { _i++; return new Etape("self", "node", null); }
                if (EstOp("..")) { _i++; return new Etape("parent", "node", null); }
                string axe = "child";
                if (EstOp("@")) { _i++; axe = "attribute"; }
                else if (Courant != null && Courant.Sorte == Sorte.Nom && Suivant != null && Suivant.Sorte == Sorte.Op && Suivant.Texte == "::")
                {
                    axe = Courant.Texte;
                    _i += 2;
                }
                Jeton j = Courant;
                if (j == null || j.Sorte != Sorte.Nom) throw Erreur();
                _i++;
                Etape e;
                if (EstOp("(") && EstTypeNoeud(j.Texte))
                {
                    _i++;
                    string litteral = null;
                    if (Courant != null && Courant.Sorte == Sorte.Litteral) { litteral = Courant.Texte; _i++; }
                    Attendre(")");
                    e = new Etape(axe, j.Texte, litteral);
                }
                else e = new Etape(axe, null, j.Texte);
                while (EstOp("[")) { _i++; e.Predicats.Add(Ou()); Attendre("]"); }
                return e;
            }

            private Expr Filtre()
            {
                Expr p = Primaire();
                if (!EstOp("[")) return p;
                Filtre f = new Filtre(p);
                while (EstOp("[")) { _i++; f.Predicats.Add(Ou()); Attendre("]"); }
                return f;
            }

            private Expr Primaire()
            {
                Jeton j = Courant;
                if (j == null) throw Erreur();
                if (j.Sorte == Sorte.Litteral) { _i++; return new Constante(j.Texte); }
                if (j.Sorte == Sorte.Nombre) { _i++; return new Constante(j.Nombre); }
                if (j.Sorte == Sorte.Variable) { _i++; return new Variable(j.Texte); }
                if (EstOp("(")) { _i++; Expr e = Ou(); Attendre(")"); return e; }
                if (j.Sorte == Sorte.Nom && Suivant != null && Suivant.Sorte == Sorte.Op && Suivant.Texte == "(")
                {
                    _i += 2;
                    Fonction f = new Fonction(j.Texte);
                    if (!EstOp(")"))
                    {
                        f.Args.Add(Ou());
                        while (EstOp(",")) { _i++; f.Args.Add(Ou()); }
                    }
                    Attendre(")");
                    return f;
                }
                throw Erreur();
            }
        }

        // ── Conversions (§4) ──

        public static string EnChaine(object v)
        {
            if (v is string) return (string)v;
            if (v is bool) return (bool)v ? "true" : "false";
            if (v is double) return NombreEnChaine((double)v);
            List<XmlNode> l = v as List<XmlNode>;
            if (l != null) return l.Count == 0 ? string.Empty : Chaine(l[0]);
            XPathNavigator nav = v as XPathNavigator;
            if (nav != null) return nav.Value;
            return v == null ? string.Empty : Convert.ToString(v, CultureInfo.InvariantCulture);
        }

        public static string NombreEnChaine(double d)
        {
            if (double.IsNaN(d)) return "NaN";
            if (double.IsPositiveInfinity(d)) return "Infinity";
            if (double.IsNegativeInfinity(d)) return "-Infinity";
            if (d == Math.Floor(d) && Math.Abs(d) < 1e15) return ((long)d).ToString(CultureInfo.InvariantCulture);
            string s = d.ToString("R", CultureInfo.InvariantCulture);
            if (s.IndexOf('E') >= 0) s = d.ToString("0.###################", CultureInfo.InvariantCulture);
            return s;
        }

        public static double EnNombre(object v)
        {
            if (v is double) return (double)v;
            if (v is bool) return (bool)v ? 1 : 0;
            string s = EnChaine(v).Trim(' ', '\t', '\n', '\r');
            if (s.Length == 0) return double.NaN;
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (!((c >= '0' && c <= '9') || c == '.' || (c == '-' && i == 0))) return double.NaN;
            }
            double r;
            return double.TryParse(s, NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out r) ? r : double.NaN;
        }

        public static bool EnBooleen(object v)
        {
            if (v is bool) return (bool)v;
            if (v is double) { double d = (double)v; return d != 0 && !double.IsNaN(d); }
            if (v is string) return ((string)v).Length > 0;
            List<XmlNode> l = v as List<XmlNode>;
            if (l != null) return l.Count > 0;
            return v != null;
        }

        private static List<XmlNode> EnNoeuds(object v)
        {
            List<XmlNode> l = v as List<XmlNode>;
            if (l == null) throw new XPathException("Expression must evaluate to a node-set.");
            return l;
        }

        // Valeur rendue par une fonction ou une variable d'extension.
        private static object DepuisExtension(object v)
        {
            XPathNodeIterator it = v as XPathNodeIterator;
            if (it != null)
            {
                List<XmlNode> l = new List<XmlNode>();
                XPathNodeIterator c = it.Clone();
                while (c.MoveNext())
                {
                    XmlNode n = c.Current.UnderlyingObject as XmlNode;
                    if (n != null) l.Add(n);
                }
                return l;
            }
            XPathNavigator nav = v as XPathNavigator;
            if (nav != null)
            {
                XmlNode n = nav.UnderlyingObject as XmlNode;
                List<XmlNode> l = new List<XmlNode>();
                if (n != null) l.Add(n);
                return l;
            }
            if (v is string || v is bool || v is double) return v;
            if (v is int || v is long || v is float || v is decimal || v is short || v is byte || v is uint) return Convert.ToDouble(v, CultureInfo.InvariantCulture);
            return v == null ? string.Empty : EnChaine(v);
        }

        private static object VersExtension(object v)
        {
            List<XmlNode> l = v as List<XmlNode>;
            if (l != null)
            {
                XmlDocument d = null;
                if (l.Count > 0) d = l[0] as XmlDocument ?? l[0].OwnerDocument;
                return new IterateurNoeuds(l, d);
            }
            return v;
        }

        // ── Comparaisons (§3.4) ──

        private static bool Comparer(string op, object a, object b)
        {
            List<XmlNode> la = a as List<XmlNode>, lb = b as List<XmlNode>;
            if (la != null && lb != null)
            {
                for (int i = 0; i < la.Count; i++)
                    for (int k = 0; k < lb.Count; k++)
                        if (Atomes(op, Chaine(la[i]), Chaine(lb[k]))) return true;
                return false;
            }
            if (la != null || lb != null)
            {
                List<XmlNode> l = la ?? lb;
                object autre = la != null ? b : a;
                bool inverse = la == null;
                if (autre is bool) return inverse ? Atomes(op, autre, l.Count > 0) : Atomes(op, l.Count > 0, autre);
                for (int i = 0; i < l.Count; i++)
                {
                    object v = autre is double ? (object)EnNombre(Chaine(l[i])) : Chaine(l[i]);
                    if (inverse ? Atomes(op, autre, v) : Atomes(op, v, autre)) return true;
                }
                return false;
            }
            return Atomes(op, a, b);
        }

        private static bool Atomes(string op, object a, object b)
        {
            if (op == "=" || op == "!=")
            {
                bool egal;
                if (a is bool || b is bool) egal = EnBooleen(a) == EnBooleen(b);
                else if (a is double || b is double) egal = EnNombre(a) == EnNombre(b);
                else egal = EnChaine(a) == EnChaine(b);
                return op == "=" ? egal : !egal;
            }
            double x = EnNombre(a), y = EnNombre(b);
            switch (op)
            {
                case "<": return x < y;
                case ">": return x > y;
                case "<=": return x <= y;
                default: return x >= y;
            }
        }

        // ── Nœuds de l'arbre ──

        private sealed class Constante : Expr
        {
            private readonly object _v;
            public Constante(object v) { _v = v; }
            public override object Eval(Contexte c) { return _v; }
            public override XPathResultType Type { get { return _v is string ? XPathResultType.String : XPathResultType.Number; } }
        }

        private sealed class Negation : Expr
        {
            private readonly Expr _e;
            public Negation(Expr e) { _e = e; }
            public override object Eval(Contexte c) { return -EnNombre(_e.Eval(c)); }
            public override XPathResultType Type { get { return XPathResultType.Number; } }
        }

        private sealed class Binaire : Expr
        {
            private readonly string _op;
            private readonly Expr _g, _d;
            public Binaire(string op, Expr g, Expr d) { _op = op; _g = g; _d = d; }

            public override XPathResultType Type
            {
                get
                {
                    switch (_op)
                    {
                        case "|": return XPathResultType.NodeSet;
                        case "+": case "-": case "*mul": case "div": case "mod": return XPathResultType.Number;
                        default: return XPathResultType.Boolean;
                    }
                }
            }

            public override object Eval(Contexte c)
            {
                switch (_op)
                {
                    case "or": return EnBooleen(_g.Eval(c)) || EnBooleen(_d.Eval(c));
                    case "and": return EnBooleen(_g.Eval(c)) && EnBooleen(_d.Eval(c));
                    case "|":
                        {
                            List<XmlNode> l = new List<XmlNode>(EnNoeuds(_g.Eval(c)));
                            l.AddRange(EnNoeuds(_d.Eval(c)));
                            return Trier(l);
                        }
                    case "+": return EnNombre(_g.Eval(c)) + EnNombre(_d.Eval(c));
                    case "-": return EnNombre(_g.Eval(c)) - EnNombre(_d.Eval(c));
                    case "*mul": return EnNombre(_g.Eval(c)) * EnNombre(_d.Eval(c));
                    case "div": return EnNombre(_g.Eval(c)) / EnNombre(_d.Eval(c));
                    case "mod": return EnNombre(_g.Eval(c)) % EnNombre(_d.Eval(c));
                    default: return Comparer(_op, _g.Eval(c), _d.Eval(c));
                }
            }
        }

        private sealed class Variable : Expr
        {
            private readonly string _nom;
            public Variable(string nom) { _nom = nom; }

            public override object Eval(Contexte c)
            {
                XsltContext x = c.Ns as XsltContext;
                if (x == null) throw new XPathException("Namespace Manager or XsltContext needed. This query has a prefix, variable, or user-defined function.");
                string p = string.Empty, l = _nom;
                int k = _nom.IndexOf(':');
                if (k > 0) { p = _nom.Substring(0, k); l = _nom.Substring(k + 1); }
                IXsltContextVariable v = x.ResolveVariable(p, l);
                if (v == null) throw new XPathException(string.Concat("The variable '", _nom, "' is undefined."));
                return DepuisExtension(v.Evaluate(x));
            }
        }

        private sealed class Filtre : Expr
        {
            private readonly Expr _e;
            public readonly List<Expr> Predicats = new List<Expr>();
            public Filtre(Expr e) { _e = e; }
            public override XPathResultType Type { get { return XPathResultType.NodeSet; } }

            public override object Eval(Contexte c)
            {
                List<XmlNode> l = EnNoeuds(_e.Eval(c));
                for (int i = 0; i < Predicats.Count; i++) l = Appliquer(Predicats[i], l, c);
                return l;
            }
        }

        private static List<XmlNode> Appliquer(Expr predicat, List<XmlNode> l, Contexte parent)
        {
            List<XmlNode> r = new List<XmlNode>();
            for (int i = 0; i < l.Count; i++)
            {
                Contexte c = new Contexte();
                c.Noeud = l[i];
                c.Position = i + 1;
                c.Taille = l.Count;
                c.Ns = parent.Ns;
                object v = predicat.Eval(c);
                bool garder = v is double ? (double)v == c.Position : EnBooleen(v);
                if (garder) r.Add(l[i]);
            }
            return r;
        }

        private sealed class Etape
        {
            public readonly string Axe;
            public readonly string TypeNoeud;   // node, text, comment, processing-instruction ; null pour un nom
            public readonly string Nom;         // nom, préfixe:*, * ; ou littéral de processing-instruction
            public readonly List<Expr> Predicats = new List<Expr>();

            public Etape(string axe, string typeNoeud, string nom)
            {
                switch (axe)
                {
                    case "child": case "descendant": case "descendant-or-self": case "parent": case "ancestor":
                    case "ancestor-or-self": case "following-sibling": case "preceding-sibling": case "following":
                    case "preceding": case "attribute": case "self": case "namespace":
                        break;
                    default:
                        throw new XPathException(string.Concat("'", axe, "' is an invalid axis."));
                }
                Axe = axe;
                TypeNoeud = typeNoeud;
                Nom = nom;
            }

            public static Etape DescendantOuSoi() { return new Etape("descendant-or-self", "node", null); }

            public bool Correspond(XmlNode n, IXmlNamespaceResolver ns)
            {
                if (TypeNoeud != null)
                {
                    switch (TypeNoeud)
                    {
                        case "node": return true;
                        case "text": return EstTexte(n);
                        case "comment": return n.NodeType == XmlNodeType.Comment;
                        default: return n.NodeType == XmlNodeType.ProcessingInstruction && (Nom == null || n.Name == Nom);
                    }
                }
                XmlNodeType principal = Axe == "attribute" ? XmlNodeType.Attribute : XmlNodeType.Element;
                if (n.NodeType != principal) return false;
                if (Nom == "*") return true;
                int k = Nom.IndexOf(':');
                string prefixe = k > 0 ? Nom.Substring(0, k) : string.Empty;
                string local = k > 0 ? Nom.Substring(k + 1) : Nom;
                string uri = string.Empty;
                if (prefixe.Length > 0)
                {
                    if (ns == null) throw new XPathException("Namespace Manager or XsltContext needed. This query has a prefix, variable, or user-defined function.");
                    uri = ns.LookupNamespace(prefixe);
                    if (uri == null) throw new XPathException(string.Concat("Namespace prefix '", prefixe, "' is not defined."));
                }
                if (n.NamespaceURI != uri) return false;
                return local == "*" || n.LocalName == local;
            }

            // Nœuds de l'axe dans l'ordre de proximité (§2.4).
            public List<XmlNode> Parcourir(XmlNode n)
            {
                List<XmlNode> l = new List<XmlNode>();
                switch (Axe)
                {
                    case "self": l.Add(n); break;
                    case "child": l.AddRange(Enfants(n)); break;
                    case "attribute": if (n is XmlElement) l.AddRange(Attributs((XmlElement)n)); break;
                    case "parent": { XmlNode p = Parent(n); if (p != null) l.Add(p); break; }
                    case "ancestor-or-self": l.Add(n); for (XmlNode p = Parent(n); p != null; p = Parent(p)) l.Add(p); break;
                    case "ancestor": for (XmlNode p = Parent(n); p != null; p = Parent(p)) l.Add(p); break;
                    case "descendant-or-self": l.Add(n); Descendre(n, l); break;
                    case "descendant": Descendre(n, l); break;
                    case "following-sibling":
                    case "preceding-sibling":
                        {
                            if (n is XmlAttribute) break;
                            XmlNode p = n.ParentNode;
                            if (p == null) break;
                            List<XmlNode> freres = Enfants(p);
                            int i = freres.IndexOf(n);
                            if (Axe == "following-sibling") for (int k = i + 1; k < freres.Count; k++) l.Add(freres[k]);
                            else for (int k = i - 1; k >= 0; k--) l.Add(freres[k]);
                            break;
                        }
                    case "following":
                        {
                            XmlNode x = n is XmlAttribute ? ((XmlAttribute)n).OwnerElement : n;
                            if (x == null) break;
                            for (XmlNode a = x; a != null; a = a.ParentNode)
                            {
                                XmlNode p = a.ParentNode;
                                if (p == null) break;
                                List<XmlNode> freres = Enfants(p);
                                for (int k = freres.IndexOf(a) + 1; k < freres.Count; k++)
                                {
                                    l.Add(freres[k]);
                                    Descendre(freres[k], l);
                                }
                            }
                            if (n is XmlAttribute) { List<XmlNode> d = new List<XmlNode>(); Descendre(x, d); d.AddRange(l); l = d; }
                            break;
                        }
                    case "preceding":
                        {
                            XmlNode x = n is XmlAttribute ? ((XmlAttribute)n).OwnerElement : n;
                            if (x == null) break;
                            List<XmlNode> tout = new List<XmlNode>();
                            for (XmlNode a = x; a != null; a = a.ParentNode)
                            {
                                XmlNode p = a.ParentNode;
                                if (p == null) break;
                                List<XmlNode> freres = Enfants(p);
                                List<XmlNode> bloc = new List<XmlNode>();
                                int fin = freres.IndexOf(a);
                                for (int k = 0; k < fin; k++) { bloc.Add(freres[k]); Descendre(freres[k], bloc); }
                                tout.InsertRange(0, bloc);
                            }
                            for (int k = tout.Count - 1; k >= 0; k--) l.Add(tout[k]);
                            break;
                        }
                }
                return l;
            }

            private static void Descendre(XmlNode n, List<XmlNode> l)
            {
                List<XmlNode> e = Enfants(n);
                for (int i = 0; i < e.Count; i++)
                {
                    l.Add(e[i]);
                    Descendre(e[i], l);
                }
            }
        }

        private sealed class Chemin : Expr
        {
            private readonly Expr _depart;
            private readonly bool _absolu;
            public readonly List<Etape> Etapes = new List<Etape>();

            public Chemin(Expr depart, bool absolu) { _depart = depart; _absolu = absolu; }
            public override XPathResultType Type { get { return XPathResultType.NodeSet; } }

            public override object Eval(Contexte c)
            {
                List<XmlNode> courant;
                if (_depart != null) courant = EnNoeuds(_depart.Eval(c));
                else
                {
                    courant = new List<XmlNode>();
                    courant.Add(_absolu ? Racine(c.Noeud) : c.Noeud);
                }
                for (int e = 0; e < Etapes.Count; e++)
                {
                    Etape etape = Etapes[e];
                    List<XmlNode> suivant = new List<XmlNode>();
                    for (int i = 0; i < courant.Count; i++)
                    {
                        List<XmlNode> axe = etape.Parcourir(courant[i]);
                        List<XmlNode> l = new List<XmlNode>();
                        for (int k = 0; k < axe.Count; k++)
                            if (etape.Correspond(axe[k], c.Ns)) l.Add(axe[k]);
                        for (int p = 0; p < etape.Predicats.Count; p++) l = Appliquer(etape.Predicats[p], l, c);
                        suivant.AddRange(l);
                    }
                    courant = courant.Count > 1 || EstInverse(etape.Axe) || etape.Axe == "following" || etape.Axe == "descendant" || etape.Axe == "descendant-or-self"
                        ? Trier(suivant)
                        : suivant;
                }
                return courant;
            }

            private static bool EstInverse(string axe)
            {
                return axe == "ancestor" || axe == "ancestor-or-self" || axe == "preceding" || axe == "preceding-sibling";
            }
        }

        private sealed class Fonction : Expr
        {
            private readonly string _nom;
            public readonly List<Expr> Args = new List<Expr>();
            public Fonction(string nom) { _nom = nom; }

            public override XPathResultType Type
            {
                get
                {
                    switch (_nom)
                    {
                        case "last": case "position": case "count": case "string-length": case "number": case "sum":
                        case "floor": case "ceiling": case "round": return XPathResultType.Number;
                        case "boolean": case "not": case "true": case "false": case "lang": case "starts-with": case "contains":
                            return XPathResultType.Boolean;
                        case "id": return XPathResultType.NodeSet;
                        case "local-name": case "namespace-uri": case "name": case "string": case "concat": case "substring-before":
                        case "substring-after": case "substring": case "normalize-space": case "translate":
                            return XPathResultType.String;
                    }
                    return XPathResultType.Any;
                }
            }

            private void Nombre(int min, int max)
            {
                if (Args.Count < min || Args.Count > max)
                    throw new XPathException(string.Concat("Function '", _nom, "()' has an invalid number of arguments."));
            }

            private string ArgChaine(Contexte c, int i) { return i < Args.Count ? EnChaine(Args[i].Eval(c)) : Chaine(c.Noeud); }

            private XmlNode Premier(Contexte c)
            {
                if (Args.Count == 0) return c.Noeud;
                List<XmlNode> l = EnNoeuds(Args[0].Eval(c));
                return l.Count > 0 ? l[0] : null;
            }

            public override object Eval(Contexte c)
            {
                switch (_nom)
                {
                    case "last": Nombre(0, 0); return (double)c.Taille;
                    case "position": Nombre(0, 0); return (double)c.Position;
                    case "count": Nombre(1, 1); return (double)EnNoeuds(Args[0].Eval(c)).Count;
                    case "id": Nombre(1, 1); return new List<XmlNode>();
                    case "local-name": { Nombre(0, 1); XmlNode n = Premier(c); return n != null && EstNomme(n) ? n.LocalName : string.Empty; }
                    case "namespace-uri": { Nombre(0, 1); XmlNode n = Premier(c); return n != null && EstNomme(n) ? n.NamespaceURI : string.Empty; }
                    case "name": { Nombre(0, 1); XmlNode n = Premier(c); return n != null && EstNomme(n) ? n.Name : string.Empty; }
                    case "string": Nombre(0, 1); return ArgChaine(c, 0);
                    case "concat":
                        {
                            if (Args.Count < 2) Nombre(2, int.MaxValue);
                            StringBuilder sb = new StringBuilder();
                            for (int i = 0; i < Args.Count; i++) sb.Append(EnChaine(Args[i].Eval(c)));
                            return sb.ToString();
                        }
                    case "starts-with": Nombre(2, 2); return ArgChaine(c, 0).StartsWith(ArgChaine(c, 1), StringComparison.Ordinal);
                    case "contains": Nombre(2, 2); return ArgChaine(c, 0).IndexOf(ArgChaine(c, 1), StringComparison.Ordinal) >= 0;
                    case "substring-before":
                        {
                            Nombre(2, 2);
                            string s = ArgChaine(c, 0), t = ArgChaine(c, 1);
                            int k = s.IndexOf(t, StringComparison.Ordinal);
                            return k < 0 ? string.Empty : s.Substring(0, k);
                        }
                    case "substring-after":
                        {
                            Nombre(2, 2);
                            string s = ArgChaine(c, 0), t = ArgChaine(c, 1);
                            int k = s.IndexOf(t, StringComparison.Ordinal);
                            return k < 0 ? string.Empty : s.Substring(k + t.Length);
                        }
                    case "substring":
                        {
                            Nombre(2, 3);
                            string s = ArgChaine(c, 0);
                            double debut = Math.Round(EnNombre(Args[1].Eval(c)), MidpointRounding.AwayFromZero);
                            double fin = Args.Count > 2 ? debut + Math.Round(EnNombre(Args[2].Eval(c)), MidpointRounding.AwayFromZero) : double.PositiveInfinity;
                            if (double.IsNaN(debut) || double.IsNaN(fin)) return string.Empty;
                            StringBuilder sb = new StringBuilder();
                            for (int i = 0; i < s.Length; i++)
                            {
                                double pos = i + 1;
                                if (pos >= debut && pos < fin) sb.Append(s[i]);
                            }
                            return sb.ToString();
                        }
                    case "string-length": Nombre(0, 1); return (double)ArgChaine(c, 0).Length;
                    case "normalize-space":
                        {
                            Nombre(0, 1);
                            string s = ArgChaine(c, 0);
                            StringBuilder sb = new StringBuilder();
                            bool blanc = false;
                            for (int i = 0; i < s.Length; i++)
                            {
                                char ch = s[i];
                                if (ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r') { blanc = sb.Length > 0; continue; }
                                if (blanc) { sb.Append(' '); blanc = false; }
                                sb.Append(ch);
                            }
                            return sb.ToString();
                        }
                    case "translate":
                        {
                            Nombre(3, 3);
                            string s = ArgChaine(c, 0), de = ArgChaine(c, 1), vers = ArgChaine(c, 2);
                            StringBuilder sb = new StringBuilder();
                            for (int i = 0; i < s.Length; i++)
                            {
                                int k = de.IndexOf(s[i]);
                                if (k < 0) sb.Append(s[i]);
                                else if (k < vers.Length) sb.Append(vers[k]);
                            }
                            return sb.ToString();
                        }
                    case "boolean": Nombre(1, 1); return EnBooleen(Args[0].Eval(c));
                    case "not": Nombre(1, 1); return !EnBooleen(Args[0].Eval(c));
                    case "true": Nombre(0, 0); return true;
                    case "false": Nombre(0, 0); return false;
                    case "lang":
                        {
                            Nombre(1, 1);
                            string voulu = ArgChaine(c, 0);
                            for (XmlNode n = c.Noeud; n != null; n = Parent(n))
                            {
                                XmlElement e = n as XmlElement;
                                if (e == null || !e.HasAttribute("xml:lang")) continue;
                                string l = e.GetAttribute("xml:lang");
                                return string.Equals(l, voulu, StringComparison.OrdinalIgnoreCase)
                                    || l.StartsWith(voulu + "-", StringComparison.OrdinalIgnoreCase);
                            }
                            return false;
                        }
                    case "number": Nombre(0, 1); return Args.Count == 0 ? EnNombre(Chaine(c.Noeud)) : EnNombre(Args[0].Eval(c));
                    case "sum":
                        {
                            Nombre(1, 1);
                            List<XmlNode> l = EnNoeuds(Args[0].Eval(c));
                            double s = 0;
                            for (int i = 0; i < l.Count; i++) s += EnNombre(Chaine(l[i]));
                            return s;
                        }
                    case "floor": Nombre(1, 1); return Math.Floor(EnNombre(Args[0].Eval(c)));
                    case "ceiling": Nombre(1, 1); return Math.Ceiling(EnNombre(Args[0].Eval(c)));
                    case "round": Nombre(1, 1); return Math.Floor(EnNombre(Args[0].Eval(c)) + 0.5);
                }
                return Extension(c);
            }

            private object Extension(Contexte c)
            {
                XsltContext x = c.Ns as XsltContext;
                if (x == null) throw new XPathException(string.Concat("'", _nom, "()' is an unknown XSLT function."));
                string p = string.Empty, l = _nom;
                int k = _nom.IndexOf(':');
                if (k > 0) { p = _nom.Substring(0, k); l = _nom.Substring(k + 1); }
                object[] args = new object[Args.Count];
                XPathResultType[] types = new XPathResultType[Args.Count];
                for (int i = 0; i < Args.Count; i++)
                {
                    object v = Args[i].Eval(c);
                    args[i] = VersExtension(v);
                    types[i] = v is List<XmlNode> ? XPathResultType.NodeSet : v is string ? XPathResultType.String : v is bool ? XPathResultType.Boolean : XPathResultType.Number;
                }
                IXsltContextFunction f = x.ResolveFunction(p, l, types);
                if (f == null) throw new XPathException(string.Concat("'", _nom, "()' is an unknown XSLT function."));
                XmlDocument d = c.Noeud as XmlDocument ?? c.Noeud.OwnerDocument;
                return DepuisExtension(f.Invoke(x, args, new NavigateurDom(c.Noeud, d)));
            }
        }
    }
}

namespace System.Xml.Xsl
{
    using System.Xml.XPath;

    public interface IXsltContextFunction
    {
        XPathResultType[] ArgTypes { get; }
        int Maxargs { get; }
        int Minargs { get; }
        XPathResultType ReturnType { get; }
        object Invoke(XsltContext xsltContext, object[] args, XPathNavigator docContext);
    }

    public interface IXsltContextVariable
    {
        bool IsLocal { get; }
        bool IsParam { get; }
        XPathResultType VariableType { get; }
        object Evaluate(XsltContext xsltContext);
    }

    public abstract class XsltContext : XmlNamespaceManager
    {
        protected XsltContext() : base(new NameTable()) { }
        protected XsltContext(NameTable table) : base(table) { }

        public abstract bool Whitespace { get; }
        public abstract int CompareDocument(string baseUri, string nextbaseUri);
        public abstract bool PreserveWhitespace(XPathNavigator node);
        public abstract IXsltContextFunction ResolveFunction(string prefix, string name, XPathResultType[] ArgTypes);
        public abstract IXsltContextVariable ResolveVariable(string prefix, string name);
    }

    public class XsltException : SystemException
    {
        public XsltException() { }
        public XsltException(string message) : base(message) { }
        public XsltException(string message, Exception innerException) : base(message, innerException) { }
        public virtual int LineNumber { get { return 0; } }
        public virtual int LinePosition { get { return 0; } }
        public virtual string SourceUri { get { return null; } }
    }

    public class XsltCompileException : XsltException
    {
        public XsltCompileException() { }
        public XsltCompileException(string message) : base(message) { }
        public XsltCompileException(Exception inner, string sourceUri, int lineNumber, int linePosition) : base(inner != null ? inner.Message : string.Empty, inner) { }
    }

    public sealed class XsltSettings
    {
        public XsltSettings() { }
        public XsltSettings(bool enableDocumentFunction, bool enableScript) { EnableDocumentFunction = enableDocumentFunction; EnableScript = enableScript; }
        public static XsltSettings Default { get { return new XsltSettings(); } }
        public static XsltSettings TrustedXslt { get { return new XsltSettings(true, true); } }
        public bool EnableDocumentFunction { get; set; }
        public bool EnableScript { get; set; }
    }

    public class XsltArgumentList
    {
        private readonly Dictionary<string, object> _params = new Dictionary<string, object>();
        private readonly Dictionary<string, object> _extensions = new Dictionary<string, object>();

        public void AddParam(string name, string namespaceUri, object parameter) { _params[string.Concat(namespaceUri, "|", name)] = parameter; }

        public object GetParam(string name, string namespaceUri)
        {
            object v;
            return _params.TryGetValue(string.Concat(namespaceUri, "|", name), out v) ? v : null;
        }

        public object RemoveParam(string name, string namespaceUri)
        {
            object v = GetParam(name, namespaceUri);
            _params.Remove(string.Concat(namespaceUri, "|", name));
            return v;
        }

        public void AddExtensionObject(string namespaceUri, object extension) { _extensions[namespaceUri] = extension; }

        public object GetExtensionObject(string namespaceUri)
        {
            object v;
            return _extensions.TryGetValue(namespaceUri, out v) ? v : null;
        }

        public object RemoveExtensionObject(string namespaceUri)
        {
            object v = GetExtensionObject(namespaceUri);
            _extensions.Remove(namespaceUri);
            return v;
        }

        public void Clear() { _params.Clear(); _extensions.Clear(); }
    }

    // La feuille de style est lue et gardée ; la transformation n'est pas
    // encore écrite et le dit par une exception.
    public sealed class XslCompiledTransform
    {
        private XmlDocument _feuille;

        public XslCompiledTransform() { }
        public XslCompiledTransform(bool enableDebug) { }

        public XmlWriterSettings OutputSettings
        {
            get
            {
                XmlWriterSettings s = new XmlWriterSettings();
                if (_feuille != null)
                {
                    XmlNamespaceManager ns = new XmlNamespaceManager(_feuille.NameTable);
                    ns.AddNamespace("xsl", "http://www.w3.org/1999/XSL/Transform");
                    XmlElement o = _feuille.SelectSingleNode("/*/xsl:output", ns) as XmlElement;
                    if (o != null)
                    {
                        s.Indent = o.GetAttribute("indent") == "yes";
                        s.OmitXmlDeclaration = o.GetAttribute("omit-xml-declaration") == "yes";
                        string enc = o.GetAttribute("encoding");
                        if (enc.Length > 0)
                        {
                            try { s.Encoding = Encoding.GetEncoding(enc); }
                            catch (Exception) { }
                        }
                    }
                }
                return s;
            }
        }

        public void Load(string stylesheetUri) { _feuille = new XmlDocument(); _feuille.Load(stylesheetUri); }
        public void Load(string stylesheetUri, XsltSettings settings, XmlResolver stylesheetResolver) { Load(stylesheetUri); }
        public void Load(XmlReader stylesheet) { _feuille = new XmlDocument(); _feuille.Load(stylesheet); }
        public void Load(XmlReader stylesheet, XsltSettings settings, XmlResolver stylesheetResolver) { Load(stylesheet); }

        public void Load(IXPathNavigable stylesheet)
        {
            _feuille = new XmlDocument();
            _feuille.LoadXml(stylesheet.CreateNavigator().OuterXml);
        }

        public void Load(IXPathNavigable stylesheet, XsltSettings settings, XmlResolver stylesheetResolver) { Load(stylesheet); }
        public void Load(Type compiledStylesheet) { throw NonEcrite(); }

        private static NotSupportedException NonEcrite()
        {
            return new NotSupportedException("XSLT transformations are not supported yet by the built-in .NET runtime.");
        }

        public void Transform(string inputUri, string resultsFile) { throw NonEcrite(); }
        public void Transform(string inputUri, XmlWriter results) { throw NonEcrite(); }
        public void Transform(string inputUri, XsltArgumentList arguments, Stream results) { throw NonEcrite(); }
        public void Transform(string inputUri, XsltArgumentList arguments, TextWriter results) { throw NonEcrite(); }
        public void Transform(string inputUri, XsltArgumentList arguments, XmlWriter results) { throw NonEcrite(); }
        public void Transform(XmlReader input, XmlWriter results) { throw NonEcrite(); }
        public void Transform(XmlReader input, XsltArgumentList arguments, Stream results) { throw NonEcrite(); }
        public void Transform(XmlReader input, XsltArgumentList arguments, TextWriter results) { throw NonEcrite(); }
        public void Transform(XmlReader input, XsltArgumentList arguments, XmlWriter results) { throw NonEcrite(); }
        public void Transform(IXPathNavigable input, XmlWriter results) { throw NonEcrite(); }
        public void Transform(IXPathNavigable input, XsltArgumentList arguments, Stream results) { throw NonEcrite(); }
        public void Transform(IXPathNavigable input, XsltArgumentList arguments, TextWriter results) { throw NonEcrite(); }
        public void Transform(IXPathNavigable input, XsltArgumentList arguments, XmlWriter results) { throw NonEcrite(); }
    }
}
