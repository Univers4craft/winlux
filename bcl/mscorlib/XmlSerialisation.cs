// System.Xml.Serialization (lot 7 de #733) : attributs et XmlSerializer.
//
// Sources : documentation publique de XmlSerializer et des attributs qui
// règlent la sérialisation XML (Microsoft Learn : « Introducing XML
// Serialization », « Attributes That Control XML Serialization », « Examples
// of XML Serialization »), qui décrit les noms d'éléments produits, le
// traitement des collections, des attributs, du texte et des valeurs nulles.
//
// Le sérialiseur parcourt les membres publics par réflexion à chaque appel,
// sans produire de code : champs publics, puis propriétés publiques en
// lecture et écriture (ou en lecture seule pour une collection), en
// commençant par la classe de base.

using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Text;
using System.Xml.Schema;

namespace System.Xml.Schema
{
    public enum XmlSchemaForm { None = 0, Qualified = 1, Unqualified = 2 }
}

namespace System.Xml.Serialization
{
    [AttributeUsage(AttributeTargets.Class | AttributeTargets.Struct | AttributeTargets.Enum | AttributeTargets.Interface | AttributeTargets.ReturnValue)]
    public class XmlRootAttribute : Attribute
    {
        public XmlRootAttribute() { }
        public XmlRootAttribute(string elementName) { ElementName = elementName; }
        public string ElementName { get; set; }
        public string Namespace { get; set; }
        public string DataType { get; set; }
        public bool IsNullable { get; set; }
    }

    [AttributeUsage(AttributeTargets.Class | AttributeTargets.Struct | AttributeTargets.Enum | AttributeTargets.Interface)]
    public class XmlTypeAttribute : Attribute
    {
        public XmlTypeAttribute() { IncludeInSchema = true; }
        public XmlTypeAttribute(string typeName) : this() { TypeName = typeName; }
        public string TypeName { get; set; }
        public string Namespace { get; set; }
        public bool IncludeInSchema { get; set; }
        public bool AnonymousType { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue, AllowMultiple = true)]
    public class XmlElementAttribute : Attribute
    {
        public XmlElementAttribute() { Order = -1; }
        public XmlElementAttribute(string elementName) : this() { ElementName = elementName; }
        public XmlElementAttribute(Type type) : this() { Type = type; }
        public XmlElementAttribute(string elementName, Type type) : this() { ElementName = elementName; Type = type; }
        public string ElementName { get; set; }
        public Type Type { get; set; }
        public string Namespace { get; set; }
        public string DataType { get; set; }
        public bool IsNullable { get; set; }
        public int Order { get; set; }
        public XmlSchemaForm Form { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue)]
    public class XmlAttributeAttribute : Attribute
    {
        public XmlAttributeAttribute() { }
        public XmlAttributeAttribute(string attributeName) { AttributeName = attributeName; }
        public XmlAttributeAttribute(Type type) { Type = type; }
        public XmlAttributeAttribute(string attributeName, Type type) { AttributeName = attributeName; Type = type; }
        public string AttributeName { get; set; }
        public Type Type { get; set; }
        public string Namespace { get; set; }
        public string DataType { get; set; }
        public XmlSchemaForm Form { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue)]
    public class XmlArrayAttribute : Attribute
    {
        public XmlArrayAttribute() { Order = -1; }
        public XmlArrayAttribute(string elementName) : this() { ElementName = elementName; }
        public string ElementName { get; set; }
        public string Namespace { get; set; }
        public bool IsNullable { get; set; }
        public int Order { get; set; }
        public XmlSchemaForm Form { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue, AllowMultiple = true)]
    public class XmlArrayItemAttribute : Attribute
    {
        public XmlArrayItemAttribute() { }
        public XmlArrayItemAttribute(string elementName) { ElementName = elementName; }
        public XmlArrayItemAttribute(Type type) { Type = type; }
        public XmlArrayItemAttribute(string elementName, Type type) { ElementName = elementName; Type = type; }
        public string ElementName { get; set; }
        public Type Type { get; set; }
        public string Namespace { get; set; }
        public string DataType { get; set; }
        public bool IsNullable { get; set; }
        public int NestingLevel { get; set; }
        public XmlSchemaForm Form { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue)]
    public class XmlIgnoreAttribute : Attribute { }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue)]
    public class XmlTextAttribute : Attribute
    {
        public XmlTextAttribute() { }
        public XmlTextAttribute(Type type) { Type = type; }
        public Type Type { get; set; }
        public string DataType { get; set; }
    }

    [AttributeUsage(AttributeTargets.Field)]
    public class XmlEnumAttribute : Attribute
    {
        public XmlEnumAttribute() { }
        public XmlEnumAttribute(string name) { Name = name; }
        public string Name { get; set; }
    }

    [AttributeUsage(AttributeTargets.Class | AttributeTargets.Struct | AttributeTargets.Interface | AttributeTargets.Method, AllowMultiple = true)]
    public class XmlIncludeAttribute : Attribute
    {
        public XmlIncludeAttribute(Type type) { Type = type; }
        public Type Type { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue, AllowMultiple = true)]
    public class XmlAnyElementAttribute : Attribute
    {
        public XmlAnyElementAttribute() { }
        public XmlAnyElementAttribute(string name) { Name = name; }
        public XmlAnyElementAttribute(string name, string ns) { Name = name; Namespace = ns; }
        public string Name { get; set; }
        public string Namespace { get; set; }
        public int Order { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue)]
    public class XmlAnyAttributeAttribute : Attribute { }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue)]
    public class XmlChoiceIdentifierAttribute : Attribute
    {
        public XmlChoiceIdentifierAttribute() { }
        public XmlChoiceIdentifierAttribute(string name) { MemberName = name; }
        public string MemberName { get; set; }
    }

    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Field | AttributeTargets.Parameter | AttributeTargets.ReturnValue)]
    public class XmlNamespaceDeclarationsAttribute : Attribute { }

    [AttributeUsage(AttributeTargets.Assembly | AttributeTargets.Class | AttributeTargets.Struct | AttributeTargets.Interface | AttributeTargets.Enum | AttributeTargets.Delegate)]
    public sealed class XmlSerializerAssemblyAttribute : Attribute
    {
        public XmlSerializerAssemblyAttribute() { }
        public XmlSerializerAssemblyAttribute(string assemblyName) { AssemblyName = assemblyName; }
        public XmlSerializerAssemblyAttribute(string assemblyName, string codeBase) { AssemblyName = assemblyName; CodeBase = codeBase; }
        public string AssemblyName { get; set; }
        public string CodeBase { get; set; }
    }

    [AttributeUsage(AttributeTargets.Class | AttributeTargets.Struct | AttributeTargets.Interface)]
    public sealed class XmlSchemaProviderAttribute : Attribute
    {
        public XmlSchemaProviderAttribute(string methodName) { MethodName = methodName; }
        public string MethodName { get; private set; }
        public bool IsAny { get; set; }
    }

    public interface IXmlSerializable
    {
        object GetSchema();
        void ReadXml(XmlReader reader);
        void WriteXml(XmlWriter writer);
    }

    public class XmlSerializerNamespaces
    {
        private readonly List<XmlQualifiedName> _l = new List<XmlQualifiedName>();

        public XmlSerializerNamespaces() { }
        public XmlSerializerNamespaces(XmlQualifiedName[] namespaces) { if (namespaces != null) _l.AddRange(namespaces); }
        public XmlSerializerNamespaces(XmlSerializerNamespaces namespaces) { if (namespaces != null) _l.AddRange(namespaces._l); }

        public int Count { get { return _l.Count; } }
        public void Add(string prefix, string ns) { _l.Add(new XmlQualifiedName(prefix ?? string.Empty, ns ?? string.Empty)); }
        public XmlQualifiedName[] ToArray() { return _l.ToArray(); }
    }

    // Surcharges d'attributs : gardées, appliquées au membre nommé.
    public class XmlAttributes
    {
        public XmlAttributes() { XmlElements = new XmlElementAttributes(); XmlArrayItems = new XmlArrayItemAttributes(); }
        public XmlAttributes(ICustomAttributeProvider provider) : this() { }
        public bool XmlIgnore { get; set; }
        public XmlRootAttribute XmlRoot { get; set; }
        public XmlTypeAttribute XmlType { get; set; }
        public XmlTextAttribute XmlText { get; set; }
        public XmlArrayAttribute XmlArray { get; set; }
        public XmlAttributeAttribute XmlAttribute { get; set; }
        public XmlElementAttributes XmlElements { get; private set; }
        public XmlArrayItemAttributes XmlArrayItems { get; private set; }
        public object XmlDefaultValue { get; set; }
        public bool Xmlns { get; set; }
    }

    public class XmlElementAttributes : IEnumerable
    {
        private readonly List<XmlElementAttribute> _l = new List<XmlElementAttribute>();
        public int Count { get { return _l.Count; } }
        public XmlElementAttribute this[int index] { get { return _l[index]; } set { _l[index] = value; } }
        public int Add(XmlElementAttribute attribute) { _l.Add(attribute); return _l.Count - 1; }
        public void Clear() { _l.Clear(); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
    }

    public class XmlArrayItemAttributes : IEnumerable
    {
        private readonly List<XmlArrayItemAttribute> _l = new List<XmlArrayItemAttribute>();
        public int Count { get { return _l.Count; } }
        public XmlArrayItemAttribute this[int index] { get { return _l[index]; } set { _l[index] = value; } }
        public int Add(XmlArrayItemAttribute attribute) { _l.Add(attribute); return _l.Count - 1; }
        public void Clear() { _l.Clear(); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
    }

    public class XmlAttributeOverrides
    {
        private readonly Dictionary<string, XmlAttributes> _d = new Dictionary<string, XmlAttributes>();

        public void Add(Type type, XmlAttributes attributes) { Add(type, string.Empty, attributes); }
        public void Add(Type type, string member, XmlAttributes attributes) { _d[string.Concat(type.FullName, "|", member)] = attributes; }
        public XmlAttributes this[Type type] { get { return this[type, string.Empty]; } }

        public XmlAttributes this[Type type, string member]
        {
            get
            {
                XmlAttributes a;
                return _d.TryGetValue(string.Concat(type.FullName, "|", member), out a) ? a : null;
            }
        }
    }

    public class XmlNodeEventArgs : EventArgs
    {
        internal XmlNodeEventArgs() { }
        public int LineNumber { get; internal set; }
        public int LinePosition { get; internal set; }
        public string LocalName { get; internal set; }
        public string Name { get; internal set; }
        public string NamespaceURI { get; internal set; }
        public XmlNodeType NodeType { get; internal set; }
        public object ObjectBeingDeserialized { get; internal set; }
        public string Text { get; internal set; }
    }

    public delegate void XmlNodeEventHandler(object sender, XmlNodeEventArgs e);
    public delegate void XmlElementEventHandler(object sender, XmlNodeEventArgs e);
    public delegate void XmlAttributeEventHandler(object sender, XmlNodeEventArgs e);
    public delegate void UnreferencedObjectEventHandler(object sender, EventArgs e);

    public class XmlSerializer
    {
        private const string NsXsi = "http://www.w3.org/2001/XMLSchema-instance";
        private const string NsXsd = "http://www.w3.org/2001/XMLSchema";

        private readonly Type _type;
        private readonly XmlRootAttribute _racine;
        private readonly string _ns;
        private readonly XmlAttributeOverrides _surcharges;
        private readonly Type[] _autres;

        protected XmlSerializer() { }
        public XmlSerializer(Type type) : this(type, null, null, null, null) { }
        public XmlSerializer(Type type, string defaultNamespace) : this(type, null, null, null, defaultNamespace) { }
        public XmlSerializer(Type type, Type[] extraTypes) : this(type, null, extraTypes, null, null) { }
        public XmlSerializer(Type type, XmlRootAttribute root) : this(type, null, null, root, null) { }
        public XmlSerializer(Type type, XmlAttributeOverrides overrides) : this(type, overrides, null, null, null) { }

        public XmlSerializer(Type type, XmlAttributeOverrides overrides, Type[] extraTypes, XmlRootAttribute root, string defaultNamespace)
        {
            if (type == null) throw new ArgumentNullException("type");
            _type = type;
            _surcharges = overrides;
            _autres = extraTypes ?? new Type[0];
            _racine = root;
            _ns = defaultNamespace ?? string.Empty;
        }

        public XmlSerializer(Type type, XmlAttributeOverrides overrides, Type[] extraTypes, XmlRootAttribute root, string defaultNamespace, string location)
            : this(type, overrides, extraTypes, root, defaultNamespace) { }

        public static XmlSerializer[] FromTypes(Type[] types)
        {
            if (types == null) return new XmlSerializer[0];
            XmlSerializer[] r = new XmlSerializer[types.Length];
            for (int i = 0; i < types.Length; i++) r[i] = new XmlSerializer(types[i]);
            return r;
        }

        public event XmlAttributeEventHandler UnknownAttribute { add { } remove { } }
        public event XmlElementEventHandler UnknownElement { add { } remove { } }
        public event XmlNodeEventHandler UnknownNode { add { } remove { } }
        public event UnreferencedObjectEventHandler UnreferencedObject { add { } remove { } }

        // ── Description d'un type ──

        private sealed class Membre
        {
            public string Nom;
            public MemberInfo Info;
            public Type Type;
            public bool EnAttribut;
            public bool EnTexte;
            public bool Collection;
            public bool Aplati;        // XmlElement sur une collection : pas d'élément englobant
            public string NomItem;     // nom des éléments d'une collection
            public Type TypeItem;
            public bool PeutEcrire;
            public bool Nullable;

            public object Lire(object o)
            {
                PropertyInfo p = Info as PropertyInfo;
                return p != null ? p.GetValue(o, null) : ((FieldInfo)Info).GetValue(o);
            }

            public void Ecrire(object o, object v)
            {
                PropertyInfo p = Info as PropertyInfo;
                if (p != null) p.SetValue(o, v, null);
                else ((FieldInfo)Info).SetValue(o, v);
            }
        }

        private static T Attr<T>(MemberInfo m) where T : Attribute
        {
            object[] a = m.GetCustomAttributes(typeof(T), true);
            return a.Length > 0 ? (T)a[0] : null;
        }

        private static readonly Dictionary<Type, List<Membre>> _cache = new Dictionary<Type, List<Membre>>();

        private List<Membre> Membres(Type t)
        {
            List<Membre> l;
            lock (_cache)
                if (_cache.TryGetValue(t, out l)) return l;
            l = new List<Membre>();
            List<Type> chaine = new List<Type>();
            for (Type b = t; b != null && b != typeof(object) && b != typeof(ValueType); b = b.BaseType) chaine.Insert(0, b);
            for (int k = 0; k < chaine.Count; k++)
            {
                Type b = chaine[k];
                const BindingFlags drapeaux = BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly;
                FieldInfo[] champs = b.GetFields(drapeaux);
                for (int i = 0; i < champs.Length; i++)
                {
                    FieldInfo f = champs[i];
                    if (f.IsStatic || f.IsInitOnly || f.IsLiteral) continue;
                    Membre m = Decrire(f, f.FieldType, true);
                    if (m != null) l.Add(m);
                }
                PropertyInfo[] props = b.GetProperties(drapeaux);
                for (int i = 0; i < props.Length; i++)
                {
                    PropertyInfo p = props[i];
                    if (!p.CanRead || p.GetIndexParameters().Length > 0) continue;
                    MethodInfo get = p.GetGetMethod();
                    if (get == null || get.IsStatic) continue;
                    bool ecrire = p.CanWrite && p.GetSetMethod() != null;
                    Membre m = Decrire(p, p.PropertyType, ecrire);
                    if (m == null) continue;
                    if (!ecrire && !m.Collection) continue;
                    l.Add(m);
                }
            }
            lock (_cache) _cache[t] = l;
            return l;
        }

        private Membre Decrire(MemberInfo info, Type type, bool ecrire)
        {
            if (Attr<XmlIgnoreAttribute>(info) != null) return null;
            XmlAttributes sur = _surcharges != null ? _surcharges[info.DeclaringType, info.Name] : null;
            if (sur != null && sur.XmlIgnore) return null;
            Membre m = new Membre();
            m.Info = info;
            m.Type = type;
            m.Nom = info.Name;
            m.PeutEcrire = ecrire;
            XmlAttributeAttribute aa = sur != null && sur.XmlAttribute != null ? sur.XmlAttribute : Attr<XmlAttributeAttribute>(info);
            XmlTextAttribute ta = sur != null && sur.XmlText != null ? sur.XmlText : Attr<XmlTextAttribute>(info);
            XmlElementAttribute ea = sur != null && sur.XmlElements.Count > 0 ? sur.XmlElements[0] : Attr<XmlElementAttribute>(info);
            XmlArrayAttribute ra = sur != null && sur.XmlArray != null ? sur.XmlArray : Attr<XmlArrayAttribute>(info);
            XmlArrayItemAttribute ia = sur != null && sur.XmlArrayItems.Count > 0 ? sur.XmlArrayItems[0] : Attr<XmlArrayItemAttribute>(info);
            if (aa != null)
            {
                m.EnAttribut = true;
                if (!string.IsNullOrEmpty(aa.AttributeName)) m.Nom = aa.AttributeName;
                return m;
            }
            if (ta != null) { m.EnTexte = true; return m; }
            m.Collection = EstCollection(type);
            if (m.Collection)
            {
                m.TypeItem = TypeElement(type);
                if (ia != null && ia.Type != null) m.TypeItem = ia.Type;
                if (ea != null && ea.Type != null) m.TypeItem = ea.Type;
                if (ea != null)
                {
                    m.Aplati = true;
                    m.NomItem = !string.IsNullOrEmpty(ea.ElementName) ? ea.ElementName : info.Name;
                }
                else
                {
                    if (ra != null && !string.IsNullOrEmpty(ra.ElementName)) m.Nom = ra.ElementName;
                    m.NomItem = ia != null && !string.IsNullOrEmpty(ia.ElementName) ? ia.ElementName : NomDeType(m.TypeItem);
                    m.Nullable = ra != null && ra.IsNullable;
                }
                return m;
            }
            if (ea != null)
            {
                if (!string.IsNullOrEmpty(ea.ElementName)) m.Nom = ea.ElementName;
                m.Nullable = ea.IsNullable;
            }
            return m;
        }

        private static bool EstCollection(Type t)
        {
            if (t == typeof(string) || t == typeof(byte[])) return false;
            if (t.IsArray) return true;
            return typeof(IEnumerable).IsAssignableFrom(t) && TypeElement(t) != null && !typeof(IDictionary).IsAssignableFrom(t);
        }

        private static Type TypeElement(Type t)
        {
            if (t.IsArray)
            {
                Type e = t.GetElementType();
                if (e != null) return e;
                string n = t.FullName ?? t.Name;
                if (n != null && n.EndsWith("[]"))
                {
                    string nom = n.Substring(0, n.Length - 2);
                    e = Type.GetType(nom);
                    if (e == null && t.Assembly != null) e = t.Assembly.GetType(nom);
                    if (e != null) return e;
                }
                return typeof(object);
            }
            if (t.IsGenericType)
            {
                Type[] a = t.GetGenericArguments();
                if (a.Length == 1) return a[0];
            }
            // Indexeur public Item(int) d'une collection non générique.
            PropertyInfo[] props = t.GetProperties(BindingFlags.Public | BindingFlags.Instance);
            for (int i = 0; i < props.Length; i++)
            {
                ParameterInfo[] ip = props[i].GetIndexParameters();
                if (props[i].Name == "Item" && ip.Length == 1 && ip[0].ParameterType == typeof(int)) return props[i].PropertyType;
            }
            for (Type b = t.BaseType; b != null; b = b.BaseType)
                if (b.IsGenericType && b.GetGenericArguments().Length == 1) return b.GetGenericArguments()[0];
            return null;
        }

        private static string NomPrimitif(Type t)
        {
            if (t == typeof(string)) return "string";
            if (t == typeof(int)) return "int";
            if (t == typeof(bool)) return "boolean";
            if (t == typeof(long)) return "long";
            if (t == typeof(short)) return "short";
            if (t == typeof(double)) return "double";
            if (t == typeof(float)) return "float";
            if (t == typeof(decimal)) return "decimal";
            if (t == typeof(DateTime)) return "dateTime";
            if (t == typeof(byte)) return "unsignedByte";
            if (t == typeof(sbyte)) return "byte";
            if (t == typeof(ushort)) return "unsignedShort";
            if (t == typeof(uint)) return "unsignedInt";
            if (t == typeof(ulong)) return "unsignedLong";
            if (t == typeof(char)) return "char";
            if (t == typeof(Guid)) return "guid";
            if (t == typeof(byte[])) return "base64Binary";
            if (t == typeof(TimeSpan)) return "TimeSpan";
            if (t == typeof(object)) return "anyType";
            return null;
        }

        private string NomDeType(Type t)
        {
            if (t == null) return "anyType";
            string p = NomPrimitif(t);
            if (p != null) return p;
            XmlTypeAttribute xt = Attr<XmlTypeAttribute>(t);
            if (xt != null && !string.IsNullOrEmpty(xt.TypeName)) return xt.TypeName;
            if (EstCollection(t)) return "ArrayOf" + Majuscule(NomDeType(TypeElement(t)));
            string n = t.Name;
            int k = n.IndexOf('`');
            if (k > 0)
            {
                StringBuilder sb = new StringBuilder(n.Substring(0, k));
                sb.Append("Of");
                Type[] a = t.GetGenericArguments();
                for (int i = 0; i < a.Length; i++) sb.Append(Majuscule(NomDeType(a[i])));
                n = sb.ToString();
            }
            return n;
        }

        private static string Majuscule(string s)
        {
            return string.IsNullOrEmpty(s) ? s : char.ToUpperInvariant(s[0]) + s.Substring(1);
        }

        private string NomRacine()
        {
            if (_racine != null && !string.IsNullOrEmpty(_racine.ElementName)) return _racine.ElementName;
            XmlAttributes sur = _surcharges != null ? _surcharges[_type] : null;
            if (sur != null && sur.XmlRoot != null && !string.IsNullOrEmpty(sur.XmlRoot.ElementName)) return sur.XmlRoot.ElementName;
            XmlRootAttribute r = Attr<XmlRootAttribute>(_type);
            if (r != null && !string.IsNullOrEmpty(r.ElementName)) return r.ElementName;
            return NomDeType(_type);
        }

        private string NsRacine()
        {
            if (_racine != null && _racine.Namespace != null) return _racine.Namespace;
            XmlRootAttribute r = Attr<XmlRootAttribute>(_type);
            if (r != null && r.Namespace != null) return r.Namespace;
            return _ns;
        }

        // ── Valeurs simples ──

        private static bool EstSimple(Type t)
        {
            return NomPrimitif(t) != null && t != typeof(object) || t.IsEnum || Nullable.GetUnderlyingType(t) != null;
        }

        private static string EnTexte(object v)
        {
            if (v == null) return string.Empty;
            if (v is string) return (string)v;
            if (v is bool) return XmlConvert.ToString((bool)v);
            if (v is DateTime) return XmlConvert.ToString((DateTime)v, XmlDateTimeSerializationMode.RoundtripKind);
            if (v is double) return XmlConvert.ToString((double)v);
            if (v is float) return XmlConvert.ToString((float)v);
            if (v is decimal) return XmlConvert.ToString((decimal)v);
            if (v is TimeSpan) return XmlConvert.ToString((TimeSpan)v);
            if (v is char) return XmlConvert.ToString((int)(char)v);
            if (v is byte[]) return Convert.ToBase64String((byte[])v);
            if (v is Enum) return TexteEnum((Enum)v);
            IFormattable f = v as IFormattable;
            return f != null ? f.ToString(null, CultureInfo.InvariantCulture) : v.ToString();
        }

        private static string NomEnum(Type t, string nom)
        {
            FieldInfo f = t.GetField(nom, BindingFlags.Public | BindingFlags.Static);
            if (f != null)
            {
                XmlEnumAttribute a = Attr<XmlEnumAttribute>(f);
                if (a != null && a.Name != null) return a.Name;
            }
            return nom;
        }

        private static string TexteEnum(Enum e)
        {
            Type t = e.GetType();
            string s = e.ToString();
            if (s.IndexOf(", ", StringComparison.Ordinal) < 0) return NomEnum(t, s);
            string[] parts = s.Split(new string[] { ", " }, StringSplitOptions.RemoveEmptyEntries);
            for (int i = 0; i < parts.Length; i++) parts[i] = NomEnum(t, parts[i]);
            return string.Join(" ", parts);
        }

        private static object DepuisTexte(string s, Type t)
        {
            Type sous = Nullable.GetUnderlyingType(t);
            if (sous != null) return s.Length == 0 ? null : DepuisTexte(s, sous);
            if (t.IsEnum)
            {
                string[] parts = s.Split(new char[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
                FieldInfo[] champs = t.GetFields(BindingFlags.Public | BindingFlags.Static);
                for (int i = 0; i < parts.Length; i++)
                {
                    for (int k = 0; k < champs.Length; k++)
                    {
                        XmlEnumAttribute a = Attr<XmlEnumAttribute>(champs[k]);
                        if (a != null && a.Name == parts[i]) { parts[i] = champs[k].Name; break; }
                    }
                }
                return Enum.Parse(t, string.Join(", ", parts));
            }
            if (t == typeof(char)) return (char)XmlConvert.ToInt32(s);
            return XmlReader.Convertir(s, t);
        }

        // ── Écriture ──

        public void Serialize(Stream stream, object o) { Serialize(stream, o, null); }

        public void Serialize(Stream stream, object o, XmlSerializerNamespaces namespaces)
        {
            XmlTextWriter w = new XmlTextWriter(stream, null);
            w.Formatting = Formatting.Indented;
            w.Indentation = 2;
            Serialize(w, o, namespaces);
            w.Flush();
        }

        public void Serialize(TextWriter textWriter, object o) { Serialize(textWriter, o, null); }

        public void Serialize(TextWriter textWriter, object o, XmlSerializerNamespaces namespaces)
        {
            XmlTextWriter w = new XmlTextWriter(textWriter);
            w.FermerSortie(false);
            w.Formatting = Formatting.Indented;
            w.Indentation = 2;
            Serialize(w, o, namespaces);
            w.Flush();
        }

        public void Serialize(XmlWriter xmlWriter, object o) { Serialize(xmlWriter, o, null); }

        public void Serialize(XmlWriter xmlWriter, object o, XmlSerializerNamespaces namespaces)
        {
            if (xmlWriter == null) throw new ArgumentNullException("xmlWriter");
            try
            {
                if (xmlWriter.WriteState == WriteState.Start) xmlWriter.WriteStartDocument();
                string ns = NsRacine();
                xmlWriter.WriteStartElement(null, NomRacine(), ns.Length > 0 ? ns : null);
                if (namespaces == null)
                {
                    xmlWriter.WriteAttributeString("xmlns", "xsi", null, NsXsi);
                    xmlWriter.WriteAttributeString("xmlns", "xsd", null, NsXsd);
                }
                else
                {
                    XmlQualifiedName[] q = namespaces.ToArray();
                    for (int i = 0; i < q.Length; i++)
                        if (q[i].Name.Length > 0 || q[i].Namespace.Length > 0)
                            xmlWriter.WriteAttributeString("xmlns", q[i].Name.Length > 0 ? q[i].Name : null, null, q[i].Namespace);
                }
                if (o == null) xmlWriter.WriteAttributeString("xsi", "nil", NsXsi, "true");
                else Contenu(xmlWriter, o, _type);
                xmlWriter.WriteEndElement();
            }
            catch (Exception e)
            {
                if (e is InvalidOperationException) throw;
                throw new InvalidOperationException("There was an error generating the XML document.", e);
            }
        }

        // Contenu d'un élément déjà ouvert : attributs, texte, enfants.
        private void Contenu(XmlWriter w, object o, Type declare)
        {
            IXmlSerializable propre = o as IXmlSerializable;
            if (propre != null) { propre.WriteXml(w); return; }
            Type t = o.GetType();
            if (EstSimple(t)) { w.WriteString(EnTexte(o)); return; }
            if (o is XmlNode) { ((XmlNode)o).WriteTo(w); return; }
            if (EstCollection(t))
            {
                Type item = TypeElement(t);
                string nom = NomDeType(item);
                foreach (object x in (IEnumerable)o) Element(w, nom, x, item, false);
                return;
            }
            List<Membre> membres = Membres(t);
            for (int i = 0; i < membres.Count; i++)
            {
                Membre m = membres[i];
                if (!m.EnAttribut) continue;
                object v = m.Lire(o);
                if (v == null) continue;
                w.WriteAttributeString(m.Nom, EnTexte(v));
            }
            for (int i = 0; i < membres.Count; i++)
            {
                Membre m = membres[i];
                if (m.EnAttribut) continue;
                object v = m.Lire(o);
                if (m.EnTexte) { if (v != null) w.WriteString(EnTexte(v)); continue; }
                if (m.Collection)
                {
                    if (v == null)
                    {
                        if (m.Nullable) Nil(w, m.Nom);
                        continue;
                    }
                    if (!m.Aplati) w.WriteStartElement(m.Nom);
                    foreach (object x in (IEnumerable)v) Element(w, m.NomItem, x, m.TypeItem, true);
                    if (!m.Aplati) w.WriteEndElement();
                    continue;
                }
                if (v == null)
                {
                    if (m.Nullable) Nil(w, m.Nom);
                    continue;
                }
                Element(w, m.Nom, v, m.Type, false);
            }
        }

        private static void Nil(XmlWriter w, string nom)
        {
            w.WriteStartElement(nom);
            w.WriteAttributeString("xsi", "nil", NsXsi, "true");
            w.WriteEndElement();
        }

        private void Element(XmlWriter w, string nom, object v, Type declare, bool nilPourNull)
        {
            if (v == null)
            {
                if (nilPourNull) Nil(w, nom);
                return;
            }
            w.WriteStartElement(nom);
            Type reel = v.GetType();
            if (declare != null && reel != declare && !EstSimple(reel) && declare != typeof(object) || declare == typeof(object) && reel != typeof(object))
            {
                string p = NomPrimitif(reel);
                w.WriteAttributeString("xsi", "type", NsXsi, p != null ? "xsd:" + p : NomDeType(reel));
            }
            Contenu(w, v, declare);
            w.WriteEndElement();
        }

        // ── Lecture ──

        public virtual bool CanDeserialize(XmlReader xmlReader)
        {
            if (xmlReader == null) return false;
            return xmlReader.IsStartElement(NomRacine());
        }

        public object Deserialize(Stream stream)
        {
            XmlReaderSettings s = new XmlReaderSettings();
            s.IgnoreWhitespace = true;
            s.DtdProcessing = DtdProcessing.Ignore;
            return Deserialize(XmlReader.Create(stream, s));
        }

        public object Deserialize(TextReader textReader)
        {
            XmlReaderSettings s = new XmlReaderSettings();
            s.IgnoreWhitespace = true;
            s.DtdProcessing = DtdProcessing.Ignore;
            return Deserialize(XmlReader.Create(textReader, s));
        }

        public object Deserialize(XmlReader xmlReader)
        {
            if (xmlReader == null) throw new ArgumentNullException("xmlReader");
            try
            {
                if (xmlReader.MoveToContent() != XmlNodeType.Element)
                    throw new InvalidOperationException("There is an error in XML document (0, 0).");
                string attendu = NomRacine();
                if (xmlReader.LocalName != attendu)
                    throw new InvalidOperationException(string.Concat("<", xmlReader.LocalName, " xmlns='", xmlReader.NamespaceURI, "'> was not expected."));
                return LireElement(xmlReader, _type);
            }
            catch (InvalidOperationException) { throw; }
            catch (Exception e)
            {
                IXmlLineInfo li = xmlReader as IXmlLineInfo;
                string ou = li != null ? string.Concat("(", li.LineNumber.ToString(CultureInfo.InvariantCulture), ", ", li.LinePosition.ToString(CultureInfo.InvariantCulture), ")") : "(0, 0)";
                throw new InvalidOperationException(string.Concat("There is an error in XML document ", ou, "."), e);
            }
        }

        // xsi:type ne désigne qu'un type connu d'avance : le type déclaré,
        // les types simples, ceux des [XmlInclude] du type déclaré et de ses
        // bases, et les extraTypes du constructeur. Un autre nom est refusé :
        // le document ne choisit jamais la classe instanciée.
        private Type TypeXsi(XmlReader r, Type declare)
        {
            string xt = r.GetAttribute("type", NsXsi);
            if (string.IsNullOrEmpty(xt)) return declare;
            int k = xt.IndexOf(':');
            string local = k >= 0 ? xt.Substring(k + 1) : xt;
            switch (local)
            {
                case "string": return typeof(string);
                case "int": return typeof(int);
                case "boolean": return typeof(bool);
                case "long": return typeof(long);
                case "double": return typeof(double);
                case "float": return typeof(float);
                case "decimal": return typeof(decimal);
                case "dateTime": return typeof(DateTime);
            }
            if (declare != null && NomDeType(declare) == local) return declare;
            List<Type> permis = new List<Type>(_autres);
            for (Type b = declare; b != null && b != typeof(object); b = b.BaseType)
            {
                object[] inc = b.GetCustomAttributes(typeof(XmlIncludeAttribute), false);
                for (int i = 0; i < inc.Length; i++)
                {
                    Type t = ((XmlIncludeAttribute)inc[i]).Type;
                    if (t != null) permis.Add(t);
                }
            }
            for (int i = 0; i < permis.Count; i++)
                if (NomDeType(permis[i]) == local && (declare == null || declare.IsAssignableFrom(permis[i]))) return permis[i];
            throw new InvalidOperationException(string.Concat("The specified type was not recognized: name='", local, "'."));
        }

        // Le lecteur est sur l'élément ; il en ressort après sa fin.
        private object LireElement(XmlReader r, Type t)
        {
            if (r.GetAttribute("nil", NsXsi) == "true") { r.Skip(); return null; }
            t = TypeXsi(r, t);
            if (typeof(IXmlSerializable).IsAssignableFrom(t))
            {
                IXmlSerializable o = (IXmlSerializable)Activator.CreateInstance(t);
                o.ReadXml(r);
                return o;
            }
            if (EstSimple(t) || t == typeof(object)) return DepuisTexte(r.ReadElementContentAsString(), t == typeof(object) ? typeof(string) : t);
            if (typeof(XmlNode).IsAssignableFrom(t))
            {
                XmlDocument d = new XmlDocument();
                XmlNode n = d.ReadNode(r);
                return n;
            }
            if (EstCollection(t))
            {
                Type item = TypeElement(t);
                IList l = NouvelleListe(t, item);
                LireItems(r, l, item, null);
                return FinirListe(l, t, item);
            }
            object o2 = Activator.CreateInstance(t);
            List<Membre> membres = Membres(t);
            if (r.MoveToFirstAttribute())
            {
                do
                {
                    for (int i = 0; i < membres.Count; i++)
                    {
                        Membre m = membres[i];
                        if (m.EnAttribut && m.Nom == r.LocalName && m.PeutEcrire) { m.Ecrire(o2, DepuisTexte(r.Value, m.Type)); break; }
                    }
                } while (r.MoveToNextAttribute());
                r.MoveToElement();
            }
            if (r.IsEmptyElement) { r.Read(); return o2; }
            int profondeur = r.Depth;
            r.Read();
            Dictionary<Membre, IList> aplatis = new Dictionary<Membre, IList>();
            while (!(r.NodeType == XmlNodeType.EndElement && r.Depth == profondeur) && !r.EOF)
            {
                if (r.NodeType == XmlNodeType.Text || r.NodeType == XmlNodeType.CDATA)
                {
                    for (int i = 0; i < membres.Count; i++)
                        if (membres[i].EnTexte && membres[i].PeutEcrire) membres[i].Ecrire(o2, DepuisTexte(r.Value, membres[i].Type));
                    r.Read();
                    continue;
                }
                if (r.NodeType != XmlNodeType.Element) { r.Read(); continue; }
                Membre trouve = null;
                for (int i = 0; i < membres.Count && trouve == null; i++)
                {
                    Membre m = membres[i];
                    if (m.EnAttribut || m.EnTexte) continue;
                    if (m.Aplati ? m.NomItem == r.LocalName : m.Nom == r.LocalName) trouve = m;
                }
                if (trouve == null) { r.Skip(); continue; }
                if (trouve.Collection)
                {
                    IList l;
                    if (trouve.Aplati)
                    {
                        if (!aplatis.TryGetValue(trouve, out l)) { l = new List<object>(); aplatis[trouve] = l; }
                        l.Add(LireElement(r, trouve.TypeItem));
                        continue;
                    }
                    if (r.GetAttribute("nil", NsXsi) == "true") { r.Skip(); continue; }
                    object existant = trouve.Lire(o2);
                    IList cible = existant as IList;
                    if (cible == null || cible is Array)
                    {
                        List<object> tampon = new List<object>();
                        LireItems(r, tampon, trouve.TypeItem, trouve.NomItem);
                        if (trouve.PeutEcrire) trouve.Ecrire(o2, Convertir(tampon, trouve.Type, trouve.TypeItem));
                        else if (cible != null) RemplirExistant(cible, tampon);
                    }
                    else
                    {
                        Vider(cible);
                        LireItems(r, cible, trouve.TypeItem, trouve.NomItem);
                    }
                    continue;
                }
                object v = LireElement(r, trouve.Type);
                if (trouve.PeutEcrire) trouve.Ecrire(o2, v);
            }
            foreach (KeyValuePair<Membre, IList> p in aplatis)
            {
                object existant = p.Key.Lire(o2);
                IList cible = existant as IList;
                if (cible != null && !(cible is Array)) { Vider(cible); RemplirExistant(cible, p.Value); }
                else if (p.Key.PeutEcrire) p.Key.Ecrire(o2, Convertir(p.Value, p.Key.Type, p.Key.TypeItem));
            }
            r.Read();
            return o2;
        }

        private void LireItems(XmlReader r, IList l, Type item, string nomItem)
        {
            if (r.IsEmptyElement) { r.Read(); return; }
            int profondeur = r.Depth;
            r.Read();
            while (!(r.NodeType == XmlNodeType.EndElement && r.Depth == profondeur) && !r.EOF)
            {
                if (r.NodeType != XmlNodeType.Element) { r.Read(); continue; }
                if (nomItem != null && r.LocalName != nomItem) { r.Skip(); continue; }
                l.Add(LireElement(r, item));
            }
            r.Read();
        }

        private static IList NouvelleListe(Type t, Type item)
        {
            if (!t.IsArray && !t.IsInterface && !t.IsAbstract)
            {
                IList l = Activator.CreateInstance(t) as IList;
                if (l != null) return l;
            }
            return new List<object>();
        }

        private static void Vider(IList l)
        {
            MethodInfo clear = l.GetType().GetMethod("Clear", Type.EmptyTypes);
            if (clear != null) clear.Invoke(l, null);
        }

        private static void RemplirExistant(IList cible, IList source)
        {
            for (int i = 0; i < source.Count; i++) cible.Add(source[i]);
        }

        private static object FinirListe(IList l, Type t, Type item)
        {
            if (t.IsInstanceOfType(l)) return l;
            return Convertir(l, t, item);
        }

        private static object Convertir(IList source, Type t, Type item)
        {
            if (t.IsArray)
            {
                Array a = Array.CreateInstance(item ?? typeof(object), source.Count);
                for (int i = 0; i < source.Count; i++) a.SetValue(source[i], i);
                return a;
            }
            IList l = null;
            if (!t.IsInterface && !t.IsAbstract) l = Activator.CreateInstance(t) as IList;
            if (l == null)
            {
                Type liste = typeof(List<>).MakeGenericType(item ?? typeof(object));
                l = (IList)Activator.CreateInstance(liste);
            }
            for (int i = 0; i < source.Count; i++) l.Add(source[i]);
            return l;
        }
    }
}

namespace System.Xml
{
    public class XmlQualifiedName
    {
        public static readonly XmlQualifiedName Empty = new XmlQualifiedName(string.Empty, string.Empty);

        public XmlQualifiedName() : this(string.Empty, string.Empty) { }
        public XmlQualifiedName(string name) : this(name, string.Empty) { }

        public XmlQualifiedName(string name, string ns)
        {
            Name = name ?? string.Empty;
            Namespace = ns ?? string.Empty;
        }

        public string Name { get; private set; }
        public string Namespace { get; private set; }
        public bool IsEmpty { get { return Name.Length == 0 && Namespace.Length == 0; } }

        public override bool Equals(object other)
        {
            XmlQualifiedName q = other as XmlQualifiedName;
            return q != null && q.Name == Name && q.Namespace == Namespace;
        }

        public override int GetHashCode() { return Name.GetHashCode(); }
        public override string ToString() { return Namespace.Length == 0 ? Name : string.Concat(Namespace, ":", Name); }
        public static string ToString(string name, string ns) { return string.IsNullOrEmpty(ns) ? name : string.Concat(ns, ":", name); }

        public static bool operator ==(XmlQualifiedName a, XmlQualifiedName b)
        {
            if ((object)a == (object)b) return true;
            if ((object)a == null || (object)b == null) return false;
            return a.Name == b.Name && a.Namespace == b.Namespace;
        }

        public static bool operator !=(XmlQualifiedName a, XmlQualifiedName b) { return !(a == b); }
    }
}
