// Témoin de System.Xml (lot 7 de #733) : lecteur, écrivain, XmlConvert,
// DOM et XPath.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.IO;
using System.Text;
using System.Xml;
using System.Xml.XPath;

static class Program
{
    const string Doc =
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n" +
        "<!-- configuration -->\n" +
        "<Racine version=\"2\" xmlns:p=\"urn:p\">\n" +
        "  <Entree nom=\"a&amp;b\" actif=\"true\">Texte &lt;1&gt; &#233;t&#xE9;</Entree>\n" +
        "  <Entree nom=\"c\"/>\n" +
        "  <p:Special>x<![CDATA[<y>]]>z</p:Special>\n" +
        "  <Nombre>42</Nombre>\n" +
        "</Racine>";

    static int Main()
    {
        // ── Lecteur ──
        XmlReaderSettings rs = new XmlReaderSettings();
        rs.IgnoreWhitespace = true;
        rs.IgnoreComments = true;
        XmlReader r = XmlReader.Create(new StringReader(Doc), rs);
        if (!r.Read() || r.NodeType != XmlNodeType.XmlDeclaration) return 1;
        if (r.MoveToContent() != XmlNodeType.Element || r.Name != "Racine") return 2;
        if (r.GetAttribute("version") != "2" || r.AttributeCount != 2) return 3;
        r.ReadStartElement("Racine");
        if (r.Name != "Entree" || r.GetAttribute("nom") != "a&b") return 4;
        if (!r.MoveToAttribute("actif") || r.Value != "true" || !r.MoveToElement()) return 5;
        string t = r.ReadElementString("Entree");
        if (t != "Texte <1> été") return 6;
        if (r.Name != "Entree" || !r.IsEmptyElement) return 7;
        r.Skip();
        if (r.LocalName != "Special" || r.NamespaceURI != "urn:p" || r.Prefix != "p") return 8;
        if (r.ReadElementContentAsString() != "x<y>z") return 9;
        if (r.ReadElementContentAsInt() != 42) return 10;
        if (r.NodeType != XmlNodeType.EndElement) return 11;
        r.Read();
        if (!r.EOF) return 12;

        // Erreur de syntaxe : XmlException avec ligne.
        try
        {
            XmlReader m = XmlReader.Create(new StringReader("<a>\n<b></a>"));
            while (m.Read()) { }
            return 13;
        }
        catch (XmlException e)
        {
            if (e.LineNumber != 2) return 14;
        }

        // ── Écrivain ──
        XmlWriterSettings ws = new XmlWriterSettings();
        ws.Indent = true;
        ws.IndentChars = "\t";
        ws.Encoding = new UTF8Encoding(false);
        MemoryStream ms = new MemoryStream();
        XmlWriter w = XmlWriter.Create(ms, ws);
        w.WriteStartDocument();
        w.WriteStartElement("Base");
        w.WriteAttributeString("id", "1 < 2 & \"3\"");
        w.WriteElementString("Nom", "Été");
        w.WriteStartElement("Donnees");
        w.WriteBase64(new byte[] { 1, 2, 3, 4, 5 }, 0, 5);
        w.WriteEndElement();
        w.WriteStartElement("Vide");
        w.WriteEndElement();
        w.WriteStartElement("q", "Elt", "urn:q");
        w.WriteString("a\nb");
        w.WriteEndElement();
        w.WriteEndElement();
        w.WriteEndDocument();
        w.Close();
        string sortie = Encoding.UTF8.GetString(ms.ToArray());
        string attendu =
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n" +
            "<Base id=\"1 &lt; 2 &amp; &quot;3&quot;\">\r\n" +
            "\t<Nom>Été</Nom>\r\n" +
            "\t<Donnees>AQIDBAU=</Donnees>\r\n" +
            "\t<Vide />\r\n" +
            "\t<q:Elt xmlns:q=\"urn:q\">a\r\nb</q:Elt>\r\n" +
            "</Base>";
        if (sortie != attendu)
        {
            Console.WriteLine(sortie);
            return 15;
        }

        // Relecture de ce qui a été écrit.
        XmlReader r2 = XmlReader.Create(new MemoryStream(ms.ToArray()));
        r2.ReadToFollowing("Donnees");
        byte[] b = new byte[16];
        int n = r2.ReadElementContentAsBase64(b, 0, 16);
        if (n != 5 || b[4] != 5) return 16;

        // ── XmlConvert ──
        if (XmlConvert.ToString(true) != "true" || !XmlConvert.ToBoolean(" 1 ")) return 17;
        if (XmlConvert.ToString(1.5) != "1.5" || XmlConvert.ToDouble("INF") != double.PositiveInfinity) return 18;
        DateTime d = new DateTime(2026, 12, 20, 10, 30, 0, DateTimeKind.Utc);
        string ds = XmlConvert.ToString(d, XmlDateTimeSerializationMode.Utc);
        if (ds != "2026-12-20T10:30:00Z") return 19;
        DateTime d2 = XmlConvert.ToDateTime(ds, XmlDateTimeSerializationMode.Utc);
        if (d2 != d || d2.Kind != DateTimeKind.Utc) return 20;
        if (XmlConvert.ToString(new TimeSpan(1, 2, 3, 4)) != "P1DT2H3M4S") return 21;
        if (XmlConvert.ToTimeSpan("PT1H30M") != new TimeSpan(1, 30, 0)) return 22;
        if (XmlConvert.EncodeName("a b") != "a_x0020_b" || XmlConvert.DecodeName("a_x0020_b") != "a b") return 23;

        // ── DOM ──
        XmlDocument doc = new XmlDocument();
        doc.LoadXml(Doc);
        XmlElement racine = doc.DocumentElement;
        if (racine == null || racine.Name != "Racine" || racine.GetAttribute("version") != "2") return 24;
        if (racine.ChildNodes.Count != 4) return 25;
        XmlNode e1 = racine.FirstChild;
        if (e1.InnerText != "Texte <1> été" || e1.Attributes["nom"].Value != "a&b") return 26;
        if (racine["Nombre"].InnerText != "42") return 27;
        XmlElement neuf = doc.CreateElement("Ajout");
        neuf.SetAttribute("cle", "v");
        neuf.InnerText = "z";
        racine.AppendChild(neuf);
        if (racine.LastChild != neuf || neuf.OuterXml != "<Ajout cle=\"v\">z</Ajout>") return 28;
        racine.RemoveChild(racine["Nombre"]);
        if (racine.ChildNodes.Count != 4) return 29;
        XmlElement copie = (XmlElement)neuf.CloneNode(true);
        if (copie.ParentNode != null || copie.InnerText != "z") return 30;
        neuf.InnerXml = "<a>1</a><b/>";
        if (neuf.ChildNodes.Count != 2 || neuf.InnerXml != "<a>1</a><b />") return 31;

        // Enregistrement en retrait puis relecture.
        StringWriter sw = new StringWriter();
        doc.Save(sw);
        XmlDocument doc2 = new XmlDocument();
        doc2.LoadXml(sw.ToString());
        if (doc2.DocumentElement.SelectSingleNode("Ajout/a").InnerText != "1") return 32;

        // ── XPath ──
        if (doc.SelectNodes("/Racine/Entree").Count != 2) return 33;
        if (doc.SelectSingleNode("//Entree[@nom='c']") == null) return 34;
        if (doc.SelectSingleNode("//Entree[2]").Attributes["nom"].Value != "c") return 35;
        if (doc.SelectNodes("//*[starts-with(name(), 'E')]").Count != 2) return 36;
        XmlNamespaceManager ns = new XmlNamespaceManager(doc.NameTable);
        ns.AddNamespace("pp", "urn:p");
        if (doc.SelectSingleNode("//pp:Special", ns) == null) return 37;
        XPathNavigator nav = doc.CreateNavigator();
        if (Convert.ToDouble(nav.Evaluate("count(//Entree) + 1")) != 3) return 38;
        if ((string)nav.Evaluate("string(/Racine/@version)") != "2") return 39;
        if (!(bool)nav.Evaluate("not(//Absent) and 2 > 1")) return 40;
        XPathNodeIterator it = nav.Select("/Racine/Entree/@nom");
        int k = 0;
        while (it.MoveNext()) k++;
        if (k != 2) return 41;
        XPathNavigator ajout = nav.SelectSingleNode("/Racine/Ajout");
        if (ajout == null || !ajout.MoveToChild("a", "")) return 42;
        ajout.SetValue("2");
        if (doc.SelectSingleNode("//Ajout/a").InnerText != "2") return 43;
        ajout.DeleteSelf();
        if (doc.SelectSingleNode("//Ajout/a") != null) return 44;
        if (ajout.Name != "Ajout") return 45;
        if ((string)nav.Evaluate("substring-after('cle=val', '=')") != "val") return 46;
        if ((string)nav.Evaluate("translate('abc', 'b', 'B')") != "aBc") return 47;

        return 200;
    }
}
