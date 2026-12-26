// System.ComponentModel de la mscorlib Winlux (#733) : convertisseurs de
// types (TypeConverter, TypeDescriptor.GetConverter), DBNull et le
// convertisseur des touches de Windows Forms. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « TypeConverter », « TypeDescriptor.GetConverter », « EnumConverter »,
// « KeysConverter », « DBNull »). Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace System
{
    public sealed class DBNull
    {
        public static readonly DBNull Value = new DBNull();
        private DBNull() { }
        public override string ToString() { return string.Empty; }
        public string ToString(IFormatProvider provider) { return string.Empty; }
        public TypeCode GetTypeCode() { return TypeCode.DBNull; }
    }
}

namespace System.ComponentModel
{
    public interface ITypeDescriptorContext : IServiceProvider
    {
        IContainer Container { get; }
        object Instance { get; }
        void OnComponentChanged();
        bool OnComponentChanging();
    }

    [AttributeUsage(AttributeTargets.All)]
    public sealed class TypeConverterAttribute : Attribute
    {
        private readonly string _type;
        public static readonly TypeConverterAttribute Default = new TypeConverterAttribute();
        public TypeConverterAttribute() { _type = string.Empty; }
        public TypeConverterAttribute(string typeName) { _type = typeName ?? string.Empty; }
        public TypeConverterAttribute(Type type) { _type = type.AssemblyQualifiedName; }
        public string ConverterTypeName { get { return _type; } }
    }

    public class TypeConverter
    {
        public bool CanConvertFrom(Type sourceType) { return CanConvertFrom(null, sourceType); }
        public virtual bool CanConvertFrom(ITypeDescriptorContext context, Type sourceType) { return false; }
        public bool CanConvertTo(Type destinationType) { return CanConvertTo(null, destinationType); }
        public virtual bool CanConvertTo(ITypeDescriptorContext context, Type destinationType) { return destinationType == typeof(string); }

        public object ConvertFrom(object value) { return ConvertFrom(null, CultureInfo.CurrentCulture, value); }

        public virtual object ConvertFrom(ITypeDescriptorContext context, CultureInfo culture, object value)
        {
            throw GetConvertFromException(value);
        }

        public object ConvertFromInvariantString(string text) { return ConvertFromString(null, CultureInfo.InvariantCulture, text); }
        public object ConvertFromInvariantString(ITypeDescriptorContext context, string text) { return ConvertFromString(context, CultureInfo.InvariantCulture, text); }
        public object ConvertFromString(string text) { return ConvertFrom(null, null, text); }
        public object ConvertFromString(ITypeDescriptorContext context, string text) { return ConvertFrom(context, CultureInfo.CurrentCulture, text); }
        public object ConvertFromString(ITypeDescriptorContext context, CultureInfo culture, string text) { return ConvertFrom(context, culture, text); }

        public object ConvertTo(object value, Type destinationType) { return ConvertTo(null, null, value, destinationType); }

        public virtual object ConvertTo(ITypeDescriptorContext context, CultureInfo culture, object value, Type destinationType)
        {
            if ((object)destinationType == null) throw new ArgumentNullException("destinationType");
            if (destinationType == typeof(string))
            {
                if (value == null) return string.Empty;
                IFormattable f = value as IFormattable;
                if (f != null && culture != null) return f.ToString(null, culture);
                return value.ToString();
            }
            throw GetConvertToException(value, destinationType);
        }

        public string ConvertToInvariantString(object value) { return ConvertToString(null, CultureInfo.InvariantCulture, value); }
        public string ConvertToInvariantString(ITypeDescriptorContext context, object value) { return ConvertToString(context, CultureInfo.InvariantCulture, value); }
        public string ConvertToString(object value) { return (string)ConvertTo(null, CultureInfo.CurrentCulture, value, typeof(string)); }
        public string ConvertToString(ITypeDescriptorContext context, object value) { return (string)ConvertTo(context, CultureInfo.CurrentCulture, value, typeof(string)); }
        public string ConvertToString(ITypeDescriptorContext context, CultureInfo culture, object value) { return (string)ConvertTo(context, culture, value, typeof(string)); }

        public bool IsValid(object value) { return IsValid(null, value); }

        public virtual bool IsValid(ITypeDescriptorContext context, object value)
        {
            try { ConvertFrom(context, CultureInfo.InvariantCulture, value); return true; }
            catch (Exception) { return false; }
        }

        public bool GetStandardValuesSupported() { return GetStandardValuesSupported(null); }
        public virtual bool GetStandardValuesSupported(ITypeDescriptorContext context) { return false; }
        public bool GetStandardValuesExclusive() { return GetStandardValuesExclusive(null); }
        public virtual bool GetStandardValuesExclusive(ITypeDescriptorContext context) { return false; }
        public ICollection GetStandardValues() { return GetStandardValues(null); }
        public virtual StandardValuesCollection GetStandardValues(ITypeDescriptorContext context) { return null; }

        protected Exception GetConvertFromException(object value)
        {
            string n = value == null ? "(null)" : value.GetType().FullName;
            return new NotSupportedException(GetType().Name + " cannot convert from " + n + ".");
        }

        protected Exception GetConvertToException(object value, Type destinationType)
        {
            string n = value == null ? "(null)" : value.GetType().FullName;
            return new NotSupportedException("'" + GetType().Name + "' is unable to convert '" + n + "' to '" + destinationType.FullName + "'.");
        }

        public class StandardValuesCollection : ICollection
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }

            private readonly List<object> _valeurs = new List<object>();
            public StandardValuesCollection(ICollection values) { if (values != null) foreach (object o in values) _valeurs.Add(o); }
            internal StandardValuesCollection(IEnumerable values) { foreach (object o in values) _valeurs.Add(o); }
            public int Count { get { return _valeurs.Count; } }
            public object this[int index] { get { return _valeurs[index]; } }
            public IEnumerator GetEnumerator() { return _valeurs.GetEnumerator(); }
        }
    }

    // Convertisseur des types de base : chaînes analysées dans la culture
    // donnée (Learn « BaseNumberConverter », « BooleanConverter »…).
    public class BaseTypeConverter : TypeConverter
    {
        private readonly Type _type;
        internal BaseTypeConverter(Type type) { _type = type; }

        public override bool CanConvertFrom(ITypeDescriptorContext context, Type sourceType) { return sourceType == typeof(string); }

        public override object ConvertFrom(ITypeDescriptorContext context, CultureInfo culture, object value)
        {
            string s = value as string;
            if (s == null) return base.ConvertFrom(context, culture, value);
            s = s.Trim();
            if (_type == typeof(string)) return value;
            if (s.Length == 0 && _type != typeof(string)) return null;
            return Convert.ChangeType(s, _type, culture ?? CultureInfo.CurrentCulture);
        }
    }

    public class StringConverter : BaseTypeConverter { public StringConverter() : base(typeof(string)) { } }
    public class BooleanConverter : BaseTypeConverter { public BooleanConverter() : base(typeof(bool)) { } }
    public class Int32Converter : BaseTypeConverter { public Int32Converter() : base(typeof(int)) { } }
    public class Int64Converter : BaseTypeConverter { public Int64Converter() : base(typeof(long)) { } }
    public class DoubleConverter : BaseTypeConverter { public DoubleConverter() : base(typeof(double)) { } }
    public class DecimalConverter : BaseTypeConverter { public DecimalConverter() : base(typeof(decimal)) { } }

    public class EnumConverter : TypeConverter
    {
        private readonly Type _type;
        public EnumConverter(Type type) { _type = type; }
        protected Type EnumType { get { return _type; } }

        public override bool CanConvertFrom(ITypeDescriptorContext context, Type sourceType) { return sourceType == typeof(string) || base.CanConvertFrom(context, sourceType); }

        public override object ConvertFrom(ITypeDescriptorContext context, CultureInfo culture, object value)
        {
            string s = value as string;
            if (s == null) return base.ConvertFrom(context, culture, value);
            // Plusieurs drapeaux s'écrivent séparés par des virgules.
            return Enum.Parse(_type, s.Trim(), true);
        }

        public override object ConvertTo(ITypeDescriptorContext context, CultureInfo culture, object value, Type destinationType)
        {
            if (destinationType == typeof(string) && value != null) return Enum.GetName(_type, value) ?? value.ToString();
            return base.ConvertTo(context, culture, value, destinationType);
        }

        public override bool GetStandardValuesSupported(ITypeDescriptorContext context) { return true; }
        public override StandardValuesCollection GetStandardValues(ITypeDescriptorContext context) { return new StandardValuesCollection((IEnumerable)Enum.GetValues(_type)); }
    }

    public static class TypeDescriptor
    {
        public static TypeConverter GetConverter(object component) { return component == null ? new TypeConverter() : GetConverter(component.GetType()); }

        public static TypeConverter GetConverter(Type type)
        {
            if ((object)type == null) throw new ArgumentNullException("type");
            if (type == typeof(System.Windows.Forms.Keys)) return new System.Windows.Forms.KeysConverter();
            if (type.IsEnum) return new EnumConverter(type);
            switch (Type.GetTypeCode(type))
            {
                case TypeCode.String: return new StringConverter();
                case TypeCode.Boolean: return new BooleanConverter();
                case TypeCode.Int32: return new Int32Converter();
                case TypeCode.Int64: return new Int64Converter();
                case TypeCode.Double: return new DoubleConverter();
                case TypeCode.Decimal: return new DecimalConverter();
                case TypeCode.Char: case TypeCode.SByte: case TypeCode.Byte: case TypeCode.Int16: case TypeCode.UInt16:
                case TypeCode.UInt32: case TypeCode.UInt64: case TypeCode.Single: case TypeCode.DateTime:
                    return new BaseTypeConverter(type);
            }
            return new TypeConverter();
        }
    }
}

namespace System.Windows.Forms
{
    // Learn « KeysConverter » : « Ctrl+Shift+A » dans les deux sens.
    public class KeysConverter : System.ComponentModel.TypeConverter, IComparer
    {
        public KeysConverter() { }

        public int Compare(object a, object b) { return string.Compare(ConvertToString(a), ConvertToString(b), StringComparison.InvariantCulture); }

        public override bool CanConvertFrom(System.ComponentModel.ITypeDescriptorContext context, Type sourceType) { return sourceType == typeof(string) || base.CanConvertFrom(context, sourceType); }

        public override bool CanConvertTo(System.ComponentModel.ITypeDescriptorContext context, Type destinationType) { return destinationType == typeof(Enum[]) || base.CanConvertTo(context, destinationType); }

        public override object ConvertFrom(System.ComponentModel.ITypeDescriptorContext context, CultureInfo culture, object value)
        {
            string s = value as string;
            if (s == null) return base.ConvertFrom(context, culture, value);
            s = s.Trim();
            if (s.Length == 0) return null;
            Keys r = Keys.None;
            string[] parts = s.Split('+');
            for (int i = 0; i < parts.Length; i++)
            {
                string p = parts[i].Trim();
                if (p.Length == 0 && i == parts.Length - 1) { r |= Keys.Oemplus; continue; }
                Keys k;
                if (!Nom(p, out k)) throw new FormatException("Invalid key name: '" + p + "'.");
                r |= k;
            }
            return r;
        }

        private static bool Nom(string p, out Keys k)
        {
            switch (p.ToUpperInvariant())
            {
                case "CTRL": case "CONTROL": k = Keys.Control; return true;
                case "SHIFT": k = Keys.Shift; return true;
                case "ALT": k = Keys.Alt; return true;
                case "DEL": k = Keys.Delete; return true;
                case "INS": k = Keys.Insert; return true;
                case "ENTER": k = Keys.Return; return true;
                case "ESC": k = Keys.Escape; return true;
                case "PGDN": k = Keys.Next; return true;
                case "PGUP": k = Keys.Prior; return true;
                case "NONE": k = Keys.None; return true;
            }
            if (p.Length == 1 && p[0] >= '0' && p[0] <= '9') { k = Keys.D0 + (p[0] - '0'); return true; }
            try { k = (Keys)Enum.Parse(typeof(Keys), p, true); return true; }
            catch (ArgumentException) { k = Keys.None; return false; }
        }

        public override object ConvertTo(System.ComponentModel.ITypeDescriptorContext context, CultureInfo culture, object value, Type destinationType)
        {
            if ((object)destinationType == null) throw new ArgumentNullException("destinationType");
            if (value is Keys || value is int)
            {
                Keys k = value is Keys ? (Keys)value : (Keys)(int)value;
                if (destinationType == typeof(string)) return k == Keys.None ? "None" : MenusNatifs.NomRaccourci(k);
                if (destinationType == typeof(Enum[]))
                {
                    List<Enum> l = new List<Enum>();
                    if ((k & Keys.Control) != 0) l.Add(Keys.Control);
                    if ((k & Keys.Shift) != 0) l.Add(Keys.Shift);
                    if ((k & Keys.Alt) != 0) l.Add(Keys.Alt);
                    if ((k & Keys.KeyCode) != Keys.None) l.Add(k & Keys.KeyCode);
                    return l.ToArray();
                }
            }
            return base.ConvertTo(context, culture, value, destinationType);
        }

        public override bool GetStandardValuesSupported(System.ComponentModel.ITypeDescriptorContext context) { return true; }
    }
}
