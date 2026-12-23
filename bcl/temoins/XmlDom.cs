// Témoin du System.Xml réduit (log4net de Greenshot 1.3, #389).
// Code de sortie attendu : 42.
// Sinon : le numéro (1 à 30) de la première vérification qui échoue.
using System;
using System.IO;
using System.Text;
using System.Xml;

static class XmlDom
{
    const string Config =
        "﻿<?xml version=\"1.0\" encoding=\"utf-8\" ?>\r\n<configuration>\r\n  <!-- commentaire -->\r\n" +
        "  <log4net>\r\n    <appender name=\"File\" type=\"log4net.Appender.RollingFileAppender\">\r\n" +
        "      <file value=\"a &amp; b &#x41;&#66;\" />\r\n      <layout><![CDATA[%date <x>]]></layout>\r\n" +
        "    </appender>\r\n    <root><level value='INFO'/><appender-ref ref=\"File\" /></root>\r\n  </log4net>\r\n</configuration>";

    static int Main()
    {
        XmlDocument doc = new XmlDocument();
        doc.XmlResolver = null;
        XmlReaderSettings s = new XmlReaderSettings();
        s.DtdProcessing = DtdProcessing.Ignore;
        doc.Load(XmlReader.Create(new MemoryStream(Encoding.UTF8.GetBytes(Config)), s));
        if (doc.DocumentElement == null || doc.DocumentElement.Name != "configuration") return 1;
        XmlNodeList l = doc.GetElementsByTagName("log4net");
        if (l.Count != 1) return 2;
        XmlElement log = (XmlElement)l[0];
        if (log.NodeType != XmlNodeType.Element || log.LocalName != "log4net") return 3;
        int elements = 0;
        foreach (XmlNode n in log.ChildNodes) if (n.NodeType == XmlNodeType.Element) elements++;
        if (elements != 2) return 4;
        XmlElement app = (XmlElement)log.FirstChild;
        if (app.GetAttribute("name") != "File") return 5;
        if (app.GetAttribute("absent") != "") return 6;
        if (app.GetAttributeNode("type") == null || app.GetAttributeNode("absent") != null) return 7;
        XmlElement file = (XmlElement)app.ChildNodes[0];
        if (file.GetAttribute("value") != "a & b AB") return 8;
        XmlNode layout = app.ChildNodes[1];
        if (!layout.HasChildNodes || layout.InnerText != "%date <x>") return 9;
        if (layout.FirstChild.NodeType != XmlNodeType.CDATA) return 10;
        XmlElement level = (XmlElement)doc.GetElementsByTagName("level")[0];
        if (level.GetAttribute("value") != "INFO") return 11;
        if (level.OwnerDocument != doc) return 12;
        // ImportNode dans un autre document (log4net copie la section).
        XmlDocument autre = new XmlDocument();
        XmlNode copie = autre.ImportNode(log, true);
        autre.AppendChild(copie);
        if (autre.DocumentElement.Name != "log4net" || copie.OwnerDocument != autre) return 13;
        if (((XmlElement)autre.GetElementsByTagName("file")[0]).GetAttribute("value") != "a & b AB") return 14;
        // Erreurs de syntaxe.
        try { new XmlDocument().LoadXml("<a><b></a>"); return 15; } catch (XmlException) { }
        try { new XmlDocument().LoadXml("<a/><b/>"); return 16; } catch (XmlException) { }
        // Réglages par défaut d'XmlReader : DTD interdite ; XmlDocument.LoadXml la saute.
        try { new XmlDocument().Load(XmlReader.Create(new StringReader("<!DOCTYPE a []><a/>"))); return 17; } catch (XmlException) { }
        XmlDocument dtd = new XmlDocument();
        dtd.LoadXml("<!DOCTYPE a [<!ELEMENT a ANY>]><a/>");
        if (dtd.DocumentElement.Name != "a") return 23;
        // Création et écriture.
        XmlDocument d2 = new XmlDocument();
        XmlElement r = d2.CreateElement("r");
        d2.AppendChild(r);
        r.SetAttribute("k", "1 < 2 \"q\"");
        r.AppendChild(d2.CreateTextNode("x & y"));
        if (d2.OuterXml != "<r k=\"1 &lt; 2 &quot;q&quot;\">x &amp; y</r>") return 18;
        // XmlConvert.
        if (XmlConvert.EncodeLocalName("a b:c") != "a_x0020_b_x003A_c") return 19;
        if (XmlConvert.DecodeName("a_x0020_b") != "a b") return 20;
        DateTime t = new DateTime(2026, 12, 19, 8, 5, 3, DateTimeKind.Utc);
        if (XmlConvert.ToString(t, XmlDateTimeSerializationMode.Utc) != "2026-12-19T08:05:03Z") return 21;
        // XmlTextWriter (XmlLayout de log4net).
        StringWriter sw = new StringWriter();
        XmlTextWriter w = new XmlTextWriter(sw);
        w.Formatting = Formatting.None;
        w.Namespaces = false;
        w.WriteStartElement("event");
        w.WriteAttributeString("level", "WARN");
        w.WriteStartElement("message");
        w.WriteString("a<b");
        w.WriteEndElement();
        w.WriteStartElement("data");
        w.WriteCData("c]]>d");
        w.WriteEndElement();
        w.WriteEndElement();
        w.Flush();
        if (sw.ToString() != "<event level=\"WARN\"><message>a&lt;b</message><data><![CDATA[c]]]]><![CDATA[>d]]></data></event>") return 22;
        return 42;
    }
}
