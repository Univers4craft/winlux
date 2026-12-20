// Témoin de XmlSerializer (lot 7 de #733) : aller-retour d'un objet avec
// attributs, listes, tableau, énumération, valeurs nulles et objets imbriqués.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Collections.Generic;
using System.IO;
using System.Xml;
using System.Xml.Serialization;

public enum Couleur { Rouge, Vert, [XmlEnum("bleu-clair")] BleuClair }

public class Colonne
{
    [XmlAttribute("type")]
    public string Type = "titre";
    public int Largeur;
}

[XmlRoot("Reglages")]
public class Config
{
    public string Nom { get; set; }
    public bool Actif { get; set; }
    public int Compte { get; set; }
    public double Taux { get; set; }
    public Couleur Teinte { get; set; }
    public DateTime Date { get; set; }
    public string Absent { get; set; }

    [XmlIgnore]
    public string Ignore { get; set; }

    [XmlArray("Colonnes")]
    [XmlArrayItem("Col")]
    public List<Colonne> Colonnes { get; set; }

    private readonly List<string> _fichiers = new List<string>();
    public List<string> Fichiers { get { return _fichiers; } }

    [XmlElement("Mot")]
    public List<string> Mots { get; set; }

    public Colonne Principale { get; set; }

    public Config()
    {
        Colonnes = new List<Colonne>();
        Mots = new List<string>();
    }
}

static class Program
{
    static int Main()
    {
        Config c = new Config();
        c.Nom = "Essai <1>";
        c.Actif = true;
        c.Compte = 7;
        c.Taux = 2.5;
        c.Teinte = Couleur.BleuClair;
        c.Date = new DateTime(2026, 12, 20, 8, 0, 0, DateTimeKind.Utc);
        c.Ignore = "x";
        Colonne a = new Colonne();
        a.Largeur = 100;
        c.Colonnes.Add(a);
        Colonne b = new Colonne();
        b.Type = "url";
        b.Largeur = 50;
        c.Colonnes.Add(b);
        c.Fichiers.Add("un.kdbx");
        c.Fichiers.Add("deux.kdbx");
        c.Mots.Add("alpha");
        c.Mots.Add("beta");
        c.Principale = b;

        XmlSerializer s = new XmlSerializer(typeof(Config));
        StringWriter sw = new StringWriter();
        s.Serialize(sw, c);
        string xml = sw.ToString();

        XmlDocument d = new XmlDocument();
        d.LoadXml(xml);
        XmlElement r = d.DocumentElement;
        if (r.Name != "Reglages") return 1;
        if (r["Nom"].InnerText != "Essai <1>") return 2;
        if (r["Actif"].InnerText != "true") return 3;
        if (r["Teinte"].InnerText != "bleu-clair") return 4;
        if (r["Date"].InnerText != "2026-12-20T08:00:00Z") return 5;
        if (r["Absent"] != null || r["Ignore"] != null) return 6;
        if (r.SelectNodes("Colonnes/Col").Count != 2) return 7;
        if (((XmlElement)r.SelectSingleNode("Colonnes/Col[2]")).GetAttribute("type") != "url") return 8;
        if (r.SelectNodes("Fichiers/string").Count != 2) return 9;
        if (r.SelectNodes("Mot").Count != 2) return 10;
        if (r.GetAttribute("xmlns:xsi") != "http://www.w3.org/2001/XMLSchema-instance") return 11;

        Config e = (Config)s.Deserialize(new StringReader(xml));
        if (e.Nom != "Essai <1>" || !e.Actif || e.Compte != 7 || e.Taux != 2.5) return 12;
        if (e.Teinte != Couleur.BleuClair) return 13;
        if (e.Date != c.Date) return 14;
        if (e.Absent != null || e.Ignore != null) return 15;
        if (e.Colonnes.Count != 2 || e.Colonnes[1].Type != "url" || e.Colonnes[1].Largeur != 50) return 16;
        if (e.Colonnes[0].Type != "titre") return 17;
        if (e.Fichiers.Count != 2 || e.Fichiers[1] != "deux.kdbx") return 18;
        if (e.Mots.Count != 2 || e.Mots[0] != "alpha") return 19;
        if (e.Principale == null || e.Principale.Largeur != 50) return 20;

        // Liste à la racine.
        XmlSerializer sl = new XmlSerializer(typeof(List<string>));
        StringWriter sw2 = new StringWriter();
        List<string> l = new List<string>();
        l.Add("a");
        l.Add("b");
        sl.Serialize(sw2, l);
        if (sw2.ToString().IndexOf("<ArrayOfString", StringComparison.Ordinal) < 0) return 21;
        List<string> l2 = (List<string>)sl.Deserialize(new StringReader(sw2.ToString()));
        if (l2.Count != 2 || l2[1] != "b") return 22;

        // Mauvaise racine : InvalidOperationException.
        try
        {
            s.Deserialize(new StringReader("<Autre/>"));
            return 23;
        }
        catch (InvalidOperationException) { }

        // xsi:type inconnu : refusé, jamais cherché dans l'assembly.
        try
        {
            s.Deserialize(new StringReader("<Reglages xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'><Principale xsi:type='Program'/></Reglages>"));
            return 24;
        }
        catch (InvalidOperationException) { }

        // L'écrivain refuse ce qui sortirait du balisage.
        XmlWriter xw = XmlWriter.Create(new StringWriter());
        try { xw.WriteProcessingInstruction("pi", "a ?><x/>"); return 25; } catch (ArgumentException) { }
        try { xw.WriteStartElement("a b"); return 26; } catch (XmlException) { } catch (ArgumentException) { }
        try { xw.WriteDocType("r", null, "a\" x=\"", null); return 27; } catch (ArgumentException) { }

        try { xw.WriteDocType("r", null, null, "<!ENTITY a 'b'>] \n><x/"); return 28; } catch (ArgumentException) { }

        return 200;
    }
}
