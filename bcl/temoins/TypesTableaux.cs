// Témoin des types tableau vus par la réflexion (#733) : typeof(string[]),
// GetType() d'un tableau, PropertyType, GetElementType, MakeArrayType,
// IsAssignableFrom, et XmlSerializer sur une propriété string[] (KeePass
// enregistre ainsi ses dossiers de travail).
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.IO;
using System.Reflection;
using System.Xml.Serialization;

public class Reglages
{
    public string[] Dossiers { get; set; }
    public int[] Tailles;
    public byte[] Brut;
}

static class Program
{
    static int Main()
    {
        Type ts = typeof(string[]);
        if (!ts.IsArray) return 1;
        if (ts.GetElementType() != typeof(string)) return 2;
        if (ts.FullName != "System.String[]") return 3;
        if (ts.Name != "String[]") return 4;
        if (ts == typeof(byte[])) return 5;
        if (ts.BaseType != typeof(Array)) return 6;
        if (typeof(Array).GetElementType() != null) return 7;
        if (typeof(string).IsArray || typeof(string).HasElementType) return 8;

        if (new string[2].GetType() != ts) return 9;
        if (new int[1].GetType() != typeof(int[])) return 10;
        if (new Reglages[0].GetType().GetElementType() != typeof(Reglages)) return 11;

        PropertyInfo p = typeof(Reglages).GetProperty("Dossiers");
        if (p.PropertyType != ts) return 12;
        if (typeof(Reglages).GetField("Tailles").FieldType != typeof(int[])) return 13;
        if (typeof(string).MakeArrayType() != ts) return 14;
        if (typeof(string[][]).GetElementType() != ts) return 15;

        if (!typeof(object[]).IsAssignableFrom(ts)) return 16;
        if (typeof(int[]).IsAssignableFrom(ts)) return 17;
        if (!typeof(Array).IsAssignableFrom(ts)) return 18;
        if (!ts.IsInstanceOfType(new string[0])) return 19;

        // Lecture et écriture par réflexion d'un champ tableau.
        Reglages r = new Reglages();
        p.SetValue(r, new string[] { "a", "b" }, null);
        if (r.Dossiers.Length != 2) return 20;
        typeof(Reglages).GetField("Tailles").SetValue(r, new int[] { 7 });
        if (r.Tailles[0] != 7) return 21;

        // XmlSerializer : la liste survit à l'aller-retour.
        r.Brut = new byte[] { 1, 2, 3 };
        XmlSerializer xs = new XmlSerializer(typeof(Reglages));
        StringWriter sw = new StringWriter();
        xs.Serialize(sw, r);
        string xml = sw.ToString();
        if (xml.IndexOf("System.Array") >= 0) return 22;
        if (xml.IndexOf("<string>a</string>") < 0) return 23;
        if (xml.IndexOf("<Brut>AQID</Brut>") < 0) return 24;
        Reglages lu = (Reglages)xs.Deserialize(new StringReader(xml));
        if (lu.Dossiers == null || lu.Dossiers.Length != 2 || lu.Dossiers[1] != "b") return 25;
        if (lu.Tailles == null || lu.Tailles[0] != 7) return 26;
        if (lu.Brut == null || lu.Brut.Length != 3 || lu.Brut[2] != 3) return 27;
        return 200;
    }
}
